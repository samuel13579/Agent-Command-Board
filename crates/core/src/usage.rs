//! Token usage of one agent for one task, read from the agent CLI's own session log (port of `usage.ps1`).
//! Prints `usage: tokens=412k fresh=38k out=18k ctx_left=63% limit_left=41% week_left=58% limit_used=3% code=+120/-8 model=...`
//! ("usage LOW:" when context, the 5-hour or the 7-day plan window is under 10%).
//! Sources: Claude Code `~/.claude/projects/<cwd>/<session>.jsonl` (+ subagents) and, when present, the status line
//! dump `<boards>/_usage/claude-<session>.json`; Codex `~/.codex/sessions/**/rollout-*<thread>.jsonl`;
//! Antigravity `~/.gemini/antigravity-cli/brain/<conv>/.system_generated/logs/transcript.jsonl` + `agy usage --json`.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Usage {
    pub bot: String,
    pub tokens: f64,
    pub fresh: f64,
    pub out: f64,
    pub ctx_left: Option<i64>,
    pub limit_left: Option<i64>,
    pub week_left: Option<i64>,
    pub limit_used: Option<f64>,
    pub add: i64,
    pub del: i64,
    pub model: String,
    pub file: Option<String>,
}

fn k(n: f64) -> String {
    if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1000.0 {
        format!("{:.0}k", n / 1000.0)
    } else {
        format!("{n}")
    }
}

impl Usage {
    pub fn low(&self) -> bool {
        [self.ctx_left, self.limit_left, self.week_left].iter().any(|x| x.is_some_and(|v| v < 10))
    }
    pub fn line(&self) -> String {
        let q = |v: Option<i64>| v.map(|x| format!("{x}%")).unwrap_or_else(|| "?".into());
        let lu = self.limit_used.map(|x| format!("{}%", (x * 10.0).round() / 10.0)).unwrap_or_else(|| "?".into());
        format!(
            "{} tokens={} fresh={} out={} ctx_left={} limit_left={} week_left={} limit_used={} code=+{}/-{} model={}",
            if self.low() { "usage LOW:" } else { "usage:" },
            k(self.tokens),
            k(self.fresh),
            k(self.out),
            q(self.ctx_left),
            q(self.limit_left),
            q(self.week_left),
            lu,
            self.add,
            self.del,
            if self.model.is_empty() { "?" } else { &self.model }
        )
    }
}

fn ts(o: &Value) -> Option<DateTime<Utc>> {
    o.get("timestamp").and_then(Value::as_str).and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc))
}
fn lines(s: &str) -> i64 {
    if s.is_empty() { 0 } else { s.split('\n').count() as i64 }
}
fn f(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}
fn read_jsonl(p: &Path) -> Vec<Value> {
    let Ok(fh) = fs::File::open(p) else { return vec![] };
    BufReader::new(fh).lines().map_while(Result::ok).filter(|l| l.starts_with('{')).filter_map(|l| serde_json::from_str(&l).ok()).collect()
}
fn newest(files: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    files.filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p))).max_by_key(|x| x.0).map(|x| x.1)
}
fn walk(dir: &Path, pred: &dyn Fn(&str) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, pred, out);
        } else if pred(&e.file_name().to_string_lossy()) {
            out.push(p);
        }
    }
}

/// `since`: local time the task started. `session`: a session id or file (else from the CLI's environment
/// variable, else the newest for this folder). `usage_dir`: where status line dumps are (`<boards>/_usage`).
pub fn read(bot: &str, since: Option<chrono::NaiveDateTime>, session: Option<&str>, usage_dir: &Path, cwd: &Path) -> Result<Usage> {
    let since_utc: DateTime<Utc> = since
        .and_then(|s| s.and_local_timezone(chrono::Local).single())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(DateTime::<Utc>::MIN_UTC);
    let home = dirs::home_dir().ok_or_else(|| anyhow!("no home folder"))?;
    let mut r = Usage { bot: bot.into(), model: "?".into(), ..Default::default() };
    match bot {
        "claude" | "claude-local" => {
            let proj = home.join(".claude").join("projects");
            let sid = session.map(String::from).or_else(|| std::env::var("CLAUDE_CODE_SESSION_ID").ok());
            let mut main = None;
            if let Some(s) = &sid {
                if Path::new(s).is_file() {
                    main = Some(PathBuf::from(s));
                } else {
                    let mut v = vec![];
                    let name = format!("{s}.jsonl");
                    walk(&proj, &|n| n == name, &mut v);
                    main = v.into_iter().next();
                }
            }
            if main.is_none() {
                let enc: String = cwd.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
                main = fs::read_dir(proj.join(enc)).ok().and_then(|rd| newest(rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl"))));
            }
            let main = main.ok_or_else(|| anyhow!("no claude transcript found"))?;
            r.file = Some(main.display().to_string());
            let sid = main.file_stem().unwrap().to_string_lossy().to_string();
            let mut files = vec![main.clone()];
            if let Ok(rd) = fs::read_dir(main.parent().unwrap().join(&sid).join("subagents")) {
                files.extend(rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")));
            }
            let mut seen = HashSet::new();
            let mut last = None;
            let mut first_utc: Option<DateTime<Utc>> = None;
            for file in &files {
                for o in read_jsonl(file) {
                    if o.get("type").and_then(Value::as_str) != Some("assistant") {
                        continue;
                    }
                    let Some(m) = o.get("message") else { continue };
                    let t = ts(&o).unwrap_or(DateTime::<Utc>::MIN_UTC);
                    if t < since_utc {
                        continue;
                    }
                    first_utc.get_or_insert(t);
                    if let Some(content) = m.get("content").and_then(Value::as_array) {
                        for c in content {
                            if c.get("type").and_then(Value::as_str) != Some("tool_use") {
                                continue;
                            }
                            let inp = c.get("input");
                            let s = |k: &str| inp.and_then(|i| i.get(k)).and_then(Value::as_str).unwrap_or("").to_string();
                            match c.get("name").and_then(Value::as_str) {
                                Some("Edit") => {
                                    r.add += lines(&s("new_string"));
                                    r.del += lines(&s("old_string"));
                                }
                                Some("Write") => r.add += lines(&s("content")),
                                Some("NotebookEdit") => r.add += lines(&s("new_source")),
                                _ => {}
                            }
                        }
                    }
                    let Some(u) = m.get("usage") else { continue };
                    let key = m.get("id").or(o.get("requestId")).and_then(Value::as_str).unwrap_or("").to_string();
                    if !seen.insert(key) {
                        continue;
                    }
                    let inp = f(u.get("input_tokens")) + f(u.get("cache_creation_input_tokens")) + f(u.get("cache_read_input_tokens"));
                    let out = f(u.get("output_tokens"));
                    r.tokens += inp + out;
                    r.fresh += f(u.get("input_tokens")) + f(u.get("cache_creation_input_tokens")) + out;
                    r.out += out;
                    if *file == main {
                        last = Some(inp + out);
                        if let Some(md) = m.get("model").and_then(Value::as_str) {
                            r.model = md.into();
                        }
                    }
                }
            }
            let dump = usage_dir.join(format!("claude-{sid}.json"));
            let mut win = if r.model.contains("[1m]") { 1_000_000.0 } else { 200_000.0 };
            if let Ok(t) = fs::read_to_string(&dump) {
                if let Ok(s) = serde_json::from_str::<Value>(&t) {
                    if let Some(w) = s.pointer("/context_window/context_window_size").and_then(Value::as_f64) {
                        win = w;
                    }
                    let fresh_dump = fs::metadata(&dump).and_then(|m| m.modified()).map(|m| m.elapsed().map(|e| e.as_secs() < 1800).unwrap_or(false)).unwrap_or(false);
                    if fresh_dump {
                        r.ctx_left = s.pointer("/context_window/remaining_percentage").and_then(Value::as_f64).map(|x| x.floor() as i64);
                    }
                    r.limit_left = s.pointer("/rate_limits/five_hour/used_percentage").and_then(Value::as_f64).map(|x| (100.0 - x).floor() as i64);
                    r.week_left = s.pointer("/rate_limits/seven_day/used_percentage").and_then(Value::as_f64).map(|x| (100.0 - x).floor() as i64);
                }
            }
            // 5-hour limit used during the task, from the status line's history file.
            if let Ok(t) = fs::read_to_string(usage_dir.join("claude-limits.csv")) {
                let rows: Vec<(DateTime<Utc>, f64, String)> = t
                    .lines()
                    .filter_map(|l| {
                        let p: Vec<&str> = l.split(',').collect();
                        if p.len() < 4 || p[1].is_empty() {
                            return None;
                        }
                        let when = DateTime::parse_from_rfc3339(p[0]).ok().map(|d| d.with_timezone(&Utc)).or_else(|| {
                            chrono::NaiveDateTime::parse_from_str(p[0], "%Y-%m-%d %H:%M:%S").ok().and_then(|n| n.and_local_timezone(chrono::Local).single()).map(|d| d.with_timezone(&Utc))
                        })?;
                        Some((when, p[1].parse().ok()?, p[3].to_string()))
                    })
                    .collect();
                if let Some(end) = rows.last() {
                    let from = if since_utc > DateTime::<Utc>::MIN_UTC { Some(since_utc) } else { first_utc };
                    if let Some(from) = from {
                        let start = rows.iter().rev().find(|r| r.0 <= from).or_else(|| rows.iter().find(|r| r.0 > from && (r.0 - from).num_minutes() <= 10));
                        if let Some(s) = start {
                            r.limit_used = Some(if s.2 == end.2 { end.1 - s.1 } else { end.1 });
                        }
                    }
                }
            }
            if r.ctx_left.is_none() {
                if let Some(l) = last {
                    r.ctx_left = Some((100.0 - 100.0 * l / win).max(0.0).floor() as i64);
                }
            }
        }
        "codex" | "codex-oss" => {
            let root = home.join(".codex").join("sessions");
            let tid = session.map(String::from).or_else(|| std::env::var("CODEX_THREAD_ID").ok());
            let mut file = None;
            if let Some(t) = &tid {
                if Path::new(t).is_file() {
                    file = Some(PathBuf::from(t));
                } else {
                    let mut v = vec![];
                    let t2 = t.clone();
                    walk(&root, &move |n| n.starts_with("rollout-") && n.ends_with(&format!("{t2}.jsonl")), &mut v);
                    file = v.into_iter().next();
                }
            }
            if file.is_none() {
                let mut v = vec![];
                walk(&root, &|n| n.starts_with("rollout-") && n.ends_with(".jsonl"), &mut v);
                file = newest(v.into_iter());
            }
            let file = file.ok_or_else(|| anyhow!("no codex rollout found"))?;
            r.file = Some(file.display().to_string());
            let [mut before, mut end, mut info, mut limits, mut lim_start]: [Option<Value>; 5] = Default::default();
            for o in read_jsonl(&file) {
                let Some(p) = o.get("payload") else { continue };
                let t = ts(&o).unwrap_or(DateTime::<Utc>::MIN_UTC);
                if o.get("type").and_then(Value::as_str) == Some("turn_context") {
                    if let Some(m) = p.get("model").and_then(Value::as_str) {
                        r.model = m.into();
                    }
                }
                if p.get("type").and_then(Value::as_str) == Some("token_count") {
                    if let Some(i) = p.get("info").filter(|v| !v.is_null()) {
                        if t < since_utc {
                            before = i.get("total_token_usage").cloned();
                        } else {
                            end = i.get("total_token_usage").cloned();
                        }
                        info = Some(i.clone());
                    }
                    if let Some(rl) = p.get("rate_limits").filter(|v| !v.is_null()) {
                        limits = Some(rl.clone());
                        if rl.get("primary").is_some_and(|x| !x.is_null()) && (t < since_utc || lim_start.is_none()) {
                            lim_start = rl.get("primary").cloned();
                        }
                    }
                    continue;
                }
                if t < since_utc {
                    continue;
                }
                let txt = match p.get("type").and_then(Value::as_str) {
                    Some("custom_tool_call") => p.get("input").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())),
                    Some("function_call") => p.get("arguments").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string()).replace("\\n", "\n")),
                    _ => None,
                };
                if let Some(txt) = txt.filter(|t| t.contains("*** Begin Patch")) {
                    let mut in_patch = false;
                    for l in txt.split('\n') {
                        if l.contains("*** Begin Patch") {
                            in_patch = true;
                            continue;
                        }
                        if l.contains("*** End Patch") {
                            in_patch = false;
                            continue;
                        }
                        if !in_patch || l.trim_start().starts_with("***") {
                            continue;
                        }
                        if l.starts_with('+') {
                            r.add += 1;
                        } else if l.starts_with('-') {
                            r.del += 1;
                        }
                    }
                }
            }
            if let Some(e) = &end {
                let g = |v: Option<&Value>, k: &str| f(v.and_then(|x| x.get(k)));
                let b = before.as_ref();
                r.tokens = (g(Some(e), "input_tokens") - g(b, "input_tokens")) + (g(Some(e), "output_tokens") - g(b, "output_tokens"));
                r.fresh = r.tokens - (g(Some(e), "cached_input_tokens") - g(b, "cached_input_tokens"));
                r.out = g(Some(e), "output_tokens") - g(b, "output_tokens");
            }
            if let Some(i) = &info {
                let w = f(i.get("model_context_window"));
                if w > 0.0 {
                    r.ctx_left = Some((100.0 - 100.0 * f(i.pointer("/last_token_usage/input_tokens")) / w).max(0.0).floor() as i64);
                }
            }
            if let Some(l) = &limits {
                if let Some(up) = l.pointer("/primary/used_percent").and_then(Value::as_f64) {
                    r.limit_left = Some((100.0 - up).floor() as i64);
                    if let Some(s) = &lim_start {
                        let same = s.get("resets_at") == l.pointer("/primary/resets_at");
                        r.limit_used = Some(if same { up - f(s.get("used_percent")) } else { up });
                    }
                }
                if let Some(us) = l.pointer("/secondary/used_percent").and_then(Value::as_f64) {
                    r.week_left = Some((100.0 - us).floor() as i64);
                }
            }
        }
        "antigravity" | "agy" => {
            let app_data = std::env::var("ANTIGRAVITY_APP_DATA_DIR")
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| home.join(".gemini").join("antigravity-cli"));
            let brain = app_data.join("brain");
            let mut transcript: Option<PathBuf> = None;
            if let Some(s) = session {
                let sp = PathBuf::from(s);
                if sp.is_file() {
                    transcript = Some(sp);
                } else {
                    let candidate = brain.join(s).join(".system_generated").join("logs").join("transcript.jsonl");
                    if candidate.is_file() {
                        transcript = Some(candidate);
                    }
                }
            }
            if transcript.is_none() {
                if let Ok(cid) = std::env::var("ANTIGRAVITY_CONVERSATION_ID") {
                    let cid = cid.trim();
                    if !cid.is_empty() {
                        let candidate = brain.join(cid).join(".system_generated").join("logs").join("transcript.jsonl");
                        if candidate.is_file() {
                            transcript = Some(candidate);
                        }
                    }
                }
            }
            if transcript.is_none() {
                transcript = newest_antigravity_transcript(&brain, cwd);
            }
            let mut found_transcript = false;
            let mut first_utc: Option<DateTime<Utc>> = None;
            if let Some(file) = transcript {
                found_transcript = true;
                r.file = Some(file.display().to_string());
                let (tokens, fresh, out, last, model, first) = parse_antigravity_transcript(&read_jsonl(&file), since_utc);
                r.tokens = tokens;
                r.fresh = fresh;
                r.out = out;
                first_utc = first;
                if let Some(m) = model {
                    r.model = m;
                }
                if let Some(l) = last {
                    let win = if r.model.to_ascii_lowercase().starts_with("claude") { 200_000.0 } else { 1_000_000.0 };
                    r.ctx_left = Some((100.0 - 100.0 * l / win).max(0.0).floor() as i64);
                }
            }
            let mut found_quota = false;
            if let Ok(q) = antigravity_quota(None, &r.model) {
                found_quota = true;
                r.limit_left = q.limit_left;
                r.week_left = q.week_left;
                if let Some(left5h) = q.limit_left {
                    let used5h = (100 - left5h).clamp(0, 100) as f64;
                    let used_week = q.week_left.map(|w| (100 - w).clamp(0, 100).to_string()).unwrap_or_default();
                    let reset_key = q.reset_5h.clone().unwrap_or_default();
                    let csv = usage_dir.join("antigravity-limits.csv");
                    if fs::create_dir_all(usage_dir).is_ok() {
                        if let Ok(mut fh) = fs::OpenOptions::new().create(true).append(true).open(&csv) {
                            use std::io::Write;
                            let _ = writeln!(fh, "{},{used5h},{used_week},{reset_key}", Utc::now().to_rfc3339());
                        }
                    }
                    if let Ok(t) = fs::read_to_string(&csv) {
                        r.limit_used = compute_limit_used(&t, since_utc, first_utc);
                    }
                }
            }
            if !found_transcript && !found_quota {
                return Err(anyhow!("no antigravity transcript or quota found"));
            }
        }
        other => return Err(anyhow!("token usage is read for Claude Code, Codex and Antigravity, not {other}")),
    }
    Ok(r)
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct AgyQuota {
    pub limit_left: Option<i64>,
    pub week_left: Option<i64>,
    pub reset_5h: Option<String>,
}

fn find_agy_exe(override_exe: Option<&str>) -> Option<String> {
    if let Some(e) = override_exe.filter(|x| !x.trim().is_empty() && Path::new(x).is_file()) {
        return Some(e.to_string());
    }
    if let Ok(p) = which::which("agy") {
        return Some(p.display().to_string());
    }
    for cand in ["%LOCALAPPDATA%/agy/bin/agy.exe", "~/.local/bin/agy"] {
        let p = crate::adapters::expand(cand);
        if Path::new(&p).is_file() {
            return Some(p);
        }
    }
    None
}

/// Parses `agy usage --json` output for the matching model group (`Gemini Models` vs `Claude and GPT models`).
pub fn parse_antigravity_usage_json(raw: &str, model_hint: &str) -> Option<AgyQuota> {
    let trimmed = raw.trim();
    let v: Value = serde_json::from_str(trimmed)
        .ok()
        .or_else(|| {
            let start = trimmed.find('{')?;
            let end = trimmed.rfind('}')?;
            (start < end).then(|| serde_json::from_str(&trimmed[start..=end]).ok()).flatten()
        })?;
    let m = model_hint.to_ascii_lowercase();
    let want_3p = m.starts_with("claude") || m.starts_with("gpt");
    let mut q = AgyQuota::default();

    if let Some(groups) = v.pointer("/command/data/groups").and_then(Value::as_array) {
        let picked = groups
            .iter()
            .find(|g| {
                let name = g.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                if want_3p {
                    name.contains("claude") || name.contains("gpt")
                } else {
                    name.contains("gemini")
                }
            })
            .or_else(|| groups.first());
        if let Some(buckets) = picked.and_then(|g| g.get("buckets")).and_then(Value::as_array) {
            for b in buckets {
                let pct = b
                    .get("remaining_fraction")
                    .and_then(Value::as_f64)
                    .map(|frac| (frac * 100.0).clamp(0.0, 100.0).floor() as i64);
                let win = b.get("window").and_then(Value::as_str).unwrap_or("");
                match win {
                    "5h" => {
                        if pct.is_some() {
                            q.limit_left = pct;
                        }
                        if let Some(rt) = b.get("reset_time").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            q.reset_5h = Some(rt.to_string());
                        }
                    }
                    "weekly" if pct.is_some() => q.week_left = pct,
                    _ => {}
                }
            }
        }
    }

    if q.limit_left.is_none() && q.week_left.is_none() {
        if let Some(resp) = v.get("response").and_then(Value::as_str) {
            for line in resp.lines() {
                let cols: Vec<&str> = line.split('\t').collect();
                if cols.len() < 3 {
                    continue;
                }
                let grp = cols[0].to_ascii_lowercase();
                let matches_grp = if want_3p {
                    grp.contains("claude") || grp.contains("gpt")
                } else {
                    grp.contains("gemini")
                };
                if !matches_grp {
                    continue;
                }
                let label = cols[1].to_ascii_lowercase();
                let pct = cols[2].trim().trim_end_matches('%').parse::<f64>().ok().map(|x| x.clamp(0.0, 100.0).floor() as i64);
                if label.contains("five hour") || label.contains("5-hour") || label.contains("5h") {
                    q.limit_left = pct;
                    if let Some(rt) = cols.get(3).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                        q.reset_5h = Some(rt.to_string());
                    }
                } else if label.contains("weekly") {
                    q.week_left = pct;
                }
            }
        }
    }

    (q.limit_left.is_some() || q.week_left.is_some()).then_some(q)
}

/// Runs `agy usage --json` and parses the active 5-hour and weekly limits.
pub fn antigravity_quota(exe: Option<&str>, model_hint: &str) -> Result<AgyQuota> {
    let exe = find_agy_exe(exe).ok_or_else(|| anyhow!("agy executable not found"))?;
    let argv = vec![exe, "usage".into(), "--json".into()];
    let out = crate::models::run_with_timeout(&argv, std::time::Duration::from_secs(20))?;
    parse_antigravity_usage_json(&out, model_hint).ok_or_else(|| anyhow!("could not parse agy usage output"))
}

/// Compact `usage:` / `usage LOW:` line with live Antigravity 5h and weekly quota percentages.
pub fn antigravity_live_line(exe: Option<&str>, model_hint: &str) -> Option<(String, bool)> {
    let q = antigravity_quota(exe, model_hint).ok()?;
    let low = [q.limit_left, q.week_left].iter().any(|x| x.is_some_and(|v| v < 10));
    let fmt_pct = |v: Option<i64>| v.map(|x| format!("{x}%")).unwrap_or_else(|| "?".into());
    let model = if model_hint.trim().is_empty() || model_hint == "?" { "?" } else { model_hint.trim() };
    let line = format!(
        "{} tokens=? fresh=? out=? ctx_left=? limit_left={} week_left={} limit_used=? code=? model={model}",
        if low { "usage LOW:" } else { "usage:" },
        fmt_pct(q.limit_left),
        fmt_pct(q.week_left)
    );
    Some((line, low))
}

/// tokens, fresh tokens, output tokens, tokens of the last turn, model, first record's time
type TranscriptTotals = (f64, f64, f64, Option<f64>, Option<String>, Option<DateTime<Utc>>);

fn parse_antigravity_transcript(rows: &[Value], since_utc: DateTime<Utc>) -> TranscriptTotals {
    let mut tokens = 0.0;
    let mut fresh = 0.0;
    let mut out = 0.0;
    let mut last = None;
    let mut model: Option<String> = None;
    let mut first_utc: Option<DateTime<Utc>> = None;
    for o in rows {
        let t = o
            .get("created_at")
            .or_else(|| o.get("timestamp"))
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or(DateTime::<Utc>::MIN_UTC);
        if t < since_utc {
            continue;
        }
        if t > DateTime::<Utc>::MIN_UTC {
            first_utc.get_or_insert(t);
        }
        if let Some(md) = o.get("model").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            model = Some(md.to_string());
        }
        if o.get("input_tokens").is_some() || o.get("output_tokens").is_some() {
            let inp_fresh = f(o.get("input_tokens"));
            let cache_read = f(o.get("cache_read_tokens"));
            let out_tok = f(o.get("output_tokens"));
            tokens += inp_fresh + cache_read + out_tok;
            fresh += inp_fresh + out_tok;
            out += out_tok;
            last = Some(inp_fresh + cache_read + out_tok);
        }
    }
    (tokens, fresh, out, last, model, first_utc)
}

fn newest_antigravity_transcript(brain: &Path, cwd: &Path) -> Option<PathBuf> {
    let Ok(rd) = fs::read_dir(brain) else { return None };
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path().join(".system_generated").join("logs").join("transcript.jsonl");
            let mod_t = fs::metadata(&p).ok()?.modified().ok()?;
            Some((mod_t, p))
        })
        .collect();
    candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
    if let Some(folder) = cwd.file_name().and_then(|s| s.to_str()).filter(|s| !s.is_empty()) {
        let needle = folder.to_ascii_lowercase();
        for (_, p) in candidates.iter().take(8) {
            if let Ok(fh) = fs::File::open(p) {
                let matched = BufReader::new(fh)
                    .lines()
                    .take(5)
                    .map_while(Result::ok)
                    .any(|l| l.to_ascii_lowercase().contains(&needle));
                if matched {
                    return Some(p.clone());
                }
            }
        }
    }
    candidates.into_iter().next().map(|x| x.1)
}

fn compute_limit_used(csv: &str, since_utc: DateTime<Utc>, first_utc: Option<DateTime<Utc>>) -> Option<f64> {
    let rows: Vec<(DateTime<Utc>, f64, String)> = csv
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split(',').collect();
            if p.len() < 4 || p[1].is_empty() {
                return None;
            }
            let when = DateTime::parse_from_rfc3339(p[0]).ok().map(|d| d.with_timezone(&Utc)).or_else(|| {
                chrono::NaiveDateTime::parse_from_str(p[0], "%Y-%m-%d %H:%M:%S")
                    .ok()
                    .and_then(|n| n.and_local_timezone(chrono::Local).single())
                    .map(|d| d.with_timezone(&Utc))
            })?;
            Some((when, p[1].parse().ok()?, p[3].to_string()))
        })
        .collect();
    let end = rows.last()?;
    let from = if since_utc > DateTime::<Utc>::MIN_UTC { Some(since_utc) } else { first_utc }?;
    let start = rows.iter().rev().find(|r| r.0 <= from).or_else(|| rows.iter().find(|r| r.0 > from && (r.0 - from).num_minutes() <= 10))?;
    Some(if start.2 == end.2 { (end.1 - start.1).max(0.0) } else { end.1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_AGY_USAGE: &str = r#"{"conversation_id":"","status":"SUCCESS","response":"Gemini Models\tWeekly Limit Remaining\t93%\t2026-12-25T15:19:07Z\nGemini Models\tFive Hour Limit Remaining\t72%\t2026-12-18T20:19:07Z\nClaude and GPT models\tWeekly Limit Remaining\t100%\t\nClaude and GPT models\tFive Hour Limit Remaining\t100%\t\n","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.9310749173164368,"reset_time":"2026-12-25T15:19:07Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":0.7242998480796814,"reset_time":"2026-12-18T20:19:07Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":1},{"id":"3p-5h","window":"5h","remaining_fraction":1}]}]}}}"#;

    #[test]
    fn parses_agy_usage_json_groups() {
        let q = parse_antigravity_usage_json(SAMPLE_AGY_USAGE, "gemini-4-neon-high").unwrap();
        assert_eq!(q.limit_left, Some(72));
        assert_eq!(q.week_left, Some(93));
        assert_eq!(q.reset_5h.as_deref(), Some("2026-12-18T20:19:07Z"));

        let q3p = parse_antigravity_usage_json(SAMPLE_AGY_USAGE, "claude-opus-5-5-high").unwrap();
        assert_eq!(q3p.limit_left, Some(100));
        assert_eq!(q3p.week_left, Some(100));
        assert_eq!(q3p.reset_5h, None);
    }

    #[test]
    fn parses_agy_usage_with_log_prefix() {
        let noisy = format!("I1218 14:35:00 server starting\n{SAMPLE_AGY_USAGE}\n");
        let q = parse_antigravity_usage_json(&noisy, "").unwrap();
        assert_eq!(q.limit_left, Some(72));
        assert_eq!(q.week_left, Some(93));
    }

    #[test]
    fn parses_agy_transcript_tokens() {
        let rows: Vec<Value> = [
            r#"{"created_at":"2026-12-18T19:33:22Z","model":"gemini-4-neon-high","input_tokens":14460,"cache_read_tokens":0,"output_tokens":763}"#,
            r#"{"created_at":"2026-12-18T19:33:35Z","model":"gemini-4-neon-high","input_tokens":3411,"cache_read_tokens":14461,"output_tokens":446}"#,
        ]
        .iter()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
        let (tokens, fresh, out, last, model, first) = parse_antigravity_transcript(&rows, DateTime::<Utc>::MIN_UTC);
        assert_eq!(tokens, 14460.0 + 763.0 + 3411.0 + 14461.0 + 446.0);
        assert_eq!(fresh, 14460.0 + 763.0 + 3411.0 + 446.0);
        assert_eq!(out, 763.0 + 446.0);
        assert_eq!(last, Some(3411.0 + 14461.0 + 446.0));
        assert_eq!(model.as_deref(), Some("gemini-4-neon-high"));
        assert!(first.is_some());
    }
}
