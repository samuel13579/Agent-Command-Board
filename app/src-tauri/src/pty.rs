//! Terminal tabs inside the app: each agent (or shell) runs in a pseudo-terminal owned by the app, so the app
//! knows exactly which sessions are alive and can type into them. Output goes to the window as `pty-data`.

use crate::boards::{err, Res};
use crate::state::AppState;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct Session {
    pub info: SessionInfo,
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    alive: Arc<AtomicBool>,
    /// Recent output, so a tab opened later (or after a reload) shows what happened.
    pub scrollback: Arc<Mutex<String>>,
    /// Output since you last typed in this tab: where an approval prompt would show.
    tail: Arc<Mutex<String>>,
    t0: Instant,
    /// Milliseconds after `t0` of the last output and of the last key you typed.
    last_output: Arc<AtomicU64>,
    last_input: Arc<AtomicU64>,
    patterns: Vec<regex::Regex>,
    /// How it was started (to start it again in its own terminal window when the app closes).
    spec: SpawnSpec,
}

impl Session {
    /// Seconds since anything happened in this tab (output or typing).
    pub fn idle_secs(&self) -> u64 {
        let last = self.last_output.load(Ordering::SeqCst).max(self.last_input.load(Ordering::SeqCst));
        (self.t0.elapsed().as_millis() as u64).saturating_sub(last) / 1000
    }
    /// Milliseconds since the program last printed anything.
    pub fn quiet_ms(&self) -> u64 {
        (self.t0.elapsed().as_millis() as u64).saturating_sub(self.last_output.load(Ordering::SeqCst))
    }
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    /// Asks the OS whether the program ended (on Windows the output pipe can stay open after it exits).
    fn reap(&self) -> bool {
        if self.is_alive() && matches!(self.child.lock().unwrap().try_wait(), Ok(Some(_))) {
            self.alive.store(false, Ordering::SeqCst);
            return true;
        }
        false
    }
    /// The approval prompt on screen, if the agent is waiting for one (checked once output settles).
    fn check_attention(&self) -> Option<String> {
        if !self.is_alive() || self.patterns.is_empty() {
            return None;
        }
        let quiet = (self.t0.elapsed().as_millis() as u64).saturating_sub(self.last_output.load(Ordering::SeqCst));
        if quiet < 600 {
            return self.info.attention.clone();
        }
        let tail = self.tail.lock().unwrap().clone();
        acb_core::screen::needs_approval(&tail, &self.patterns)
    }
    pub fn kill(&self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct SessionInfo {
    pub id: u32,
    pub title: String,
    pub board: String,
    pub agent: String,
    pub cwd: String,
    pub command: String,
    pub started: String,
    pub alive: bool,
    /// The agent waits for you to approve something: the prompt line.
    pub attention: Option<String>,
    pub idle_secs: u64,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct SpawnSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: BTreeMap<String, String>,
    pub title: String,
    pub board: String,
    pub agent: String,
    pub type_after_start: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Serialize, Clone)]
struct Data {
    id: u32,
    data: String,
}

const SCROLLBACK: usize = 400_000;
const TAIL: usize = 12_000;

/// Programs that Windows can't start directly (npm's .cmd shims) go through cmd.exe; their arguments lose the
/// characters cmd.exe would interpret.
fn windows_wrap(program: &str, args: &[String]) -> (String, Vec<String>) {
    let lower = program.to_ascii_lowercase();
    if cfg!(windows) && (lower.ends_with(".cmd") || lower.ends_with(".bat")) {
        let safe: Vec<String> = args.iter().map(|a| a.replace('"', "'").replace('%', "％").replace(['\r', '\n'], " ")).collect();
        let mut v = vec!["/d".to_string(), "/s".to_string(), "/c".to_string(), program.to_string()];
        v.extend(safe);
        return ("cmd.exe".into(), v);
    }
    (program.to_string(), args.to_vec())
}

pub fn spawn(app: &AppHandle, spec: SpawnSpec) -> Res<SessionInfo> {
    let st = app.state::<AppState>();
    let size = PtySize { rows: if spec.rows > 0 { spec.rows } else { 32 }, cols: if spec.cols > 0 { spec.cols } else { 120 }, pixel_width: 0, pixel_height: 0 };
    let pair = native_pty_system().openpty(size).map_err(err)?;
    let (program, args) = windows_wrap(&spec.program, &spec.args);
    let mut cmd = CommandBuilder::new(&program);
    cmd.args(&args);
    let cwd = if spec.cwd.is_empty() { dirs_home() } else { PathBuf::from(&spec.cwd) };
    cmd.cwd(&cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    for (k, v) in &spec.env {
        if v.is_empty() {
            cmd.env_remove(k);
        } else {
            cmd.env(k, v);
        }
    }
    let child = pair.slave.spawn_command(cmd).map_err(|e| format!("could not start {}: {e}", spec.program))?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(err)?;
    let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(pair.master.take_writer().map_err(err)?));
    let id = st.next_pty.fetch_add(1, Ordering::SeqCst);
    let info = SessionInfo {
        id,
        title: if spec.title.is_empty() { spec.program.clone() } else { spec.title.clone() },
        board: spec.board.clone(),
        agent: spec.agent.clone(),
        cwd: cwd.display().to_string(),
        command: std::iter::once(spec.program.clone()).chain(spec.args.iter().map(|a| if a.len() > 60 { format!("{}…", a.chars().take(60).collect::<String>()) } else { a.clone() })).collect::<Vec<_>>().join(" "),
        started: chrono::Local::now().format("%H:%M:%S").to_string(),
        alive: true,
        attention: None,
        idle_secs: 0,
    };
    // Approval prompts: the common ones, plus the agent's own from its adapter (shells get none).
    let patterns = if spec.agent.is_empty() {
        vec![]
    } else {
        let extra = st.adapters().into_iter().find(|a| a.id == spec.agent).map(|a| a.launch.approval_patterns).unwrap_or_default();
        acb_core::screen::approval_patterns(&extra)
    };
    let tail = Arc::new(Mutex::new(String::new()));
    let last_input = Arc::new(AtomicU64::new(0));
    let alive = Arc::new(AtomicBool::new(true));
    let scrollback = Arc::new(Mutex::new(String::new()));
    let last_output = Arc::new(AtomicU64::new(0));
    let t0 = Instant::now();

    // Output pump: bytes -> text (keeping split UTF-8 sequences for the next read) -> window.
    {
        let app = app.clone();
        let alive = alive.clone();
        let sb = scrollback.clone();
        let tl = tail.clone();
        let last = last_output.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 16384];
            let mut carry: Vec<u8> = vec![];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        carry.extend_from_slice(&buf[..n]);
                        let valid = match std::str::from_utf8(&carry) {
                            Ok(_) => carry.len(),
                            Err(e) => {
                                if e.error_len().is_some() { carry.len() } else { e.valid_up_to() }
                            }
                        };
                        let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
                        carry.drain(..valid);
                        last.store(t0.elapsed().as_millis() as u64, Ordering::SeqCst);
                        {
                            let mut t = tl.lock().unwrap();
                            t.push_str(&text);
                            if t.len() > TAIL {
                                let cut = t.len() - TAIL;
                                let cut = (cut..t.len()).find(|i| t.is_char_boundary(*i)).unwrap_or(t.len());
                                t.drain(..cut);
                            }
                        }
                        {
                            let mut s = sb.lock().unwrap();
                            s.push_str(&text);
                            if s.len() > SCROLLBACK {
                                let cut = s.len() - SCROLLBACK;
                                let cut = (cut..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len());
                                s.drain(..cut);
                            }
                        }
                        let _ = app.emit("pty-data", Data { id, data: text });
                    }
                }
            }
            alive.store(false, Ordering::SeqCst);
            let _ = app.emit("pty-exit", id);
            if let Some(s) = app.state::<AppState>().ptys.lock().unwrap().get_mut(&id) {
                s.info.alive = false;
            }
        });
    }

    // Tools that take the prompt typed in: wait until the screen settles, then type it and press Enter.
    if let Some(text) = spec.type_after_start.clone().filter(|t| !t.trim().is_empty()) {
        let w = writer.clone();
        let last = last_output.clone();
        let alive2 = alive.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(250));
                if !alive2.load(Ordering::SeqCst) {
                    return;
                }
                let since_output = t0.elapsed().as_millis() as u64 - last.load(Ordering::SeqCst);
                let some_output = last.load(Ordering::SeqCst) > 0;
                if (some_output && since_output > 1500 && start.elapsed() > Duration::from_secs(2)) || start.elapsed() > Duration::from_secs(20) {
                    break;
                }
            }
            let mut g = w.lock().unwrap();
            let _ = g.write_all(text.as_bytes());
            let _ = g.flush();
            std::thread::sleep(Duration::from_millis(300));
            let _ = g.write_all(b"\r");
            let _ = g.flush();
        });
    }

    let session = Session { info: info.clone(), master: pair.master, writer, child: Arc::new(Mutex::new(child)), alive, scrollback, tail, t0, last_output, last_input, patterns, spec };
    st.ptys.lock().unwrap().insert(id, session);
    let _ = app.emit("pty-list", ());
    Ok(info)
}

fn dirs_home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// The user's shell for "Open shell" and run requests.
pub fn shell() -> (String, Vec<String>) {
    if cfg!(windows) {
        let ps = if which_ok("pwsh") { "pwsh" } else { "powershell" };
        (ps.into(), vec!["-NoLogo".into()])
    } else {
        (std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into()), vec!["-l".into()])
    }
}

/// A shell that runs one command, then stays open.
pub fn shell_running(command: &str) -> (String, Vec<String>) {
    if cfg!(windows) {
        let ps = if which_ok("pwsh") { "pwsh" } else { "powershell" };
        (ps.into(), vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), command.into()])
    } else {
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
        (sh.clone(), vec!["-c".into(), format!("{command}; exec {sh}")])
    }
}

fn which_ok(p: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|d| d.join(format!("{p}.exe")).is_file() || d.join(p).is_file()))
        .unwrap_or(false)
}

#[tauri::command]
pub fn pty_spawn(app: AppHandle, spec: SpawnSpec) -> Res<SessionInfo> {
    spawn(&app, spec)
}

#[tauri::command]
pub fn pty_shell(app: AppHandle, cwd: String, board: String) -> Res<SessionInfo> {
    let (program, args) = shell();
    spawn(&app, SpawnSpec { program, args, cwd, title: format!("shell {board}"), board, ..Default::default() })
}

#[tauri::command]
pub fn pty_write(app: AppHandle, st: State<AppState>, id: u32, data: String) -> Res<()> {
    let (w, had) = {
        let mut p = st.ptys.lock().unwrap();
        let s = p.get_mut(&id).ok_or("no such terminal")?;
        // You answered (or typed): what was on screen no longer counts as waiting for you.
        s.tail.lock().unwrap().clear();
        s.last_input.store(s.t0.elapsed().as_millis() as u64, Ordering::SeqCst);
        (s.writer.clone(), s.info.attention.take().is_some())
    };
    if had {
        let _ = app.emit("pty-list", ());
        crate::tray::update(&app);
    }
    let mut g = w.lock().unwrap();
    g.write_all(data.as_bytes()).map_err(err)?;
    g.flush().map_err(err)
}

#[tauri::command]
pub fn pty_resize(st: State<AppState>, id: u32, cols: u16, rows: u16) -> Res<()> {
    let p = st.ptys.lock().unwrap();
    let s = p.get(&id).ok_or("no such terminal")?;
    s.master.resize(PtySize { rows: rows.max(2), cols: cols.max(10), pixel_width: 0, pixel_height: 0 }).map_err(err)
}

#[tauri::command]
pub fn pty_kill(app: AppHandle, st: State<AppState>, id: u32) -> Res<()> {
    let s = st.ptys.lock().unwrap().remove(&id);
    if let Some(s) = s {
        s.kill();
    }
    let _ = app.emit("pty-list", ());
    Ok(())
}

#[tauri::command]
pub fn pty_list(st: State<AppState>) -> Vec<SessionInfo> {
    let p = st.ptys.lock().unwrap();
    let mut v: Vec<SessionInfo> = p.values().map(|s| SessionInfo { alive: s.is_alive(), idle_secs: s.idle_secs(), ..s.info.clone() }).collect();
    v.sort_by_key(|s| s.id);
    v
}

#[tauri::command]
pub fn pty_scrollback(st: State<AppState>, id: u32) -> Res<String> {
    let p = st.ptys.lock().unwrap();
    let s = p.get(&id).ok_or("no such terminal")?;
    let text = s.scrollback.lock().unwrap().clone();
    Ok(text)
}

/// Looks for approval prompts in every agent tab. Returns the tabs that just started waiting for you, and whether
/// anything changed.
pub fn scan_attention(st: &AppState) -> (Vec<SessionInfo>, bool) {
    let mut p = st.ptys.lock().unwrap();
    let mut fresh = vec![];
    let mut changed = false;
    for s in p.values_mut() {
        if s.reap() {
            s.info.alive = false;
            changed = true;
        }
        let now = s.check_attention();
        if now != s.info.attention {
            changed = true;
            if now.is_some() && s.info.attention.is_none() {
                fresh.push(SessionInfo { attention: now.clone(), ..s.info.clone() });
            }
            s.info.attention = now;
        }
    }
    (fresh, changed)
}

/// Tabs waiting for an approval (for the tray and the window title).
pub fn attention_count(st: &AppState) -> usize {
    st.ptys.lock().unwrap().values().filter(|s| s.info.attention.is_some()).count()
}

/// Stops every session (on quit).
pub fn kill_all(st: &AppState) {
    for (_, s) in st.ptys.lock().unwrap().drain() {
        let _ = s.child.lock().unwrap().kill();
    }
}

/// Agent tabs still running (what closing the app would stop).
pub fn running_agents(st: &AppState) -> Vec<SessionInfo> {
    let p = st.ptys.lock().unwrap();
    let mut v: Vec<SessionInfo> = p.values().filter(|s| s.is_alive() && !s.info.agent.is_empty()).map(|s| s.info.clone()).collect();
    v.sort_by_key(|s| s.id);
    v
}

/// Typed into a resumed agent (adapters whose `resume` has `{prompt}`), so it keeps working instead of waiting.
const CARRY_ON: &str = "You were moved to your own terminal window and restarted. Carry on exactly where you left off: re-check the board and the files you were changing, then continue the same task.";

/// The command that carries an agent on outside the app: its adapter's `resume` (picks up the conversation in
/// the same folder), else the command it was started with.
fn outside_command(st: &AppState, spec: &SpawnSpec) -> (String, Vec<String>) {
    let resume = st.adapters().into_iter().find(|a| a.id == spec.agent).map(|a| a.launch.resume).unwrap_or_default();
    if resume.is_empty() {
        return (spec.program.clone(), spec.args.clone());
    }
    let mut argv: Vec<String> = resume.iter().map(|x| x.replace("{exe}", &spec.program).replace("{prompt}", CARRY_ON)).collect();
    let program = argv.remove(0);
    (program, argv)
}

/// Saves the agent's screen to the logs folder and stops it; returns how to start it again outside the app.
fn take_out(st: &AppState, s: Session, stamp: &str) -> Option<(SpawnSpec, String, PathBuf)> {
    let was_agent = s.is_alive() && !s.info.agent.is_empty();
    let mut keep = None;
    if was_agent {
        let logs = st.paths.logs_dir().join("terminals");
        let _ = std::fs::create_dir_all(&logs);
        let log = logs.join(format!("{stamp}-{}-{}.txt", s.info.agent, s.info.id));
        let text = acb_core::screen::plain(&s.scrollback.lock().unwrap());
        let _ = std::fs::write(&log, text);
        keep = Some((s.spec.clone(), s.info.title.clone(), log));
    }
    s.kill();
    keep
}

/// Starts stopped agents again in their own terminal windows (Windows Terminal tabs where there is one).
fn reopen_outside(st: &AppState, moving: Vec<(SpawnSpec, String, PathBuf)>) -> Vec<String> {
    let mut out = vec![];
    if !moving.is_empty() {
        // Let the stopped agents finish writing their session files before the resumed ones read them.
        std::thread::sleep(Duration::from_millis(800));
    }
    for (spec, title, log) in moving {
        let (program, args) = outside_command(st, &spec);
        let cwd = if spec.cwd.is_empty() { dirs_home() } else { PathBuf::from(&spec.cwd) };
        let mut env = spec.env.clone();
        env.insert("ACB_PREVIOUS_SCREEN".into(), log.display().to_string());
        match acb_core::terminal::open_external(&cwd, &program, &args, &env, &title) {
            Ok(m) => out.push(format!("{title}: {m} (screen saved to {})", log.display())),
            Err(e) => out.push(format!("{title}: could not open a terminal: {e} (screen saved to {})", log.display())),
        }
    }
    out
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// Saves each running agent's screen to the logs folder, stops it, and starts it again in its own terminal window
/// so the work goes on after the app closes (it picks up the same conversation). Shell tabs just stop.
/// Returns one line per agent saying what happened.
pub fn pop_out_all(st: &AppState) -> Vec<String> {
    let sessions: Vec<Session> = st.ptys.lock().unwrap().drain().map(|(_, s)| s).collect();
    let t = stamp();
    let moving: Vec<_> = sessions.into_iter().filter_map(|s| take_out(st, s, &t)).collect();
    reopen_outside(st, moving)
}

/// "Move to its own window" on one agent tab.
#[tauri::command]
pub async fn pty_pop_out(app: AppHandle, id: u32) -> Res<String> {
    let app2 = app.clone();
    let lines = tauri::async_runtime::spawn_blocking(move || {
        let st = app2.state::<AppState>();
        // Wait (up to 90 s) for a quiet moment, so a running step or a file write isn't cut off mid-way.
        let until = Instant::now() + Duration::from_secs(90);
        while Instant::now() < until {
            let quiet = st.ptys.lock().unwrap().get(&id).map(|s| s.quiet_ms() >= 4000 || s.info.attention.is_some() || !s.is_alive());
            if quiet != Some(false) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let s = st.ptys.lock().unwrap().remove(&id).ok_or("no such terminal")?;
        if !s.is_alive() || s.info.agent.is_empty() {
            st.ptys.lock().unwrap().insert(id, s);
            return Err("only a running agent tab can move to its own window".to_string());
        }
        let moving: Vec<_> = take_out(&st, s, &stamp()).into_iter().collect();
        Ok::<_, String>(reopen_outside(&st, moving))
    })
    .await
    .map_err(err)??;
    let _ = app.emit("pty-list", ());
    Ok(lines.join("\n"))
}
