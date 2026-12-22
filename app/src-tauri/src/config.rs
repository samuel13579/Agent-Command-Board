//! Settings, detection, models and adapters for the window.

use crate::boards::{err, Res};
use crate::state::AppState;
use acb_core::adapters::{self, Adapter, Kind};
use acb_core::detect::Found;
use acb_core::models::{self, ModelInfo};
use acb_core::settings::Settings;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

#[derive(Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub config_dir: String,
    pub settings_file: String,
    pub adapters_dir: String,
    pub templates_dir: String,
    pub skills_dir: String,
    pub notes_dir: String,
    pub os: &'static str,
    pub acb: Option<String>,
    pub portable: bool,
}

#[tauri::command]
pub fn app_info(st: State<AppState>) -> AppInfo {
    let p = &st.paths;
    AppInfo {
        name: acb_core::APP_NAME,
        version: env!("CARGO_PKG_VERSION"),
        config_dir: p.config.display().to_string(),
        settings_file: p.settings_file().display().to_string(),
        adapters_dir: p.adapters_dir().display().to_string(),
        templates_dir: p.templates_dir().display().to_string(),
        skills_dir: p.skills_dir().display().to_string(),
        notes_dir: p.notes_dir().display().to_string(),
        os: std::env::consts::OS,
        acb: crate::dispatching::acb_exe().map(|x| x.display().to_string()),
        portable: std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("portable").exists())).unwrap_or(false),
    }
}

#[tauri::command]
pub fn get_settings(st: State<AppState>) -> Settings {
    st.settings()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, st: State<AppState>, settings: Settings) -> Res<()> {
    settings.save(&st.paths).map_err(err)?;
    let dir_changed = st.settings().boards_dir != settings.boards_dir;
    *st.settings.lock().unwrap() = settings;
    if dir_changed {
        st.found.lock().unwrap().clear();
    }
    let _ = app.emit("settings-changed", ());
    let _ = app.emit("boards-changed", ());
    Ok(())
}

/// Finds agents, servers and API keys. `full` also asks each agent for its version.
#[tauri::command]
pub async fn detect(app: AppHandle, full: bool) -> Res<Vec<Found>> {
    use tauri::Manager;
    let app2 = app.clone();
    let found = tauri::async_runtime::spawn_blocking(move || app2.state::<AppState>().detect(full)).await.map_err(err)?;
    let _ = app.emit("detected", ());
    Ok(found)
}

#[tauri::command]
pub fn last_detect(st: State<AppState>) -> Vec<Found> {
    st.found.lock().unwrap().clone()
}

#[tauri::command]
pub fn list_adapters(st: State<AppState>) -> Vec<Adapter> {
    st.adapters()
}

/// Models one adapter offers. `ask_tool` lets it run the tool's own listing command (some tools start up to
/// answer, so the window only does this when the user clicks).
#[tauri::command]
pub async fn list_models(app: AppHandle, adapter: String, ask_tool: bool) -> Res<Vec<ModelInfo>> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let all = st.adapters();
        let a = all.iter().find(|x| x.id == adapter).ok_or("unknown adapter")?;
        let s = st.settings();
        let exe = st.exes().get(&adapter).cloned();
        let srv_base;
        if a.kind == Kind::Server {
            srv_base = s.endpoint_for(a);
            return models::server_models(a, &srv_base).map_err(err);
        }
        models::list_cached(a, &st.paths.config, &s, &all, exe.as_deref(), ask_tool).map_err(err)
    })
    .await
    .map_err(err)?
}

#[derive(Deserialize)]
pub struct LinkServer {
    pub name: String,
    pub base_url: String,
    /// `ollama` or `openai`
    pub api: String,
    /// Name of an environment variable holding a key (optional, never the key).
    pub key_env: String,
    pub paid: bool,
}

#[derive(Serialize)]
pub struct Probe {
    pub ok: bool,
    pub detail: String,
    pub models: Vec<ModelInfo>,
}

fn server_adapter(l: &LinkServer) -> Res<Adapter> {
    let name = l.name.trim();
    if name.is_empty() {
        return Err("give the server a name".into());
    }
    let url = l.base_url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("the address must start with http:// or https://".into());
    }
    let ollama = l.api == "ollama";
    let toml = format!(
        "id = {id:?}\nname = {name:?}\nkind = \"server\"\ncost = {cost:?}\ndescription = \"Linked by hand.\"\nverified = true\n\n[server]\nbase_url = {url:?}\napi = {api:?}\nprobe = {probe:?}\nmodels_path = {mp:?}\n{key}",
        id = format!("custom-{}", adapters::sanitize(&name.to_lowercase())),
        cost = if l.paid { "api" } else { "local" },
        api = if ollama { "ollama" } else { "openai" },
        probe = if ollama { "/api/version" } else { "/v1/models" },
        mp = if ollama { "/api/tags" } else { "/v1/models" },
        key = if l.key_env.trim().is_empty() { String::new() } else { format!("\n[paid]\nenv = [{:?}]\n", l.key_env.trim()) },
    );
    adapters::parse(&toml).map_err(err)
}

/// Tries an address before linking it.
#[tauri::command]
pub async fn test_server(link: LinkServer) -> Res<Probe> {
    tauri::async_runtime::spawn_blocking(move || {
        let a = server_adapter(&link)?;
        let base = a.server.as_ref().map(|s| s.base_url.clone()).unwrap_or_default();
        Ok(match models::server_models(&a, &base) {
            Ok(m) => Probe { ok: true, detail: format!("answering, {} model(s)", m.len()), models: m },
            Err(e) => Probe { ok: false, detail: format!("no answer: {e}"), models: vec![] },
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn link_server(st: State<AppState>, link: LinkServer) -> Res<String> {
    let a = server_adapter(&link)?;
    let f = adapters::save_user_adapter(&st.paths, &a).map_err(err)?;
    st.reload_adapters();
    st.found.lock().unwrap().clear();
    Ok(f.display().to_string())
}

/// Removes an adapter file the user added (built-ins can't be removed, only hidden by turning the agent off).
#[tauri::command]
pub fn remove_adapter(st: State<AppState>, id: String) -> Res<()> {
    let a = st.adapters().into_iter().find(|x| x.id == id).ok_or("unknown adapter")?;
    if a.source.starts_with("built-in:") {
        return Err("built-in adapters can't be removed; turn the agent off instead".into());
    }
    std::fs::remove_file(&a.source).map_err(err)?;
    st.reload_adapters();
    st.found.lock().unwrap().clear();
    Ok(())
}

/// The adapter file text (built-in or the user's), for "Edit adapter".
#[tauri::command]
pub fn adapter_text(st: State<AppState>, id: String) -> Res<(String, String)> {
    let a = st.adapters().into_iter().find(|x| x.id == id).ok_or("unknown adapter")?;
    if let Some(file) = a.source.strip_prefix("built-in:") {
        let txt = adapters::BUILTIN.iter().find(|(f, _)| *f == file).map(|(_, t)| t.to_string()).unwrap_or_default();
        return Ok((txt, st.paths.adapters_dir().join(file).display().to_string()));
    }
    Ok((std::fs::read_to_string(&a.source).map_err(err)?, a.source))
}

/// Saves adapter text the user edited into their adapters folder (a copy overrides the built-in with the same id).
#[tauri::command]
pub fn save_adapter_text(st: State<AppState>, text: String) -> Res<String> {
    let a = adapters::parse(&text).map_err(|e| format!("not saved: {e}"))?;
    std::fs::create_dir_all(st.paths.adapters_dir()).map_err(err)?;
    let f = st.paths.adapters_dir().join(format!("{}.toml", adapters::sanitize(&a.id)));
    std::fs::write(&f, text).map_err(err)?;
    st.reload_adapters();
    st.found.lock().unwrap().clear();
    Ok(f.display().to_string())
}

#[tauri::command]
pub fn paid_lines(st: State<AppState>) -> Vec<String> {
    st.adapters().iter().filter(|a| a.is_agent()).map(|a| acb_core::cost::nopaid_line(&acb_core::cost::check(a))).collect()
}
