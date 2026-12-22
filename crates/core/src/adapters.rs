//! Adapters: one TOML file per AI tool, describing how to find it, start it, pick its model and thinking level,
//! list its models, where its skills go and what would make it bill per token. Built-ins live in the repo's
//! `adapters/` folder (compiled in); a user's own files in `<config>/adapters/` add to or replace them by `id`.

use crate::settings::Paths;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Built-in adapter files, compiled into the binaries.
pub const BUILTIN: &[(&str, &str)] = &[
    ("claude-code.toml", include_str!("../../../adapters/claude-code.toml")),
    ("codex.toml", include_str!("../../../adapters/codex.toml")),
    ("antigravity.toml", include_str!("../../../adapters/antigravity.toml")),
    ("gemini-cli.toml", include_str!("../../../adapters/gemini-cli.toml")),
    ("opencode.toml", include_str!("../../../adapters/opencode.toml")),
    ("aider.toml", include_str!("../../../adapters/aider.toml")),
    ("copilot-cli.toml", include_str!("../../../adapters/copilot-cli.toml")),
    ("cursor-agent.toml", include_str!("../../../adapters/cursor-agent.toml")),
    ("qwen-code.toml", include_str!("../../../adapters/qwen-code.toml")),
    ("goose.toml", include_str!("../../../adapters/goose.toml")),
    ("amp.toml", include_str!("../../../adapters/amp.toml")),
    ("crush.toml", include_str!("../../../adapters/crush.toml")),
    ("kiro-cli.toml", include_str!("../../../adapters/kiro-cli.toml")),
    ("droid.toml", include_str!("../../../adapters/droid.toml")),
    ("claude-local.toml", include_str!("../../../adapters/claude-local.toml")),
    ("codex-oss.toml", include_str!("../../../adapters/codex-oss.toml")),
    ("ollama.toml", include_str!("../../../adapters/ollama.toml")),
    ("lm-studio.toml", include_str!("../../../adapters/lm-studio.toml")),
    ("llama-cpp.toml", include_str!("../../../adapters/llama-cpp.toml")),
    ("jan.toml", include_str!("../../../adapters/jan.toml")),
    ("vllm.toml", include_str!("../../../adapters/vllm.toml")),
    ("localai.toml", include_str!("../../../adapters/localai.toml")),
    ("gpt4all.toml", include_str!("../../../adapters/gpt4all.toml")),
    ("koboldcpp.toml", include_str!("../../../adapters/koboldcpp.toml")),
    ("text-generation-webui.toml", include_str!("../../../adapters/text-generation-webui.toml")),
    ("docker-model-runner.toml", include_str!("../../../adapters/docker-model-runner.toml")),
    ("litellm.toml", include_str!("../../../adapters/litellm.toml")),
    ("cloud-apis.toml", include_str!("../../../adapters/cloud-apis.toml")),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A coding agent you run in a terminal (Claude Code, Codex, ...). Can work on a board.
    Cli,
    /// A program serving models on this computer (Ollama, LM Studio, ...). Chat, or drive a CLI agent with it.
    Server,
    /// A cloud model API reached with a key. Chat only; billed per token.
    Api,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Cost {
    /// Covered by a monthly plan when you log in with it (may switch to per-token billing with an API key).
    Subscription,
    /// Billed per token.
    Api,
    /// Runs on your own computer.
    Local,
    /// Depends on how it is set up (e.g. a tool that can use any provider).
    Mixed,
    Free,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Detect {
    /// Command names to look for on PATH.
    #[serde(default)]
    pub commands: Vec<String>,
    /// Extra install locations (`~` = home; `%LOCALAPPDATA%`-style and `$VAR` are expanded).
    #[serde(default)]
    pub paths: Vec<String>,
    /// Arguments that print a version without starting anything (`--version`). Empty = don't run it at all.
    #[serde(default)]
    pub version_args: Vec<String>,
    /// For APIs: any of these environment variables set = available.
    #[serde(default)]
    pub env_any: Vec<String>,
}

/// A permission mode the tool offers (`--permission-mode plan`, `-s read-only`, ...).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PermissionMode {
    pub id: String,
    pub label: String,
    /// Added to the launch options.
    #[serde(default)]
    pub args: Vec<String>,
    /// `ask` (asks before acting), `plan` (plans first / read-only), `auto` (approves some actions itself) or
    /// `unsafe` (approves everything: shown only when Settings allow it).
    #[serde(default = "default_level")]
    pub level: String,
}
fn default_level() -> String {
    "ask".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Launch {
    /// Start in a terminal for you to watch: `{exe}`, `{options}` (model/effort flags), `{prompt}`.
    #[serde(default)]
    pub interactive: Vec<String>,
    /// Run once and exit, printing the answer.
    #[serde(default)]
    pub headless: Vec<String>,
    /// Model flag, e.g. `["--model", "{model}"]`.
    #[serde(default)]
    pub model: Vec<String>,
    /// Thinking level flag, e.g. `["--effort", "{effort}"]`.
    #[serde(default)]
    pub effort: Vec<String>,
    /// `arg` (prompt is a command-line argument) or `type` (start the tool, then type the prompt into it).
    #[serde(default = "default_prompt_mode")]
    pub prompt_mode: String,
    /// Extra environment variables (`{endpoint}`, `{model}` expanded).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Permission modes to offer (first = the tool's default).
    #[serde(default)]
    pub permissions: Vec<PermissionMode>,
    /// Extra regexes that mean "waiting for your approval" on this tool's screen (added to the common ones).
    #[serde(default)]
    pub approval_patterns: Vec<String>,
    /// Picks up the last conversation in the folder, e.g. `["{exe}", "--continue"]` (used when the app closes and
    /// moves running agents to their own terminal windows). Empty = start the tool again the same way.
    #[serde(default)]
    pub resume: Vec<String>,
}
fn default_prompt_mode() -> String {
    "arg".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Thinking levels this model accepts (empty = the adapter's `efforts`).
    #[serde(default)]
    pub efforts: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JsonFileSource {
    pub path: String,
    /// Key of the array in the file (e.g. `models`).
    #[serde(default)]
    pub list: String,
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Key of an array of thinking levels on each item; `field.sub` picks a key inside each element.
    #[serde(default)]
    pub efforts: String,
    /// Keep only items where this key equals `filter_value`.
    #[serde(default)]
    pub filter_key: String,
    #[serde(default)]
    pub filter_value: String,
    /// Sort by this numeric key.
    #[serde(default)]
    pub sort_key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Models {
    /// Fixed list (first = default).
    #[serde(default, rename = "static")]
    pub fixed: Vec<ModelEntry>,
    /// A command printing `id<TAB>label` lines. Only run on request (it may start the tool).
    #[serde(default)]
    pub command: Vec<String>,
    /// A JSON file the tool keeps (e.g. Codex's model cache).
    #[serde(default)]
    pub json_file: Option<JsonFileSource>,
    /// Thinking levels for every model, unless a model lists its own.
    #[serde(default)]
    pub efforts: Vec<String>,
    /// Group command-listed variants whose id ends in an effort suffix (`-low`, `-medium`, `-high`, `-xhigh`, ...)
    /// into one model entry with those levels as `efforts`.
    #[serde(default)]
    pub group_effort_suffix: bool,
    /// Free text naming a model, e.g. `provider/model` for tools that take any.
    #[serde(default)]
    pub free_text_hint: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Server {
    /// e.g. `http://127.0.0.1:11434`
    pub base_url: String,
    /// `ollama`, `openai` (OpenAI-compatible) or `kobold`.
    pub api: String,
    /// Path answering when the server runs (e.g. `/api/version`).
    pub probe: String,
    /// Path listing models.
    pub models_path: String,
    /// Path for chat (OpenAI-compatible `/v1/chat/completions` unless set).
    #[serde(default)]
    pub chat_path: String,
    /// The JSON key that must be in the probe answer to be sure it's this server (empty = any 200).
    #[serde(default)]
    pub probe_key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub env: Vec<String>,
    pub base_url: String,
    #[serde(default)]
    pub homepage: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Skills {
    /// The tool's own skills folder for the user (`~/.claude/skills`).
    #[serde(default)]
    pub dir: String,
    /// Inside a project (`.claude/skills`).
    #[serde(default)]
    pub project_dir: String,
    /// The project instruction file it reads (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`).
    #[serde(default)]
    pub instructions_file: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PaidFile {
    pub path: String,
    /// Regex; a match means per-token billing is set up.
    pub pattern: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Paid {
    /// Environment variables that switch the tool to per-token billing.
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub files: Vec<PaidFile>,
    /// A file that must exist and match for the subscription login (e.g. Codex `auth_mode: chatgpt`).
    #[serde(default)]
    pub login_file: Option<PaidFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Adapter {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Two-letter code used on boards (`cl`). CLI agents only.
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub homepage: String,
    /// How to install it (shown when it is missing).
    #[serde(default)]
    pub install: String,
    pub cost: Cost,
    /// Launch flags checked by the maintainers. Unverified ones are shown with a note to report problems.
    #[serde(default)]
    pub verified: bool,
    /// Another adapter this one copies everything from, changing only what it sets.
    #[serde(default)]
    pub extends: String,
    /// For adapters that drive a CLI with a local server: the server adapter id (`ollama`).
    #[serde(default)]
    pub uses_server: String,
    #[serde(default)]
    pub detect: Detect,
    #[serde(default)]
    pub launch: Launch,
    #[serde(default)]
    pub models: Models,
    #[serde(default)]
    pub server: Option<Server>,
    /// Cloud providers (one adapter file lists them all).
    #[serde(default)]
    pub providers: Vec<Provider>,
    #[serde(default)]
    pub skills: Skills,
    #[serde(default)]
    pub paid: Paid,
    /// Which token-usage reader fits (`claude`, `codex`), if any.
    #[serde(default)]
    pub usage_reader: String,
    /// Where this file came from (filled in when loaded).
    #[serde(skip_deserializing, default)]
    pub source: String,
}

impl Adapter {
    pub fn is_agent(&self) -> bool {
        self.kind == Kind::Cli
    }
}

/// Loads built-ins, then the user's folder (same id = replace). Resolves `extends`.
pub fn load_all(paths: &Paths) -> Vec<Adapter> {
    let mut list: Vec<Adapter> = vec![];
    let mut errors = vec![];
    for (file, txt) in BUILTIN {
        match parse(txt) {
            Ok(mut a) => {
                a.source = format!("built-in:{file}");
                list.push(a);
            }
            Err(e) => errors.push(format!("{file}: {e}")),
        }
    }
    if let Ok(rd) = std::fs::read_dir(paths.adapters_dir()) {
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
        files.sort();
        for f in files {
            match std::fs::read_to_string(&f).map_err(anyhow::Error::from).and_then(|t| parse(&t)) {
                Ok(mut a) => {
                    a.source = f.display().to_string();
                    list.retain(|x| x.id != a.id);
                    list.push(a);
                }
                Err(e) => errors.push(format!("{}: {e}", f.display())),
            }
        }
    }
    for e in errors {
        eprintln!("adapter skipped: {e}");
    }
    resolve_extends(list)
}

pub fn parse(txt: &str) -> Result<Adapter> {
    toml::from_str(txt).context("bad adapter file")
}

fn resolve_extends(list: Vec<Adapter>) -> Vec<Adapter> {
    let base = list.clone();
    list.into_iter()
        .map(|a| {
            if a.extends.is_empty() {
                return a;
            }
            let Some(p) = base.iter().find(|b| b.id == a.extends) else { return a };
            let mut m = p.clone();
            m.id = a.id.clone();
            m.name = a.name.clone();
            m.kind = a.kind.clone();
            m.cost = a.cost.clone();
            m.verified = a.verified;
            m.extends = a.extends.clone();
            m.uses_server = a.uses_server.clone();
            m.source = a.source.clone();
            if !a.code.is_empty() {
                m.code = a.code.clone();
            }
            if !a.description.is_empty() {
                m.description = a.description.clone();
            }
            if !a.install.is_empty() {
                m.install = a.install.clone();
            }
            if !a.launch.env.is_empty() {
                m.launch.env = a.launch.env.clone();
            }
            if !a.launch.interactive.is_empty() {
                m.launch.interactive = a.launch.interactive.clone();
            }
            if !a.launch.headless.is_empty() {
                m.launch.headless = a.launch.headless.clone();
            }
            if !a.launch.model.is_empty() {
                m.launch.model = a.launch.model.clone();
            }
            if !a.launch.effort.is_empty() {
                m.launch.effort = a.launch.effort.clone();
            }
            if !a.launch.permissions.is_empty() {
                m.launch.permissions = a.launch.permissions.clone();
            }
            if !a.launch.approval_patterns.is_empty() {
                m.launch.approval_patterns = a.launch.approval_patterns.clone();
            }
            if !a.models.fixed.is_empty() || a.models.json_file.is_some() || !a.models.command.is_empty() || a.models.group_effort_suffix || !a.models.free_text_hint.is_empty() {
                m.models = a.models.clone();
            }
            if !a.models.efforts.is_empty() {
                m.models.efforts = a.models.efforts.clone();
            }
            if !a.paid.env.is_empty() || !a.paid.files.is_empty() {
                m.paid = a.paid.clone();
            }
            m
        })
        .collect()
}

/// Expands `~`, `$VAR`, `${VAR}` and `%VAR%`.
pub fn expand(p: &str) -> String {
    let mut s = p.to_string();
    if let Some(rest) = s.strip_prefix("~") {
        if let Some(h) = dirs::home_dir() {
            s = format!("{}{}", h.display(), rest);
        }
    }
    let re = regex::Regex::new(r"%([A-Za-z_][A-Za-z0-9_]*)%|\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    re.replace_all(&s, |c: &regex::Captures| {
        let name = c.get(1).or(c.get(2)).or(c.get(3)).unwrap().as_str();
        std::env::var(name).unwrap_or_default()
    })
    .into_owned()
    .replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR)
}

pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// Text to type after start (prompt_mode = type).
    pub type_after_start: Option<String>,
}

/// The command line for an agent: `{exe}` from detection, model and effort flags in `{options}`.
#[allow(clippy::too_many_arguments)]
pub fn launch_spec(a: &Adapter, exe: &str, prompt: &str, model: Option<&str>, effort: Option<&str>, permission: Option<&str>, endpoint: Option<&str>, headless: bool) -> LaunchSpec {
    let tpl = if headless && !a.launch.headless.is_empty() { &a.launch.headless } else { &a.launch.interactive };
    let typed = a.launch.prompt_mode == "type" && !headless;
    let mut options: Vec<String> = vec![];
    if let Some(pm) = permission.filter(|p| !p.is_empty()).and_then(|p| a.launch.permissions.iter().find(|m| m.id == p)) {
        options.extend(pm.args.iter().cloned());
    }
    let mut model_id = model.filter(|m| !m.is_empty()).map(str::to_string);
    let mut effort_val = effort.filter(|e| !e.is_empty()).map(str::to_string);
    if a.models.group_effort_suffix {
        if let Some(m) = model_id.clone() {
            if effort_val.is_some() {
                if let Some((base, _)) = crate::models::split_effort_suffix(&m) {
                    model_id = Some(base.to_string());
                }
            }
            if let Some(ref e) = effort_val {
                if let Some(entry) = a.models.fixed.iter().find(|x| Some(x.id.as_str()) == model_id.as_deref()) {
                    if !entry.efforts.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                        effort_val = None;
                    }
                }
            }
        } else if a.models.efforts.is_empty() {
            effort_val = None;
        }
    }
    if let Some(e) = effort_val.as_deref() {
        options.extend(a.launch.effort.iter().map(|x| x.replace("{effort}", e)));
    }
    if let Some(m) = model_id.as_deref() {
        options.extend(a.launch.model.iter().map(|x| x.replace("{model}", m)));
    }
    let mut argv: Vec<String> = vec![];
    let mut placed = false;
    for part in tpl {
        match part.as_str() {
            "{exe}" => argv.push(exe.to_string()),
            "{options}" => {
                argv.extend(options.iter().cloned());
                placed = true;
            }
            p if p.contains("{prompt}") => {
                if !typed {
                    argv.push(p.replace("{prompt}", prompt));
                }
            }
            p => argv.push(p.to_string()),
        }
    }
    if argv.is_empty() {
        argv.push(exe.to_string());
    }
    if !placed && !options.is_empty() {
        let tail = argv.split_off(1);
        argv.extend(options);
        argv.extend(tail);
    }
    let program = argv.remove(0);
    let env = a
        .launch
        .env
        .iter()
        .map(|(k, v)| (k.clone(), v.replace("{endpoint}", endpoint.unwrap_or("")).replace("{model}", model_id.as_deref().unwrap_or(""))))
        .collect();
    LaunchSpec { program, args: argv, env, type_after_start: typed.then(|| prompt.to_string()) }
}

/// Writes an adapter file to the user's adapters folder (for "Add a tool" in the app).
pub fn save_user_adapter(paths: &Paths, a: &Adapter) -> Result<PathBuf> {
    std::fs::create_dir_all(paths.adapters_dir())?;
    let f = paths.adapters_dir().join(format!("{}.toml", sanitize(&a.id)));
    std::fs::write(&f, toml::to_string_pretty(a)?)?;
    Ok(f)
}

pub fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect()
}

pub fn path_exists(p: &str) -> bool {
    Path::new(&expand(p)).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_parses() {
        for (f, txt) in BUILTIN {
            let a = parse(txt).unwrap_or_else(|e| panic!("{f}: {e:#}"));
            assert!(!a.id.is_empty(), "{f}");
            if a.kind == Kind::Cli {
                assert_eq!(a.code.len(), 2, "{f}: code must be 2 letters");
            }
        }
    }

    #[test]
    fn codes_are_unique() {
        let mut seen = std::collections::HashMap::new();
        for (f, txt) in BUILTIN {
            let a = parse(txt).unwrap();
            if a.kind == Kind::Cli && a.extends.is_empty() {
                if let Some(prev) = seen.insert(a.code.clone(), f) {
                    panic!("code {} used by {prev} and {f}", a.code);
                }
            }
        }
    }

    #[test]
    fn claude_launch_matches_old_app() {
        let a = parse(BUILTIN[0].1).unwrap();
        let s = launch_spec(&a, "claude", "do it", Some("opus"), Some("high"), None, None, false);
        assert_eq!(s.program, "claude");
        assert_eq!(s.args, vec!["--effort", "high", "--model", "opus", "do it"]);
        let codex = parse(BUILTIN[1].1).unwrap();
        let s = launch_spec(&codex, "codex", "x", None, Some("low"), None, None, false);
        assert_eq!(s.args, vec!["-c", "model_reasoning_effort=low", "x"]);
        let agy = parse(BUILTIN[2].1).unwrap();
        let s = launch_spec(&agy, "agy", "x", Some("m"), None, None, None, false);
        assert_eq!(s.args, vec!["--model", "m", "-i", "x"]);
    }

    #[test]
    fn resume_commands_for_closing_the_app() {
        assert_eq!(parse(BUILTIN[0].1).unwrap().launch.resume, vec!["{exe}", "--continue", "{prompt}"]);
        assert_eq!(parse(BUILTIN[1].1).unwrap().launch.resume, vec!["{exe}", "resume", "--last", "{prompt}"]);
        assert_eq!(parse(BUILTIN[2].1).unwrap().launch.resume, vec!["{exe}", "--continue", "-i", "{prompt}"]);
    }

    #[test]
    fn antigravity_launch_model_and_effort() {
        let agy = parse(BUILTIN[2].1).unwrap();
        assert_eq!(
            launch_spec(&agy, "agy", "go", Some("gemini-4-neon"), Some("high"), None, None, false).args,
            vec!["--effort", "high", "--model", "gemini-4-neon", "-i", "go"]
        );
        assert_eq!(
            launch_spec(&agy, "agy", "go", Some("gemini-4-neon"), None, None, None, false).args,
            vec!["--model", "gemini-4-neon", "-i", "go"]
        );
        assert_eq!(
            launch_spec(&agy, "agy", "go", Some("gemini-pro-orchestrator-neon"), Some("high"), None, None, false).args,
            vec!["--model", "gemini-pro-orchestrator-neon", "-i", "go"]
        );
        assert_eq!(
            launch_spec(&agy, "agy", "go", Some("gemini-4-carbon"), Some("xhigh"), None, None, false).args,
            vec!["--model", "gemini-4-carbon", "-i", "go"]
        );
        assert_eq!(
            launch_spec(&agy, "agy", "go", Some("gemini-4-neon-high"), Some("low"), None, None, false).args,
            vec!["--effort", "low", "--model", "gemini-4-neon", "-i", "go"]
        );
        assert_eq!(
            launch_spec(&agy, "agy", "go", None, Some("high"), None, None, false).args,
            vec!["-i", "go"]
        );
        assert_eq!(
            launch_spec(&agy, "agy", "go", Some("gemini-5-nova"), Some("high"), None, None, false).args,
            vec!["--effort", "high", "--model", "gemini-5-nova", "-i", "go"]
        );
    }

    #[test]
    fn permission_mode_goes_into_options() {
        let a = parse(BUILTIN[0].1).unwrap();
        assert!(a.launch.permissions.iter().any(|m| m.id == "plan"));
        let s = launch_spec(&a, "claude", "go", None, None, Some("plan"), None, false);
        assert_eq!(s.args, vec!["--permission-mode", "plan", "go"]);
        // unknown or empty mode: nothing added
        assert_eq!(launch_spec(&a, "claude", "go", None, None, Some("nope"), None, false).args, vec!["go"]);
        // every unsafe mode is marked, so the app can hide it
        for (_, txt) in BUILTIN {
            let a = parse(txt).unwrap();
            for m in &a.launch.permissions {
                let risky = m.args.iter().any(|x| x.contains("dangerous") || x.contains("bypass") || x == "--yolo" || x == "yolo" || x == "--allow-all-tools" || x == "never");
                assert!(!risky || m.level == "unsafe", "{}: {} should be unsafe", a.id, m.id);
            }
        }
    }
}
