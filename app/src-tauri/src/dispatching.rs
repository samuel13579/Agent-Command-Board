//! Dispatch from the window: preview prompts, check paid usage, start agents (in terminal tabs or the OS
//! terminal), follow team plans, run or decline run requests, and set up the demo project.

use crate::boards::{err, find, Res};
use crate::pty::{self, SpawnSpec};
use crate::state::AppState;
use acb_core::analysis::View;
use acb_core::board::{self, Board};
use acb_core::cost;
use acb_core::dispatch::{self, Ctx, Launch, Request};
use acb_core::settings::{PaidPolicy, Settings};
use acb_core::templates;
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager, State};

/// Every board gets a tool agents can call. Boards from the original PowerShell setup keep their bb.cmd.
pub fn ensure_tool(s: &Settings, b: &Board) -> Res<()> {
    if s.legacy_tool() && cfg!(windows) {
        let f = b.dir.join("bb.cmd");
        if !f.exists() {
            std::fs::write(&f, "@echo off\r\nset BB_BOARD=%~dp0\r\npowershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0..\\_tool\\bb.ps1\" %*\r\n").map_err(err)?;
        }
        return Ok(());
    }
    let exe = acb_exe().ok_or("the acb tool was not found next to the app")?;
    dispatch::ensure_board_tool(b, &exe).map_err(err)?;
    Ok(())
}

/// The `acb` program shipped next to the app.
pub fn acb_exe() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let name = if cfg!(windows) { "acb.exe" } else { "acb" };
    [dir.join(name), dir.join("bin").join(name), dir.join("../Resources").join(name)].into_iter().find(|p| p.is_file())
}

#[derive(Serialize)]
pub struct PreviewItem {
    pub agent: String,
    pub text: String,
    pub tokens: usize,
}

#[tauri::command]
pub fn preview_prompt(st: State<AppState>, req: Request) -> Res<Vec<PreviewItem>> {
    let b = find(&st, &req.board)?;
    let s = st.settings();
    let a = st.adapters();
    let exes = st.exes();
    let ctx = Ctx { paths: &st.paths, settings: &s, adapters: &a, exes: &exes };
    Ok(dispatch::preview(&ctx, &b, &req).into_iter().map(|(agent, text)| PreviewItem { tokens: templates::estimate_tokens(&text), agent, text }).collect())
}

#[derive(Serialize)]
pub struct PaidInfo {
    pub agent: String,
    pub paid: bool,
    pub reasons: Vec<String>,
    pub billing: String,
}

#[tauri::command]
pub fn paid_check(st: State<AppState>, agents: Vec<String>) -> Vec<PaidInfo> {
    let a = st.adapters();
    agents
        .iter()
        .filter_map(|id| a.iter().find(|x| x.id == *id))
        .map(|ad| {
            let c = cost::check(ad);
            PaidInfo { agent: ad.id.clone(), paid: c.paid, reasons: c.reasons, billing: c.billing }
        })
        .collect()
}

#[derive(Serialize, Clone)]
pub struct Outcome {
    pub agent: String,
    pub how: String,
    pub detail: String,
    pub session: Option<u32>,
}

/// Starts one launch in a tab (or the OS terminal, per settings).
pub fn start(app: &AppHandle, s: &Settings, b: &Board, l: &Launch) -> Outcome {
    if l.how != "launch" && l.how != "planning" {
        return Outcome { agent: l.agent.clone(), how: l.how.clone(), detail: l.detail.clone(), session: None };
    }
    let cwd = l.cwd.clone().unwrap_or_default();
    if s.terminal == "external" {
        return match acb_core::terminal::open_external(&cwd, &l.program, &l.args, &l.env, &l.title) {
            Ok(d) => Outcome { agent: l.agent.clone(), how: l.how.clone(), detail: d, session: None },
            Err(e) => Outcome { agent: l.agent.clone(), how: "failed".into(), detail: e.to_string(), session: None },
        };
    }
    let spec = SpawnSpec {
        program: l.program.clone(),
        args: l.args.clone(),
        cwd: cwd.display().to_string(),
        env: l.env.clone(),
        title: l.title.clone(),
        board: b.name.clone(),
        agent: l.agent.clone(),
        type_after_start: l.type_after_start.clone(),
        ..Default::default()
    };
    match pty::spawn(app, spec) {
        Ok(info) => Outcome { agent: l.agent.clone(), how: l.how.clone(), detail: format!("{} (terminal tab {})", l.detail, info.id), session: Some(info.id) },
        Err(e) => Outcome { agent: l.agent.clone(), how: "failed".into(), detail: e, session: None },
    }
}

#[derive(Serialize)]
pub struct DispatchResult {
    pub task_id: String,
    pub outcomes: Vec<Outcome>,
}

/// Posts the task and starts the agents. `confirm_paid` must be true to start anything that may bill per token
/// (the window asks first); with the "block" policy it is refused regardless.
#[tauri::command]
pub fn dispatch(app: AppHandle, st: State<AppState>, mut req: Request, confirm_paid: bool) -> Res<DispatchResult> {
    let b = find(&st, &req.board)?;
    let mut s = st.settings();
    let a = st.adapters();
    let mut ids: Vec<String> = req.picks.iter().map(|p| p.adapter.clone()).collect();
    if !req.head.is_empty() {
        ids.push(req.head.clone());
    }
    for id in &ids {
        if let Some(ad) = a.iter().find(|x| x.id == *id) {
            let c = cost::check(ad);
            if c.paid {
                match s.paid_policy {
                    PaidPolicy::Block => return Err(format!("{} may bill per token ({}). Subscription-only is on: not started.", ad.name, c.reasons.join("; "))),
                    PaidPolicy::Warn if !confirm_paid => return Err(format!("PAID:{} may bill per token ({}).", ad.name, c.reasons.join("; "))),
                    _ => {}
                }
            }
        }
    }
    ensure_tool(&s, &b)?;
    // Everyone dispatched joins the team (the board tool only knows agents on it).
    for id in &ids {
        if s.slot(id).is_none() {
            if let Some(ad) = a.iter().find(|x| x.id == *id) {
                s.agents.push(acb_core::settings::AgentSlot { adapter: ad.id.clone(), code: ad.code.clone(), enabled: true, ..Default::default() });
            }
        }
    }
    let _ = s.save(&st.paths);
    let exes = st.exes();
    // An agent waiting on the board gets the task there, in its running session. If that session is ours and went
    // stale (nothing posted for longer than the cache lasts), close it and start a fresh one: cheaper than having
    // it re-read its whole old history.
    if s.stale_minutes > 0 {
        let mut kill = vec![];
        for p in &req.picks {
            if b.listening(&p.adapter).is_none() {
                continue;
            }
            let ours: Vec<u32> = st.ptys.lock().unwrap().values().filter(|x| x.info.board == b.name && x.info.agent == p.adapter && x.is_alive()).map(|x| x.info.id).collect();
            let stale = crate::poller::minutes_since_post(&st, &b.name, &p.adapter).is_none_or(|m| m >= s.stale_minutes as i64);
            if !ours.is_empty() && stale {
                kill.extend(ours);
                req.restart.push(p.adapter.clone());
            }
        }
        for id in kill {
            if let Some(x) = st.ptys.lock().unwrap().remove(&id) {
                x.kill();
            }
        }
        if !req.restart.is_empty() {
            let _ = app.emit("pty-list", ());
        }
    }
    let ctx = Ctx { paths: &st.paths, settings: &s, adapters: &a, exes: &exes };
    let (task_id, launches) = dispatch::dispatch(&ctx, &b, &req).map_err(err)?;
    let outcomes: Vec<Outcome> = launches.iter().map(|l| start(&app, &s, &b, l)).collect();
    if !req.head.is_empty() {
        st.plans.lock().unwrap().insert(b.name.clone(), format!("{} planning {task_id} · waiting for ready", req.head));
    }
    // Remember the picks for next time.
    for p in &req.picks {
        s.last_models.insert(p.adapter.clone(), p.model.clone());
        s.last_efforts.insert(p.adapter.clone(), p.effort.clone());
        s.last_permissions.insert(p.adapter.clone(), p.permission.clone());
    }
    let _ = s.save(&st.paths);
    *st.settings.lock().unwrap() = s;
    let _ = app.emit("boards-changed", ());
    Ok(DispatchResult { task_id, outcomes })
}

#[tauri::command]
pub fn cancel_plan(app: AppHandle, st: State<AppState>, board: String) -> Res<()> {
    dispatch::cancel(&st.paths, &board);
    st.plans.lock().unwrap().remove(&board);
    let _ = app.emit("boards-changed", ());
    Ok(())
}

/// Called by the poller: starts workers for any team plan whose head posted ready.
pub fn advance_plans(app: &AppHandle) {
    let st = app.state::<AppState>();
    let s = st.settings();
    let a = st.adapters();
    let boards = s.home().boards();
    let mut any = false;
    for b in &boards {
        if dispatch::pending(&st.paths, &b.name).is_none() {
            if st.plans.lock().unwrap().remove(&b.name).is_some() {
                any = true;
            }
            continue;
        }
        let exes = st.exes();
        let ctx = Ctx { paths: &st.paths, settings: &s, adapters: &a, exes: &exes };
        if let Some(p) = dispatch::advance(&ctx, b) {
            if p.finished {
                st.plans.lock().unwrap().remove(&b.name);
                let outs: Vec<Outcome> = p.launches.iter().map(|l| start(app, &s, b, l)).collect();
                let _ = app.emit("plan-started", (b.name.clone(), p.status.clone(), outs));
            } else {
                st.plans.lock().unwrap().insert(b.name.clone(), p.status);
            }
            any = true;
        }
    }
    if any {
        let _ = app.emit("boards-changed", ());
    }
}

/// Runs a bot's run request in a terminal tab, after posting the approval (so it can't run twice).
#[tauri::command]
pub fn run_request(app: AppHandle, st: State<AppState>, board: String, id: String) -> Res<Outcome> {
    let b = find(&st, &board)?;
    let s = st.settings();
    let roster = s.roster_for(&b);
    let recs = b.recent();
    let view = View::new(&recs, &roster, board::now());
    let r = view.open_run_requests().into_iter().find(|r| r.id == id).cloned().ok_or("request changed or already handled; refresh")?;
    let (dir, cmd, _why) = View::parse_run_request(&r.text);
    if !Path::new(&dir).is_dir() {
        return Err(format!("that folder does not exist: {dir}"));
    }
    b.add(acb_core::roster::HUMAN, "N", &id, "approved for terminal launch").map_err(err)?;
    let (program, args) = pty::shell_running(&cmd);
    let l = Launch {
        agent: roster.name(&r.bot),
        how: "launch".into(),
        detail: format!("run request {id}"),
        cwd: Some(dir.into()),
        program,
        args,
        env: Default::default(),
        type_after_start: None,
        title: format!("run {id}"),
        prompt: String::new(),
    };
    let out = start(&app, &s, &b, &l);
    if out.how == "failed" {
        let _ = b.add(acb_core::roster::HUMAN, "N", &id, "Terminal launch failed. Please resubmit.");
        return Err(out.detail);
    }
    let _ = app.emit("boards-changed", ());
    Ok(out)
}

/// A throwaway project and board for a first test run. Returns the board name.
#[tauri::command]
pub fn demo_setup(st: State<AppState>, name: Option<String>) -> Res<String> {
    // Your first board: a folder in the boards folder, named by you; the agents work in it too.
    let s = st.settings();
    let home = s.home();
    std::fs::create_dir_all(&home.dir).map_err(err)?;
    acb_core::library::ensure_protocol(&home.dir);
    let name = name.filter(|n| !acb_core::board::Home::folder_name(n).is_empty()).unwrap_or_else(|| "My first board".into());
    let b = match home.board(&acb_core::board::Home::folder_name(&name)) {
        Some(b) => b,
        None => home.new_named_board(&name).map_err(err)?,
    };
    if let Some(project) = &b.project {
        let readme = project.join("README.md");
        if !readme.exists() {
            let _ = std::fs::write(&readme, format!("# {}\n\nA first board for trying Agent Command Board. Agents may create files here.\n", b.name));
        }
    }
    let pm = b.dir.join("PROJECT.md");
    if let Ok(t) = std::fs::read_to_string(&pm) {
        if t.contains("TODO: one or two lines") {
            let t = t
                .replace("TODO: one or two lines (the bot that created the board fills this in).", "A first board for trying Agent Command Board: small test tasks.")
                .replace("TODO: its own instruction files (AGENTS.md, CLAUDE.md, GEMINI.md, docs index...).", "README.md")
                .replace("- TODO: anything else (who owns what, folders not to touch).", "- Keep everything inside this board's folder.");
            let _ = std::fs::write(&pm, t);
        }
    }
    ensure_tool(&s, &b)?;
    Ok(b.name)
}
