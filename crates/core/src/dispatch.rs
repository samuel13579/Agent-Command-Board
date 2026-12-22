//! Sending work: post the task record, build each agent's prompt from a template, and work out how to start it.
//! Launching itself (a terminal tab in the app, or the OS terminal) is done by the caller with the [`Launch`]s.
//!
//! Team with a head (same records as the original app): only the head starts; the plan is kept in
//! `<config>/pending/<board>.json` until the head posts `ready`, then [`advance`] returns the workers to start.

use crate::adapters::{launch_spec, Adapter, LaunchSpec};
use crate::analysis::View;
use crate::board::{self, Board, Record};
use crate::library::{self, Skill};
use crate::roster::HUMAN;
use crate::settings::{Paths, Settings};
use crate::templates;
use anyhow::{anyhow, bail, Result};
use chrono::NaiveDateTime;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CATEGORIES: &[&str] = &["ui", "gameplay", "art", "3d", "audio", "tooling", "backend", "tests", "docs", "research", "review", "fix"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pick {
    /// Adapter id (also the agent's name on the board).
    pub adapter: String,
    pub model: String,
    pub effort: String,
    /// Permission mode id from the adapter (`plan`, `acceptEdits`, ...). Empty = the tool's default (asks you).
    pub permission: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub board: String,
    pub task: String,
    pub picks: Vec<Pick>,
    /// Template for everyone (`team`, `solo`, `review`, `research`, or the user's own). Empty = settings default
    /// (`solo` when one agent is picked).
    pub template: String,
    /// Team with a head: the head's adapter id. Its pick must be in `picks` only if it also works.
    pub head: String,
    pub skills: Vec<String>,
    /// Note files attached to the prompt.
    pub notes: Vec<String>,
    /// Text the user edited in the preview: used as-is for every agent instead of the template.
    pub prompt_override: String,
    /// Agents to start in a new session even when one is waiting on the board (its old session went stale).
    pub restart: Vec<String>,
}

/// How one agent gets the task.
#[derive(Debug, Clone, Serialize)]
pub struct Launch {
    pub agent: String,
    /// `board` (already listening: it reads the task there), `launch`, `planning` (head) or `failed`.
    pub how: String,
    pub detail: String,
    pub cwd: Option<PathBuf>,
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub type_after_start: Option<String>,
    pub title: String,
    pub prompt: String,
}

impl Launch {
    fn failed(agent: &str, detail: String) -> Launch {
        Launch { agent: agent.into(), how: "failed".into(), detail, cwd: None, program: String::new(), args: vec![], env: BTreeMap::new(), type_after_start: None, title: String::new(), prompt: String::new() }
    }
    fn on_board(agent: &str, detail: String) -> Launch {
        Launch { how: "board".into(), ..Launch::failed(agent, detail) }
    }
}

/// Everything dispatch needs to know.
pub struct Ctx<'a> {
    pub paths: &'a Paths,
    pub settings: &'a Settings,
    pub adapters: &'a [Adapter],
    /// adapter id -> program found on this computer
    pub exes: &'a BTreeMap<String, String>,
}

impl Ctx<'_> {
    pub fn adapter(&self, id: &str) -> Option<&Adapter> {
        self.adapters.iter().find(|a| a.id == id)
    }
}

/// The board tool agents should call: the board's own `bb.cmd` (Windows) or `bb`.
pub fn board_cmd(b: &Board) -> String {
    let name = if cfg!(windows) { "bb.cmd" } else { "bb" };
    b.dir.join(name).display().to_string()
}

/// Writes the board's tool: a tiny script calling the `acb` program with this board. Rewritten when it points at
/// another `acb` (the app moved or was reinstalled). Boards made by the original PowerShell tool keep their bb.cmd.
pub fn ensure_board_tool(b: &Board, acb_exe: &Path) -> Result<PathBuf> {
    let f = PathBuf::from(board_cmd(b));
    if let Ok(old) = std::fs::read_to_string(&f) {
        // AICC_BOARD: written before the app was renamed.
        let ours = old.contains("ACB_BOARD") || old.contains("AICC_BOARD");
        if !ours || old.contains(&acb_exe.display().to_string()) {
            return Ok(f);
        }
    }
    if cfg!(windows) {
        std::fs::write(&f, format!("@echo off\r\nset ACB_BOARD=%~dp0\r\n\"{}\" %*\r\n", acb_exe.display()))?;
    } else {
        std::fs::write(&f, format!("#!/bin/sh\nACB_BOARD=\"$(cd \"$(dirname \"$0\")\" && pwd)\" exec \"{}\" \"$@\"\n", acb_exe.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(f)
}

fn flatten(s: &str) -> String {
    s.replace("\r\n", " ").replace(['\r', '\n'], " ").trim().to_string()
}

/// Posts the task record (as the human) and returns its id. Refuses while the board is paused.
pub fn post_task(b: &Board, settings: &Settings, req: &Request) -> Result<String> {
    let roster = settings.roster_for(b);
    let recs = b.recent();
    if let Some(p) = View::new(&recs, &roster, board::now()).paused() {
        bail!("board paused: vote {} {} ({}). Decide it first.", p.id, p.status.as_str(), p.why);
    }
    let task = flatten(&req.task);
    if task.is_empty() {
        bail!("type the task first");
    }
    let text = if !req.head.is_empty() {
        // Mentions inside the task would wake agents early: neutralise them.
        let mut names: Vec<String> = roster.members.iter().flat_map(|m| [m.name.clone(), m.code.clone()]).collect();
        names.push("all".into());
        let re = Regex::new(&format!(r"(?i)@({})\b", names.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|"))).unwrap();
        let body = re.replace_all(&task, "＠$1").to_string();
        let workers: Vec<&str> = req.picks.iter().map(|p| p.adapter.as_str()).collect();
        format!("task @{} head workers={}: {body}", req.head, workers.join(","))
    } else {
        let names: Vec<&str> = req.picks.iter().map(|p| p.adapter.as_str()).collect();
        let everyone = roster.voters().len() > 1 && names.len() == roster.voters().len();
        let mention = if everyone { "@all".to_string() } else { names.iter().map(|n| format!("@{n}")).collect::<Vec<_>>().join(" ") };
        format!("task {mention}: {task}")
    };
    b.add(HUMAN, "H", "-", &text)
}

/// Variables for templates.
#[allow(clippy::too_many_arguments)]
pub fn vars(ctx: &Ctx, b: &Board, task_id: &str, task: &str, agent: &str, team: &[String], head: &str, workers: &[String], assign_id: &str, skills: &[Skill], notes: &[String]) -> BTreeMap<String, String> {
    let mut v = BTreeMap::new();
    let a = ctx.adapter(agent);
    let protocol = library::ensure_protocol(Path::new(&ctx.settings.boards_dir)).map(|p| p.display().to_string()).unwrap_or_default();
    v.insert("user".into(), ctx.settings.human_name());
    v.insert("task".into(), flatten(task));
    v.insert("task_id".into(), task_id.into());
    v.insert("board".into(), b.name.clone());
    v.insert("board_dir".into(), b.dir.display().to_string());
    v.insert("board_cmd".into(), board_cmd(b));
    v.insert("project".into(), b.project.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
    v.insert("agent".into(), agent.into());
    v.insert("agent_name".into(), a.map(|a| a.name.clone()).unwrap_or_else(|| agent.into()));
    v.insert("team".into(), team.join(", "));
    v.insert("head".into(), head.into());
    v.insert("workers".into(), workers.join(", "));
    v.insert("head_works".into(), if !head.is_empty() && workers.iter().any(|w| w == head) { "yes".into() } else { String::new() });
    v.insert("assign_id".into(), assign_id.into());
    v.insert("categories".into(), ctx.settings.work_categories().join(" "));
    v.insert("protocol".into(), protocol);
    v.insert("date".into(), board::today());
    v.insert("skills".into(), library::skills_block(skills, a));
    let mut all_notes: Vec<&String> = notes.iter().collect();
    for n in &b.config.notes {
        if !all_notes.contains(&n) {
            all_notes.push(n);
        }
    }
    v.insert("notes".into(), all_notes.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n"));
    // Rule blocks, filled in with the same variables.
    let enabled: Vec<String> = templates::rules(ctx.paths)
        .into_iter()
        .filter(|r| ctx.settings.rules.contains(&r.id))
        .map(|r| format!("- {}", templates::render(&r.text, &v)))
        .collect();
    let mut enabled = enabled;
    let pulse = ctx.settings.pulse_for(agent);
    v.insert("pulse_minutes".into(), if pulse > 0 { pulse.to_string() } else { String::new() });
    if pulse > 0 {
        enabled.push(pulse_rule(pulse, &v));
    }
    v.insert("rules".into(), enabled.join("\n"));
    v
}

/// The check-in rule: every `minutes` while working the agent reads the board, answers, and posts usage and status.
fn pulse_rule(minutes: u32, v: &BTreeMap<String, String>) -> String {
    templates::render(
        &format!(
            "- Pulse check every {minutes} min while you work (look at the clock; do it between steps): `{{{{board_cmd}}}} todo {{{{agent}}}}` and answer any question or open response, `{{{{board_cmd}}}} usage {{{{agent}}}} <task or assign id>` to post your token usage, and `{{{{board_cmd}}}} wk {{{{agent}}}} \"<status: done so far, doing now, blockers>\"`. Skip it only while waiting in `{{{{board_cmd}}}} wait {{{{agent}}}}`."
        ),
        v,
    )
}

pub fn render_for(ctx: &Ctx, b: &Board, template: &str, agent: &str, vars: &BTreeMap<String, String>) -> Result<String> {
    let t = templates::resolve(ctx.paths, Some(&b.dir), template, Some(agent))?;
    Ok(templates::render(&t.text, vars))
}

fn picked_skills(ctx: &Ctx, b: &Board, names: &[String]) -> Vec<Skill> {
    let mut all = names.to_vec();
    for d in ctx.settings.default_skills.iter().chain(&b.config.skills) {
        if !all.contains(d) {
            all.push(d.clone());
        }
    }
    library::skills(ctx.paths, ctx.adapters).into_iter().filter(|s| all.iter().any(|n| n.eq_ignore_ascii_case(&s.name))).collect()
}

/// The prompt each agent would get (for the preview), without posting anything. `task_id` is a placeholder.
pub fn preview(ctx: &Ctx, b: &Board, req: &Request) -> Vec<(String, String)> {
    let skills = picked_skills(ctx, b, &req.skills);
    let team: Vec<String> = req.picks.iter().map(|p| p.adapter.clone()).collect();
    let tid = "<task id>";
    let mut out = vec![];
    if !req.head.is_empty() {
        let v = vars(ctx, b, tid, &req.task, &req.head, &team, &req.head, &team, "", &skills, &req.notes);
        out.push((req.head.clone(), render_for(ctx, b, "head", &req.head, &v).unwrap_or_else(|e| e.to_string())));
        return out;
    }
    let tpl = template_for(ctx, b, req);
    for p in &req.picks {
        let v = vars(ctx, b, tid, &req.task, &p.adapter, &team, "", &[], "", &skills, &req.notes);
        out.push((p.adapter.clone(), render_for(ctx, b, &tpl, &p.adapter, &v).unwrap_or_else(|e| e.to_string())));
    }
    out
}

fn template_for(ctx: &Ctx, b: &Board, req: &Request) -> String {
    if !req.template.is_empty() {
        return req.template.clone();
    }
    if !b.config.template.is_empty() {
        return b.config.template.clone();
    }
    if req.picks.len() == 1 && ctx.settings.template == "team" {
        return "solo".into();
    }
    if ctx.settings.template.is_empty() { "team".into() } else { ctx.settings.template.clone() }
}

/// Builds how to start one agent with a prompt.
pub fn launch_for(ctx: &Ctx, b: &Board, p: &Pick, prompt: &str, title: &str, how: &str) -> Launch {
    let Some(a) = ctx.adapter(&p.adapter) else { return Launch::failed(&p.adapter, format!("unknown agent '{}'", p.adapter)) };
    let Some(exe) = ctx.exes.get(&p.adapter) else {
        return Launch::failed(&p.adapter, format!("{} not found on this computer. {}", a.name, a.install));
    };
    let Some(project) = b.project.clone().filter(|p| p.is_dir()) else {
        return Launch::failed(&p.adapter, format!("project folder not found: '{}'", b.project.as_ref().map(|p| p.display().to_string()).unwrap_or_default()));
    };
    let endpoint = if a.uses_server.is_empty() {
        None
    } else {
        let slot = ctx.settings.slot(&a.id).map(|s| s.endpoint.clone()).unwrap_or_default();
        Some(if slot.is_empty() { ctx.adapter(&a.uses_server).map(|s| ctx.settings.endpoint_for(s)).unwrap_or_default() } else { slot })
    };
    if let Some(m) = a.launch.permissions.iter().find(|m| m.id == p.permission) {
        if m.level == "unsafe" && !ctx.settings.allow_risky_permissions {
            return Launch::failed(&p.adapter, format!("'{}' skips approvals; turn on risky permission modes in Settings to use it", m.label));
        }
    }
    let LaunchSpec { program, args, env, type_after_start } = launch_spec(a, exe, prompt, Some(&p.model), Some(&p.effort), Some(&p.permission), endpoint.as_deref(), false);
    Launch {
        agent: p.adapter.clone(),
        how: how.into(),
        detail: format!("{} in {}", a.name, project.display()),
        cwd: Some(project),
        program,
        args,
        env,
        type_after_start: type_after_start.map(|t| templates::one_line(&t)),
        title: title.into(),
        prompt: prompt.into(),
    }
}

/// Posts the task and returns how each agent gets it. With a head, only the head is started now; the plan waits
/// in `<config>/pending` for [`advance`].
pub fn dispatch(ctx: &Ctx, b: &Board, req: &Request) -> Result<(String, Vec<Launch>)> {
    if req.picks.is_empty() && req.head.is_empty() {
        bail!("pick at least one agent");
    }
    for p in &req.picks {
        if ctx.adapter(&p.adapter).is_none() {
            bail!("unknown agent '{}'", p.adapter);
        }
    }
    if !req.head.is_empty() && pending(ctx.paths, &b.name).is_some() {
        bail!("{} already has a team plan waiting for its head; cancel it first", b.name);
    }
    let task_id = post_task(b, ctx.settings, req)?;
    let skills = picked_skills(ctx, b, &req.skills);
    let team: Vec<String> = req.picks.iter().map(|p| p.adapter.clone()).collect();
    let mut out = vec![];
    if !req.head.is_empty() {
        let hp = req.picks.iter().find(|p| p.adapter == req.head).cloned().unwrap_or(Pick {
            adapter: req.head.clone(),
            model: ctx.settings.last_models.get(&req.head).cloned().unwrap_or_default(),
            effort: ctx.settings.last_efforts.get(&req.head).cloned().unwrap_or_default(),
            permission: ctx.settings.last_permissions.get(&req.head).cloned().unwrap_or_default(),
        });
        let v = vars(ctx, b, &task_id, &req.task, &req.head, &team, &req.head, &team, "", &skills, &req.notes);
        let prompt = if req.prompt_override.trim().is_empty() { render_for(ctx, b, "head", &req.head, &v)? } else { req.prompt_override.clone() };
        let plan = Pending {
            id: task_id.clone(),
            board: b.name.clone(),
            board_dir: b.dir.clone(),
            project: b.project.clone(),
            started: board::now(),
            head: req.head.clone(),
            workers: team.clone(),
            picks: req.picks.clone(),
            task: req.task.clone(),
            skills: req.skills.clone(),
            notes: req.notes.clone(),
        };
        save_pending(ctx.paths, &plan)?;
        let l = launch_for(ctx, b, &hp, &prompt, &format!("{}:{} (head)", b.name, req.head), "planning");
        if l.how == "failed" {
            cancel(ctx.paths, &b.name);
        }
        out.push(l);
        return Ok((task_id, out));
    }
    let tpl = template_for(ctx, b, req);
    for p in &req.picks {
        if let Some(secs) = b.listening(&p.adapter).filter(|_| !req.restart.contains(&p.adapter)) {
            out.push(Launch::on_board(&p.adapter, format!("{} is waiting on the board (heartbeat {secs}s ago) and picks up {task_id} now", p.adapter)));
            continue;
        }
        let v = vars(ctx, b, &task_id, &req.task, &p.adapter, &team, "", &[], "", &skills, &req.notes);
        let prompt = if req.prompt_override.trim().is_empty() { render_for(ctx, b, &tpl, &p.adapter, &v)? } else { req.prompt_override.clone() };
        out.push(launch_for(ctx, b, p, &prompt, &format!("{}:{}", b.name, p.adapter), "launch"));
    }
    Ok((task_id, out))
}

/// A team plan waiting for its head's `ready`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub id: String,
    pub board: String,
    pub board_dir: PathBuf,
    pub project: Option<PathBuf>,
    pub started: NaiveDateTime,
    pub head: String,
    pub workers: Vec<String>,
    pub picks: Vec<Pick>,
    pub task: String,
    pub skills: Vec<String>,
    pub notes: Vec<String>,
}

fn pending_file(paths: &Paths, board: &str) -> PathBuf {
    paths.pending_dir().join(format!("{}.json", crate::adapters::sanitize(board)))
}
pub fn pending(paths: &Paths, board: &str) -> Option<Pending> {
    serde_json::from_str(&std::fs::read_to_string(pending_file(paths, board)).ok()?).ok()
}
fn save_pending(paths: &Paths, p: &Pending) -> Result<()> {
    std::fs::create_dir_all(paths.pending_dir())?;
    let f = pending_file(paths, &p.board);
    let mut fh = std::fs::OpenOptions::new().write(true).create_new(true).open(&f).map_err(|_| anyhow!("{} already has a plan waiting", p.board))?;
    std::io::Write::write_all(&mut fh, serde_json::to_string_pretty(p)?.as_bytes())?;
    Ok(())
}
pub fn cancel(paths: &Paths, board: &str) {
    let _ = std::fs::remove_file(pending_file(paths, board));
}

/// Where a waiting team plan stands.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub status: String,
    pub launches: Vec<Launch>,
    pub finished: bool,
}

/// Checks a waiting plan: once the head posted `ready`, returns the workers to start (and forgets the plan).
pub fn advance(ctx: &Ctx, b: &Board) -> Option<Progress> {
    let p = pending(ctx.paths, &b.name)?;
    let roster = ctx.settings.roster_for(b);
    if p.board_dir != b.dir || p.project != b.project || (board::now() - p.started).num_hours() >= 3 {
        cancel(ctx.paths, &b.name);
        return Some(Progress { status: format!("plan {} expired or the project changed; no workers started", p.id), launches: vec![], finished: true });
    }
    let recs: Vec<Record> = b.days().into_iter().filter(|d| *d >= p.started.format("%Y-%m-%d").to_string()).flat_map(|d| b.read_day(&d)).collect();
    if View::new(&recs, &roster, board::now()).paused().is_some() {
        return Some(Progress { status: format!("paused · {}", p.id), launches: vec![], finished: false });
    }
    let head_code = roster.code(&p.head).unwrap_or_default();
    let assign = Regex::new(r"(?i)^assign @([\w-]+) \[[a-z0-9_-]+\]:\s*\S").unwrap();
    let mut assigned: BTreeMap<String, String> = BTreeMap::new();
    let mut ready: Vec<String> = vec![];
    for e in recs.iter().filter(|e| e.bot == head_code && e.kind == "N" && e.reference == p.id) {
        if let Some(m) = assign.captures(&e.text) {
            let w = roster.code(&m[1]).map(|c| roster.name(&c)).unwrap_or_else(|| m[1].to_ascii_lowercase());
            if p.workers.contains(&w) {
                assigned.insert(w, e.id.clone());
            }
            ready.clear();
        }
        if let Some(rest) = e.text.strip_prefix("ready: assigned ") {
            ready = rest.split(',').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
        }
    }
    if ready.is_empty() || !ready.iter().all(|r| assigned.contains_key(r)) {
        return Some(Progress { status: format!("{} planning {} · {}/{} assigned · waiting for ready", p.head, p.id, assigned.len(), p.workers.len()), launches: vec![], finished: false });
    }
    // Claim atomically so a second window or a refresh can't start the workers twice.
    let f = pending_file(ctx.paths, &b.name);
    let claimed = f.with_extension(format!("claimed-{}", std::process::id()));
    if std::fs::rename(&f, &claimed).is_err() {
        return None;
    }
    let skills = picked_skills(ctx, b, &p.skills);
    let mut launches = vec![];
    for w in &p.workers {
        if !ready.contains(w) {
            launches.push(Launch { how: "not needed".into(), ..Launch::failed(w, "no assignment".into()) });
            continue;
        }
        let aid = assigned[w].clone();
        let wc = roster.code(w).unwrap_or_default();
        if *w == p.head || b.listening(w).is_some() || recs.iter().any(|r| r.bot == wc && r.reference == aid && (r.kind == "N" || r.kind == "DN")) {
            launches.push(Launch::on_board(w, format!("{aid} in its existing session")));
            continue;
        }
        let v = vars(ctx, b, &p.id, &p.task, w, &p.workers, &p.head, &p.workers, &aid, &skills, &p.notes);
        let pick = p.picks.iter().find(|x| x.adapter == *w).cloned().unwrap_or(Pick { adapter: w.clone(), ..Default::default() });
        match render_for(ctx, b, "worker", w, &v) {
            Ok(prompt) => launches.push(launch_for(ctx, b, &pick, &prompt, &format!("{}:{}", b.name, w), "launch")),
            Err(e) => launches.push(Launch::failed(w, e.to_string())),
        }
    }
    let _ = std::fs::remove_file(claimed);
    Some(Progress { status: format!("{} is ready: starting workers", p.head), launches, finished: true })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pulse_rule_fills_in_the_board_tool_and_agent() {
        let mut v = BTreeMap::new();
        v.insert("board_cmd".to_string(), "X\\bb.cmd".to_string());
        v.insert("agent".to_string(), "claude".to_string());
        let r = pulse_rule(5, &v);
        assert!(r.contains("every 5 min"));
        assert!(r.contains("X\\bb.cmd todo claude"));
        assert!(r.contains("X\\bb.cmd usage claude"));
        assert!(!r.contains("{{"));
    }
}
