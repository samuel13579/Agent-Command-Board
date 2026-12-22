//! Model lists and thinking levels, from wherever each tool keeps them.

use crate::adapters::{expand, Adapter, JsonFileSource, Kind};
use crate::net;
use crate::settings::Settings;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    /// Thinking levels to offer (empty = the model has no thinking setting; hide the drop-down).
    pub efforts: Vec<String>,
    /// What the server says the model can do: `tools`, `thinking`, `vision`, `embedding`, ...
    pub capabilities: Vec<String>,
    pub context: Option<u64>,
    /// Bytes on disk (local models).
    pub size: Option<u64>,
    pub details: String,
}

/// Models for an adapter. `exe` is the detected program; `allow_command` lets it run a listing command
/// (only on request: some tools start a session or a server to answer).
pub fn list(a: &Adapter, settings: &Settings, all: &[Adapter], exe: Option<&str>, allow_command: bool) -> Result<Vec<ModelInfo>> {
    let mut out: Vec<ModelInfo> = vec![];
    // An agent driven by a local server lists that server's models.
    if !a.uses_server.is_empty() {
        let slot_ep = settings.slot(&a.id).map(|s| s.endpoint.clone()).unwrap_or_default();
        if let Some(srv) = all.iter().find(|x| x.id == a.uses_server) {
            let ep = if slot_ep.is_empty() { settings.endpoint_for(srv) } else { slot_ep };
            return server_models(srv, &ep);
        }
    }
    for m in &a.models.fixed {
        out.push(ModelInfo {
            id: m.id.clone(),
            label: if m.label.is_empty() { m.id.clone() } else { m.label.clone() },
            efforts: if !m.efforts.is_empty() || a.models.group_effort_suffix {
                m.efforts.clone()
            } else {
                a.models.efforts.clone()
            },
            ..Default::default()
        });
    }
    if let Some(src) = &a.models.json_file {
        match from_json_file(src, &a.models.efforts) {
            Ok(v) => merge(&mut out, v),
            Err(e) => {
                if out.is_empty() && a.models.command.is_empty() {
                    return Err(e);
                }
            }
        }
    }
    if allow_command && !a.models.command.is_empty() {
        if let Some(exe) = exe {
            let argv: Vec<String> = a.models.command.iter().map(|x| x.replace("{exe}", exe)).collect();
            let v = from_command(&argv, &a.models.efforts, a.models.group_effort_suffix)?;
            merge(&mut out, v);
        }
    }
    if a.kind == Kind::Server {
        let ep = settings.endpoint_for(a);
        return server_models(a, &ep);
    }
    Ok(out)
}

/// Models for an adapter, using a per-adapter disk cache for command-listed tools so dropdowns
/// fill immediately without starting the tool on every launch.
pub fn list_cached(a: &Adapter, config_dir: &Path, settings: &Settings, all: &[Adapter], exe: Option<&str>, allow_command: bool) -> Result<Vec<ModelInfo>> {
    if !a.uses_server.is_empty() || a.kind == Kind::Server || a.models.command.is_empty() {
        return list(a, settings, all, exe, allow_command);
    }
    if allow_command {
        if let Some(exe) = exe {
            let argv: Vec<String> = a.models.command.iter().map(|x| x.replace("{exe}", exe)).collect();
            match from_command(&argv, &a.models.efforts, a.models.group_effort_suffix) {
                Ok(v) if !v.is_empty() => {
                    write_cached(config_dir, &a.id, &v);
                    return Ok(v);
                }
                Ok(_) => {}
                Err(e) => {
                    if let Some(cached) = read_cached(config_dir, &a.id) {
                        return Ok(cached);
                    }
                    let fallback = list(a, settings, all, Some(exe), false)?;
                    if !fallback.is_empty() {
                        return Ok(fallback);
                    }
                    return Err(e);
                }
            }
        }
    }
    if let Some(cached) = read_cached(config_dir, &a.id) {
        return Ok(cached);
    }
    list(a, settings, all, exe, false)
}

const CACHE_VERSION: u64 = 2;

pub fn cache_path(config_dir: &Path, adapter_id: &str) -> PathBuf {
    config_dir.join("models-cache").join(format!("{}.json", crate::adapters::sanitize(adapter_id)))
}

pub fn read_cached(config_dir: &Path, adapter_id: &str) -> Option<Vec<ModelInfo>> {
    let txt = std::fs::read_to_string(cache_path(config_dir, adapter_id)).ok()?;
    let v: Value = serde_json::from_str(&txt).ok()?;
    if v.get("version").and_then(Value::as_u64) != Some(CACHE_VERSION) {
        return None;
    }
    let models: Vec<ModelInfo> = serde_json::from_value(v.get("models")?.clone()).ok()?;
    (!models.is_empty()).then_some(models)
}

pub fn write_cached(config_dir: &Path, adapter_id: &str, models: &[ModelInfo]) {
    if models.is_empty() {
        return;
    }
    let dir = config_dir.join("models-cache");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = cache_path(config_dir, adapter_id);
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::json!({ "version": CACHE_VERSION, "models": models });
    if let Ok(text) = serde_json::to_string_pretty(&body) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn merge(out: &mut Vec<ModelInfo>, more: Vec<ModelInfo>) {
    for m in more {
        if let Some(x) = out.iter_mut().find(|x| x.id == m.id) {
            if !m.efforts.is_empty() {
                x.efforts = m.efforts;
            }
        } else {
            out.push(m);
        }
    }
}

fn pick<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    if key.is_empty() {
        return Some(v);
    }
    key.split('.').try_fold(v, |acc, k| acc.get(k))
}

fn from_json_file(src: &JsonFileSource, default_efforts: &[String]) -> Result<Vec<ModelInfo>> {
    let path = expand(&src.path);
    let txt = std::fs::read_to_string(&path).map_err(|e| anyhow!("{path}: {e}"))?;
    let root: Value = serde_json::from_str(&txt)?;
    let arr = pick(&root, &src.list).and_then(Value::as_array).ok_or_else(|| anyhow!("no list '{}' in {path}", src.list))?;
    let mut items: Vec<&Value> = arr
        .iter()
        .filter(|it| src.filter_key.is_empty() || pick(it, &src.filter_key).and_then(Value::as_str) == Some(src.filter_value.as_str()))
        .collect();
    if !src.sort_key.is_empty() {
        items.sort_by(|a, b| {
            let x = pick(a, &src.sort_key).and_then(Value::as_f64).unwrap_or(f64::MAX);
            let y = pick(b, &src.sort_key).and_then(Value::as_f64).unwrap_or(f64::MAX);
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    let mut out = vec![];
    for it in items {
        let Some(id) = pick(it, &src.id).and_then(Value::as_str) else { continue };
        let label = pick(it, &src.label).and_then(Value::as_str).unwrap_or(id).to_string();
        let mut efforts = vec![];
        if !src.efforts.is_empty() {
            let (arr_key, sub) = src.efforts.split_once('.').unwrap_or((&src.efforts, ""));
            if let Some(levels) = it.get(arr_key).and_then(Value::as_array) {
                for l in levels {
                    let s = if sub.is_empty() { l.as_str() } else { l.get(sub).and_then(Value::as_str) };
                    if let Some(s) = s {
                        efforts.push(s.to_string());
                    }
                }
            }
        }
        if efforts.is_empty() {
            efforts = default_efforts.to_vec();
        }
        out.push(ModelInfo { id: id.into(), label, efforts, ..Default::default() });
    }
    Ok(out)
}

/// Parses `id<TAB>label` lines from a model-listing command, skipping headers/noise lines.
pub fn parse_command_output(out: &str, efforts: &[String]) -> Vec<ModelInfo> {
    out.lines()
        .filter_map(|l| {
            let l = l.trim_end_matches('\r');
            let (id, label) = l.split_once('\t')?;
            let id = id.trim();
            (!id.is_empty() && !id.contains(' ')).then(|| ModelInfo {
                id: id.into(),
                label: label.trim().into(),
                efforts: efforts.to_vec(),
                ..Default::default()
            })
        })
        .collect()
}

const EFFORT_ORDER: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// If `id` ends with a known thinking-effort suffix (`-low`, `-medium`, `-high`, `-xhigh`, ...),
/// returns `(base_id, canonical_effort)`.
pub fn split_effort_suffix(id: &str) -> Option<(&str, &'static str)> {
    let (base, suffix) = id.rsplit_once('-')?;
    if base.is_empty() {
        return None;
    }
    let eff = EFFORT_ORDER.iter().copied().find(|e| e.eq_ignore_ascii_case(suffix))?;
    Some((base, eff))
}

fn strip_effort_label(label: &str, effort: &str) -> Option<String> {
    let trimmed = label.trim_end();
    let without_close = trimmed.strip_suffix(')')?;
    let (prefix, inner) = without_close.rsplit_once('(')?;
    let norm: String = inner
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_lowercase)
        .collect();
    let matches = norm == effort || (effort == "xhigh" && (norm == "extra" || norm == "extrahigh"));
    if !matches {
        return None;
    }
    let clean = prefix.trim_end();
    (!clean.is_empty()).then(|| clean.to_string())
}

/// Groups model variants whose IDs end in an effort suffix (such as `gemini-4-neon-high`)
/// into one `ModelInfo` per base model with its available levels sorted in `efforts`.
pub fn group_effort_variants(models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let mut base_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for m in &models {
        if let Some((base, _)) = split_effort_suffix(&m.id) {
            *base_counts.entry(base.to_string()).or_default() += 1;
        }
    }

    let mut out: Vec<ModelInfo> = vec![];
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for m in models {
        let grouped = split_effort_suffix(&m.id).and_then(|(base, eff)| {
            let stripped = strip_effort_label(&m.label, eff);
            let count = base_counts.get(base).copied().unwrap_or(0);
            if stripped.is_some() || count >= 2 {
                Some((base.to_string(), eff.to_string(), stripped))
            } else {
                None
            }
        });

        if let Some((base, eff, stripped)) = grouped {
            if let Some(&idx) = index.get(&base) {
                let entry = &mut out[idx];
                if !entry.efforts.iter().any(|e| e == &eff) {
                    entry.efforts.push(eff);
                }
                if entry.label == entry.id {
                    if let Some(lbl) = stripped {
                        entry.label = lbl;
                    }
                }
            } else {
                let idx = out.len();
                index.insert(base.clone(), idx);
                let label = stripped.unwrap_or_else(|| base.clone());
                out.push(ModelInfo {
                    id: base,
                    label,
                    efforts: vec![eff],
                    capabilities: m.capabilities,
                    context: m.context,
                    size: m.size,
                    details: m.details,
                });
            }
        } else if !index.contains_key(&m.id) {
            let idx = out.len();
            index.insert(m.id.clone(), idx);
            out.push(m);
        }
    }

    for m in &mut out {
        if m.efforts.len() > 1 {
            m.efforts.sort_by_key(|e| EFFORT_ORDER.iter().position(|x| x == e).unwrap_or(usize::MAX));
        }
    }
    out
}

/// Runs a listing command (`id<TAB>label` per line) with a time limit.
fn from_command(argv: &[String], efforts: &[String], group_effort_suffix: bool) -> Result<Vec<ModelInfo>> {
    let out = run_with_timeout(argv, Duration::from_secs(40))?;
    if group_effort_suffix {
        let raw = parse_command_output(&out, &[]);
        Ok(group_effort_variants(raw))
    } else {
        Ok(parse_command_output(&out, efforts))
    }
}

/// Runs a program and returns stdout, killing it after `limit`.
pub fn run_with_timeout(argv: &[String], limit: Duration) -> Result<String> {
    let (prog, args) = argv.split_first().ok_or_else(|| anyhow!("empty command"))?;
    let mut cmd = Command::new(prog);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn()?;
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut s);
        s
    });
    let start = std::time::Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!("{} took too long", prog));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(reader.join().unwrap_or_default())
}

/// Models on a running server, with what each can do when the server says so.
pub fn server_models(a: &Adapter, base: &str) -> Result<Vec<ModelInfo>> {
    let srv = a.server.as_ref().ok_or_else(|| anyhow!("{} is not a server", a.id))?;
    if srv.api == "ollama" {
        return ollama_models(base);
    }
    if a.id == "lm-studio" {
        if let Ok(v) = lmstudio_models(base) {
            return Ok(v);
        }
    }
    openai_models(&net::join(base, &srv.models_path), None)
}

pub fn openai_models(url: &str, key: Option<&str>) -> Result<Vec<ModelInfo>> {
    let v = net::get_json(url, if key.is_some() { 15000 } else { 3000 }, key)?;
    let arr = v.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out: Vec<ModelInfo> = arr
        .iter()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.to_string();
            let ctx = m.get("context_length").or(m.get("max_model_len")).and_then(Value::as_u64);
            Some(ModelInfo { label: id.clone(), id, context: ctx, ..Default::default() })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// LM Studio's richer list: type (llm / vlm / embeddings), loaded state, context size.
fn lmstudio_models(base: &str) -> Result<Vec<ModelInfo>> {
    let v = net::get_json(&net::join(base, "/api/v0/models"), 3000, None)?;
    let arr = v.get("data").and_then(Value::as_array).ok_or_else(|| anyhow!("no data"))?;
    Ok(arr
        .iter()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.to_string();
            let ty = m.get("type").and_then(Value::as_str).unwrap_or("").to_string();
            let state = m.get("state").and_then(Value::as_str).unwrap_or("").to_string();
            let mut caps = vec![];
            if ty == "vlm" {
                caps.push("vision".to_string());
            }
            if ty == "embeddings" {
                caps.push("embedding".to_string());
            }
            if let Some(c) = m.get("capabilities").and_then(Value::as_array) {
                caps.extend(c.iter().filter_map(|x| x.as_str().map(String::from)));
            }
            Some(ModelInfo {
                label: id.clone(),
                id,
                capabilities: caps,
                context: m.get("max_context_length").and_then(Value::as_u64),
                details: [ty, state].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
                ..Default::default()
            })
        })
        .collect())
}

/// Ollama: `/api/tags` for the list, `/api/show` for capabilities (thinking, tools, vision) and context size.
pub fn ollama_models(base: &str) -> Result<Vec<ModelInfo>> {
    let v = net::get_json(&net::join(base, "/api/tags"), 3000, None)?;
    let arr = v.get("models").and_then(Value::as_array).cloned().unwrap_or_default();
    let infos: Vec<ModelInfo> = std::thread::scope(|s| {
        let hs: Vec<_> = arr
            .iter()
            .take(60)
            .map(|m| {
                s.spawn(move || {
                    let id = m.get("name").or(m.get("model")).and_then(Value::as_str)?.to_string();
                    let size = m.get("size").and_then(Value::as_u64);
                    let d = m.get("details");
                    let params = d.and_then(|d| d.get("parameter_size")).and_then(Value::as_str).unwrap_or("");
                    let quant = d.and_then(|d| d.get("quantization_level")).and_then(Value::as_str).unwrap_or("");
                    let family = d.and_then(|d| d.get("family")).and_then(Value::as_str).unwrap_or("").to_string();
                    let mut info = ModelInfo {
                        label: id.clone(),
                        id: id.clone(),
                        size,
                        details: [params, quant].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" "),
                        ..Default::default()
                    };
                    if let Ok(show) = net::post_json(&net::join(base, "/api/show"), &serde_json::json!({ "model": id }), 4000, None) {
                        info.capabilities = show.get("capabilities").and_then(Value::as_array).map(|c| c.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                        if let Some(mi) = show.get("model_info").and_then(Value::as_object) {
                            info.context = mi.iter().find(|(k, _)| k.ends_with(".context_length")).and_then(|(_, v)| v.as_u64());
                        }
                    }
                    info.efforts = ollama_efforts(&info.id, &family, &info.capabilities);
                    Some(info)
                })
            })
            .collect();
        hs.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
    });
    Ok(infos)
}

/// Ollama's `think` setting: gpt-oss takes low/medium/high, other thinking models on/off; others none.
pub fn ollama_efforts(id: &str, family: &str, caps: &[String]) -> Vec<String> {
    if !caps.iter().any(|c| c == "thinking") {
        return vec![];
    }
    if id.starts_with("gpt-oss") || family.contains("gptoss") || family.contains("gpt-oss") {
        vec!["low".into(), "medium".into(), "high".into()]
    } else {
        vec!["off".into(), "on".into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codex_cache_shape() {
        let dir = std::env::temp_dir().join(format!("acb-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("cache.json");
        std::fs::write(&f, r#"{"models":[
            {"slug":"b","display_name":"B","visibility":"list","priority":2,"supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}]},
            {"slug":"hidden","display_name":"H","visibility":"hide","priority":0},
            {"slug":"a","display_name":"A","visibility":"list","priority":1}]}"#).unwrap();
        let src = JsonFileSource {
            path: f.display().to_string(),
            list: "models".into(),
            id: "slug".into(),
            label: "display_name".into(),
            efforts: "supported_reasoning_levels.effort".into(),
            filter_key: "visibility".into(),
            filter_value: "list".into(),
            sort_key: "priority".into(),
        };
        let v = from_json_file(&src, &["medium".into()]).unwrap();
        assert_eq!(v.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(v[1].efforts, vec!["low", "high"]);
        assert_eq!(v[0].efforts, vec!["medium"]);
    }
    #[test]
    fn thinking_levels() {
        assert_eq!(ollama_efforts("gpt-oss:20b", "", &["thinking".into()]), vec!["low", "medium", "high"]);
        assert_eq!(ollama_efforts("qwen3:8b", "qwen3", &["thinking".into(), "tools".into()]), vec!["off", "on"]);
        assert!(ollama_efforts("llama3", "llama", &["tools".into()]).is_empty());
    }

    #[test]
    fn parses_agy_models_output() {
        let sample = "Fetching available models...\r\ngemini-4-neon-high\tGemini Neon (High)\r\ngemini-4-carbon-low\tGemini Carbon (Low)\r\nnot a model line\r\n";
        let efforts = vec!["low".into(), "high".into()];
        let parsed = parse_command_output(sample, &efforts);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "gemini-4-neon-high");
        assert_eq!(parsed[0].label, "Gemini Neon (High)");
        assert_eq!(parsed[0].efforts, efforts);
        assert_eq!(parsed[1].id, "gemini-4-carbon-low");
    }

    #[test]
    fn groups_agy_models_with_real_efforts() {
        let sample = "\
Fetching available models...\r
gemini-4-neon-high\tGemini Neon (High)\r
gemini-4-neon-xhigh\tGemini Neon (XHigh)\r
gemini-4-neon-medium\tGemini Neon (Medium)\r
gemini-4-neon-low\tGemini Neon (Low)\r
gemini-4-carbon-medium\tGemini Carbon (Medium)\r
gemini-4-carbon-high\tGemini Carbon (High)\r
gemini-4-carbon-low\tGemini Carbon (Low)\r
gemini-pro-orchestrator-neon\tOrchestrator (Neon)\r
gemini-pro-orchestrator\tOrchestrator (Carbon)\r
claude-opus-5-5-low\tClaude Opus 5.5 (Low)\r
claude-opus-5-5-medium\tClaude Opus 5.5 (Medium)\r
claude-opus-5-5-high\tClaude Opus 5.5 (High)\r
claude-sonnet-5-5-low\tClaude Sonnet 5.5 (Low)\r
claude-sonnet-5-5-medium\tClaude Sonnet 5.5 (Medium)\r
claude-sonnet-5-5-high\tClaude Sonnet 5.5 (High)\r
qwen-max\tQwen Max\r
";
        let grouped = group_effort_variants(parse_command_output(sample, &[]));
        let summary: Vec<(&str, &str, Vec<&str>)> = grouped
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str(), m.efforts.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("gemini-4-neon", "Gemini Neon", vec!["low", "medium", "high", "xhigh"]),
                ("gemini-4-carbon", "Gemini Carbon", vec!["low", "medium", "high"]),
                ("gemini-pro-orchestrator-neon", "Orchestrator (Neon)", vec![]),
                ("gemini-pro-orchestrator", "Orchestrator (Carbon)", vec![]),
                ("claude-opus-5-5", "Claude Opus 5.5", vec!["low", "medium", "high"]),
                ("claude-sonnet-5-5", "Claude Sonnet 5.5", vec!["low", "medium", "high"]),
                ("qwen-max", "Qwen Max", vec![]),
            ]
        );
    }

    #[test]
    fn disk_cache_roundtrip_and_fallback() {
        let dir = std::env::temp_dir().join(format!("acb-models-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = crate::adapters::parse(include_str!("../../../adapters/antigravity.toml")).unwrap();
        let settings = Settings::default();
        // No cache yet -> falls back to grouped static models.
        let initial = list_cached(&a, &dir, &settings, &[], None, false).unwrap();
        assert!(!initial.is_empty());
        assert!(!initial.iter().any(|m| m.id == "gemini-4-neon-high"));
        let neon = initial.iter().find(|m| m.id == "gemini-4-neon").unwrap();
        assert_eq!(neon.efforts, vec!["low", "medium", "high", "xhigh"]);
        let orch = initial.iter().find(|m| m.id == "gemini-pro-orchestrator-neon").unwrap();
        assert!(orch.efforts.is_empty());
        // Stale v1 cache (no version field) -> ignored, still falls back to grouped static list.
        std::fs::create_dir_all(dir.join("models-cache")).unwrap();
        std::fs::write(cache_path(&dir, &a.id), r#"{"models":[{"id":"gemini-4-neon-high","label":"Gemini Neon (High)","efforts":["low","high"]}]}"#).unwrap();
        assert!(read_cached(&dir, &a.id).is_none());
        let after_stale = list_cached(&a, &dir, &settings, &[], None, false).unwrap();
        assert!(after_stale.iter().any(|m| m.id == "gemini-4-neon"));
        // v2 cache written -> read back immediately without running command.
        let cached_models = vec![ModelInfo { id: "live-model-1".into(), label: "Live Model 1".into(), efforts: vec!["high".into()], ..Default::default() }];
        write_cached(&dir, &a.id, &cached_models);
        let got = list_cached(&a, &dir, &settings, &[], None, false).unwrap();
        assert_eq!(got, cached_models);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
