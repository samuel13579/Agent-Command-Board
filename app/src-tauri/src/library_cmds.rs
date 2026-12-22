//! Library (skills and notes), prompt templates and rules, and file previews.

use crate::boards::{err, Res};
use crate::state::AppState;
use acb_core::library::{self, Note, Skill};
use acb_core::templates::{self, Rule, TemplateInfo};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

fn board_dir(st: &AppState, board: &Option<String>) -> Option<PathBuf> {
    board.as_ref().filter(|b| !b.is_empty()).and_then(|b| st.settings().home().board(b)).map(|b| b.dir)
}

// ---------- skills ----------

#[tauri::command]
pub fn list_skills(st: State<AppState>) -> Vec<Skill> {
    library::skills(&st.paths, &st.adapters())
}

#[tauri::command]
pub fn read_skill(st: State<AppState>, name: String) -> Res<(String, String)> {
    let s = library::skills(&st.paths, &st.adapters()).into_iter().find(|s| s.name == name).ok_or("no such skill")?;
    let t = std::fs::read_to_string(&s.file).map_err(err)?;
    Ok((s.description, library::strip_front_matter(&t).trim_start().to_string()))
}

#[tauri::command]
pub fn save_skill(st: State<AppState>, name: String, description: String, body: String) -> Res<String> {
    library::save_skill(&st.paths, &name, &description, &body).map(|p| p.display().to_string()).map_err(err)
}

#[tauri::command]
pub fn delete_skill(st: State<AppState>, name: String) -> Res<()> {
    for a in st.adapters().iter().filter(|a| !a.skills.dir.is_empty()) {
        let _ = library::uninstall(&name, a);
    }
    library::delete_skill(&st.paths, &name).map_err(err)
}

#[tauri::command]
pub fn import_skill(st: State<AppState>, path: String) -> Res<String> {
    library::import_skill(&st.paths, Path::new(&path)).map_err(err)
}

/// Copies a skill into (or out of) an agent's own skills folder.
#[tauri::command]
pub fn install_skill(st: State<AppState>, name: String, adapter: String, on: bool) -> Res<()> {
    let a = st.adapters().into_iter().find(|a| a.id == adapter).ok_or("unknown agent")?;
    if on {
        library::install(&st.paths, &name, &a).map(|_| ()).map_err(err)
    } else {
        library::uninstall(&name, &a).map_err(err)
    }
}

// ---------- notes ----------

#[tauri::command]
pub fn list_notes(st: State<AppState>, board: Option<String>) -> Vec<Note> {
    let b = board.filter(|b| !b.is_empty()).and_then(|b| st.settings().home().board(&b));
    library::notes(&st.paths, b.as_ref())
}

#[tauri::command]
pub fn save_note(st: State<AppState>, name: String, text: String) -> Res<String> {
    library::save_note(&st.paths, &name, &text).map(|p| p.display().to_string()).map_err(err)
}

#[tauri::command]
pub fn delete_note(st: State<AppState>, path: String) -> Res<()> {
    let p = PathBuf::from(&path);
    // Only library notes are deleted from here (board notes belong to the board).
    if !p.starts_with(st.paths.notes_dir()) {
        return Err("only notes in your library can be deleted here".into());
    }
    std::fs::remove_file(p).map_err(err)
}

// ---------- templates and rules ----------

#[derive(Serialize)]
pub struct TemplateList {
    pub templates: Vec<TemplateInfo>,
    pub rules: Vec<Rule>,
    pub variables: Vec<(&'static str, &'static str)>,
}

pub const VARIABLES: &[(&str, &str)] = &[
    ("task", "what you typed in the dispatch box"),
    ("task_id", "the task's id on the board (1218.5)"),
    ("agent", "this agent's name on the board (claude)"),
    ("agent_name", "the tool's name (Claude Code)"),
    ("user", "your name from Settings"),
    ("board", "the board's name"),
    ("board_dir", "the board's folder"),
    ("board_cmd", "the board tool the agent calls (path to bb.cmd / bb)"),
    ("project", "the project folder"),
    ("team", "everyone dispatched, comma separated"),
    ("head", "the head of a team plan"),
    ("workers", "the workers of a team plan"),
    ("head_works", "\"yes\" when the head also takes a part"),
    ("assign_id", "a worker's assignment id"),
    ("categories", "the work categories used for ratings"),
    ("protocol", "path to the board rules file"),
    ("skills", "the skills you attached (names and where they are)"),
    ("notes", "the notes you attached (and the board's own)"),
    ("rules", "the rules you turned on in Prompts"),
    ("date", "today"),
];

#[tauri::command]
pub fn list_templates(st: State<AppState>, board: Option<String>) -> TemplateList {
    TemplateList { templates: templates::list(&st.paths, board_dir(&st, &board).as_deref()), rules: templates::rules(&st.paths), variables: VARIABLES.to_vec() }
}

#[tauri::command]
pub fn get_template(st: State<AppState>, name: String, board: Option<String>, agent: Option<String>) -> Res<TemplateInfo> {
    templates::resolve(&st.paths, board_dir(&st, &board).as_deref(), &name, agent.as_deref().filter(|a| !a.is_empty())).map_err(err)
}

/// Saves a template for everyone (board = None) or only for one board, optionally only for one agent.
#[tauri::command]
pub fn save_template(st: State<AppState>, name: String, board: Option<String>, agent: Option<String>, text: String) -> Res<String> {
    templates::save(&st.paths, board_dir(&st, &board).as_deref(), &name, agent.as_deref().filter(|a| !a.is_empty()), &text).map(|p| p.display().to_string()).map_err(err)
}

#[tauri::command]
pub fn reset_template(st: State<AppState>, name: String, board: Option<String>, agent: Option<String>) -> Res<()> {
    templates::reset(&st.paths, board_dir(&st, &board).as_deref(), &name, agent.as_deref().filter(|a| !a.is_empty())).map_err(err)
}

/// Saves the user's own rule (or a changed built-in one) into rules.toml.
#[tauri::command]
pub fn save_rule(st: State<AppState>, rule: Rule) -> Res<()> {
    let id = library::valid_name(&rule.id).map_err(err)?;
    let f = st.paths.templates_dir().join("rules.toml");
    let mut list: Vec<Rule> = std::fs::read_to_string(&f)
        .ok()
        .and_then(|t| toml::from_str::<RulesFile>(&t).ok())
        .map(|r| r.rule)
        .unwrap_or_default();
    list.retain(|r| r.id != id);
    if !rule.text.trim().is_empty() {
        list.push(Rule { id, ..rule });
    }
    std::fs::create_dir_all(st.paths.templates_dir()).map_err(err)?;
    std::fs::write(&f, toml::to_string_pretty(&RulesFile { rule: list }).map_err(err)?).map_err(err)
}

#[derive(Serialize, serde::Deserialize)]
struct RulesFile {
    rule: Vec<Rule>,
}

#[tauri::command]
pub fn render_template(text: String, vars: std::collections::BTreeMap<String, String>) -> (String, usize) {
    let out = templates::render(&text, &vars);
    let n = templates::estimate_tokens(&out);
    (out, n)
}

// ---------- file preview ----------

#[derive(Serialize)]
pub struct FilePreview {
    pub path: String,
    /// markdown | html | image | pdf | text | missing | too-big
    pub kind: String,
    pub text: String,
    /// Base64 bytes for images and PDFs.
    pub data: String,
    /// `preview://` / `http://preview.localhost` URL for HTML (and images).
    pub url: String,
    pub mime: String,
    pub size: u64,
}

const MAX_PREVIEW: u64 = 25 * 1024 * 1024;

fn expand_preview_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix(r"~\")) {
        if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
            return PathBuf::from(home).join(rest.replace('/', std::path::MAIN_SEPARATOR_STR));
        }
    }
    PathBuf::from(trimmed)
}

fn preview_fallback_roots(st: &AppState, doc_path: &Path, board: Option<&str>) -> Vec<PathBuf> {
    let s = st.settings();
    let home = s.home();
    let mut roots = Vec::new();
    let push_unique = |roots: &mut Vec<PathBuf>, dir: PathBuf| {
        if dir.is_dir() && !roots.iter().any(|r| r == &dir) {
            roots.push(dir);
        }
    };
    if let Some(name) = board.filter(|b| !b.is_empty()) {
        if let Some(b) = home.board(name) {
            if let Some(proj) = b.project {
                push_unique(&mut roots, proj);
            }
            push_unique(&mut roots, b.dir);
        }
    }
    if roots.is_empty() {
        let doc_canon = std::fs::canonicalize(doc_path).ok();
        for b in home.boards() {
            let b_dir_canon = std::fs::canonicalize(&b.dir).ok();
            let proj_path = b.project;
            let proj_canon = proj_path.as_ref().and_then(|p| std::fs::canonicalize(p).ok());
            let in_board = doc_canon.as_ref().is_some_and(|dc| {
                b_dir_canon.as_ref().is_some_and(|bd| dc.starts_with(bd))
                    || proj_canon.as_ref().is_some_and(|pd| dc.starts_with(pd))
            });
            if in_board {
                if let Some(pp) = proj_path {
                    push_unique(&mut roots, pp);
                }
                push_unique(&mut roots, b.dir);
                break;
            }
        }
    }
    roots
}

#[tauri::command]
pub async fn resolve_board_links(st: State<'_, AppState>, board: String, paths: Vec<String>) -> Result<std::collections::HashMap<String, String>, String> {
    let settings = st.settings();
    let home = settings.home();
    let Some(b) = home.board(&board) else { return Ok(Default::default()) };
    let base = b.project.as_deref().unwrap_or(&b.dir);
    let mut roots = vec![b.dir.clone(), b.dir.join("notes")];
    for sub in ["docs/mockups", "docs/mockups/research", "docs/mockups/map-design-kit", "docs/research", "docs"] {
        roots.push(base.join(sub));
    }
    Ok(paths.into_iter().filter_map(|raw| {
        let expanded = expand_preview_path(&raw);
        let path = crate::preview::resolve_local_ref(&expanded.to_string_lossy(), base, &roots)
            .or_else(|| {
                // Keep older records useful after review pages move.
                let rel = expanded.strip_prefix(base).unwrap_or(&expanded).strip_prefix("docs").ok()?;
                crate::preview::resolve_local_ref(&rel.to_string_lossy(), &base.join("docs/mockups"), &[])
            })?;
        Some((raw, path.display().to_string()))
    }).collect())
}

#[tauri::command]
pub fn preview_file(st: State<AppState>, path: String, board: Option<String>) -> FilePreview {
    let p = expand_preview_path(&path);
    let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    let mut fp = FilePreview {
        path: p.display().to_string(),
        kind: "missing".into(),
        text: String::new(),
        data: String::new(),
        url: String::new(),
        mime: String::new(),
        size,
    };
    if !p.is_file() {
        return fp;
    }
    if size > MAX_PREVIEW {
        fp.kind = "too-big".into();
        return fp;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let (kind, mime) = match ext.as_str() {
        "md" | "markdown" => ("markdown", "text/markdown"),
        "html" | "htm" => ("html", "text/html"),
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "gif" => ("image", "image/gif"),
        "webp" => ("image", "image/webp"),
        "bmp" => ("image", "image/bmp"),
        "svg" => ("image", "image/svg+xml"),
        "pdf" => ("pdf", "application/pdf"),
        _ => ("text", "text/plain"),
    };
    fp.kind = kind.into();
    fp.mime = mime.into();
    let fallback_roots = preview_fallback_roots(&st, &p, board.as_deref());
    let doc_dir = p.parent();
    {
        let mut scope = st.preview.lock().unwrap();
        scope.allow_file(&p);
        if let Some(dir) = doc_dir {
            scope.allow_root(dir);
        }
        for r in &fallback_roots {
            scope.allow_root(r);
        }
        scope.set_active_doc(doc_dir, &fallback_roots);
    }
    match kind {
        "markdown" => {
            let raw = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let mut scope = st.preview.lock().unwrap();
            fp.text = crate::preview::prepare_markdown(&raw, &p, &fallback_roots, &mut scope);
        }
        "html" => {
            let raw = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let base = doc_dir.unwrap_or_else(|| Path::new("."));
            {
                let mut scope = st.preview.lock().unwrap();
                crate::preview::register_html_refs(&raw, base, &fallback_roots, &mut scope);
            }
            fp.url = crate::preview::path_to_preview_url(&p);
            fp.text = raw;
        }
        "image" => {
            fp.url = crate::preview::path_to_preview_url(&p);
            if let Ok(b) = std::fs::read(&p) {
                fp.data = base64(&b);
            }
        }
        "pdf" => {
            if let Ok(b) = std::fs::read(&p) {
                fp.data = base64(&b);
            }
        }
        _ => {
            fp.text = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        }
    }
    fp
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_reference() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }
}
