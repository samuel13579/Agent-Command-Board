//! Track record of the agents over all boards (port of `record.ps1`): who did what, how long, how many tokens,
//! and the human's 1-10 rating. Built only from board logs. An entry is one of:
//!   worker  an "assign @x [cat]: ..." N record by a head   (id = the assign record; rate that id)
//!   lead    a head task H "task @x head workers=...: ..."   (id = the task record)
//!   task    a plain H task an agent posted a usage note for (id = that usage record)

use crate::board::{Home, Record};
use crate::roster::{Roster, HUMAN};
use chrono::NaiveDateTime;
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub board: String,
    pub id: String,
    pub task: String,
    pub task_text: String,
    pub agent: String,
    pub role: String,
    pub category: String,
    pub text: String,
    pub summary: Option<String>,
    #[serde(rename = "try")]
    pub try_steps: Option<String>,
    pub done_text: Option<String>,
    pub start: String,
    pub end: Option<String>,
    pub minutes: Option<f64>,
    pub fresh: Option<i64>,
    pub tokens: Option<i64>,
    pub code: Option<String>,
    pub status: String,
    pub rating: Option<i64>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryStat {
    pub category: String,
    pub count: usize,
    pub avg_rating: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentStat {
    pub agent: String,
    pub count: usize,
    pub rated: usize,
    pub avg_rating: Option<f64>,
    pub avg_minutes: Option<f64>,
    pub avg_fresh: Option<f64>,
    pub by_category: Vec<CategoryStat>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub entries: Vec<Entry>,
    pub agents: Vec<AgentStat>,
}

static RATING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^rating (\d+)/10:?\s*(.*)$").unwrap());
static TRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^try:\s*(.+)$").unwrap());
static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^task @([\w-]+) head\b").unwrap());
static ASSIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^assign @([\w-]+)\s*\[([\w-]+)\]:\s*(.*)$").unwrap());
static USAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^usage( LOW)?:").unwrap());
static TASK_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^task\s+(@\S+\s+)*(head\s+)?(workers=\S+\s*)?:?\s*").unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bcode=(\S+)").unwrap());

fn num(t: &str, key: &str) -> Option<i64> {
    let re = Regex::new(&format!(r"\b{key}=([\d.]+)([kM]?)")).ok()?;
    let c = re.captures(t)?;
    let mut v: f64 = c[1].parse().ok()?;
    match &c[2] {
        "k" => v *= 1e3,
        "M" => v *= 1e6,
        _ => {}
    }
    Some(v as i64)
}

fn short(t: &str, n: usize) -> String {
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n {
        format!("{}~", t.chars().take(n - 1).collect::<String>())
    } else {
        t
    }
}

/// Plain words for the human: drop paths, file names and record ids, keep the first sentence or two.
pub fn plain(t: &str) -> String {
    let mut s = t.to_string();
    for (pat, rep) in [
        (r"(?i)^\s*re\s+[\d./]+:?\s*", ""),
        (r"\b\d{4}\.\d+\b", ""),
        (r"\S*\\\S*", ""),
        (r"\S*/\S*/\S*", ""),
        (r"(?i)\S+\.(cs|xaml|ps1|psm1|md|json|cmd|js|ts|py|gd|tscn|csproj|rs|toml|svelte|html|css)\b", ""),
        (r"\(\s*[,+/]*\s*\)", ""),
        (r"(\s*[,+/]\s*)+([,.;:]|$)", "$2"),
        (r"\s+", " "),
        (r"\s+([,.;:])", "$1"),
        (r"([,;:])+", "$1"),
    ] {
        s = Regex::new(pat).unwrap().replace_all(&s, rep).into_owned();
    }
    let s = s.trim_matches(|c: char| c == ' ' || c == ',' || c == ';' || c == ':').to_string();
    let s = Regex::new(r"^(\([^)]*\)[\s,;:]*)+").unwrap().replace(&s, "").trim().to_string();
    let first = Regex::new(r"^(.{40,240}?[.!?])(\s|$)").unwrap().captures(&s).map(|c| c[1].to_string());
    let s = first.unwrap_or(s);
    if s.chars().count() > 240 {
        format!("{}~", s.chars().take(239).collect::<String>())
    } else {
        s
    }
}

fn when(r: &Record) -> Option<NaiveDateTime> {
    r.when()
}
fn fmt_dt(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn build(home: &Home, roster: &Roster) -> Report {
    let mut entries: Vec<Entry> = vec![];
    for b in home.boards() {
        let recs = b.all_records();
        // Replies keyed by the full id they point at (same-day refs are written as a bare number).
        let mut kids: HashMap<String, Vec<&Record>> = HashMap::new();
        for r in &recs {
            if let Some(full) = crate::board::full_id(&r.reference, &r.day) {
                kids.entry(full).or_default().push(r);
            }
        }
        let empty = vec![];
        let get = |id: &str| -> &Vec<&Record> { kids.get(id).unwrap_or(&empty) };
        let new_entry = |id: &str, task: &Record, agent: &str, role: &str, cat: &str, text: &str, start: NaiveDateTime, end_rec: Option<&Record>, usage: Option<&Record>| -> Entry {
            let (mut rating, mut comment) = (None, None);
            // A rating replies to the entry's record or to its done record (the app's rate button).
            let rated = get(id).iter().chain(end_rec.filter(|e| e.id != id).map(|e| get(&e.id).iter()).into_iter().flatten());
            for k in rated {
                if k.bot == HUMAN && k.kind == "N" {
                    if let Some(c) = RATING.captures(&k.text) {
                        rating = c[1].parse().ok();
                        comment = Some(c[2].to_string()).filter(|s| !s.is_empty());
                    }
                }
            }
            let end = end_rec.and_then(when).or_else(|| usage.and_then(when));
            let u = usage.map(|u| u.text.as_str()).unwrap_or("");
            let try_on = if role == "worker" { id } else { task.id.as_str() };
            let mut try_steps = None;
            for k in get(try_on) {
                if k.bot == agent {
                    if let Some(c) = TRY.captures(&k.text) {
                        try_steps = Some(c[1].trim().to_string());
                    }
                }
            }
            let done = end_rec.map(|e| e.text.clone()).unwrap_or_else(|| text.to_string());
            Entry {
                board: b.name.clone(),
                id: id.into(),
                task: task.id.clone(),
                task_text: short(&TASK_PREFIX.replace(&task.text, ""), 160),
                agent: roster.name(agent),
                role: role.into(),
                category: cat.into(),
                text: short(text, 200),
                summary: Some(plain(&done)).filter(|s| !s.is_empty()),
                try_steps,
                done_text: end_rec.map(|e| e.text.clone()),
                start: fmt_dt(start),
                end: end.map(fmt_dt),
                minutes: end.map(|e| ((e - start).num_seconds() as f64 / 60.0 * 10.0).round() / 10.0),
                fresh: num(u, "fresh"),
                tokens: num(u, "tokens"),
                code: CODE.captures(u).map(|c| c[1].to_string()),
                status: if end_rec.is_some() { "done".into() } else { "open".into() },
                rating,
                comment,
            }
        };
        for h in &recs {
            if h.kind != "H" || !h.text.to_ascii_lowercase().starts_with("task") || !h.text.contains('@') {
                continue;
            }
            let k = get(&h.id);
            let Some(hstart) = when(h) else { continue };
            if let Some(c) = HEAD.captures(&h.text) {
                let Some(head) = roster.code(&c[1]).or_else(|| Some(c[1].to_ascii_lowercase())) else { continue };
                let plan = k.iter().rev().find(|r| r.bot == head && r.text.to_ascii_lowercase().starts_with("plan:"));
                let ready = k.iter().rev().find(|r| r.bot == head && r.text.to_ascii_lowercase().starts_with("ready:"));
                let dn = k.iter().rev().find(|r| r.bot == head && r.kind == "DN").copied();
                let us = k.iter().rev().find(|r| r.bot == head && USAGE.is_match(&r.text)).copied();
                let ptext = match plan {
                    Some(p) => p.text.trim_start_matches("plan:").trim().to_string(),
                    None => format!("split: {}", TASK_PREFIX.replace(&h.text, "")),
                };
                entries.push(new_entry(&h.id, h, &head, "lead", "lead", &ptext, hstart, dn, us));
                for a in k.iter() {
                    if a.kind != "N" {
                        continue;
                    }
                    let Some(m) = ASSIGN.captures(&a.text) else { continue };
                    let Some(w) = roster.code(&m[1]) else { continue };
                    let ak = get(&a.id);
                    let wd = ak.iter().rev().find(|r| r.bot == w && r.kind == "DN").copied();
                    let wu = ak.iter().rev().find(|r| r.bot == w && USAGE.is_match(&r.text)).copied();
                    let a_at = when(a).unwrap_or(hstart);
                    let st = match ready.and_then(|r| when(r)) {
                        Some(rt) if rt >= a_at => rt,
                        _ => a_at,
                    };
                    entries.push(new_entry(&a.id, h, &w, "worker", &m[2].to_ascii_lowercase(), &m[3], st, wd, wu));
                }
            } else {
                // One entry per agent that reported on the task: its usage note (when it posts one) or its done.
                let mut bots: Vec<&str> = vec![];
                for r in k.iter().filter(|r| r.bot != HUMAN && (r.kind == "DN" || (r.kind == "N" && USAGE.is_match(&r.text)))) {
                    if !bots.contains(&r.bot.as_str()) {
                        bots.push(r.bot.as_str());
                    }
                }
                for bot in bots {
                    let us = k.iter().rev().find(|r| r.bot == bot && r.kind == "N" && USAGE.is_match(&r.text)).copied();
                    let dn = k
                        .iter()
                        .rev()
                        .find(|r| r.bot == bot && r.kind == "DN")
                        .copied()
                        .or_else(|| recs.iter().rev().find(|r| r.bot == bot && r.kind == "DN" && r.text.starts_with(&h.id)));
                    let what = match dn {
                        Some(d) => d.text.trim_start_matches(h.id.as_str()).trim().to_string(),
                        None => h.text.clone(),
                    };
                    let Some(key) = us.or(dn) else { continue };
                    entries.push(new_entry(&key.id, h, bot, "task", "-", &what, hstart, dn, us));
                }
            }
        }
    }
    // A head that also worked: its lead entry keeps only the remainder (no double counting).
    let workers: Vec<Entry> = entries.iter().filter(|e| e.role == "worker").cloned().collect();
    for l in entries.iter_mut().filter(|e| e.role == "lead") {
        for w in workers.iter().filter(|w| w.board == l.board && w.task == l.task && w.agent == l.agent) {
            if let (Some(lf), Some(wf)) = (l.fresh, w.fresh) {
                l.fresh = Some((lf - wf).max(0));
            }
            if let (Some(lt), Some(wt)) = (l.tokens, w.tokens) {
                l.tokens = Some((lt - wt).max(0));
            }
            l.code = None;
        }
    }
    entries.sort_by(|a, b| a.start.cmp(&b.start));
    let agents = stats(&entries);
    Report { entries, agents }
}

fn avg(xs: impl Iterator<Item = f64>) -> Option<f64> {
    let v: Vec<f64> = xs.collect();
    if v.is_empty() {
        None
    } else {
        Some((v.iter().sum::<f64>() / v.len() as f64 * 10.0).round() / 10.0)
    }
}

pub fn stats(entries: &[Entry]) -> Vec<AgentStat> {
    let mut names: Vec<String> = entries.iter().map(|e| e.agent.clone()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|n| {
            let g: Vec<&Entry> = entries.iter().filter(|e| e.agent == n).collect();
            let mut cats: Vec<String> = g.iter().filter(|e| e.category != "-").map(|e| e.category.clone()).collect();
            cats.sort();
            cats.dedup();
            let mut by_category: Vec<CategoryStat> = cats
                .into_iter()
                .map(|c| {
                    let cg: Vec<&&Entry> = g.iter().filter(|e| e.category == c).collect();
                    CategoryStat { count: cg.len(), avg_rating: avg(cg.iter().filter_map(|e| e.rating.map(|r| r as f64))), category: c }
                })
                .collect();
            by_category.sort_by(|a, b| b.avg_rating.unwrap_or(-1.0).partial_cmp(&a.avg_rating.unwrap_or(-1.0)).unwrap());
            AgentStat {
                count: g.len(),
                rated: g.iter().filter(|e| e.rating.is_some()).count(),
                avg_rating: avg(g.iter().filter_map(|e| e.rating.map(|r| r as f64))),
                avg_minutes: avg(g.iter().filter(|e| e.status == "done").filter_map(|e| e.minutes)),
                avg_fresh: avg(g.iter().filter_map(|e| e.fresh.map(|f| f as f64))),
                by_category,
                agent: n,
            }
        })
        .collect()
}

pub fn filter(r: &Report, f: &str, roster: &Roster) -> Report {
    let fl = f.to_ascii_lowercase();
    let agent = roster.code(&fl).map(|c| roster.name(&c));
    let entries: Vec<Entry> = r.entries.iter().filter(|e| Some(&e.agent) == agent.as_ref() || e.category == fl || e.board.eq_ignore_ascii_case(f)).cloned().collect();
    let agents = stats(&entries);
    Report { entries, agents }
}

fn k(n: Option<f64>) -> String {
    match n {
        None => "-".into(),
        Some(n) if n >= 1e6 => format!("{:.1}M", n / 1e6),
        Some(n) if n >= 1000.0 => format!("{:.0}k", n / 1000.0),
        Some(n) => format!("{n}"),
    }
}
fn v(n: Option<f64>) -> String {
    n.map(|x| format!("{x}")).unwrap_or_else(|| "-".into())
}

/// The text table `bb record` prints.
pub fn text(r: &Report, filter: Option<&str>, recent: usize, human: &str) -> String {
    let mut out = vec![format!(
        "TRACK RECORD{} - {} entries, {} rated by {human} (1-10). Use it to pick who gets which part.",
        filter.map(|f| format!(" ({f})")).unwrap_or_default(),
        r.entries.len(),
        r.entries.iter().filter(|e| e.rating.is_some()).count()
    )];
    out.push(format!("{:<12}{:>6}{:>6}{:>7}{:>8}{:>8}  categories (avg rating, count)", "agent", "tasks", "rated", "avg", "min", "fresh"));
    for a in &r.agents {
        let cs: Vec<String> = a.by_category.iter().map(|c| format!("{} {} ({})", c.category, v(c.avg_rating), c.count)).collect();
        out.push(format!("{:<12}{:>6}{:>6}{:>7}{:>8}{:>8}  {}", a.agent, a.count, a.rated, v(a.avg_rating), v(a.avg_minutes), k(a.avg_fresh), cs.join(", ")));
    }
    if !r.entries.is_empty() {
        out.push("recent (newest last):".into());
        let skip = r.entries.len().saturating_sub(recent);
        for e in &r.entries[skip..] {
            let rt = match e.rating {
                Some(x) => format!("{x}/10{}", e.comment.as_ref().map(|c| format!(" \"{}\"", short(c, 60))).unwrap_or_default()),
                None => "unrated".into(),
            };
            out.push(format!("  {} {} {:<11} {:<7}[{}] {} {}m {}: {}", e.id, e.board, e.agent, e.role, e.category, rt, v(e.minutes), k(e.fresh.map(|f| f as f64)), short(&e.text, 90)));
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roster::Roster;

    #[test]
    fn custom_names_and_categories() {
        let head = HEAD.captures("task @claude-local head workers=codex-oss: review").unwrap();
        let worker = ASSIGN.captures("assign @codex-oss [front-end]: test").unwrap();
        assert_eq!((&head[1], &worker[1], &worker[2]), ("claude-local", "codex-oss", "front-end"));
    }

    #[test]
    fn same_day_replies_count() {
        let home = crate::board::tests::temp_home("track");
        let b = home.new_board(Some("T"), std::path::Path::new("C:\\proj"), "claude").unwrap();
        let at = |t: &str| NaiveDateTime::parse_from_str(&format!("2026-12-18 {t}"), "%Y-%m-%d %H%M%S").unwrap();
        let task = b.add_at(&at("090000"), "hu", "H", "-", "task @claude: write hello.md").unwrap();
        b.add_at(&at("090500"), "cl", "N", &task, "try: open hello.md").unwrap();
        let dn = b.add_at(&at("091000"), "cl", "DN", &task, "Wrote hello.md").unwrap();
        b.add_at(&at("091500"), "hu", "N", &dn, "rating 8/10: nice").unwrap();
        let r = build(&home, &Roster::classic());
        assert_eq!(r.entries.len(), 1, "{:?}", r.entries);
        let e = &r.entries[0];
        assert_eq!(e.status, "done");
        assert_eq!(e.minutes.map(|m| m.round() as i64), Some(10));
        assert_eq!(e.try_steps.as_deref(), Some("open hello.md"));
        assert_eq!(e.rating, Some(8));
    }
}
