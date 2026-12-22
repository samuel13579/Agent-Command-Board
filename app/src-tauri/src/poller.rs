//! Watches the boards in the background: tells the window when a board changed, shows a notification for what
//! needs the user (questions, paused votes, run requests, finished work, agents out), and starts team workers
//! once a head posts `ready`.

use crate::state::AppState;
use acb_core::analysis::View;
use acb_core::board::{self, Record};
use acb_core::settings::Settings;
use serde::Serialize;
use std::collections::HashMap;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

#[derive(Serialize, Clone)]
pub struct Notice {
    pub key: String,
    pub board: String,
    pub id: String,
    /// question | vote | runreq | done | out | low | approval
    pub kind: String,
    pub title: String,
    pub body: String,
    #[serde(skip)]
    intermediate: bool,
}

fn short(t: &str, n: usize) -> String {
    if t.chars().count() > n {
        format!("{}…", t.chars().take(n).collect::<String>())
    } else {
        t.to_string()
    }
}

fn notices_for(st: &AppState, b: &acb_core::board::Board) -> Vec<Notice> {
    let s = st.settings();
    let roster = s.roster_for(b);
    let recs = st.logs.lock().unwrap().get(b);
    let view = View::new(&recs, &roster, board::now());
    let today = board::today();
    let mut out = vec![];
    let n = |kind: &str, r: &Record, title: String, body: String| Notice {
        key: format!("{}|{}|{kind}", b.name, r.id),
        board: b.name.clone(),
        id: r.id.clone(),
        kind: kind.into(),
        title: format!("{}: {title}", b.name),
        body,
        intermediate: kind == "done" && view.intermediate_done(r),
    };
    for q in view.open_questions().into_iter().filter(|q| view.for_human(q)) {
        out.push(n("question", q, format!("{}: question for you", roster.name(&q.bot)), short(&q.text, 180)));
    }
    for v in view.votes().into_iter().filter(|v| v.status.paused()) {
        if let Some(r) = recs.iter().find(|r| r.id == v.id) {
            out.push(n("vote", r, "a vote needs you".into(), format!("{} ({})", short(&v.q, 140), v.why)));
        }
    }
    for r in view.open_run_requests() {
        let (dir, cmd, _) = View::parse_run_request(&r.text);
        out.push(n("runreq", r, format!("{} asks you to run a command", roster.name(&r.bot)), format!("{cmd}\nin {dir}")));
    }
    for r in recs.iter().filter(|r| r.day == today) {
        match r.kind.as_str() {
            "DN" => out.push(n("done", r, format!("{} finished", roster.name(&r.bot)), short(&r.text, 180))),
            "OUT" => out.push(n("out", r, format!("{} is out", roster.name(&r.bot)), short(&r.text, 180))),
            "N" if r.text.starts_with("usage LOW") => {
                out.push(n("low", r, format!("{} is low on usage", roster.name(&r.bot)), short(&r.text, 180)))
            }
            _ => {}
        }
    }
    out
}

/// The agent's last record on a board, if it posted this week.
pub fn last_post(st: &AppState, board: &str, agent: &str) -> Option<Record> {
    let s = st.settings();
    let b = s.home().board(board)?;
    let code = s.roster_for(&b).code(agent)?;
    b.recent().into_iter().rev().find(|r| r.bot == code)
}

/// Minutes since the agent last posted on the board (None if never this week).
pub fn minutes_since_post(st: &AppState, board: &str, agent: &str) -> Option<i64> {
    let r = last_post(st, board, agent)?;
    r.when().map(|w| (board::now() - w).num_minutes())
}

/// Closes agent tabs whose session is finished (posted done, bye or out, or the program ended) and that have been
/// idle for `minutes`: their prompt cache has expired, so a new task is cheaper in a fresh session. Never closes a
/// tab that waits for your approval, a shell, or an agent still working.
fn close_stale(st: &AppState, minutes: u32) -> usize {
    let candidates: Vec<(u32, String, String, bool)> = {
        let p = st.ptys.lock().unwrap();
        p.values()
            .filter(|s| !s.info.agent.is_empty() && s.info.attention.is_none() && s.idle_secs() >= minutes as u64 * 60)
            .map(|s| (s.info.id, s.info.board.clone(), s.info.agent.clone(), s.is_alive()))
            .collect()
    };
    let mut closed = 0;
    for (id, board, agent, alive) in candidates {
        let finished = !alive || last_post(st, &board, &agent).is_some_and(|r| matches!(r.kind.as_str(), "BY" | "OUT" | "DN"));
        if finished {
            if let Some(s) = st.ptys.lock().unwrap().remove(&id) {
                s.kill();
                closed += 1;
            }
        }
    }
    closed
}

/// Notification grouping never changes the stream of individual UI events.
fn desktop(s: &Settings, events: &[Notice]) -> Vec<(String, String)> {
    if !s.notifications {
        return vec![];
    }
    let mut groups: std::collections::BTreeMap<&str, Vec<&Notice>> = Default::default();
    for n in events {
        if !n.intermediate && !s.muted_boards.contains(&n.board) && !s.muted_notices.contains(&n.kind) {
            groups.entry(&n.board).or_default().push(n);
        }
    }
    groups
        .into_iter()
        .map(|(board, group)| {
            let n = group[0];
            if group.len() == 1 {
                let body = if n.kind == "runreq" { format!("Open request {} to review the command.", n.id) } else { short(&n.body, 180) };
                (n.title.clone(), body)
            } else {
                let titles: Vec<_> = group.iter().map(|n| n.title.split_once(": ").map_or(n.title.as_str(), |(_, t)| t)).collect();
                let label = if board.is_empty() { "Terminal" } else { board };
                (format!("{label}: {} updates", group.len()), short(&titles.join(" · "), 180))
            }
        })
        .collect()
}

#[derive(PartialEq)]
struct Fingerprint {
    logs: Option<board::LogStamp>,
    config: board::BoardConfig,
    project: Option<std::path::PathBuf>,
    agents: Vec<String>,
    listening: Vec<bool>,
    minute: String,
}

fn fingerprint(b: &board::Board, s: &Settings) -> Fingerprint {
    let roster = s.roster_for(b);
    Fingerprint {
        logs: b.log_stamp().ok(),
        config: b.config.clone(),
        project: b.project.clone(),
        agents: b.agents.clone(),
        listening: roster.members.iter().map(|m| b.listening(&m.name).is_some()).collect(),
        minute: board::now().format("%Y%m%d%H%M").to_string(),
    }
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut prints = HashMap::new();
        let mut tick: u64 = 0;
        loop {
            let st = app.state::<AppState>();
            let s = st.settings();
            let boards = s.home().boards();
            let mut changed = boards.len() != prints.len();
            let mut events = Vec::new();
            let mut next = HashMap::new();
            st.logs.lock().unwrap().retain_boards(&boards);
            for b in &boards {
                let fp = fingerprint(b, &s);
                if fp.logs.is_none() || prints.get(&b.dir) != Some(&fp) {
                    changed = true;
                    let notices = notices_for(&st, b);
                    let mut seen = st.seen.lock().unwrap();
                    for n in notices {
                        if seen.insert(n.key.clone()) && st.seeded.load(std::sync::atomic::Ordering::SeqCst) {
                            events.push(n);
                        }
                    }
                }
                next.insert(b.dir.clone(), fp);
            }
            prints = next;
            st.seeded.store(true, std::sync::atomic::Ordering::SeqCst);
            if tick.is_multiple_of(2) {
                crate::dispatching::advance_plans(&app);
            }
            if changed {
                let _ = app.emit("boards-changed", ());
            }
            // Running terminal tabs keep their agents' heartbeats fresh only through the agents themselves; nothing
            // to do here. Tray tooltip: how many things wait for the user.
            // Agents waiting for an approval in a terminal tab.
            let (fresh, att_changed) = crate::pty::scan_attention(&st);
            if s.approval_alerts {
                for f in &fresh {
                    let who = st.adapters().into_iter().find(|a| a.id == f.agent).map(|a| a.name).unwrap_or_else(|| f.title.clone());
                    let label = if f.board.is_empty() { "Terminal" } else { &f.board };
                    let title = format!("{label}: {who} needs your approval");
                    let body = f.attention.clone().unwrap_or_default();
                    events.push(Notice {
                        key: format!("pty|{}", f.id),
                        board: f.board.clone(),
                        id: f.id.to_string(),
                        kind: "approval".into(),
                        title,
                        body,
                        intermediate: false,
                    });
                }
            }
            for (title, body) in desktop(&s, &events) {
                let _ = app.notification().builder().title(title).body(body).show();
            }
            for n in events {
                let _ = app.emit("notice", n);
            }
            if att_changed {
                let _ = app.emit("pty-list", ());
            }
            // Every 30 s: close finished agent tabs that went stale.
            if tick % 20 == 10 && s.stale_minutes > 0 && close_stale(&st, s.stale_minutes) > 0 {
                let _ = app.emit("pty-list", ());
            }
            if changed || att_changed {
                crate::tray::update(&app);
            }
            tick += 1;
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(board: &str, kind: &str) -> Notice {
        Notice {
            board: board.into(),
            kind: kind.into(),
            title: format!("{board}: {kind}"),
            key: String::new(),
            id: "0101.2".into(),
            body: "private command".into(),
            intermediate: false,
        }
    }

    #[test]
    fn fingerprint_sees_board_settings_and_heartbeat_expiration() {
        let dir = std::env::temp_dir().join(format!("acb-poll-{}-{}", std::process::id(), board::now().and_utc().timestamp_micros()));
        std::fs::create_dir(&dir).unwrap();
        let mut s = Settings::default();
        s.agents.push(acb_core::settings::AgentSlot { adapter: "example".into(), code: "ex".into(), enabled: true, ..Default::default() });
        let b = board::Board::open(&dir);
        let before = fingerprint(&b, &s);
        std::fs::write(dir.join("board.toml"), "description = 'changed'").unwrap();
        assert!(before != fingerprint(&board::Board::open(&dir), &s));
        b.touch_heartbeat("example");
        let live = fingerprint(&b, &s);
        assert_ne!(before.listening, live.listening);
        std::fs::File::options()
            .write(true)
            .open(b.heartbeat_path("example"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(21))
            .unwrap();
        assert_eq!(before.listening, fingerprint(&b, &s).listening);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn popup_grouping_and_mutes() {
        let mut s = Settings::default();
        let mut worker = event("B", "done");
        worker.intermediate = true;
        let events = [event("A", "question"), event("A", "approval"), worker, event("C", "runreq")];
        let popups = desktop(&s, &events);
        assert_eq!(popups.len(), 2);
        assert!(popups[0].0.contains("A: 2"));
        assert!(!popups[1].1.contains("private") && popups[1].1.contains("0101.2"));
        s.muted_boards.push("C".into());
        s.muted_notices.push("approval".into());
        assert_eq!(desktop(&s, &events)[0].0, "A: question");
        assert_eq!(desktop(&s, &[event("B", "done")]).len(), 1);
        s.notifications = false;
        assert!(desktop(&s, &events).is_empty());
    }

    #[test]
    fn worker_completion_vs_parent_or_solo() {
        let log = "100000|hu|H|-|task @claude head workers=codex: fix\n100100|cl|N|1|assign @codex [fix]: test\n100200|cx|DN|2|done\n100300|cl|DN|1|done\n100400|cx|DN|-|solo";
        let recs = board::parse_day(&board::today(), log);
        let roster = acb_core::roster::Roster::classic();
        let v = View::new(&recs[..3], &roster, board::now());
        assert!(v.intermediate_done(&recs[2]));
        let v = View::new(&recs, &roster, board::now());
        assert!(v.intermediate_done(&recs[2]));
        assert!(!v.intermediate_done(&recs[3]));
        assert!(!v.intermediate_done(&recs[4]));
    }
}
