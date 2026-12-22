//! Finds the AI tools on this computer without starting anything that wasn't asked for:
//! - coding agents: PATH and usual install folders, then `--version` (only for tools whose adapter lists it)
//! - local model servers: a quick request to their usual port (never their own command: that can start them)
//! - cloud APIs: whether the usual environment variable is set (the key itself is never read out or shown)

use crate::adapters::{expand, Adapter, Kind};
use crate::models::{self, ModelInfo};
use crate::net;
use crate::settings::Settings;
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// Agent found / server answering / API key set.
    Ready,
    /// Server installed but not running.
    Stopped,
    Missing,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub state: State,
    pub exe: Option<String>,
    pub version: Option<String>,
    pub endpoint: Option<String>,
    /// One line for people: where it was found, or how to get it.
    pub detail: String,
    /// Running servers: their models (with thinking levels where known).
    pub models: Vec<ModelInfo>,
    /// Cloud API adapter: the providers whose key is set.
    pub providers: Vec<String>,
    pub verified: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Run `--version` on found agents (a few hundred ms each, in parallel).
    pub versions: bool,
    /// Ask running servers for their models.
    pub server_models: bool,
}

pub fn detect_all(adapters: &[Adapter], settings: &Settings, opts: &Options) -> Vec<Found> {
    let mut out: Vec<Found> = std::thread::scope(|s| {
        let hs: Vec<_> = adapters.iter().map(|a| s.spawn(move || detect_one(a, settings, opts))).collect();
        hs.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    // Two servers on one port (llama.cpp, LocalAI, ...): keep the one whose probe was specific.
    out.sort_by_key(|a| (kind_rank(&a.kind), state_rank(&a.state), a.name.to_ascii_lowercase()));
    out
}

fn kind_rank(k: &Kind) -> u8 {
    match k {
        Kind::Cli => 0,
        Kind::Server => 1,
        Kind::Api => 2,
    }
}
fn state_rank(s: &State) -> u8 {
    match s {
        State::Ready => 0,
        State::Stopped => 1,
        State::Missing => 2,
    }
}

pub fn detect_one(a: &Adapter, settings: &Settings, opts: &Options) -> Found {
    let mut f = Found {
        id: a.id.clone(),
        name: a.name.clone(),
        kind: a.kind.clone(),
        state: State::Missing,
        exe: None,
        version: None,
        endpoint: None,
        detail: String::new(),
        models: vec![],
        providers: vec![],
        verified: a.verified,
    };
    match a.kind {
        Kind::Cli => {
            let override_exe = settings.slot(&a.id).map(|s| s.exe.clone()).filter(|e| !e.is_empty());
            f.exe = override_exe.filter(|e| Path::new(e).exists()).or_else(|| find_exe(a));
            if let Some(exe) = &f.exe {
                f.state = State::Ready;
                f.detail = exe.clone();
                if opts.versions && !a.detect.version_args.is_empty() {
                    let mut argv = vec![exe.clone()];
                    argv.extend(a.detect.version_args.iter().cloned());
                    if let Ok(v) = models::run_with_timeout(&argv, Duration::from_secs(8)) {
                        f.version = v.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(80).collect());
                    }
                }
                if !a.uses_server.is_empty() {
                    f.detail = format!("{exe} (needs a local model server: {})", a.uses_server);
                }
            } else {
                f.detail = if a.install.is_empty() { a.homepage.clone() } else { a.install.clone() };
            }
        }
        Kind::Server => {
            let ep = settings.endpoint_for(a);
            f.endpoint = Some(ep.clone());
            let srv = a.server.as_ref().unwrap();
            let running = probe(&ep, &srv.probe, &srv.probe_key);
            f.exe = find_exe(a);
            if running {
                f.state = State::Ready;
                f.detail = format!("running at {ep}");
                if opts.server_models {
                    match models::server_models(a, &ep) {
                        Ok(m) => {
                            f.detail = format!("running at {ep}, {} model{}", m.len(), if m.len() == 1 { "" } else { "s" });
                            f.models = m;
                        }
                        Err(e) => f.detail = format!("running at {ep} (model list failed: {e})"),
                    }
                }
            } else if f.exe.is_some() {
                f.state = State::Stopped;
                f.detail = format!("installed ({}), not running", f.exe.as_deref().unwrap_or(""));
            } else {
                f.detail = a.install.clone();
            }
        }
        Kind::Api => {
            for p in &a.providers {
                if p.env.iter().any(|v| env_set(v)) {
                    f.providers.push(p.id.clone());
                }
            }
            if !f.providers.is_empty() {
                f.state = State::Ready;
                let names: Vec<&str> = a.providers.iter().filter(|p| f.providers.contains(&p.id)).map(|p| p.name.as_str()).collect();
                f.detail = format!("key set for: {} (billed per token)", names.join(", "));
            } else {
                f.detail = "no API key set (optional; billed per token)".into();
            }
        }
    }
    f
}

/// True if the variable is set in this process (or, on Windows, in the user's or machine's environment).
pub fn env_set(name: &str) -> bool {
    std::env::var(name).map(|v| !v.trim().is_empty() && v != "0" && !v.eq_ignore_ascii_case("false")).unwrap_or(false)
        || registry_env_names().iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Only Windows keeps these outside the process.
#[cfg(not(windows))]
fn registry_env_names() -> Vec<String> {
    vec![]
}

/// Names of the user's and machine's environment variables as stored now (a running app only sees the values
/// it inherited at start). Cached for 30 s.
#[cfg(windows)]
fn registry_env_names() -> Vec<String> {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(std::time::Instant, Vec<String>)>> = Mutex::new(None);
    let mut g = CACHE.lock().unwrap();
    if let Some((t, v)) = g.as_ref() {
        if t.elapsed() < Duration::from_secs(30) {
            return v.clone();
        }
    }
    let mut names = vec![];
    for key in ["HKCU\\Environment", "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment"] {
        let out = std::process::Command::new("reg")
            .args(["query", key])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .creation_flags_no_window()
            .output();
        if let Ok(o) = out {
            for l in String::from_utf8_lossy(&o.stdout).lines() {
                // "    NAME    REG_SZ    value": a value with no data has only two columns
                let cols: Vec<&str> = l.split("    ").map(str::trim).filter(|c| !c.is_empty()).collect();
                if cols.len() >= 3 && cols[1].starts_with("REG_") {
                    names.push(cols[0].to_string());
                }
            }
        }
    }
    *g = Some((std::time::Instant::now(), names.clone()));
    names
}

#[cfg(windows)]
trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}
#[cfg(windows)]
impl NoWindow for std::process::Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

/// First of the adapter's commands on PATH, else the first existing install path.
pub fn find_exe(a: &Adapter) -> Option<String> {
    for c in &a.detect.commands {
        if let Ok(p) = which::which(c) {
            return Some(p.display().to_string());
        }
    }
    for p in &a.detect.paths {
        let e = expand(p);
        if Path::new(&e).exists() {
            return Some(e);
        }
    }
    None
}

/// A quick GET to see whether a server is up (and is the server we think it is).
pub fn probe(base: &str, path: &str, key: &str) -> bool {
    match net::get(&net::join(base, path), 1200, None) {
        Ok((200, body)) => {
            if key.is_empty() {
                return true;
            }
            serde_json::from_str::<serde_json::Value>(&body).map(|v| v.get(key).is_some()).unwrap_or(false)
        }
        _ => false,
    }
}
