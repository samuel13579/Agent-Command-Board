//! Board files: the same layout and line format as the original PowerShell tool (`_tool\bb-lib.ps1`).
//!
//! ```text
//! <boards home>\<Board>\PROJECT.md          "path: <project folder>" (+ optional "agents: cl,cx,ag")
//!                      \logs\yyyy-MM-dd.log  one file per local day, append-only, one record per line:
//!                                            HHmmss|bot|KIND|ref|text   ref: N (same day) | MMDD.N | -
//!                      \summaries\yyyy-MM-dd.md
//!                      \notes\MMDD-topic.md
//! ```
//! A record's id is `MMDD.N`, N = its line number in its day file (blank lines count).

use anyhow::{anyhow, bail, Context, Result};
use chrono::{Local, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Days scanned for open questions, votes and pauses.
pub const LOOKBACK_DAYS: i64 = 7;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Record {
    pub day: String,
    pub n: usize,
    pub id: String,
    pub ts: String,
    pub bot: String,
    pub kind: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub text: String,
}

impl Record {
    /// Local time of the record.
    pub fn when(&self) -> Option<NaiveDateTime> {
        NaiveDateTime::parse_from_str(&format!("{} {}", self.day, self.ts), "%Y-%m-%d %H%M%S").ok()
    }
    /// Compact one-line form (what bots read): `1214.3 0930 cl Q >1214.1 text`.
    pub fn fmt(&self) -> String {
        let r = if self.reference != "-" { format!(">{} ", self.reference) } else { String::new() };
        let ts: String = self.ts.chars().take(4).collect();
        format!("{} {} {} {} {}{}", self.id, ts, self.bot, self.kind, r, self.text.replace('\n', " / "))
    }
}

/// Spelled-out kind names for people.
pub fn kind_name(kind: &str) -> &'static str {
    match kind {
        "HI" => "joined",
        "WK" => "working",
        "Q" => "QUESTION",
        "A" => "answer",
        "N" => "note",
        "VP" => "VOTE",
        "VT" => "voted",
        "DN" => "done",
        "BY" => "left",
        "TI" => "PAUSE",
        "RS" => "RESOLVED",
        "H" => "HUMAN",
        "OUT" => "OUT",
        "RQ" => "RUN REQUEST",
        _ => "?",
    }
}

pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}
pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}
/// `2026-12-14` -> `1214`
pub fn day_tag(day: &str) -> String {
    if day.len() >= 10 && day.is_ascii() {
        format!("{}{}", &day[5..7], &day[8..10])
    } else {
        String::new()
    }
}
/// `3` = today's line 3, `1214.3` stays; anything else is not an id.
pub fn full_id(s: &str, today: &str) -> Option<String> {
    let s = s.trim();
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        return Some(format!("{}.{}", day_tag(today), s));
    }
    let (a, b) = s.split_once('.')?;
    if a.len() == 4 && a.chars().all(|c| c.is_ascii_digit()) && !b.is_empty() && b.chars().all(|c| c.is_ascii_digit()) {
        return Some(s.to_string());
    }
    None
}
/// Newlines become " // " (records are one line).
pub fn encode_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' || c == '\n' {
            while matches!(chars.peek(), Some('\r') | Some('\n')) {
                chars.next();
            }
            out.push_str(" // ");
        } else {
            out.push(c);
        }
    }
    out
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// The configured folder holding all boards.
#[derive(Debug, Clone)]
pub struct Home {
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct Board {
    pub name: String,
    pub dir: PathBuf,
    /// The project folder from PROJECT.md `path:`.
    pub project: Option<PathBuf>,
    /// Agent codes from PROJECT.md `agents:` (empty = the app's roster).
    pub agents: Vec<String>,
    /// Optional `board.toml`: parent board, skills and notes for every task here, default agents.
    pub config: BoardConfig,
}

/// A board's own settings (`board.toml` in its folder). A sub-board names its parent and usually brings the skills
/// for one kind of work (art, tests, docs...).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BoardConfig {
    /// The board this one belongs under (sub-board), or empty.
    pub parent: String,
    pub description: String,
    /// Skills attached to every task sent to this board.
    pub skills: Vec<String>,
    /// Note files attached to every task sent to this board.
    pub notes: Vec<String>,
    /// Agents ticked by default when you open this board.
    pub agents: Vec<String>,
    /// Template used here (empty = the app's default).
    pub template: String,
}

/// A folder name from free text: letters, digits and dashes.
pub fn slug(text: &str, max: usize) -> String {
    let mut s = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
        if s.len() >= max {
            break;
        }
    }
    s.trim_matches('-').to_string()
}

impl Home {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Home { dir: dir.into() }
    }

    pub fn boards(&self) -> Vec<Board> {
        let mut out = vec![];
        let Ok(rd) = fs::read_dir(&self.dir) else { return out };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if !p.is_dir() || name.starts_with('_') || name.starts_with('.') || !p.join("PROJECT.md").is_file() {
                continue;
            }
            out.push(Board::open(&p));
        }
        out.sort_by_key(|a| a.name.to_ascii_lowercase());
        out
    }

    pub fn board(&self, name: &str) -> Option<Board> {
        self.boards().into_iter().find(|b| b.name.eq_ignore_ascii_case(name))
    }

    /// Longest project path containing `cwd` wins; then the board folder itself; then a folder name in `cwd`
    /// matching a board name.
    pub fn find(&self, cwd: &Path) -> Option<Board> {
        let cwd_s = trim_sep(&cwd.to_string_lossy());
        let boards = self.boards();
        let mut best: Option<(usize, &Board)> = None;
        for b in &boards {
            let mut cands = vec![trim_sep(&b.dir.to_string_lossy())];
            if let Some(p) = &b.project {
                cands.insert(0, trim_sep(&p.to_string_lossy()));
            }
            for p in cands {
                if p.is_empty() {
                    continue;
                }
                if path_within(&cwd_s, &p) && best.map(|(l, _)| p.len() > l).unwrap_or(true) {
                    best = Some((p.len(), b));
                }
            }
        }
        if let Some((_, b)) = best {
            return Some(b.clone());
        }
        let segs: Vec<String> = cwd_s.split(['\\', '/']).map(norm).collect();
        boards.into_iter().find(|b| segs.contains(&norm(&b.name)))
    }

    /// Creates a board for a project (or returns the existing one). `bot` is who created it.
    pub fn new_board(&self, name: Option<&str>, project: &Path, bot: &str) -> Result<Board> {
        let project_s = trim_sep(&project.to_string_lossy());
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => n.to_string(),
            None => Path::new(&project_s)
                .file_name()
                .map(|f| f.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric()).collect())
                .unwrap_or_default(),
        };
        if name.is_empty() {
            bail!("board name needed");
        }
        let dir = self.dir.join(&name);
        if dir.join("PROJECT.md").is_file() {
            return Ok(Board::open(&dir));
        }
        for sub in ["logs", "summaries", "notes"] {
            fs::create_dir_all(dir.join(sub))?;
        }
        let who = if bot.trim().is_empty() { "human" } else { bot.trim() };
        let body = format!(
            "# {name} board\r\npath: {project_s}\r\ncreated: {} by {who}\r\n\r\n## What the project is\r\nTODO: one or two lines (the bot that created the board fills this in).\r\n\r\n## Read in the project first\r\nTODO: its own instruction files (AGENTS.md, CLAUDE.md, GEMINI.md, docs index...).\r\n\r\n## Board rules special to this project\r\n- Commit only when the human asks (unless the project's own files say otherwise).\r\n- TODO: anything else (who owns what, folders not to touch).\r\n",
            today()
        );
        fs::write(dir.join("PROJECT.md"), body)?;
        Ok(Board::open(&dir))
    }

    /// A board name usable as a folder name: letters, digits, `-` and `_`; spaces become `-`.
    pub fn folder_name(name: &str) -> String {
        let mut s = String::new();
        for c in name.trim().chars() {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                s.push(c);
            } else if c.is_whitespace() && !s.ends_with('-') {
                s.push('-');
            }
        }
        s.trim_matches('-').to_string()
    }

    /// Creates a board from just a name: its folder goes in the boards folder, and the agents work in that same
    /// folder, so a board's log, summaries, notes and files are all in one place.
    pub fn new_named_board(&self, name: &str) -> Result<Board> {
        let folder = Self::folder_name(name);
        if folder.is_empty() {
            bail!("type a name for the board (letters and digits)");
        }
        let dir = self.dir.join(&folder);
        if dir.exists() {
            bail!("{} already has a folder named {folder}", self.dir.display());
        }
        fs::create_dir_all(&dir)?;
        self.new_board(Some(&folder), &dir, "human")
    }

    /// Creates a sub-board under `parent`: its own board folder (`<Parent>-<Name>`, so every board tool sees it)
    /// working in the parent's project (or `project`), with its own skills, notes and agents.
    pub fn new_sub_board(&self, parent: &Board, name: &str, project: Option<&Path>, mut cfg: BoardConfig) -> Result<Board> {
        let short: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        if short.is_empty() {
            bail!("sub-board name needed (letters and digits)");
        }
        let project = project.map(Path::to_path_buf).or_else(|| parent.project.clone()).ok_or_else(|| anyhow!("{} has no project folder", parent.name))?;
        let full = format!("{}-{short}", parent.name);
        if self.dir.join(&full).join("PROJECT.md").is_file() {
            bail!("a board named {full} already exists");
        }
        let b = self.new_board(Some(&full), &project, "human")?;
        let extra = format!(
            "\r\n## Sub-board\r\nPart of board {}: {}\r\nSkills for every task here: {}\r\n",
            parent.name,
            if cfg.description.is_empty() { "-" } else { &cfg.description },
            if cfg.skills.is_empty() { "-".to_string() } else { cfg.skills.join(", ") }
        );
        let mut f = OpenOptions::new().append(true).open(b.dir.join("PROJECT.md"))?;
        f.write_all(extra.as_bytes())?;
        cfg.parent = parent.name.clone();
        b.save_config(&cfg)?;
        Ok(Board::open(&b.dir))
    }
}

fn trim_sep(s: &str) -> String {
    s.trim_end_matches(['\\', '/']).to_string()
}
fn path_within(cwd: &str, root: &str) -> bool {
    let (c, r) = if cfg!(windows) { (cwd.to_ascii_lowercase(), root.to_ascii_lowercase()) } else { (cwd.to_string(), root.to_string()) };
    let c = c.replace('/', std::path::MAIN_SEPARATOR_STR);
    let r = r.replace('/', std::path::MAIN_SEPARATOR_STR);
    c == r || c.starts_with(&format!("{r}{}", std::path::MAIN_SEPARATOR))
}

impl Board {
    pub fn open(dir: &Path) -> Board {
        let name = dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let (mut project, mut agents) = (None, vec![]);
        if let Ok(txt) = fs::read_to_string(dir.join("PROJECT.md")) {
            for line in txt.lines() {
                let l = line.trim_start_matches('\u{feff}');
                if project.is_none() {
                    if let Some(rest) = l.strip_prefix("path:") {
                        let p = trim_sep(rest.trim());
                        if !p.is_empty() {
                            project = Some(PathBuf::from(p));
                        }
                    }
                }
                if let Some(rest) = l.strip_prefix("agents:") {
                    agents = rest.split([',', ' ']).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
                }
            }
        }
        let config = fs::read_to_string(dir.join("board.toml")).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        Board { name, dir: dir.to_path_buf(), project, agents, config }
    }

    pub fn save_config(&self, cfg: &BoardConfig) -> Result<()> {
        fs::write(self.dir.join("board.toml"), toml::to_string_pretty(cfg)?)?;
        Ok(())
    }

    pub fn log_dir(&self) -> PathBuf {
        self.dir.join("logs")
    }
    pub fn sum_dir(&self) -> PathBuf {
        self.dir.join("summaries")
    }
    pub fn notes_dir(&self) -> PathBuf {
        self.dir.join("notes")
    }
    pub fn day_file(&self, day: &str) -> PathBuf {
        self.log_dir().join(format!("{day}.log"))
    }
    pub fn ensure_dirs(&self) -> Result<()> {
        for d in [self.log_dir(), self.sum_dir(), self.notes_dir()] {
            fs::create_dir_all(d)?;
        }
        Ok(())
    }

    /// Every day with a log, oldest first.
    pub fn days(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.log_dir())
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| {
                        let n = e.file_name().to_string_lossy().to_string();
                        let d = n.strip_suffix(".log")?.to_string();
                        (d.len() == 10 && NaiveDate::parse_from_str(&d, "%Y-%m-%d").is_ok()).then_some(d)
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    pub fn day_from_tag(&self, tag: &str) -> Option<String> {
        self.days().into_iter().rfind(|d| day_tag(d) == tag)
    }

    pub fn read_day(&self, day: &str) -> Vec<Record> {
        let f = self.day_file(day);
        if !f.is_file() {
            return vec![];
        }
        match read_shared(&f) {
            Ok(txt) => parse_day(day, &txt),
            Err(_) => vec![],
        }
    }

    /// Records of the last [`LOOKBACK_DAYS`] days (votes, questions and pauses are looked up here).
    pub fn recent(&self) -> Vec<Record> {
        self.recent_from(&today())
    }
    pub fn recent_from(&self, today: &str) -> Vec<Record> {
        let cut = NaiveDate::parse_from_str(today, "%Y-%m-%d")
            .map(|d| (d - chrono::Duration::days(LOOKBACK_DAYS)).format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        self.days().into_iter().filter(|d| *d >= cut).flat_map(|d| self.read_day(&d)).collect()
    }

    pub fn all_records(&self) -> Vec<Record> {
        self.days().into_iter().flat_map(|d| self.read_day(&d)).collect()
    }

    /// Appends one record to today's log and returns its id. `bot` is a code (`cl`, `hu`, ...).
    pub fn add(&self, bot: &str, kind: &str, reference: &str, text: &str) -> Result<String> {
        self.add_at(&now(), bot, kind, reference, text)
    }

    pub fn add_at(&self, at: &NaiveDateTime, bot: &str, kind: &str, reference: &str, text: &str) -> Result<String> {
        self.ensure_dirs()?;
        let day = at.format("%Y-%m-%d").to_string();
        let tag = day_tag(&day);
        let r = if reference.is_empty() || reference == "-" {
            "-".to_string()
        } else if let Some(rest) = reference.strip_prefix(&format!("{tag}.")) {
            rest.to_string()
        } else {
            reference.to_string()
        };
        let line = format!("{}|{}|{}|{}|{}\n", at.format("%H%M%S"), bot, kind, r, encode_text(text));
        let f = self.day_file(&day);
        let mut last_err = None;
        for attempt in 0..30 {
            match append_locked(&f, &line) {
                Ok(n) => return Ok(format!("{tag}.{n}")),
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(Duration::from_millis(40 + (attempt * 37 % 160) as u64));
                }
            }
        }
        Err(anyhow!("board busy, try again ({})", last_err.map(|e| e.to_string()).unwrap_or_default()))
    }

    /// Bots inside `wait` touch `<board>\.listening\<name>` every 5 s.
    pub fn heartbeat_path(&self, agent_name: &str) -> PathBuf {
        self.dir.join(".listening").join(agent_name)
    }
    pub fn touch_heartbeat(&self, agent_name: &str) {
        let p = self.heartbeat_path(agent_name);
        let _ = fs::create_dir_all(p.parent().unwrap());
        let _ = fs::write(&p, Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
    }
    /// Seconds since the agent's last heartbeat, if it is listening now (fresh within 20 s).
    pub fn listening(&self, agent_name: &str) -> Option<u64> {
        let m = fs::metadata(self.heartbeat_path(agent_name)).ok()?.modified().ok()?;
        let age = std::time::SystemTime::now().duration_since(m).unwrap_or_default();
        (age < Duration::from_secs(20)).then_some(age.as_secs())
    }
}

pub fn parse_day(day: &str, txt: &str) -> Vec<Record> {
    let tag = day_tag(day);
    let txt = txt.strip_prefix('\u{feff}').unwrap_or(txt);
    let mut out = vec![];
    for (i, l) in txt.lines().enumerate() {
        let n = i + 1;
        if l.trim().is_empty() {
            continue;
        }
        let p: Vec<&str> = l.splitn(5, '|').collect();
        if p.len() < 5 {
            continue;
        }
        let mut reference = p[3].to_string();
        if !reference.is_empty() && reference.chars().all(|c| c.is_ascii_digit()) {
            reference = format!("{tag}.{reference}");
        }
        out.push(Record {
            day: day.to_string(),
            n,
            id: format!("{tag}.{n}"),
            ts: p[0].to_string(),
            bot: p[1].to_string(),
            kind: p[2].to_string(),
            reference,
            text: p[4].to_string(),
        });
    }
    out
}

/// Reads a file another process may be appending to (retries while it holds the file exclusively).
pub fn read_shared(f: &Path) -> Result<String> {
    let mut last = None;
    for _ in 0..20 {
        match fs::read(f) {
            Ok(b) => return Ok(String::from_utf8_lossy(&b).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(e.into()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }
    Err(anyhow!("cannot read {}: {}", f.display(), last.map(|e| e.to_string()).unwrap_or_default()))
}

/// Opens the day file exclusively, counts its lines and appends; returns the new record's line number.
fn append_locked(f: &Path, line: &str) -> Result<usize> {
    let mut fh = open_exclusive(f)?;
    let mut raw = vec![];
    fh.read_to_end(&mut raw)?;
    let mut n = raw.iter().filter(|b| **b == b'\n').count();
    let mut out = line.to_string();
    if !raw.is_empty() && *raw.last().unwrap() != b'\n' {
        out.insert(0, '\n');
        n += 1;
    }
    fh.seek(SeekFrom::End(0))?;
    fh.write_all(out.as_bytes())?;
    fh.flush()?;
    Ok(n + 1)
}

#[cfg(windows)]
fn open_exclusive(f: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Same as the PowerShell tool: no sharing while counting + appending.
    OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(f).with_context(|| format!("open {}", f.display()))
}

#[cfg(not(windows))]
fn open_exclusive(f: &Path) -> Result<File> {
    let fh = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(f).with_context(|| format!("open {}", f.display()))?;
    fh.lock()?;
    Ok(fh)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn temp_home(tag: &str) -> Home {
        let d = std::env::temp_dir().join(format!("acb-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Home::new(d)
    }

    #[test]
    fn ids_refs_and_blank_lines() {
        let home = temp_home("ids");
        let b = home.new_board(Some("Demo"), Path::new("C:\\proj\\demo"), "claude").unwrap();
        let at = NaiveDateTime::parse_from_str("2026-12-14 093000", "%Y-%m-%d %H%M%S").unwrap();
        assert_eq!(b.add_at(&at, "cl", "HI", "-", "hello\nworld").unwrap(), "1214.1");
        assert_eq!(b.add_at(&at, "cx", "Q", "1214.1", "a|b").unwrap(), "1214.2");
        assert_eq!(b.add_at(&at, "cl", "A", "1213.4", "x").unwrap(), "1214.3");
        let raw = fs::read_to_string(b.day_file("2026-12-14")).unwrap();
        assert_eq!(raw, "093000|cl|HI|-|hello // world\n093000|cx|Q|1|a|b\n093000|cl|A|1213.4|x\n");
        // a hand-written line without newline at the end, then a blank line in between
        fs::write(b.day_file("2026-12-14"), format!("{raw}\n093100|hu|H|-|no newline")).unwrap();
        assert_eq!(b.add_at(&at, "cl", "N", "-", "after").unwrap(), "1214.6");
        let recs = b.read_day("2026-12-14");
        assert_eq!(recs.len(), 5);
        assert_eq!(recs[1].reference, "1214.1");
        assert_eq!(recs[1].text, "a|b");
        assert_eq!(recs[3].id, "1214.5");
        assert_eq!(recs[4].id, "1214.6");
        assert_eq!(b.project.as_deref(), Some(Path::new("C:\\proj\\demo")));
    }

    #[test]
    fn full_ids() {
        assert_eq!(full_id("3", "2026-12-14").as_deref(), Some("1214.3"));
        assert_eq!(full_id("1213.12", "2026-12-14").as_deref(), Some("1213.12"));
        assert_eq!(full_id("x.3", "2026-12-14"), None);
        assert_eq!(full_id("note", "2026-12-14"), None);
    }

    #[test]
    fn finds_board_by_project_path() {
        let home = temp_home("find");
        let proj = home.dir.join("work").join("Game");
        fs::create_dir_all(&proj).unwrap();
        home.new_board(Some("Game"), &proj, "").unwrap();
        let found = home.find(&proj.join("src")).unwrap();
        assert_eq!(found.name, "Game");
    }

    #[test]
    fn sub_boards_and_task_folders() {
        let home = temp_home("sub");
        let proj = home.dir.join("proj");
        fs::create_dir_all(&proj).unwrap();
        let game = home.new_board(Some("Game"), &proj, "").unwrap();
        let cfg = BoardConfig { description: "art and models".into(), skills: vec!["blender".into()], agents: vec!["codex".into()], ..Default::default() };
        let art = home.new_sub_board(&game, "Art", None, cfg).unwrap();
        assert_eq!(art.name, "Game-Art");
        assert_eq!(art.config.parent, "Game");
        assert_eq!(art.config.skills, vec!["blender"]);
        assert_eq!(art.project.as_deref(), Some(proj.as_path()));
        assert!(home.new_sub_board(&game, "Art", None, BoardConfig::default()).is_err());
        // The parent still wins when an agent looks up its board from the project folder.
        assert_eq!(home.find(&proj).unwrap().name, "Game");
    }

    #[test]
    fn a_board_from_just_a_name_lives_in_the_boards_folder() {
        let home = temp_home("named");
        let b = home.new_named_board("Make a website!").unwrap();
        assert_eq!(b.name, "Make-a-website");
        assert_eq!(b.dir, home.dir.join("Make-a-website"));
        // Its files and its work stay together in that one folder.
        assert_eq!(b.project.as_deref(), Some(b.dir.as_path()));
        assert!(b.log_dir().is_dir() && b.sum_dir().is_dir());
        assert!(home.new_named_board("Make a website").is_err());
        assert!(home.new_named_board("  !! ").is_err());
    }
}

/// Shared by the poller, sidebar and tray. Cache only immutable records, never
/// presence, vote deadlines, settings, plan state or a board's configuration.
#[derive(Default)]
pub struct RecentCache {
    entries: std::collections::HashMap<PathBuf, (LogStamp, std::sync::Arc<Vec<Record>>)>,
}

#[derive(PartialEq, Clone)]
pub struct LogStamp(Vec<(PathBuf, u64, std::time::SystemTime)>);

impl Board {
    pub fn log_stamp(&self) -> Result<LogStamp> {
        let cut = (now().date() - chrono::Duration::days(LOOKBACK_DAYS)).format("%Y-%m-%d").to_string();
        let mut files = Vec::new();
        let entries = match fs::read_dir(self.log_dir()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LogStamp(files)),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(day) = name.to_str().and_then(|n| n.strip_suffix(".log")) else { continue };
            if day.len() == 10 && day >= cut.as_str() && NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok() {
                let meta = entry.metadata()?;
                files.push((entry.path(), meta.len(), meta.modified()?));
            }
        }
        files.sort_unstable();
        Ok(LogStamp(files))
    }
}

impl RecentCache {
    pub fn get(&mut self, board: &Board) -> std::sync::Arc<Vec<Record>> {
        let Ok(stamp) = board.log_stamp() else { return board.recent().into() };
        if let Some((previous, records)) = self.entries.get(&board.dir) {
            if previous == &stamp {
                return records.clone();
            }
        }
        let mut records = Vec::new();
        for (file, _, _) in &stamp.0 {
            let Ok(text) = read_shared(file) else { return board.recent().into() };
            let day = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            records.extend(parse_day(day, &text));
        }
        let records = std::sync::Arc::new(records);
        self.entries.insert(board.dir.clone(), (stamp, records.clone()));
        records
    }

    pub fn retain_boards(&mut self, boards: &[Board]) {
        self.entries.retain(|dir, _| boards.iter().any(|b| &b.dir == dir));
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn recent_cache_tracks_log_changes() {
        let dir = std::env::temp_dir().join(format!("acb-cache-{}-{}", std::process::id(), Local::now().timestamp_micros()));
        fs::create_dir(&dir).unwrap();
        let b = Board::open(&dir);
        b.ensure_dirs().unwrap();
        let mut cache = RecentCache::default();
        let yesterday = (now().date() - chrono::Duration::days(1)).to_string();
        fs::write(b.day_file(&yesterday), "100000|cx|WK|-|old\n").unwrap();
        fs::write(b.day_file(&today()), "100000|cx|WK|-|new\n").unwrap();
        let first = cache.get(&b);
        assert_eq!(*first, b.recent());
        assert!(std::sync::Arc::ptr_eq(&first, &cache.get(&b)));
        fs::write(b.day_file(&yesterday), "100000|cx|WK|-|changed\n").unwrap();
        assert_eq!(cache.get(&b)[0].text, "changed");
        cache.retain_boards(&[]);
        assert!(cache.entries.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "local read-only timing with ACB_BENCH_BOARD"]
    fn time_recent_reads() {
        let b = Board::open(Path::new(&std::env::var("ACB_BENCH_BOARD").unwrap()));
        let mut cache = RecentCache::default();
        let records = cache.get(&b);
        assert_eq!(*records, b.recent());
        assert!(!records.is_empty());
        let start = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(b.recent());
        }
        let before = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(cache.get(&b));
        }
        eprintln!("{} records, 100 reads: original {:?}, warm cache {:?}", records.len(), before, start.elapsed());
    }
}
