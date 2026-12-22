//! Board commands for the window: list boards, read a day, post as the human, answer, decide, rate.

use crate::state::AppState;
use acb_core::analysis::{agent_states, View, Vote};
use acb_core::board::{self, Board, Record};
use acb_core::roster::{Roster, HUMAN};
use acb_core::summary;
use serde::Serialize;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
struct LiveQuota {
    fetched_at: Option<Instant>,
    fetching: bool,
    line: Option<String>,
    low: bool,
}

static LIVE_AGY_QUOTA: LazyLock<Mutex<std::collections::HashMap<String, LiveQuota>>> = LazyLock::new(Mutex::default);
const LIVE_QUOTA_TTL: Duration = Duration::from_secs(120);

fn live_antigravity_usage(app: Option<&AppHandle>, st: &AppState, adapter: &str, model_hint: &str) -> (Option<String>, bool) {
    let mut should_fetch = false;
    let cached = {
        let mut quotas = LIVE_AGY_QUOTA.lock().unwrap();
        let g = quotas.entry(adapter.to_owned()).or_default();
        let stale = g.fetched_at.map(|t| t.elapsed() >= LIVE_QUOTA_TTL).unwrap_or(true);
        if stale && !g.fetching {
            g.fetching = true;
            should_fetch = true;
        }
        (g.line.clone(), g.low)
    };
    if should_fetch {
        let exe = st.exes().get(adapter).cloned();
        let adapter = adapter.to_owned();
        let hint = model_hint.to_string();
        let app_opt = app.cloned();
        std::thread::spawn(move || {
            let res = acb_core::usage::antigravity_live_line(exe.as_deref(), &hint);
            let changed = {
                let mut quotas = LIVE_AGY_QUOTA.lock().unwrap();
                let g = quotas.entry(adapter).or_default();
                g.fetched_at = Some(Instant::now());
                g.fetching = false;
                if let Some((line, low)) = res {
                    let diff = g.line.as_deref() != Some(line.as_str()) || g.low != low;
                    g.line = Some(line);
                    g.low = low;
                    diff
                } else {
                    false
                }
            };
            if changed {
                if let Some(a) = app_opt {
                    let _ = a.emit("boards-changed", ());
                }
            }
        });
    }
    cached
}

pub type Res<T> = Result<T, String>;
pub fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize, Clone)]
pub struct AgentView {
    pub code: String,
    pub name: String,
    /// here | listening | done | quiet | left | out | away (not today) | absent (not this week)
    pub state: String,
    pub detail: String,
    pub last: Option<Record>,
    pub usage: Option<String>,
    pub low: bool,
}

#[derive(Serialize, Clone)]
pub struct BoardSummary {
    pub name: String,
    pub dir: String,
    pub project: String,
    pub paused: bool,
    /// Things waiting for the human: paused/needs-human votes, questions for them, run requests.
    pub attention: usize,
    pub status: String,
    pub needs: acb_core::analysis::Needs,
    pub open_tasks: usize,
    pub done_today: usize,
    pub headline: String,
    pub agents: Vec<AgentView>,
    pub plan: Option<String>,
    pub last_activity: Option<String>,
    /// board.toml: parent (for sub-boards), skills, notes, default agents.
    pub config: acb_core::board::BoardConfig,
}

#[derive(Serialize)]
pub struct Question {
    pub rec: Record,
    pub for_human: bool,
}

#[derive(Serialize)]
pub struct RunRequest {
    pub rec: Record,
    pub dir: String,
    pub cmd: String,
    pub why: String,
}

#[derive(Serialize)]
pub struct BoardView {
    pub summary: BoardSummary,
    pub days: Vec<String>,
    pub day: String,
    pub today: String,
    pub records: Vec<Record>,
    pub votes: Vec<Vote>,
    pub questions: Vec<Question>,
    pub run_requests: Vec<RunRequest>,
    pub has_summary: bool,
    pub roster: Roster,
}

pub fn find(st: &AppState, name: &str) -> Res<Board> {
    st.settings().home().board(name).ok_or_else(|| format!("no board named '{name}'"))
}

fn agent_views(app: Option<&AppHandle>, st: &AppState, b: &Board, recs: &[Record], roster: &Roster, view: &View) -> Vec<AgentView> {
    let codes = roster.voters();
    let states = agent_states(recs, &codes);
    let adapters = st.adapters();
    let settings = st.settings();
    codes
        .iter()
        .map(|c| {
            let name = roster.name(c);
            let (last, usage) = states.get(c).cloned().unwrap_or((None, None));
            let listening = b.listening(&name);
            // What the agent last said wins over a heartbeat: a background `wait` can outlive its `bye`.
            let (state, detail) = match last {
                Some(l) if l.kind == "BY" => ("left", format!("left: {}", l.text)),
                Some(l) if l.kind == "OUT" => ("out", format!("out: {}", l.text)),
                Some(l) if l.kind == "DN" && !view.absent(c) => ("done", format!("finished: {}", l.text)),
                _ if listening.is_some() => ("listening", format!("waiting on the board ({}s ago)", listening.unwrap_or(0))),
                None => ("absent", "not seen this week".to_string()),
                Some(_) if view.absent(c) => ("away", "not here today".to_string()),
                Some(l) => {
                    let ago = l.when().map(|w| (view.now - w).num_minutes()).unwrap_or(0);
                    if ago >= 20 { ("quiet", format!("quiet {ago} min")) } else { ("here", format!("active {ago} min ago")) }
                }
            };
            let mut usage_text = usage.map(|u| u.text.clone());
            let mut low = usage.is_some_and(|u| u.text.starts_with("usage LOW"));
            if adapters.iter().any(|a| a.id == name && a.usage_reader == "antigravity") {
                let missing_limits = usage_text.as_deref().is_none_or(|t| !t.contains("limit_left=") || t.contains("limit_left=?"));
                if missing_limits {
                    let model_hint = settings
                        .last_models
                        .get(&name)
                        .cloned()
                        .filter(|m| !m.is_empty())
                        .or_else(|| settings.slot(&name).map(|s| s.model.clone()))
                        .unwrap_or_default();
                    let (live_line, live_low) = live_antigravity_usage(app, st, &name, &model_hint);
                    if let Some(line) = live_line {
                        usage_text = Some(line);
                        low = low || live_low;
                    }
                }
            }
            // Show the product name people know ("Claude Code") next to the state.
            let detail = match adapters.iter().find(|x| x.id == name) {
                Some(ad) => format!("{} · {detail}", ad.name),
                None => detail,
            };
            AgentView { code: c.clone(), name, state: state.into(), detail, last: last.cloned(), usage: usage_text, low }
        })
        .collect()
}

pub fn summary_of(st: &AppState, b: &Board) -> BoardSummary {
    summary_of_inner(None, st, b)
}

fn summary_of_inner(app: Option<&AppHandle>, st: &AppState, b: &Board) -> BoardSummary {
    let s = st.settings();
    let roster = s.roster_for(b);
    let recs = st.logs.lock().unwrap().get(b);
    let view = View::new(&recs, &roster, board::now());
    let agents = agent_views(app, st, b, &recs, &roster, &view);
    let states: Vec<_> = agents.iter().map(|a| (a.code.as_str(), a.state.as_str())).collect();
    let plan = st.plans.lock().unwrap().get(&b.name).cloned();
    let progress = view.progress(&states, plan.as_deref());
    BoardSummary {
        name: b.name.clone(),
        dir: b.dir.display().to_string(),
        project: b.project.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
        paused: progress.needs.votes > 0,
        attention: progress.needs.total(),
        needs: progress.needs,
        status: progress.status.into(),
        headline: progress.headline,
        open_tasks: progress.open_tasks,
        done_today: progress.done_today,
        agents,
        plan,
        last_activity: recs.last().map(|r| format!("{} {}", r.day, r.ts)),
        config: b.config.clone(),
    }
}

#[tauri::command]
pub fn list_boards(app: AppHandle, st: State<AppState>) -> Res<Vec<BoardSummary>> {
    let home = st.settings().home();
    Ok(home.boards().iter().map(|b| summary_of_inner(Some(&app), &st, b)).collect())
}

#[tauri::command]
pub fn board_view(app: AppHandle, st: State<AppState>, name: String, day: Option<String>) -> Res<BoardView> {
    let b = find(&st, &name)?;
    let s = st.settings();
    let roster = s.roster_for(&b);
    let today = board::today();
    let days = b.days();
    let day = day.filter(|d| days.contains(d)).or_else(|| days.last().cloned()).unwrap_or_else(|| today.clone());
    let recent = st.logs.lock().unwrap().get(&b);
    let view = View::new(&recent, &roster, board::now());
    let questions = view.open_questions().into_iter().map(|q| Question { for_human: view.for_human(q), rec: q.clone() }).collect();
    let run_requests = view
        .open_run_requests()
        .into_iter()
        .map(|r| {
            let (dir, cmd, why) = View::parse_run_request(&r.text);
            RunRequest { rec: r.clone(), dir, cmd, why }
        })
        .collect();
    let votes: Vec<Vote> = view.votes().into_iter().filter(|v| matches!(v.status.as_str(), "OPEN" | "TIE" | "NEEDS-HUMAN") || v.day == today).collect();
    Ok(BoardView {
        summary: summary_of_inner(Some(&app), &st, &b),
        records: b.read_day(&day),
        has_summary: b.sum_dir().join(format!("{day}.md")).is_file(),
        days,
        day,
        today,
        votes,
        questions,
        run_requests,
        roster,
    })
}

/// Everything the human posts. `action`: message | reply | answer | resolve | out | runreq-reply | rate.
#[tauri::command]
pub fn post(st: State<AppState>, board: String, action: String, reference: Option<String>, text: String) -> Res<String> {
    let b = find(&st, &board)?;
    let s = st.settings();
    let roster = s.roster_for(&b);
    let text = text.trim().to_string();
    let r = reference.unwrap_or_default();
    let recs = b.recent();
    let view = View::new(&recs, &roster, board::now());
    match action.as_str() {
        "message" => {
            if text.is_empty() {
                return Err("type a message first".into());
            }
            if text.to_ascii_lowercase().starts_with("task @") && view.paused().is_some() {
                return Err("board paused: decide the vote first".into());
            }
            b.add(HUMAN, "H", "-", &text).map_err(err)
        }
        "reply" => {
            if text.is_empty() {
                return Err("type the reply first".into());
            }
            let tag = r.split('.').next().unwrap_or("");
            let day = b.day_from_tag(tag).ok_or("record unavailable")?;
            if !b.read_day(&day).iter().any(|x| x.id == r) {
                return Err("record unavailable".into());
            }
            b.add(HUMAN, "N", &r, &text).map_err(err)
        }
        "answer" => {
            if text.is_empty() {
                return Err("type the answer first".into());
            }
            if !view.open_questions().iter().any(|q| q.id == r) {
                return Err("question no longer open".into());
            }
            b.add(HUMAN, "A", &r, &text).map_err(err)
        }
        "resolve" => {
            let v = view.votes().into_iter().find(|v| v.id == r).ok_or("vote not found")?;
            if matches!(v.status.as_str(), "RESOLVED" | "DECIDED") || !v.opts.contains(&text) {
                return Err("refresh and pick an available option".into());
            }
            b.add(HUMAN, "RS", &r, &text).map_err(err)
        }
        "out" => {
            let code = roster.code(&r).filter(|c| roster.is_agent(c)).ok_or("unknown agent")?;
            let t = if text.is_empty() { format!("marked out by {} (out of tokens)", s.human_name()) } else { text };
            b.add(&code, "OUT", "-", &t).map_err(err)
        }
        "runreq-reply" => {
            if !view.open_run_requests().iter().any(|q| q.id == r) {
                return Err("request changed or already handled; refresh".into());
            }
            b.add(HUMAN, "N", &r, &text).map_err(err)
        }
        other => Err(format!("unknown action {other}")),
    }
}

#[tauri::command]
pub fn rate(st: State<AppState>, board: String, id: String, score: u32, comment: String) -> Res<String> {
    if !(1..=10).contains(&score) {
        return Err("rating is 1 to 10".into());
    }
    let b = find(&st, &board)?;
    let c = comment.trim();
    let text = if c.is_empty() { format!("rating {score}/10") } else { format!("rating {score}/10: {c}") };
    b.add(HUMAN, "N", &id, &text).map_err(err)
}

#[tauri::command]
pub fn new_board(st: State<AppState>, project: String, name: Option<String>) -> Res<String> {
    let s = st.settings();
    let home = s.home();
    std::fs::create_dir_all(&home.dir).map_err(err)?;
    acb_core::library::ensure_protocol(&home.dir);
    // No project folder: the board's own folder in the boards folder is where the work happens.
    let b = if project.trim().is_empty() {
        home.new_named_board(name.as_deref().unwrap_or_default()).map_err(err)?
    } else {
        home.new_board(name.as_deref().map(acb_core::board::Home::folder_name).as_deref(), std::path::Path::new(&project), &s.human_name()).map_err(err)?
    };
    crate::dispatching::ensure_tool(&s, &b)?;
    Ok(b.name)
}

/// Saves a board's own settings (board.toml).
#[tauri::command]
pub fn save_board_config(app: tauri::AppHandle, st: State<AppState>, name: String, config: acb_core::board::BoardConfig) -> Res<()> {
    let b = find(&st, &name)?;
    b.save_config(&config).map_err(err)?;
    let _ = tauri::Emitter::emit(&app, "boards-changed", ());
    Ok(())
}

/// Makes a sub-board under `parent` with its own skills, notes and agents.
#[tauri::command]
pub fn new_sub_board(app: tauri::AppHandle, st: State<AppState>, parent: String, name: String, project: Option<String>, config: acb_core::board::BoardConfig) -> Res<String> {
    let s = st.settings();
    let p = find(&st, &parent)?;
    let project = project.filter(|x| !x.trim().is_empty()).map(std::path::PathBuf::from);
    let b = s.home().new_sub_board(&p, &name, project.as_deref(), config).map_err(err)?;
    crate::dispatching::ensure_tool(&s, &b)?;
    let _ = tauri::Emitter::emit(&app, "boards-changed", ());
    Ok(b.name)
}

#[tauri::command]
pub fn track_record(st: State<AppState>) -> Res<acb_core::track::Report> {
    let s = st.settings();
    Ok(acb_core::track::build(&s.home(), &s.roster()))
}

#[tauri::command]
pub fn claim_summary(st: State<AppState>, board: String, day: String) -> Res<bool> {
    let b = find(&st, &board)?;
    let s = st.settings();
    summary::claim(&b, &s.roster_for(&b), &day, HUMAN).map_err(err)
}
