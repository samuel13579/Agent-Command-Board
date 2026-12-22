//! "Plan a task": one question-and-answer turn with an agent CLI run headless on the user's subscription
//! (`claude -p`, `gemini -p`, `codex exec` ...). The whole conversation goes in on standard input, so long,
//! multi-line text never has to survive command-line quoting; the answer comes back as plain text.

use crate::boards::Res;
use crate::state::AppState;
use acb_core::adapters::{launch_spec, Kind};
use acb_core::cost;
use acb_core::settings::PaidPolicy;
use acb_core::templates::estimate_tokens;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tauri::State;

#[derive(Deserialize, Debug)]
pub struct PlanAsk {
    /// CLI adapter id (claude-code, codex, gemini-cli, antigravity ...).
    pub agent: String,
    /// Whole conversation, already laid out by the page (instructions + turns).
    pub text: String,
    /// Folder the agent runs in (the board's project) so it may look at the code; empty = a temp folder.
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub confirm_paid: bool,
}

#[derive(Serialize)]
pub struct PlanReply {
    pub text: String,
    pub seconds: f64,
    pub tokens_in: usize,
    pub tokens_out: usize,
}

const ASK: &str = "Read the conversation and instructions given on standard input and reply as asked there.";
const LIMIT: Duration = Duration::from_secs(600);

#[tauri::command]
pub async fn plan_ask(st: State<'_, AppState>, req: PlanAsk) -> Res<PlanReply> {
    let adapters = st.adapters();
    let a = adapters.iter().find(|a| a.id == req.agent && a.kind == Kind::Cli).ok_or("pick an agent")?.clone();
    if a.launch.headless.is_empty() {
        return Err(format!("{} has no one-shot (headless) mode", a.name));
    }
    let s = st.settings();
    let paid = cost::check(&a);
    if paid.paid {
        let why = paid.reasons.join(", ");
        match s.paid_policy {
            PaidPolicy::Block => return Err(format!("{} would bill per token ({why}), and Subscription-only is on in Settings", a.name)),
            PaidPolicy::Warn if !req.confirm_paid => return Err(format!("PAID:{} would bill per token ({why})", a.name)),
            _ => {}
        }
    }
    let exe = st.exes().get(&a.id).cloned().ok_or_else(|| format!("{} is not installed (or not found yet: Models > Detect)", a.name))?;
    let slot = s.agents.iter().find(|x| x.adapter == a.id);
    let model = slot.map(|x| x.model.as_str()).filter(|m| !m.is_empty());
    let effort = slot.map(|x| x.effort.as_str()).filter(|m| !m.is_empty());
    let spec = launch_spec(&a, &exe, ASK, model, effort, None, None, true);
    let cwd = if !req.cwd.trim().is_empty() && std::path::Path::new(&req.cwd).is_dir() { std::path::PathBuf::from(&req.cwd) } else { std::env::temp_dir() };
    let input = req.text;
    let tokens_in = estimate_tokens(&input);

    tauri::async_runtime::spawn_blocking(move || -> Res<PlanReply> {
        let t0 = Instant::now();
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args).envs(&spec.env).current_dir(&cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", spec.program))?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
        let mut out = child.stdout.take().ok_or("no stdout")?;
        let mut errp = child.stderr.take().ok_or("no stderr")?;
        let ro = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = out.read_to_string(&mut s);
            s
        });
        let re = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = errp.read_to_string(&mut s);
            s
        });
        let status = loop {
            if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
                break st;
            }
            if t0.elapsed() > LIMIT {
                let _ = child.kill();
                return Err("no answer after 10 minutes; stopped it".into());
            }
            std::thread::sleep(Duration::from_millis(150));
        };
        let text = ro.join().unwrap_or_default().trim().to_string();
        let errs = re.join().unwrap_or_default();
        if !status.success() && text.is_empty() {
            let tail: String = errs.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
            return Err(format!("{} stopped ({status}): {}", spec.program, if tail.trim().is_empty() { "no output" } else { tail.trim() }));
        }
        let tokens_out = estimate_tokens(&text);
        Ok(PlanReply { text, seconds: t0.elapsed().as_secs_f64(), tokens_in, tokens_out })
    })
    .await
    .map_err(|e| e.to_string())?
}
