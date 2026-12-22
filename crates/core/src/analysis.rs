//! Votes, pauses, open questions, run requests and each bot's to-do list: a port of the matching functions of
//! `bb-lib.ps1` (Vote-State, Paused, Open-Questions, Open-RunRequests, My-Todo, Absent).
//! PowerShell compares strings case-insensitively; the regexes here use `(?i)` where the original used -match.

use crate::board::{day_tag, Board, Record};
use crate::roster::{Roster, BOARD, HUMAN};
use anyhow::Result;
use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

static OPTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)opts:(\S+)").unwrap());
static DUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)due:(\d{12})").unwrap());
static STRIP_TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(opts|due):\S+").unwrap());
static ANY_MENTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@\w").unwrap());
static ASSIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^assign @([\w-]+)").unwrap());
static HEAD_TASK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^task @([\w-]+) head\b").unwrap());

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "SCREAMING-KEBAB-CASE")]
pub enum VoteStatus {
    Open,
    Decided,
    Tie,
    NeedsHuman,
    Resolved,
}
impl VoteStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            VoteStatus::Open => "OPEN",
            VoteStatus::Decided => "DECIDED",
            VoteStatus::Tie => "TIE",
            VoteStatus::NeedsHuman => "NEEDS-HUMAN",
            VoteStatus::Resolved => "RESOLVED",
        }
    }
    pub fn paused(&self) -> bool {
        matches!(self, VoteStatus::Tie | VoteStatus::NeedsHuman)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Vote {
    pub id: String,
    pub day: String,
    pub by: String,
    pub q: String,
    pub opts: Vec<String>,
    /// voter code -> option
    pub votes: BTreeMap<String, String>,
    /// option -> count, in option order
    pub tally: Vec<(String, usize)>,
    pub status: VoteStatus,
    pub winner: Option<String>,
    pub why: String,
    pub due: Option<NaiveDateTime>,
    pub eligible: Vec<String>,
    pub missing: Vec<String>,
    pub pros: Vec<String>,
}

/// Everything about one board at one moment: built once, used by status, todo, wait and the app.
pub struct View<'a> {
    pub recs: &'a [Record],
    pub roster: &'a Roster,
    pub now: NaiveDateTime,
    pub today: String,
}

impl<'a> View<'a> {
    pub fn new(recs: &'a [Record], roster: &'a Roster, now: NaiveDateTime) -> Self {
        View { recs, roster, now, today: now.format("%Y-%m-%d").to_string() }
    }

    /// No post today, or the latest post today is BY (left) or OUT (out of tokens).
    pub fn absent(&self, code: &str) -> bool {
        let t = format!("{}.", day_tag(&self.today));
        match self.recs.iter().rev().find(|r| r.bot == code && r.id.starts_with(&t)) {
            None => true,
            Some(last) => last.kind == "BY" || last.kind == "OUT",
        }
    }

    pub fn vote_state(&self, vp: &Record) -> Vote {
        let opts: Vec<String> = OPTS
            .captures(&vp.text)
            .map(|c| c[1].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        let due = DUE.captures(&vp.text).and_then(|c| NaiveDateTime::parse_from_str(&c[1], "%Y%m%d%H%M").ok());
        let legacy = due.is_none();
        let eligible: Vec<String> = self.roster.voters().into_iter().filter(|v| legacy || *v != vp.bot).collect();
        let mut votes = BTreeMap::new();
        for r in self.recs {
            if r.kind == "VT" && r.reference == vp.id && eligible.contains(&r.bot) {
                let t = r.text.trim();
                if let Some(o) = opts.iter().find(|o| o.eq_ignore_ascii_case(t)) {
                    votes.insert(r.bot.clone(), o.clone());
                }
            }
        }
        let res = self.recs.iter().rev().find(|r| r.kind == "RS" && r.reference == vp.id);
        let pros: Vec<String> = self.recs.iter().filter(|r| r.kind == "N" && r.reference == vp.id && r.bot == vp.bot).map(|r| r.text.clone()).collect();
        let tally: Vec<(String, usize)> = opts.iter().map(|o| (o.clone(), votes.values().filter(|v| *v == o).count())).collect();
        let max = tally.iter().map(|t| t.1).max().unwrap_or(0);
        let top: Vec<&String> = tally.iter().filter(|t| t.1 == max).map(|t| &t.0).collect();
        let missing: Vec<String> = eligible.iter().filter(|e| !votes.contains_key(*e)).cloned().collect();
        let (mut status, mut winner, mut why) = (VoteStatus::Open, None, String::new());
        if let Some(r) = res {
            status = VoteStatus::Resolved;
            winner = Some(r.text.trim().to_string());
        } else if eligible.is_empty() {
            // Only one agent on the board and it opened the vote: nobody else can decide.
            status = VoteStatus::NeedsHuman;
            why = "no other agent can vote".into();
        } else if votes.len() >= eligible.len() {
            if top.len() == 1 {
                status = VoteStatus::Decided;
                winner = Some(top[0].clone());
            } else {
                status = VoteStatus::Tie;
                why = "votes split".into();
            }
        } else if !legacy {
            let gone: Vec<&String> = missing.iter().filter(|m| self.absent(m)).collect();
            if due.is_some_and(|deadline| self.now > deadline) {
                status = VoteStatus::NeedsHuman;
                why = format!("deadline passed with {} of {} votes", votes.len(), eligible.len());
            } else if gone.len() == missing.len() {
                status = VoteStatus::NeedsHuman;
                let names: Vec<String> = gone.iter().map(|g| self.roster.name(g)).collect();
                why = format!("only {} of {} votes possible; not running: {}", votes.len(), eligible.len(), names.join(", "));
            }
        }
        let q = STRIP_TAGS.replace_all(&vp.text, "").trim().to_string();
        Vote { id: vp.id.clone(), day: vp.day.clone(), by: vp.bot.clone(), q, opts, votes, tally, status, winner, why, due, eligible, missing, pros }
    }

    pub fn votes(&self) -> Vec<Vote> {
        self.recs.iter().filter(|r| r.kind == "VP").map(|r| self.vote_state(r)).collect()
    }

    pub fn paused(&self) -> Option<Vote> {
        self.votes().into_iter().find(|v| v.status.paused())
    }

    pub fn open_questions(&self) -> Vec<&'a Record> {
        let answered: HashSet<&str> = self.recs.iter().filter(|r| r.kind == "A").map(|r| r.reference.as_str()).collect();
        self.recs.iter().filter(|r| r.kind == "Q" && !answered.contains(r.id.as_str())).collect()
    }

    /// RQ records the human has not replied to yet.
    pub fn open_run_requests(&self) -> Vec<&'a Record> {
        let done: HashSet<&str> = self.recs.iter().filter(|r| r.bot == HUMAN && r.reference != "-").map(|r| r.reference.as_str()).collect();
        self.recs.iter().filter(|r| r.kind == "RQ" && !done.contains(r.id.as_str())).collect()
    }

    /// Questions aimed at the human: naming the human, or nobody.
    pub fn for_human(&self, q: &Record) -> bool {
        let pat = format!(r"(?i)@(human|hu|{})(?:$|[^\w-])", regex::escape(&self.roster.human_name));
        Regex::new(&pat).map(|re| re.is_match(&q.text)).unwrap_or(false) || !ANY_MENTION.is_match(&q.text)
    }

    /// What this bot should act on now (same lines and wording as `bb.cmd todo`).
    pub fn todo(&self, c: &str, cmd: &str) -> Vec<String> {
        let mut out = vec![];
        let me = self.roster.name(c);
        for s in self.votes() {
            if s.status == VoteStatus::Open && s.missing.iter().any(|m| m == c) {
                out.push(format!("VOTE OWED {}: {} opts:{}  {}", s.id, s.q, s.opts.join(","), s.pros.join(" / ")));
            }
        }
        let at_me = Regex::new(&format!(r"(?i)@({}|{})(?:$|[^\w-])", regex::escape(&me), regex::escape(c))).unwrap();
        let at_me_all = Regex::new(&format!(r"(?i)@({}|{}|all)(?:$|[^\w-])", regex::escape(&me), regex::escape(c))).unwrap();
        for q in self.open_questions() {
            if q.bot == c {
                continue;
            }
            if at_me.is_match(&q.text) || !ANY_MENTION.is_match(&q.text) {
                out.push(format!("QUESTION {}", q.fmt()));
            }
        }
        let cut = NaiveDate::parse_from_str(&self.today, "%Y-%m-%d")
            .map(|d| (d - chrono::Duration::days(1)).format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        let acked: HashSet<&str> = self.recs.iter().filter(|r| r.bot == c && r.reference != "-").map(|r| r.reference.as_str()).collect();
        let head_me = Regex::new(&format!(r"(?i)^task @({}|{}) head\b", regex::escape(&me), regex::escape(c))).unwrap();
        for h in self.recs {
            if h.kind != "H" || h.day < cut || acked.contains(h.id.as_str()) {
                continue;
            }
            if at_me_all.is_match(&h.text) || !ANY_MENTION.is_match(&h.text) {
                if head_me.is_match(&h.text) {
                    out.push(format!("HUMAN TASK (you are the HEAD) {}  (ack: {cmd} say {me} note {} \"ack: head\", then {cmd} record, split, assign, ready)", h.fmt(), h.id));
                } else {
                    out.push(format!("HUMAN TASK {}  (ack: {cmd} say {me} note {} \"ack: <plan>\")", h.fmt(), h.id));
                }
            }
        }
        // Assignments from a head, once the head posted "ready" for that task, until this bot posts with that ref.
        let ready: HashSet<(String, String)> = self
            .recs
            .iter()
            .filter(|r| r.kind == "N" && r.text.to_ascii_lowercase().starts_with("ready:"))
            .map(|r| (r.bot.clone(), r.reference.clone()))
            .collect();
        let assign_me = Regex::new(&format!(r"(?i)^assign @({}|{})(?:$|[^\w-])", regex::escape(&me), regex::escape(c))).unwrap();
        for r in self.recs {
            if r.kind != "N" || r.day < cut || acked.contains(r.id.as_str()) || !assign_me.is_match(&r.text) {
                continue;
            }
            if !ready.contains(&(r.bot.clone(), r.reference.clone())) {
                continue;
            }
            out.push(format!(
                "ASSIGNED {}  (from head {} for task {}. ack: {cmd} say {me} note {} \"ack\"; end: {cmd} usage {me} {}, {cmd} done {me} {} \"...\")",
                r.fmt(),
                self.roster.name(&r.bot),
                r.reference,
                r.id,
                r.id,
                r.id
            ));
        }
        // HEAD side: every assignment closed -> REVIEW NOW; a worker went OUT with its part open -> WORKER OUT.
        for rd in self.recs {
            if rd.bot != c || rd.kind != "N" || !rd.text.to_ascii_lowercase().starts_with("ready:") || rd.day < cut {
                continue;
            }
            let task = &rd.reference;
            if self.recs.iter().any(|r| r.bot == c && r.kind == "DN" && r.reference == *task) {
                continue;
            }
            let asg: Vec<&Record> = self.recs.iter().filter(|r| r.bot == c && r.kind == "N" && r.reference == *task && ASSIGN.is_match(&r.text)).collect();
            if asg.is_empty() {
                continue;
            }
            let (mut open, mut outs) = (vec![], vec![]);
            for a in &asg {
                let wc = ASSIGN.captures(&a.text).and_then(|m| self.roster.code(&m[1])).unwrap_or_default();
                let closed = self.recs.iter().any(|r| {
                    r.reference == a.id && (r.kind == "DN" || (r.bot == c && r.kind == "N" && r.text.to_ascii_lowercase().starts_with("closed:")))
                });
                if closed {
                    continue;
                }
                open.push(a.id.clone());
                let a_when = format!("{}{}", a.day, a.ts);
                let out_rec = self.recs.iter().rev().find(|r| r.bot == wc && r.kind == "OUT" && r.id != a.id && format!("{}{}", r.day, r.ts) > a_when);
                if let Some(o) = out_rec {
                    if wc != c {
                        outs.push(format!("{} ({} OUT: {})", a.id, self.roster.name(&wc), o.text));
                    }
                }
            }
            if open.is_empty() {
                let ids: Vec<&str> = asg.iter().map(|a| a.id.as_str()).collect();
                out.push(format!(
                    "REVIEW NOW (you are HEAD of {task}): every assignment is done ({}). Read their DN/try records, check the parts together (build, test, picture), then {cmd} usage {me} {task}, {cmd} done {me} {task} \"...\", bye.",
                    ids.join(", ")
                ));
            } else if !outs.is_empty() {
                out.push(format!(
                    "WORKER OUT (you are HEAD of {task}): {}. Reassign the part or do it yourself, then close the old one: {cmd} say {me} note <assign id> \"closed: reassigned to ...\"",
                    outs.join("; ")
                ));
            }
        }
        out
    }

    /// `1214.3 [OPEN] (due 09:40, waiting on codex) question | a=1 b=0 | voted: cl | by claude`
    pub fn vote_line(&self, s: &Vote) -> String {
        let t: Vec<String> = s.tally.iter().map(|(o, n)| format!("{o}={n}")).collect();
        let w = s.winner.as_ref().map(|w| format!(" -> {w}")).unwrap_or_default();
        let extra = if !s.why.is_empty() {
            format!(" ({})", s.why)
        } else if s.status == VoteStatus::Open {
            match s.due {
                Some(d) => {
                    let names: Vec<String> = s.missing.iter().map(|m| self.roster.name(m)).collect();
                    format!(" (due {}, waiting on {})", d.format("%H:%M"), names.join(","))
                }
                None => String::new(),
            }
        } else {
            String::new()
        };
        let voted: Vec<&str> = s.votes.keys().map(|k| k.as_str()).collect();
        format!("{} [{}{}]{} {} | {} | voted: {} | by {}", s.id, s.status.as_str(), w, extra, s.q, t.join(" "), voted.join(","), self.roster.name(&s.by))
    }

    /// Run request text "dir: ... || cmd: ... || why: ...".
    pub fn parse_run_request(text: &str) -> (String, String, String) {
        let mut dir = String::new();
        let mut cmd = String::new();
        let mut why = String::new();
        for part in text.split(" || ") {
            if let Some(v) = part.strip_prefix("dir: ") {
                dir = v.trim().into();
            } else if let Some(v) = part.strip_prefix("cmd: ") {
                cmd = v.trim().into();
            } else if let Some(v) = part.strip_prefix("why: ") {
                why = v.trim().into();
            }
        }
        (dir, cmd, why)
    }

    /// Whether a human post should wake `c` in `wait`: ratings and other heads' tasks do not.
    pub fn wakes(&self, h: &Record, c: &str) -> bool {
        if h.bot != HUMAN {
            return false;
        }
        let lower = h.text.to_ascii_lowercase();
        if lower.starts_with("rating ") && lower.contains("/10") {
            return false;
        }
        if let Some(m) = HEAD_TASK.captures(&h.text) {
            if self.roster.code(&m[1]).as_deref() != Some(c) {
                return false;
            }
        }
        true
    }
}

/// Posts one pause record per paused vote, so the log shows it even when it came from a deadline.
pub fn ensure_pause_record(board: &Board, roster: &Roster) -> Result<Option<Vote>> {
    let recs = board.recent();
    let view = View::new(&recs, roster, crate::board::now());
    let Some(p) = view.paused() else { return Ok(None) };
    if !recs.iter().any(|r| r.kind == "TI" && r.reference == p.id) {
        board.add(BOARD, "TI", &p.id, &format!("PAUSE on vote {} ({}). All bots stop; human decides (in the app, under Needs you).", p.id, p.why))?;
    }
    Ok(Some(p))
}

/// Latest record per agent and its latest usage note since its last HI (what the app shows per agent).
pub fn agent_states<'a>(recs: &'a [Record], codes: &[String]) -> HashMap<String, (Option<&'a Record>, Option<&'a Record>)> {
    let mut m = HashMap::new();
    for c in codes {
        let (mut last, mut usage) = (None, None);
        for r in recs.iter().filter(|r| r.bot == *c) {
            // A note after done/bye/out (usage, try:) does not bring the agent back: it keeps that state.
            if !(r.kind == "N" && last.is_some_and(|l: &Record| ends_turn(&l.kind))) {
                last = Some(r);
            }
            if r.kind == "HI" {
                usage = None;
            }
            if r.kind == "N" && (r.text.starts_with("usage:") || r.text.starts_with("usage LOW:")) {
                usage = Some(r);
            }
        }
        m.insert(c.clone(), (last, usage));
    }
    m
}

/// Record kinds after which an agent is finished for now (done, gone, out of tokens).
pub fn ends_turn(kind: &str) -> bool {
    matches!(kind, "DN" | "BY" | "OUT")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::parse_day;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn vote_lifecycle() {
        let roster = Roster::classic();
        let log = "090000|cl|HI|-|hi\n090000|cx|HI|-|hi\n090000|ag|HI|-|hi\n090100|cl|VP|-|which db opts:a,b due:202612140920\n090100|cl|N|4|pros/cons: a good\n";
        let recs = parse_day("2026-12-14", log);
        let v = View::new(&recs, &roster, t("2026-12-14 09:05"));
        let s = v.vote_state(&recs[3]);
        assert_eq!(s.status, VoteStatus::Open);
        assert_eq!(s.eligible, vec!["cx", "ag"]);
        assert_eq!(s.q, "which db");
        assert_eq!(s.pros, vec!["pros/cons: a good"]);
        assert!(v.todo("cx", "bb.cmd")[0].starts_with("VOTE OWED 1214.4: which db opts:a,b"));
        // one vote in, deadline passed -> needs human
        let log2 = format!("{log}090200|cx|VT|4|a\n");
        let recs2 = parse_day("2026-12-14", &log2);
        let late = View::new(&recs2, &roster, t("2026-12-14 09:30"));
        assert_eq!(late.vote_state(&recs2[3]).status, VoteStatus::NeedsHuman);
        // both in, agree -> decided
        let log3 = format!("{log2}090300|ag|VT|4|A\n");
        let recs3 = parse_day("2026-12-14", &log3);
        let s3 = View::new(&recs3, &roster, t("2026-12-14 09:06")).vote_state(&recs3[3]);
        assert_eq!(s3.status, VoteStatus::Decided);
        assert_eq!(s3.winner.as_deref(), Some("a"));
    }

    #[test]
    fn absent_voter_pauses_at_once() {
        let roster = Roster::classic();
        let log = "090000|cl|HI|-|hi\n090000|cx|BY|-|bye\n090100|cl|VP|-|q opts:a,b due:202612141000\n";
        let recs = parse_day("2026-12-14", log);
        let v = View::new(&recs, &roster, t("2026-12-14 09:05"));
        let s = v.vote_state(&recs[2]);
        assert_eq!(s.status, VoteStatus::NeedsHuman);
        assert!(s.why.contains("not running: codex, antigravity"));
    }

    #[test]
    fn questions_tasks_and_head_review() {
        let roster = Roster::classic();
        let log = "\
090000|hu|H|-|task @claude head workers=codex: build it
090100|cl|N|1|ack: head
090200|cl|N|1|assign @codex [ui]: part a
090300|cl|N|1|ready: assigned codex
090400|cx|Q|-|@claude which file?
";
        let recs = parse_day("2026-12-14", log);
        let v = View::new(&recs, &roster, t("2026-12-14 09:05"));
        let cx = v.todo("cx", "bb.cmd");
        assert!(cx.iter().any(|l| l.starts_with("ASSIGNED 1214.3")), "{cx:?}");
        assert!(!cx.iter().any(|l| l.starts_with("HUMAN TASK")), "head task is not for workers: {cx:?}");
        let cl = v.todo("cl", "bb.cmd");
        assert!(cl.iter().any(|l| l.starts_with("QUESTION 1214.5")), "{cl:?}");
        let log2 = format!("{log}091000|cx|DN|1214.3|done part a\n");
        let recs2 = parse_day("2026-12-14", &log2);
        let v2 = View::new(&recs2, &roster, t("2026-12-14 09:15"));
        assert!(v2.todo("cl", "bb.cmd").iter().any(|l| l.starts_with("REVIEW NOW (you are HEAD of 1214.1)")));
    }

    #[test]
    fn run_requests_close_on_human_reply() {
        let roster = Roster::classic();
        let log = "090000|cl|RQ|-|dir: C:\\x || cmd: npm i || why: deps\n090100|hu|N|1|declined: not now\n090200|cx|RQ|-|dir: C:\\y || cmd: ls || why: look\n";
        let recs = parse_day("2026-12-14", log);
        let v = View::new(&recs, &roster, t("2026-12-14 09:05"));
        let open = v.open_run_requests();
        assert_eq!(open.len(), 1);
        assert_eq!(View::parse_run_request(&open[0].text), ("C:\\y".into(), "ls".into(), "look".into()));
    }
}

#[derive(Clone, serde::Serialize, Default)]
pub struct Needs {
    pub questions: usize,
    pub votes: usize,
    pub run_requests: usize,
}

pub struct Progress {
    pub status: &'static str,
    pub headline: String,
    pub needs: Needs,
    pub open_tasks: usize,
    pub done_today: usize,
}

impl Needs {
    pub fn total(&self) -> usize {
        self.questions + self.votes + self.run_requests
    }
}

impl View<'_> {
    /// One open item per task or assignment. A shared task stays open until every recipient finishes.
    pub fn progress(&self, agents: &[(&str, &str)], plan: Option<&str>) -> Progress {
        let questions: Vec<_> = self.open_questions().into_iter().filter(|q| self.for_human(q)).collect();
        let needs = Needs {
            questions: questions.len(),
            votes: self.votes().iter().filter(|v| v.status.paused()).count(),
            run_requests: self.open_run_requests().len(),
        };
        let today = || self.recs.iter().filter(|r| r.day == self.today);
        let done: Vec<_> = today().filter(|r| r.kind == "DN").collect();
        let finished: HashSet<_> = done.iter().map(|r| (r.reference.as_str(), r.bot.as_str())).collect();
        // A bare done closes this agent's earlier work only, never later tasks.
        let bare: HashMap<_, _> = done.iter().filter(|d| d.reference == "-").map(|d| (d.bot.as_str(), d.n)).collect();
        let closed: HashSet<_> = today()
            .filter(|r| r.kind == "N" && r.text.to_ascii_lowercase().starts_with("closed:"))
            .map(|r| (r.reference.as_str(), r.bot.as_str()))
            .collect();
        let mut pending = HashSet::new();
        let mut open_tasks = 0;
        for r in today() {
            let mut owners = Vec::new();
            if r.kind == "H" && r.text.to_ascii_lowercase().starts_with("task @") {
                // Only read the address list. Mentions inside the prompt are not recipients.
                for name in r.text.split(':').next().unwrap_or_default().split_whitespace().skip(1) {
                    let Some(name) = name.strip_prefix('@') else { break };
                    if name.eq_ignore_ascii_case("all") {
                        owners.extend(self.roster.voters());
                    } else if let Some(code) = self.roster.code(name) {
                        owners.push(code);
                    }
                }
            } else if r.kind == "N" && !closed.contains(&(r.id.as_str(), r.bot.as_str())) {
                if let Some(m) = ASSIGN.captures(&r.text) {
                    owners.extend(self.roster.code(&m[1]));
                }
            }
            owners.retain(|c| !finished.contains(&(r.id.as_str(), c.as_str())) && !bare.get(c.as_str()).is_some_and(|n| *n > r.n));
            if !owners.is_empty() {
                open_tasks += 1;
                pending.extend(owners);
            }
        }
        // A head can finish a worker slot while the parent review remains open.
        let head_review = |code: &str| done.iter().rev().find(|r| r.bot == code).is_some_and(|d| self.intermediate_done(d));
        let (status, headline) = if let Some(q) = questions.last() {
            ("needs_you", format!("question from {}", self.roster.name(&q.bot)))
        } else if needs.votes > 0 {
            ("needs_you", "vote needs your decision".into())
        } else if needs.run_requests > 0 {
            ("needs_you", "command waiting for you".into())
        } else if let Some(&(code, state)) = agents.iter().find(|&&(c, s)| pending.contains(c) && matches!(s, "out" | "left")) {
            ("blocked", format!("{} {state} with unfinished work", self.roster.name(code)))
        } else if let Some(plan) = plan {
            ("working", plan.to_owned())
        } else if let Some(&(code, _)) = agents
            .iter()
            .find(|&&(c, s)| pending.contains(c) && (matches!(s, "here" | "listening" | "quiet") || (s == "done" && head_review(c))))
        {
            let wk = today().rev().find(|r| r.bot == code && matches!(r.kind.as_str(), "WK" | "HI"));
            let action = wk.filter(|r| r.kind == "WK").map_or("working", |r| r.text.as_str());
            ("working", format!("{}: {action}", self.roster.name(code)))
        } else if let Some(d) = done.last().filter(|_| open_tasks == 0) {
            ("done", d.when().map(|t| format!("finished {}", t.format("%H:%M"))).unwrap_or_else(|| "finished".into()))
        } else {
            ("idle", String::new())
        };
        Progress { status, headline: headline.chars().take(80).collect(), needs, open_tasks, done_today: done.len() }
    }

    pub fn intermediate_done(&self, done: &Record) -> bool {
        let Some(a) = self.recs.iter().find(|r| r.id == done.reference && r.kind == "N" && ASSIGN.is_match(&r.text)) else {
            return false;
        };
        // A head may also take a worker slot. Only closing the parent announces the team's result.
        !self.recs.iter().take_while(|r| r.id != done.id).any(|r| r.kind == "DN" && r.bot == a.bot && r.reference == a.reference)
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;
    fn progress(log: &str, state: &str, plan: Option<&str>) -> Progress {
        let recs = crate::board::parse_day("2026-12-14", log);
        let roster = Roster::classic();
        let v = View::new(&recs, &roster, NaiveDateTime::parse_from_str("2026-12-14 12:00", "%Y-%m-%d %H:%M").unwrap());
        v.progress(&[("cx", state), ("cl", "here")], plan)
    }

    #[test]
    fn precedence_and_counts() {
        let task = "090000|hu|H|-|task @claude head workers=codex: review\n090100|cl|N|1|assign @codex [ui]: review\n";
        assert_eq!(progress("", "away", None).status, "idle");
        assert_eq!(progress("", "away", Some("planning")).status, "working");
        for state in ["quiet", "listening", "here"] {
            assert_eq!(progress(task, state, None).status, "working");
        }
        for state in ["left", "out"] {
            assert_eq!(progress(task, state, Some("planning")).status, "blocked");
        }
        let alerted = format!("{task}090200|cx|Q|-|help?\n090300|cl|RQ|-|command\n090400|cl|VP|-|choose opts:a,b due:202612141000");
        let p = progress(&alerted, "out", None);
        assert_eq!((p.status, p.open_tasks, p.needs.questions, p.needs.votes, p.needs.run_requests), ("needs_you", 2, 1, 1, 1));
        let part = format!("{task}100000|cx|DN|2|finished\n");
        assert_eq!(progress(&part, "left", None).status, "working");
        let p = progress(&format!("{part}110000|cl|DN|1|finished"), "left", None);
        assert_eq!((p.status, p.done_today, p.open_tasks, p.headline.as_str()), ("done", 2, 0, "finished 11:00"));
        let closed = format!("{task}100000|cl|N|2|closed: reassigned");
        assert_eq!(progress(&closed, "out", None).open_tasks, 1);
    }

    #[test]
    fn bare_done_only_closes_earlier_work_by_its_author() {
        let log = "090000|hu|H|-|task @codex: review\n090100|cl|N|1|assign @codex [ui]: fix\n090200|cx|DN|-|finished\n090300|cx|BY|-|bye";
        assert_eq!(progress(log, "left", None).status, "done");
        let next = format!("{log}\n090400|hu|H|-|task @codex: more\n090500|cl|DN|-|other");
        assert_eq!(progress(&next, "left", None).status, "blocked");
    }

    #[test]
    fn hyphenated_agent_names_do_not_wake_the_prefix() {
        let recs = crate::board::parse_day("2026-12-14","090000|hu|H|-|task @claude-local head workers=codex-oss: review\n090100|lc|N|1|assign @codex-oss [front-end]: review\n090200|lc|N|1|ready: assigned codex-oss");
        let mut roster = Roster::classic();
        roster.add_agent("lc", "claude-local", &[]);
        roster.add_agent("os", "codex-oss", &[]);
        let v = View::new(&recs, &roster, recs[2].when().unwrap());
        assert!(!v.wakes(&recs[0], "cl"));
        assert!(v.wakes(&recs[0], "lc"));
        assert!(v.todo("cx", "bb").is_empty());
        assert!(v.todo("os", "bb").iter().any(|s| s.starts_with("ASSIGNED")));
        assert_eq!(v.progress(&[("os", "out")], None).status, "blocked");
    }

    #[test]
    fn shared_task_and_unicode() {
        let log = format!("090000|hu|H|-|task @claude @codex: ask @other\n090100|cl|DN|1|ok\n090200|cx|WK|-|{}", "界".repeat(100));
        let p = progress(&log, "quiet", None);
        assert_eq!((p.open_tasks, p.headline.chars().count()), (1, 80));
    }
}
