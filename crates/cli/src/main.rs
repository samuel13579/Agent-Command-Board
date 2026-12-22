//! `acb`: the board tool agents call (same commands and output as the original `bb.cmd`), plus tools for people:
//! detect, models, doctor, dispatch, prompt preview, skills, setup. Run `acb help`.

use acb_core::adapters::{self, Adapter, Kind};
use acb_core::analysis::{ensure_pause_record, View};
use acb_core::board::{self, full_id, Board};
use acb_core::roster::{Roster, BOARD, HUMAN};
use acb_core::settings::{AgentSlot, Paths, Settings};
use acb_core::{cost, detect, dispatch, library, models, summary, templates, track, usage};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::exit;

struct Ctx {
    paths: Paths,
    settings: Settings,
    adapters: Vec<Adapter>,
    /// how agents are told to call this tool in hints
    cmd: String,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_else(|| "help".into());
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let code = match run(&cmd, &rest) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e:#}");
            1
        }
    };
    exit(code);
}

fn load() -> Ctx {
    let paths = Paths::detect();
    let mut settings = Settings::load(&paths);
    // Called through a board's own tool before any setup: the boards folder is that board's parent.
    if !paths.settings_file().exists() {
        if let Some(dir) = board_env() {
            if let Some(parent) = dir.parent() {
                settings.boards_dir = parent.display().to_string();
            }
        }
    }
    let adapters = adapters::load_all(&paths);
    let cmd = if std::env::var("BB_BOARD").is_ok() || std::env::var("ACB_BOARD").is_ok() {
        if cfg!(windows) { "bb.cmd".into() } else { "bb".into() }
    } else {
        acb_core::CLI_NAME.to_string()
    };
    Ctx { paths, settings, adapters, cmd }
}

fn board_env() -> Option<PathBuf> {
    for v in ["ACB_BOARD", "BB_BOARD"] {
        if let Ok(d) = std::env::var(v) {
            let d = d.trim().trim_end_matches(['\\', '/']).to_string();
            if !d.is_empty() && Path::new(&d).join("PROJECT.md").is_file() {
                return Some(PathBuf::from(d));
            }
        }
    }
    None
}

fn find_board(ctx: &Ctx) -> Option<Board> {
    if let Some(d) = board_env() {
        return Some(Board::open(&d));
    }
    let cwd = std::env::current_dir().ok()?;
    ctx.settings.home().find(&cwd)
}

/// Code for a bot name: the board's roster, else any known agent adapter.
fn bot_code(ctx: &Ctx, roster: &Roster, who: &str) -> Option<String> {
    roster.code(who).or_else(|| {
        let w = who.to_ascii_lowercase();
        ctx.adapters.iter().find(|a| a.kind == Kind::Cli && (a.id == w || a.code == w)).map(|a| a.code.clone())
    })
}

fn name_of(ctx: &Ctx, roster: &Roster, code: &str) -> String {
    if roster.is_agent(code) || code == HUMAN || code == BOARD {
        return roster.name(code);
    }
    ctx.adapters.iter().find(|a| a.code == code && a.extends.is_empty()).map(|a| a.id.clone()).unwrap_or_else(|| roster.name(code))
}

fn join(rest: &[String], skip: usize) -> String {
    rest.iter().skip(skip).cloned().collect::<Vec<_>>().join(" ")
}

fn arg(rest: &[String], i: usize) -> &str {
    rest.get(i).map(String::as_str).unwrap_or("")
}

fn run(cmd: &str, rest: &[String]) -> Result<i32> {
    let ctx = load();
    // Commands that need no board
    match cmd {
        "help" | "-h" | "--help" => {
            help(&ctx);
            return Ok(0);
        }
        "version" | "--version" | "-v" => {
            println!("{} {}", acb_core::CLI_NAME, env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        "nopaid" => return Ok(nopaid(&ctx, rest.first().map(String::as_str).unwrap_or("all"))),
        "boards" => {
            for b in ctx.settings.home().boards() {
                println!("{:<20} {}", b.name, b.project.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
            }
            return Ok(0);
        }
        "new" => {
            if rest.is_empty() {
                println!("usage: {} new \"<project folder>\" [BoardName] [bot]", ctx.cmd);
                return Ok(1);
            }
            let home = ctx.settings.home();
            std::fs::create_dir_all(&home.dir)?;
            let b = home.new_board(rest.get(1).map(String::as_str), Path::new(&rest[0]), arg(rest, 2))?;
            write_tool(&ctx, &b)?;
            println!("board ready: {}  Fill in the TODO lines of {}, then: {} hi <bot> ...", b.dir.display(), b.dir.join("PROJECT.md").display(), dispatch::board_cmd(&b));
            return Ok(0);
        }
        "detect" => return detect_cmd(&ctx, rest),
        "models" => return models_cmd(&ctx, rest),
        "doctor" => return Ok(doctor(&ctx)),
        "setup" => return setup(&ctx, rest),
        "skills" => return skills_cmd(&ctx, rest),
        "templates" => {
            for t in templates::list(&ctx.paths, None) {
                println!("{:<10} {:<9} {}", t.name, if t.customized { "custom" } else { "built-in" }, t.description);
            }
            return Ok(0);
        }
        "record" => {
            let roster = ctx.settings.roster();
            let mut json = false;
            let mut filter = None;
            for x in rest {
                if x == "-json" || x == "--json" {
                    json = true;
                } else if !x.is_empty() {
                    filter = Some(x.clone());
                }
            }
            let mut r = track::build(&ctx.settings.home(), &roster);
            if let Some(f) = &filter {
                r = track::filter(&r, f, &roster);
            }
            if json {
                println!("{}", serde_json::to_string(&r)?);
            } else {
                println!("{}", track::text(&r, filter.as_deref(), 12, &ctx.settings.human_name()));
            }
            return Ok(0);
        }
        _ => {}
    }

    let Some(b) = find_board(&ctx) else {
        let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
        if cmd == "start" {
            println!("BOT BOARD: none for {cwd}. If this is a project you will work on, create one: {} new \"<project root>\" [BoardName] <you>. Otherwise ignore.", acb_core::CLI_NAME);
            return Ok(0);
        }
        if matches!(cmd, "dispatch" | "prompt") {
            println!("no board for {cwd}: run it from a project folder that has a board, or create one with {} new", acb_core::CLI_NAME);
            return Ok(3);
        }
        println!("NO BOARD for {cwd}.");
        println!("If this is a project you are working on, create one: {} new \"<project root>\" [BoardName] <bot>", acb_core::CLI_NAME);
        println!("Then fill in its PROJECT.md. List boards: {} boards", acb_core::CLI_NAME);
        return Ok(3);
    };
    b.ensure_dirs()?;
    let roster = ctx.settings.roster_for(&b);
    board_cmd(&ctx, &b, &roster, cmd, rest)
}

fn write_tool(ctx: &Ctx, b: &Board) -> Result<()> {
    if ctx.settings.legacy_tool() && cfg!(windows) {
        let f = b.dir.join("bb.cmd");
        if !f.exists() {
            std::fs::write(&f, "@echo off\r\nset BB_BOARD=%~dp0\r\npowershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0..\\_tool\\bb.ps1\" %*\r\n")?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    dispatch::ensure_board_tool(b, &exe)?;
    Ok(())
}

fn need_bot(ctx: &Ctx, roster: &Roster, who: &str) -> Option<String> {
    let c = bot_code(ctx, roster, who);
    if c.is_none() {
        let names: Vec<String> = roster.members.iter().map(|m| m.name.clone()).collect();
        println!("unknown bot '{who}' ({}|human)", names.join("|"));
    }
    c
}

fn stop_if_paused(b: &Board, roster: &Roster, c: &str) -> Result<bool> {
    if c == HUMAN {
        return Ok(false);
    }
    if let Some(p) = ensure_pause_record(b, roster)? {
        println!("PAUSED: vote {} {} ({}). Not posted. Stop work and wait for the human.", p.id, p.status.as_str(), p.why);
        return Ok(true);
    }
    Ok(false)
}

fn summaries_for(ctx: &Ctx, b: &Board, roster: &Roster, c: &str) -> Result<()> {
    for p in summary::pending(b, &board::today()) {
        if p.state == "missing" && summary::claim(b, roster, &p.day, c)? {
            println!(
                "YOU CLAIMED {} (facts filled in). Now: read it ({} day {}), then replace the line 'GIST: TODO' with 3-8 terse lines: what was worked on, decisions, problems, who owns what.",
                b.sum_dir().join(format!("{}.md", p.day)).display(),
                ctx.cmd,
                p.day
            );
        } else if p.state == "needs gist" {
            println!("summaries\\{}.md still needs its gist (someone claimed it).", p.day);
        }
    }
    Ok(())
}

fn board_cmd(ctx: &Ctx, b: &Board, roster: &Roster, cmd: &str, rest: &[String]) -> Result<i32> {
    let c = &ctx.cmd;
    let today = board::today();
    match cmd {
        "start" => {
            let protocol = library::ensure_protocol(Path::new(&ctx.settings.boards_dir));
            println!(
                "BOARD {} ({}). Rules: {}. Project notes: {}",
                b.name,
                b.dir.display(),
                protocol.map(|p| p.display().to_string()).unwrap_or_default(),
                b.dir.join("PROJECT.md").display()
            );
            ensure_pause_record(b, roster)?;
            let recs = b.recent();
            for l in summary::status_lines(b, roster, &recs, c) {
                println!("{l}");
            }
            println!("--- today (last 20) ---");
            let day = b.read_day(&today);
            for r in &day[day.len().saturating_sub(20)..] {
                println!("{}", r.fmt());
            }
            println!("--- next: post  {} hi <you> \"model; task; paths\"  (claims any past-day summary to write)", dispatch::board_cmd(b));
            println!("--- then: {c} todo <you> (votes you owe, questions for you). Waiting on others? {c} wait <you>, never a plain sleep. Out of tokens? {c} out <you>");
        }
        "status" => {
            ensure_pause_record(b, roster)?;
            for l in summary::status_lines(b, roster, &b.recent(), c) {
                println!("{l}");
            }
        }
        "todo" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            let recs = b.recent();
            let t = View::new(&recs, roster, board::now()).todo(&code, c);
            if t.is_empty() {
                println!("nothing owed");
            } else {
                t.iter().for_each(|l| println!("{l}"));
            }
        }
        "out" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            let text = join(rest, 1);
            let text = if text.trim().is_empty() { "out of tokens".to_string() } else { text };
            println!("posted {}", b.add(&code, "OUT", "-", &text)?);
        }
        "wait" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            let secs: u64 = rest.get(1).and_then(|s| s.parse().ok()).unwrap_or(120);
            return wait(ctx, b, roster, &code, secs);
        }
        "read" => {
            let n: usize = rest.first().and_then(|s| s.parse().ok()).unwrap_or(40);
            let recs = b.read_day(&today);
            if recs.is_empty() {
                println!("(nothing today yet; see {c} sums 1)");
            }
            for r in &recs[recs.len().saturating_sub(n)..] {
                println!("{}", r.fmt());
            }
        }
        "day" => {
            let mut d = arg(rest, 0).to_string();
            if d.len() == 4 && d.chars().all(|x| x.is_ascii_digit()) {
                d = b.day_from_tag(&d).unwrap_or_default();
            }
            if d.is_empty() || !b.day_file(&d).is_file() {
                println!("no such day; try: {c} days");
                return Ok(1);
            }
            let n: usize = rest.get(1).and_then(|s| s.parse().ok()).unwrap_or(100000);
            let recs = b.read_day(&d);
            for r in &recs[recs.len().saturating_sub(n)..] {
                println!("{}", r.fmt());
            }
        }
        "days" => {
            for d in b.days() {
                let s = if b.sum_dir().join(format!("{d}.md")).is_file() { "summary" } else { "-" };
                println!("{d}  {:>4} records  {s}", b.read_day(&d).len());
            }
        }
        "sums" => {
            let n: usize = rest.first().and_then(|s| s.parse().ok()).unwrap_or(1);
            let mut files: Vec<PathBuf> = std::fs::read_dir(b.sum_dir())?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect();
            files.sort();
            for f in &files[files.len().saturating_sub(n)..] {
                print!("{}", std::fs::read_to_string(f).unwrap_or_default());
            }
        }
        "find" => {
            let t = join(rest, 0).to_lowercase();
            for d in b.days() {
                for r in b.read_day(&d) {
                    if r.text.to_lowercase().contains(&t) {
                        println!("{}", r.fmt());
                    }
                }
            }
        }
        "hi" | "wk" | "done" | "bye" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if (cmd == "wk" || cmd == "done") && stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let kind = match cmd {
                "hi" => "HI",
                "wk" => "WK",
                "done" => "DN",
                _ => "BY",
            };
            let (mut reference, mut skip) = ("-".to_string(), 1);
            if kind == "DN" && rest.len() > 2 {
                if let Some(id) = full_id(&rest[1], &today) {
                    reference = id;
                    skip = 2;
                }
            }
            let text = join(rest, skip);
            style_hint(b, &code, &text);
            println!("posted {}", b.add(&code, kind, &reference, &text)?);
            if kind == "HI" {
                summaries_for(ctx, b, roster, &code)?;
            }
            if kind == "DN" && reference != "-" {
                println!("Also: {c} usage {} {reference} (if not posted yet)", name_of(ctx, roster, &code));
            }
        }
        "assign" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let tid = full_id(arg(rest, 1), &today);
            let w = bot_code(ctx, roster, arg(rest, 2));
            let cat = arg(rest, 3).to_ascii_lowercase();
            let text = join(rest, 4).trim().to_string();
            let (Some(tid), Some(w)) = (tid, w) else {
                println!("usage: assign <head> <task id> <worker> <category> \"<goal; files; done when>\"");
                return Ok(1);
            };
            if text.is_empty() {
                println!("usage: assign <head> <task id> <worker> <category> \"<goal; files; done when>\"");
                return Ok(1);
            }
            let categories = ctx.settings.work_categories();
            if !categories.contains(&cat) {
                println!("category must be one of: {}", categories.join(", "));
                return Ok(1);
            }
            let wname = name_of(ctx, roster, &w);
            let id = b.add(&code, "N", &tid, &format!("assign @{wname} [{cat}]: {text}"))?;
            println!("assigned {id} to {wname}. After the last one: {c} ready {} {tid}", name_of(ctx, roster, &code));
        }
        "plan" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let tid = full_id(arg(rest, 1), &today);
            let text = join(rest, 2).trim().to_string();
            let Some(tid) = tid.filter(|_| !text.is_empty()) else {
                println!("usage: plan <head> <task id> \"<split summary; notes\\...>\"");
                return Ok(1);
            };
            println!("posted {}", b.add(&code, "N", &tid, &format!("plan: {text}"))?);
        }
        "ready" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let Some(tid) = full_id(arg(rest, 1), &today) else {
                println!("usage: ready <head> <task id>");
                return Ok(1);
            };
            let recs = b.recent();
            let re = regex_lite(r"(?i)^assign @([\w-]+)");
            let mut assigned: Vec<String> = vec![];
            for r in recs.iter().filter(|r| r.kind == "N" && r.reference == tid) {
                if let Some(m) = re.captures(&r.text) {
                    let w = m[1].to_string();
                    if !assigned.contains(&w) {
                        assigned.push(w);
                    }
                }
            }
            if assigned.is_empty() {
                println!("no assign records for {tid} yet: {c} assign first");
                return Ok(1);
            }
            let mut skip: Vec<String> = vec![];
            if let Some(task) = recs.iter().find(|r| r.id == tid) {
                if let Some(m) = regex_lite(r"\bworkers=([\w,-]+)").captures(&task.text) {
                    let offered: Vec<String> = m[1].split(',').filter(|s| !s.is_empty()).map(String::from).collect();
                    let extra: Vec<&String> = assigned.iter().filter(|a| !offered.contains(a)).collect();
                    if !extra.is_empty() {
                        println!("not ready: {} not in workers={}. Assign only those.", extra.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "), offered.join(","));
                        return Ok(1);
                    }
                    skip = offered.into_iter().filter(|o| !assigned.contains(o)).collect();
                }
            }
            println!("posted {}", b.add(&code, "N", &tid, &format!("ready: assigned {}", assigned.join(", ")))?);
            if !skip.is_empty() {
                println!("not started (no assign): {}", skip.join(", "));
            }
            // The app starts the workers (its poller checks every ~1.5 s). If it is closed (or the head was moved
            // out of it), nobody would: after a short wait, start them here in their own terminal windows.
            if dispatch::pending(&ctx.paths, &b.name).is_some_and(|p| p.id == tid) {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(6);
                while std::time::Instant::now() < until && dispatch::pending(&ctx.paths, &b.name).is_some() {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
                if dispatch::pending(&ctx.paths, &b.name).is_some() {
                    println!("The app did not pick this up (closed?): starting the workers here.");
                    advance_cmd(ctx, b)?;
                }
            }
            println!("Workers start now. {c} wait {} to follow them; review their done records, then usage + done {tid} + bye.", name_of(ctx, roster, &code));
        }
        "rate" => {
            let id = full_id(arg(rest, 0), &today);
            let n: Option<u32> = rest.get(1).and_then(|s| s.parse().ok()).filter(|n| (1..=10).contains(n));
            let (Some(id), Some(n)) = (id, n) else {
                println!("usage: rate <assign or task id> <1-10> [\"comment\"]");
                return Ok(1);
            };
            let cm = join(rest, 2).trim().to_string();
            let text = if cm.is_empty() { format!("rating {n}/10") } else { format!("rating {n}/10: {cm}") };
            println!("posted {}", b.add(HUMAN, "N", &id, &text)?);
        }
        "h" => println!("posted {}", b.add(HUMAN, "H", "-", &join(rest, 0))?),
        "say" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let kind = match arg(rest, 1).to_ascii_lowercase().as_str() {
                "note" => "N",
                "q" => "Q",
                "a" => "A",
                _ => {
                    println!("type must be note|q|a");
                    return Ok(1);
                }
            };
            let (mut reference, mut skip) = ("-".to_string(), 2);
            if rest.len() > 3 {
                if let Some(id) = full_id(&rest[2], &today) {
                    reference = id;
                    skip = 3;
                }
            }
            if kind == "A" && reference == "-" {
                println!("an answer needs the question id");
                return Ok(1);
            }
            let text = join(rest, skip);
            style_hint(b, &code, &text);
            println!("posted {}", b.add(&code, kind, &reference, &text)?);
        }
        "runreq" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let (dir, command, why) = (arg(rest, 1).trim(), arg(rest, 2).trim(), arg(rest, 3).trim());
            if dir.is_empty() || command.is_empty() || why.is_empty() {
                println!("usage: runreq <bot> \"<dir>\" \"<command>\" \"<why>\"");
                return Ok(1);
            }
            if !Path::new(dir).exists() {
                println!("no such folder: {dir}");
                return Ok(1);
            }
            let id = b.add(&code, "RQ", "-", &format!("dir: {dir} || cmd: {command} || why: {why}"))?;
            println!("run request {id} posted. {} runs or declines it in the app; {c} wait {} wakes on the reply.", ctx.settings.human_name(), name_of(ctx, roster, &code));
        }
        "usage" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            let dry = rest.iter().any(|x| x == "-n");
            let tid = rest.iter().skip(1).filter(|x| *x != "-n").filter_map(|x| full_id(x, &today)).next_back();
            let recs = b.recent();
            let from = tid.as_ref().and_then(|t| recs.iter().find(|r| r.id == *t)).or_else(|| b.read_day(&today).into_iter().rev().find(|r| r.bot == code && r.kind == "HI").and_then(|h| recs.iter().find(|r| r.id == h.id)));
            let since = from.and_then(|r| r.when());
            let name = name_of(ctx, roster, &code);
            let cwd = std::env::current_dir().unwrap_or_default();
            let u = match usage::read(&name, since, None, &Path::new(&ctx.settings.boards_dir).join("_usage"), &cwd) {
                Ok(u) => u,
                Err(e) => {
                    println!("usage failed: {e}");
                    return Ok(1);
                }
            };
            let t = tid.clone().unwrap_or_else(|| "-".into());
            let line = u.line();
            let text = if let Some(rest) = line.strip_prefix("usage LOW:") {
                format!("usage LOW: task={t}{rest}")
            } else {
                format!("usage: task={t}{}", line.trim_start_matches("usage:"))
            };
            if dry {
                println!("{text}");
                return Ok(0);
            }
            println!("posted {}", b.add(&code, "N", &t, &text)?);
            if u.low() {
                println!("LOW: under 10% left. The app flags it; others should expect you may stop answering. If you must stop: {c} out");
            }
        }
        "vote" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if stop_if_paused(b, roster, &code)? {
                return Ok(2);
            }
            let q = arg(rest, 1);
            let opts: String = arg(rest, 2).chars().filter(|ch| !ch.is_whitespace()).collect();
            let pros = arg(rest, 3).trim();
            let min: i64 = rest.get(4).and_then(|s| s.parse().ok()).unwrap_or(10);
            if q.is_empty() || !opts.contains(',') {
                println!("usage: vote <bot> \"question\" a,b[,c] \"pros/cons of each option\" [minutes]");
                return Ok(1);
            }
            if pros.is_empty() {
                println!("pros/cons required: you will not vote, so give the others \"a: + ... - ...; b: + ... - ...\" (or a notes\\ path).");
                return Ok(1);
            }
            let due = (board::now() + chrono::Duration::minutes(min)).format("%Y%m%d%H%M");
            let id = b.add(&code, "VP", "-", &format!("{q} opts:{opts} due:{due}"))?;
            b.add(&code, "N", &id, &format!("pros/cons: {pros}"))?;
            let others: Vec<String> = roster.voters().into_iter().filter(|v| *v != code).map(|v| roster.name(&v)).collect();
            println!("vote opened {id} (due in {min} min). {} decide it; you don't vote. Now: {c} wait {}", if others.is_empty() { "The human".into() } else { others.join(" and ") }, name_of(ctx, roster, &code));
            let recs = b.recent();
            let view = View::new(&recs, roster, board::now());
            if let Some(vp) = recs.iter().find(|r| r.id == id) {
                let s = view.vote_state(vp);
                if s.status.paused() {
                    ensure_pause_record(b, roster)?;
                    println!("PAUSED at once: {}. Tell the human.", s.why);
                    return Ok(2);
                }
            }
        }
        "cast" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            if !roster.voters().contains(&code) {
                println!("only agents on this board vote");
                return Ok(1);
            }
            let id = full_id(arg(rest, 1), &today).unwrap_or_default();
            let opt = join(rest, 2).trim().to_string();
            let recs = b.recent();
            let Some(vp) = recs.iter().find(|r| r.kind == "VP" && r.id == id) else {
                println!("no vote {id} in the last {} days", board::LOOKBACK_DAYS);
                return Ok(1);
            };
            let view = View::new(&recs, roster, board::now());
            let s = view.vote_state(vp);
            if !s.eligible.contains(&code) {
                println!("you opened vote {id}: you don't vote on it. Add pros/cons instead: {c} say {} note {id} \"...\"", name_of(ctx, roster, &code));
                return Ok(1);
            }
            if matches!(s.status.as_str(), "DECIDED" | "RESOLVED" | "TIE") {
                println!("vote {id} is already {}{}. Only the human changes it now.", s.status.as_str(), s.winner.map(|w| format!(": {w}")).unwrap_or_default());
                return Ok(1);
            }
            let Some(o) = s.opts.iter().find(|o| o.eq_ignore_ascii_case(&opt)) else {
                println!("option must be one of: {}", s.opts.join(", "));
                return Ok(1);
            };
            let n = b.add(&code, "VT", &id, o)?;
            let recs = b.recent();
            let view = View::new(&recs, roster, board::now());
            let vp = recs.iter().find(|r| r.id == id).unwrap();
            let s = view.vote_state(vp);
            println!(
                "voted {n}. Vote {id} is {}{}{}",
                s.status.as_str(),
                s.winner.as_ref().map(|w| format!(": {w}")).unwrap_or_default(),
                if s.why.is_empty() { String::new() } else { format!(" ({})", s.why) }
            );
            if s.status.paused() {
                ensure_pause_record(b, roster)?;
                println!("PAUSED: all bots stop. Tell the human.");
            }
        }
        "resolve" => {
            let id = full_id(arg(rest, 0), &today).unwrap_or_default();
            let opt = join(rest, 1).trim().to_string();
            let n = b.add(HUMAN, "RS", &id, &opt)?;
            println!("resolved {id} -> {opt} (record {n}). Bots may continue.");
        }
        "sum" => {
            let Some(code) = need_bot(ctx, roster, arg(rest, 0)) else { return Ok(1) };
            let d = arg(rest, 1);
            if !b.day_file(d).is_file() {
                println!("no log for that day");
                return Ok(1);
            }
            if summary::claim(b, roster, d, &code)? {
                println!("claimed summaries\\{d}.md; replace 'GIST: TODO' with the gist.");
            } else {
                println!("already exists (claimed by someone).");
            }
        }
        "dispatch" => return dispatch_cmd(ctx, b, rest),
        "advance" => return advance_cmd(ctx, b),
        "prompt" => return prompt_cmd(ctx, b, rest),
        _ => {
            println!("unknown command '{cmd}'. Try: {} help", acb_core::CLI_NAME);
            return Ok(1);
        }
    }
    Ok(0)
}

fn regex_lite(p: &str) -> regex::Regex {
    regex::Regex::new(p).expect("valid regex")
}

fn style_hint(b: &Board, code: &str, text: &str) {
    if text.chars().count() > 300 && code != HUMAN && code != BOARD {
        eprintln!("style: {} chars (aim <= 300). Next time put long text in {} and post a pointer.", text.chars().count(), b.notes_dir().join("MMDD-topic.md").display());
    }
}

fn wait(ctx: &Ctx, b: &Board, roster: &Roster, code: &str, secs: u64) -> Result<i32> {
    let start = std::time::Instant::now();
    let recs = b.recent();
    let seen: std::collections::HashSet<String> = recs.iter().map(|r| r.id.clone()).collect();
    let view = View::new(&recs, roster, board::now());
    let mine: Vec<String> = view.votes().into_iter().filter(|v| v.by == code && v.status.as_str() == "OPEN").map(|v| v.id).collect();
    let name = name_of(ctx, roster, code);
    loop {
        b.touch_heartbeat(&name);
        if let Some(p) = ensure_pause_record(b, roster)? {
            println!("PAUSED: vote {} {} ({}). Stop and tell the human.", p.id, p.status.as_str(), p.why);
            return Ok(2);
        }
        let recs = b.recent();
        let view = View::new(&recs, roster, board::now());
        let t = view.todo(code, &ctx.cmd);
        if !t.is_empty() {
            println!("ACT NOW:");
            t.iter().for_each(|l| println!("  {l}"));
            return Ok(0);
        }
        let h: Vec<_> = recs.iter().filter(|r| !seen.contains(&r.id) && view.wakes(r, code)).collect();
        if !h.is_empty() {
            println!("HUMAN POSTED:");
            h.iter().for_each(|r| println!("  {}", r.fmt()));
            return Ok(0);
        }
        let fin: Vec<_> = view.votes().into_iter().filter(|v| mine.contains(&v.id) && v.status.as_str() != "OPEN").collect();
        if !fin.is_empty() {
            println!("YOUR VOTE FINISHED:");
            fin.iter().for_each(|v| println!("  {}", view.vote_line(v)));
            return Ok(0);
        }
        if start.elapsed().as_secs() >= secs {
            println!("waited {secs}s: nothing for you.");
            for v in view.votes().iter().filter(|v| mine.contains(&v.id)) {
                println!("  {}", view.vote_line(v));
            }
            return Ok(0);
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

fn nopaid(ctx: &Ctx, which: &str) -> i32 {
    let ids: Vec<String> = if which.eq_ignore_ascii_case("all") {
        let r = ctx.settings.roster();
        r.members.iter().map(|m| m.name.clone()).collect()
    } else {
        vec![if which.eq_ignore_ascii_case("agy") { "antigravity".into() } else { which.to_ascii_lowercase() }]
    };
    let mut stop = false;
    for id in ids {
        match ctx.adapters.iter().find(|a| a.id == id) {
            Some(a) => {
                let c = cost::check(a);
                stop |= c.paid;
                println!("{}", cost::nopaid_line(&c));
            }
            None => {
                println!("unknown agent '{id}'");
                return 2;
            }
        }
    }
    if stop { 1 } else { 0 }
}

fn detect_cmd(ctx: &Ctx, rest: &[String]) -> Result<i32> {
    let json = rest.iter().any(|x| x == "--json");
    let opts = detect::Options { versions: !rest.iter().any(|x| x == "--fast"), server_models: true };
    let found = detect::detect_all(&ctx.adapters, &ctx.settings, &opts);
    if json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(0);
    }
    let mut last_kind = None;
    for f in &found {
        if last_kind.as_ref() != Some(&f.kind) {
            println!(
                "\n{}",
                match f.kind {
                    Kind::Cli => "CODING AGENTS (work on boards in a terminal)",
                    Kind::Server => "LOCAL MODEL SERVERS (chat; or drive Claude Code / Codex / opencode with a local model)",
                    Kind::Api => "CLOUD APIS (chat; billed per token)",
                }
            );
            last_kind = Some(f.kind.clone());
        }
        let mark = match f.state {
            detect::State::Ready => "OK ",
            detect::State::Stopped => "off",
            detect::State::Missing => " - ",
        };
        let ver = f.version.as_ref().map(|v| format!(" [{v}]")).unwrap_or_default();
        let unv = if !f.verified && f.state == detect::State::Ready { " (launch flags unverified)" } else { "" };
        println!("  {mark} {:<26} {}{ver}{unv}", f.name, f.detail);
        for m in f.models.iter().take(12) {
            let think = if m.efforts.is_empty() { String::new() } else { format!(" thinking: {}", m.efforts.join("/")) };
            let caps = if m.capabilities.is_empty() { String::new() } else { format!(" [{}]", m.capabilities.join(", ")) };
            println!("        - {}{caps}{think}", m.id);
        }
    }
    println!();
    Ok(0)
}

fn adapter<'a>(ctx: &'a Ctx, id: &str) -> Option<&'a Adapter> {
    let id = if id.eq_ignore_ascii_case("agy") { "antigravity" } else { id };
    ctx.adapters.iter().find(|a| a.id.eq_ignore_ascii_case(id) || (!a.code.is_empty() && a.code.eq_ignore_ascii_case(id)))
}

fn models_cmd(ctx: &Ctx, rest: &[String]) -> Result<i32> {
    let Some(a) = rest.first().and_then(|id| adapter(ctx, id)) else {
        println!("usage: {} models <agent or server id> [--run]   (--run lets it ask the tool itself)", acb_core::CLI_NAME);
        return Ok(1);
    };
    let exe = detect::find_exe(a);
    let list = models::list_cached(a, &ctx.paths.config, &ctx.settings, &ctx.adapters, exe.as_deref(), rest.iter().any(|x| x == "--run"))?;
    if list.is_empty() {
        println!("{}: no model list{}", a.name, if a.models.free_text_hint.is_empty() { String::new() } else { format!(" (type one: {})", a.models.free_text_hint) });
    }
    for m in list {
        println!("{:<32} {:<28} thinking: {}{}", m.id, m.label, if m.efforts.is_empty() { "-".into() } else { m.efforts.join("/") }, if m.capabilities.is_empty() { String::new() } else { format!("  [{}]", m.capabilities.join(", ")) });
    }
    Ok(0)
}

fn doctor(ctx: &Ctx) -> i32 {
    let mut bad = 0;
    let ok = |b: bool| if b { "OK  " } else { "FIX " };
    println!("{} {}", acb_core::APP_NAME, env!("CARGO_PKG_VERSION"));
    println!("{}settings: {}", ok(ctx.paths.settings_file().exists()), ctx.paths.settings_file().display());
    if !ctx.paths.settings_file().exists() {
        println!("      run: {} setup   (or open the app: its setup wizard does the same)", acb_core::CLI_NAME);
        bad += 1;
    }
    let bd = Path::new(&ctx.settings.boards_dir);
    println!("{}boards folder: {}", ok(bd.is_dir()), bd.display());
    if !bd.is_dir() {
        bad += 1;
    }
    let found = detect::detect_all(&ctx.adapters, &ctx.settings, &detect::Options { versions: false, server_models: false });
    let agents: Vec<_> = found.iter().filter(|f| f.kind == Kind::Cli && f.state == detect::State::Ready).collect();
    let servers: Vec<_> = found.iter().filter(|f| f.kind == Kind::Server && f.state == detect::State::Ready).collect();
    println!("{}coding agents found: {}", ok(!agents.is_empty()), agents.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", "));
    println!("    local model servers running: {}", if servers.is_empty() { "none".into() } else { servers.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ") });
    if agents.is_empty() && servers.is_empty() {
        println!("      nothing to run models with yet: install one coding agent (Claude Code, Codex, Gemini CLI, opencode...) or Ollama / LM Studio.");
        bad += 1;
    }
    for s in ctx.settings.agents.iter().filter(|s| s.enabled) {
        let Some(a) = ctx.adapters.iter().find(|a| a.id == s.adapter) else {
            println!("FIX team member '{}' has no adapter file", s.adapter);
            bad += 1;
            continue;
        };
        let present = agents.iter().any(|f| f.id == a.id);
        let c = cost::check(a);
        println!("{}{} ({}): {}{}", ok(present), a.name, s.code, if present { "found" } else { "NOT FOUND" }, if c.paid { format!("; may bill per token: {}", c.reasons.join("; ")) } else { format!("; {}", c.billing) });
        if !present {
            bad += 1;
        }
    }
    let n = ctx.settings.home().boards().len();
    println!("    boards: {n}");
    if bad == 0 {
        println!("All good. Next: open the app, or `{} demo` for a first test.", acb_core::CLI_NAME);
        0
    } else {
        1
    }
}

/// `acb setup [--boards <dir>] [--name <you>] [--agents a,b] [--subscription-only]`: writes settings without the app.
fn setup(ctx: &Ctx, rest: &[String]) -> Result<i32> {
    let mut s = ctx.settings.clone();
    let mut i = 0;
    let mut agents: Option<Vec<String>> = None;
    while i < rest.len() {
        match rest[i].as_str() {
            "--boards" => {
                s.boards_dir = arg(rest, i + 1).to_string();
                i += 1;
            }
            "--name" => {
                s.user_name = arg(rest, i + 1).to_string();
                i += 1;
            }
            "--agents" => {
                agents = Some(arg(rest, i + 1).split(',').map(|x| x.trim().to_ascii_lowercase()).filter(|x| !x.is_empty()).collect());
                i += 1;
            }
            "--subscription-only" => {
                s.paid_policy = acb_core::settings::PaidPolicy::Block;
                if !s.rules.iter().any(|r| r == "no-paid") {
                    s.rules.push("no-paid".into());
                }
            }
            x => println!("ignored: {x}"),
        }
        i += 1;
    }
    let found = detect::detect_all(&ctx.adapters, &s, &detect::Options::default());
    let pick: Vec<String> = agents.unwrap_or_else(|| found.iter().filter(|f| f.kind == Kind::Cli && f.state == detect::State::Ready && ctx.adapters.iter().any(|a| a.id == f.id && a.uses_server.is_empty())).map(|f| f.id.clone()).collect());
    for id in pick {
        let Some(a) = adapter(ctx, &id) else {
            println!("unknown agent '{id}' (see {} detect)", acb_core::CLI_NAME);
            continue;
        };
        if !s.agents.iter().any(|x| x.adapter == a.id) {
            s.agents.push(AgentSlot { adapter: a.id.clone(), code: a.code.clone(), enabled: true, ..Default::default() });
        }
    }
    std::fs::create_dir_all(&s.boards_dir)?;
    library::ensure_protocol(Path::new(&s.boards_dir));
    library::seed(&ctx.paths)?;
    s.save(&ctx.paths)?;
    println!("saved {}", ctx.paths.settings_file().display());
    println!("boards folder: {}", s.boards_dir);
    println!("team: {}", s.agents.iter().filter(|a| a.enabled).map(|a| format!("{} ({})", a.adapter, a.code)).collect::<Vec<_>>().join(", "));
    Ok(0)
}

fn skills_cmd(ctx: &Ctx, rest: &[String]) -> Result<i32> {
    library::seed(&ctx.paths)?;
    match arg(rest, 0) {
        "" | "list" => {
            for s in library::skills(&ctx.paths, &ctx.adapters) {
                println!("{:<22} ~{:>5} tokens  installed: {:<24} {}", s.name, s.tokens, if s.installed.is_empty() { "-".into() } else { s.installed.join(",") }, s.description);
            }
            println!("library: {}", ctx.paths.skills_dir().display());
        }
        "install" | "uninstall" => {
            let (name, who) = (arg(rest, 1), arg(rest, 2));
            let Some(a) = adapter(ctx, who) else {
                println!("usage: {} skills {} <skill> <agent>", acb_core::CLI_NAME, arg(rest, 0));
                return Ok(1);
            };
            if arg(rest, 0) == "install" {
                println!("installed: {}", library::install(&ctx.paths, name, a)?.display());
            } else {
                library::uninstall(name, a)?;
                println!("removed {name} from {}", a.name);
            }
        }
        "import" => println!("imported as '{}'", library::import_skill(&ctx.paths, Path::new(arg(rest, 1)))?),
        x => {
            println!("unknown: skills {x}. Use: list | install <skill> <agent> | uninstall <skill> <agent> | import <folder>");
            return Ok(1);
        }
    }
    Ok(0)
}

fn exes(ctx: &Ctx) -> std::collections::BTreeMap<String, String> {
    ctx.adapters
        .iter()
        .filter(|a| a.kind == Kind::Cli)
        .filter_map(|a| {
            let o = ctx.settings.slot(&a.id).map(|s| s.exe.clone()).filter(|e| !e.is_empty());
            o.or_else(|| detect::find_exe(a)).map(|e| (a.id.clone(), e))
        })
        .collect()
}

fn parse_request(b: &Board, rest: &[String]) -> Result<dispatch::Request> {
    let mut r = dispatch::Request { board: b.name.clone(), ..Default::default() };
    let mut words = vec![];
    let mut i = 0;
    while i < rest.len() {
        let flag = rest[i].as_str();
        if flag == "--" {
            words.extend_from_slice(&rest[i + 1..]);
            break;
        }
        if !flag.starts_with('-') || flag == "-" {
            words.push(flag.to_owned());
            i += 1;
            continue;
        }
        let hint = "Use 'acb prompt' to preview without launching agents. Use -- before literal task text.";
        let value = arg(rest, i + 1);
        match flag {
            "--agents" | "-a" | "--head" | "--template" | "-t" | "--skills" | "--note"
                if value.trim().is_empty() || value.starts_with('-') =>
            {
                anyhow::bail!("Missing value for {flag}. {hint}")
            }
            "--agents" | "-a" => {
                r.picks = value
                    .split(',')
                    .filter(|x| !x.is_empty())
                    .map(|x| {
                        let mut p = x.split(':');
                        dispatch::Pick {
                            adapter: p.next().unwrap_or("").to_ascii_lowercase(),
                            model: p.next().unwrap_or("").into(),
                            effort: p.next().unwrap_or("").into(),
                            permission: p.next().unwrap_or("").into(),
                        }
                    })
                    .collect();
            }
            "--head" => r.head = value.to_ascii_lowercase(),
            "--template" | "-t" => r.template = value.into(),
            "--skills" => r.skills = value.split(',').map(String::from).collect(),
            "--note" => r.notes.push(value.into()),
            _ => anyhow::bail!("Unknown option '{}'. {hint}", flag.split('=').next().unwrap_or_default()),
        }
        i += 2;
    }
    r.task = words.join(" ");
    Ok(r)
}

/// `acb dispatch "task" --agents claude,codex:gpt-5:high [--head claude] [--template team]`
fn dispatch_cmd(ctx: &Ctx, b: &Board, rest: &[String]) -> Result<i32> {
    let req = parse_request(b, rest)?;
    if req.picks.is_empty() && req.head.is_empty() {
        println!("usage: {} dispatch \"<task>\" --agents a[:model[:effort[:permission]]],b [--head a] [--template team|solo|review|research] [--skills x,y] [--note <file>]", acb_core::CLI_NAME);
        return Ok(1);
    }
    let exes = exes(ctx);
    // Everyone dispatched joins the team (the board tool only knows agents on it).
    let mut settings = ctx.settings.clone();
    let mut added = false;
    for p in req.picks.iter().map(|p| p.adapter.clone()).chain(std::iter::once(req.head.clone()).filter(|h| !h.is_empty())) {
        if settings.slot(&p).is_none() {
            if let Some(a) = adapter(ctx, &p) {
                settings.agents.push(AgentSlot { adapter: a.id.clone(), code: a.code.clone(), enabled: true, ..Default::default() });
                added = true;
            }
        }
    }
    if added {
        settings.save(&ctx.paths)?;
    }
    let dctx = dispatch::Ctx { paths: &ctx.paths, settings: &settings, adapters: &ctx.adapters, exes: &exes };
    for p in req.picks.iter().map(|p| p.adapter.clone()).chain(std::iter::once(req.head.clone()).filter(|h| !h.is_empty())) {
        if let Some(a) = dctx.adapter(&p) {
            let c = cost::check(a);
            if c.paid && settings.paid_policy != acb_core::settings::PaidPolicy::Allow {
                println!("{}", cost::nopaid_line(&c));
                println!("not dispatched (paid usage guard; change it in Settings if you mean to pay).");
                return Ok(1);
            }
        }
    }
    let (id, launches) = dispatch::dispatch(&dctx, b, &req)?;
    println!("posted {id}");
    for l in launches {
        match l.how.as_str() {
            "launch" | "planning" => match acb_core::terminal::open_external(l.cwd.as_deref().unwrap_or(Path::new(".")), &l.program, &l.args, &l.env, &l.title) {
                Ok(d) => println!("  {:<12} {}: {d}", l.agent, l.how),
                Err(e) => println!("  {:<12} failed: {e}", l.agent),
            },
            _ => println!("  {:<12} {}: {}", l.agent, l.how, l.detail),
        }
    }
    if !req.head.is_empty() {
        println!("The workers start when the head posts ready. Keep the app open (it starts them), or run `{} advance` later.", acb_core::CLI_NAME);
    }
    Ok(0)
}

/// `acb advance`: starts the workers of a team plan once its head posted ready (the app does this by itself).
fn advance_cmd(ctx: &Ctx, b: &Board) -> Result<i32> {
    let exes = exes(ctx);
    let dctx = dispatch::Ctx { paths: &ctx.paths, settings: &ctx.settings, adapters: &ctx.adapters, exes: &exes };
    let Some(p) = dispatch::advance(&dctx, b) else {
        println!("no team plan waiting on {}", b.name);
        return Ok(0);
    };
    println!("{}", p.status);
    for l in &p.launches {
        match l.how.as_str() {
            "launch" => match acb_core::terminal::open_external(l.cwd.as_deref().unwrap_or(Path::new(".")), &l.program, &l.args, &l.env, &l.title) {
                Ok(d) => println!("  {:<12} started: {d}", l.agent),
                Err(e) => println!("  {:<12} failed: {e}", l.agent),
            },
            _ => println!("  {:<12} {}: {}", l.agent, l.how, l.detail),
        }
    }
    Ok(0)
}

/// `acb prompt "task" --agents claude [--template x]`: shows the prompt each agent would get.
fn prompt_cmd(ctx: &Ctx, b: &Board, rest: &[String]) -> Result<i32> {
    let mut req = parse_request(b, rest)?;
    if req.picks.is_empty() && req.head.is_empty() {
        req.picks = ctx.settings.agents.iter().filter(|a| a.enabled).map(|a| dispatch::Pick { adapter: a.adapter.clone(), ..Default::default() }).collect();
    }
    if req.task.is_empty() {
        req.task = "<your task>".into();
    }
    let exes = exes(ctx);
    let dctx = dispatch::Ctx { paths: &ctx.paths, settings: &ctx.settings, adapters: &ctx.adapters, exes: &exes };
    for (agent, text) in dispatch::preview(&dctx, b, &req) {
        println!("===== {agent} (~{} tokens) =====\n{text}\n", templates::estimate_tokens(&text));
    }
    Ok(0)
}

fn help(ctx: &Ctx) {
    let c = &ctx.cmd;
    println!(
        r#"{c} <cmd>     ids: 3 (today) or 1214.3 (MMDD.N). The board is found from the current folder (or a board's own tool).
 FOR AGENTS (same as the original bb.cmd)
 start                          START HERE: status + today's last 20 records
 boards | new "<project root>" [BoardName] <bot>     list boards / create one for a project
 status                         roster, open questions, votes, summaries needed, pause
 read [N]                       today's last N records (default 40)
 day <yyyy-MM-dd|MMDD> [N]      a past day's log | days: list days | sums [N]: last N summaries
 find <text>                    search every log
 hi   <bot> "who; task; paths"  announce (also claims any missing past-day summary)
 wk   <bot> "now doing..."      | done <bot> [id] "what + files" | bye <bot> "handoff"
 say  <bot> note|q|a [id] "text"
 vote <bot> "question" a,b,c "pros/cons of each option" [minutes, default 10]
 cast <bot> <vote id> <option>  | todo <bot>: votes you owe + questions and tasks for you
 wait <bot> [seconds=120]       returns AT ONCE when something needs you. Use instead of sleeping.
 out  <bot> "why; back when"    out of tokens/usage: others stop waiting for you
 runreq <bot> "<dir>" "<command>" "<why>"   ask the human to run a command
 plan|ready <head> <task id> ["..."] | assign <head> <task id> <worker> <category> "goal; files; done when"
 record [agent|category] [--json]   track record | usage <bot> [task id] [-n]  token use
 nopaid [agent|all]             would this agent bill per token? OK / STOP
 human: h "msg" | resolve <vote id> <option> | rate <id> <1-10> ["comment"]
 FOR PEOPLE
 setup [--boards <dir>] [--name <you>] [--agents a,b] [--subscription-only]
 detect [--fast] [--json]       find coding agents, local model servers and API keys
 models <agent|server> [--run]  models and thinking levels
 doctor                         check everything, say how to fix what is missing
 dispatch "<task>" --agents a[:model[:effort[:permission]]],b [--head a] [--template t] [--skills x,y] [--note file]
 advance                        start a team plan's workers once its head posted ready
 prompt "<task>" --agents a [--template t]    show the prompt each agent would get
 skills [list|install <skill> <agent>|uninstall <skill> <agent>|import <folder>] | templates"#
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_unknown_dispatch_options_before_launch() {
        let b = Board::open(Path::new("."));
        let parse = |s: &str| parse_request(&b, &s.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
        for input in ["test --agents demo --preview", "--preview test", "-a demo --note --preview", "--head", "--typo=value"] {
            let err = parse(input).unwrap_err().to_string();
            assert!(err.contains("acb prompt") && err.contains("--"));
        }
        let req = parse("test -a demo -- --preview --head").unwrap();
        assert_eq!(req.task, "test --preview --head");
        assert_eq!(req.picks[0].adapter, "demo");
        assert!(req.head.is_empty());
    }
}
