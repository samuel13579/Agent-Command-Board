//! Past-day summaries and the session-start status digest (Pending-Summaries, New-Summary, Last-Gist, Show-Status).

use crate::analysis::View;
use crate::board::{Board, Record};
use crate::roster::{Roster, HUMAN};
use anyhow::Result;
use regex::Regex;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct PendingSummary {
    pub day: String,
    /// "missing" or "needs gist"
    pub state: &'static str,
}

pub fn pending(board: &Board, today: &str) -> Vec<PendingSummary> {
    let mut out = vec![];
    for d in board.days() {
        if d.as_str() >= today {
            continue;
        }
        let f = board.sum_dir().join(format!("{d}.md"));
        if !f.is_file() {
            out.push(PendingSummary { day: d, state: "missing" });
        } else if fs::read_to_string(&f).map(|t| t.contains("GIST: TODO")).unwrap_or(false) {
            out.push(PendingSummary { day: d, state: "needs gist" });
        }
    }
    out
}

/// Claims a past day's summary (atomic create) and fills in the facts; the bot then writes the gist.
/// Returns false when someone else claimed it first.
pub fn claim(board: &Board, roster: &Roster, day: &str, bot_code: &str) -> Result<bool> {
    fs::create_dir_all(board.sum_dir())?;
    let f = board.sum_dir().join(format!("{day}.md"));
    let mut fh = match OpenOptions::new().write(true).create_new(true).open(&f) {
        Ok(h) => h,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let recs = board.read_day(day);
    let all = board.recent();
    let view = View::new(&all, roster, crate::board::now());
    let mut who: Vec<String> = recs.iter().map(|r| roster.name(&r.bot)).collect();
    who.sort();
    who.dedup();
    let mut s = String::new();
    let nl = if cfg!(windows) { "\r\n" } else { "\n" };
    s += &format!("# Board summary {day}{nl}by: {} | records: {} | who: {}{nl}{nl}", roster.name(bot_code), recs.len(), who.join(", "));
    s += &format!("## Gist{nl}GIST: TODO{nl}{nl}## Votes{nl}");
    for vp in recs.iter().filter(|r| r.kind == "VP") {
        s += &format!("- {}{nl}", view.vote_line(&view.vote_state(vp)));
    }
    s += &format!("{nl}## Done{nl}");
    for r in recs.iter().filter(|r| r.kind == "DN") {
        s += &format!("- [{}] {}{nl}", roster.name(&r.bot), r.text.replace('\n', " / "));
    }
    s += &format!("{nl}## From the human{nl}");
    for r in recs.iter().filter(|r| r.kind == "H" || r.kind == "RS" || r.bot == HUMAN) {
        s += &format!("- {}{nl}", r.fmt());
    }
    s += &format!("{nl}## Still open (questions){nl}");
    let open: Vec<String> = view.open_questions().iter().map(|q| q.id.clone()).collect();
    for r in recs.iter().filter(|r| open.contains(&r.id)) {
        s += &format!("- {}{nl}", r.fmt());
    }
    fh.write_all(s.as_bytes())?;
    Ok(true)
}

static GIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)## Gist\s*\r?\n(.*?)\r?\n## ").unwrap());

/// "2026-12-16: line / line" from the newest summary.
pub fn last_gist(board: &Board) -> Option<String> {
    let mut files: Vec<_> = fs::read_dir(board.sum_dir()).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect();
    files.sort();
    let f = files.pop()?;
    let txt = fs::read_to_string(&f).ok()?;
    let c = GIST.captures(&txt)?;
    let body = c[1].trim().replace("\r\n", "\n").replace('\n', " / ");
    Some(format!("{}: {}", f.file_stem()?.to_string_lossy(), body))
}

/// The status digest (`bb.cmd status` / the top of `start`), as plain lines.
pub fn status_lines(board: &Board, roster: &Roster, recs: &[Record], cmd: &str) -> Vec<String> {
    let view = View::new(recs, roster, crate::board::now());
    let mut out = vec![format!("=== BOARD {}  {} ===", board.name, view.today)];
    if let Some(g) = last_gist(board) {
        out.push(format!("last summary {g}"));
    }
    let mut codes = roster.voters();
    codes.push(HUMAN.into());
    for c in codes {
        let mine: Vec<&Record> = recs.iter().filter(|r| r.bot == c).collect();
        let Some(last) = mine.last() else {
            out.push(format!("  {:<11} -", roster.name(&c)));
            continue;
        };
        let wk = mine.iter().rev().find(|r| r.kind == "HI" || r.kind == "WK");
        // Notes posted after done/bye/out (usage, try:) keep that state instead of reading as "quiet".
        let state = mine.iter().rev().find(|r| r.kind != "N").filter(|r| crate::analysis::ends_turn(&r.kind)).copied().unwrap_or(*last);
        let left = if state.kind == "BY" {
            " [left]".to_string()
        } else if state.kind == "OUT" {
            format!(" [OUT: {}]", state.text)
        } else if state.kind == "DN" && c != HUMAN {
            " [done]".to_string()
        } else if c == HUMAN {
            String::new()
        } else if view.absent(&c) {
            " [not today]".to_string()
        } else {
            let ago = last.when().map(|w| (view.now - w).num_minutes()).unwrap_or(0);
            if ago >= 20 { format!(" [quiet {ago}m: maybe out of tokens]") } else { String::new() }
        };
        let task = wk.map(|w| format!(" | {}", w.text.replace('\n', " / "))).unwrap_or_default();
        let ts: String = last.ts.chars().take(4).collect();
        out.push(format!("  {:<11} last {} {}{}{}", roster.name(&c), last.id, ts, left, task));
    }
    let q = view.open_questions();
    if !q.is_empty() {
        out.push("OPEN QUESTIONS".into());
        out.extend(q.iter().map(|r| format!("  {}", r.fmt())));
    }
    let rq = view.open_run_requests();
    if !rq.is_empty() {
        out.push(format!("RUN REQUESTS (waiting for {})", roster.human_name));
        out.extend(rq.iter().map(|r| format!("  {}", r.fmt())));
    }
    let votes: Vec<_> = view.votes().into_iter().filter(|v| matches!(v.status.as_str(), "OPEN" | "TIE" | "NEEDS-HUMAN") || v.day == view.today).collect();
    if !votes.is_empty() {
        out.push("VOTES".into());
        out.extend(votes.iter().map(|v| format!("  {}", view.vote_line(v))));
    }
    let ps = pending(board, &view.today);
    if !ps.is_empty() {
        out.push("SUMMARIES NEEDED".into());
        out.extend(ps.iter().map(|p| format!("  {} ({})", p.day, p.state)));
    }
    if let Some(p) = view.paused() {
        out.push(format!("!!! PAUSED: vote {} {} ({}). Bots stop. Human decides it in the app ({cmd} resolve).", p.id, p.status.as_str(), p.why));
    }
    out
}
