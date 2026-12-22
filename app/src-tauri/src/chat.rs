//! Chat with one model: a local server (Ollama's own API or any OpenAI-compatible one) or, when the user allows
//! it, a cloud API. Answers stream to the window as `chat-delta` events; `chat-done` ends each one.

use crate::boards::{err, Res};
use crate::state::AppState;
use acb_core::adapters::{Adapter, Cost, Kind};
use acb_core::net;
use acb_core::settings::PaidPolicy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Msg {
    pub role: String,
    pub content: String,
    /// Files the user dropped on this message: images go to the model as pictures, text files inline.
    #[serde(default)]
    pub files: Vec<String>,
}

const MAX_TEXT: u64 = 200_000;
const MAX_IMAGE: u64 = 15_000_000;

fn image_mime(path: &str) -> Option<&'static str> {
    let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => return None,
    })
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A message's text plus its dropped files: (text with text files inlined, images as (mime, base64)).
fn with_files(m: &Msg) -> (String, Vec<(&'static str, String)>) {
    let mut text = m.content.clone();
    let mut images = vec![];
    for f in &m.files {
        let size = std::fs::metadata(f).map(|x| x.len()).unwrap_or(u64::MAX);
        let name = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone());
        if let Some(mime) = image_mime(f) {
            match std::fs::read(f) {
                Ok(b) if size <= MAX_IMAGE => images.push((mime, base64(&b))),
                Ok(_) => text += &format!("\n\n[image {name} is too large to send]"),
                Err(e) => text += &format!("\n\n[could not read {name}: {e}]"),
            }
        } else if size <= MAX_TEXT {
            match std::fs::read(f).ok().and_then(|b| String::from_utf8(b).ok()) {
                Some(t) => text += &format!("\n\n--- file: {name} ---\n{t}\n--- end of {name} ---"),
                None => text += &format!("\n\n[attached file {f} (not text, not sent)]"),
            }
        } else {
            text += &format!("\n\n[attached file {f} (too large to send)]");
        }
    }
    (text, images)
}

/// The message in the server's format: Ollama takes `images` (base64); OpenAI-style servers a content array.
fn message_json(m: &Msg, ollama: bool) -> Value {
    if m.files.is_empty() {
        return json!({"role": m.role, "content": m.content});
    }
    let (text, images) = with_files(m);
    if images.is_empty() {
        json!({"role": m.role, "content": text})
    } else if ollama {
        json!({"role": m.role, "content": text, "images": images.into_iter().map(|(_, b)| b).collect::<Vec<_>>()})
    } else {
        let mut parts = vec![json!({"type": "text", "text": text})];
        parts.extend(images.into_iter().map(|(mime, b)| json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{b}")}})));
        json!({"role": m.role, "content": parts})
    }
}

#[derive(Deserialize, Debug)]
pub struct ChatReq {
    pub id: String,
    /// Server adapter id (`ollama`, `lm-studio`, `custom-...`) or `cloud-apis`.
    pub server: String,
    /// Cloud provider id when server = cloud-apis.
    #[serde(default)]
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub effort: String,
    pub messages: Vec<Msg>,
    #[serde(default)]
    pub system: String,
    #[serde(default)]
    pub confirm_paid: bool,
}

#[derive(Serialize, Clone)]
struct Delta {
    id: String,
    content: String,
    thinking: String,
}

#[derive(Serialize, Clone)]
struct Done {
    id: String,
    error: Option<String>,
    seconds: f64,
    tokens: Option<u64>,
}

/// Reads a key from the environment (and, on Windows, the user's saved variables) only to send it to its own API.
fn env_value(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        if !v.is_empty() {
            return Some(v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for hive in ["HKCU\\Environment", "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment"] {
            let out = std::process::Command::new("reg").args(["query", hive, "/v", name]).creation_flags(0x0800_0000).output().ok()?;
            let t = String::from_utf8_lossy(&out.stdout);
            for line in t.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 3 && parts[0].eq_ignore_ascii_case(name) && parts[1].starts_with("REG_") {
                    return Some(parts[2..].join(" "));
                }
            }
        }
    }
    None
}

struct Target {
    url: String,
    ollama: bool,
    key: Option<String>,
    paid: bool,
}

fn target(st: &AppState, req: &ChatReq) -> Res<Target> {
    let all: Vec<Adapter> = st.adapters();
    let a = all.iter().find(|a| a.id == req.server).ok_or("unknown server")?;
    let s = st.settings();
    if a.kind == Kind::Api {
        let p = a.providers.iter().find(|p| p.id == req.provider).ok_or("pick a provider")?;
        let key = p.env.iter().find_map(|e| env_value(e)).ok_or_else(|| format!("no key set ({})", p.env.join(" or ")))?;
        return Ok(Target { url: net::join(&p.base_url, "/chat/completions"), ollama: false, key: Some(key), paid: true });
    }
    let srv = a.server.as_ref().ok_or("not a model server")?;
    let base = s.endpoint_for(a);
    let ollama = srv.api == "ollama";
    let path = if !srv.chat_path.is_empty() {
        srv.chat_path.clone()
    } else if ollama {
        "/api/chat".into()
    } else {
        "/v1/chat/completions".into()
    };
    let key = a.paid.env.iter().find_map(|e| env_value(e));
    let paid = !matches!(a.cost, Cost::Local | Cost::Free);
    Ok(Target { url: net::join(&base, &path), ollama, key, paid })
}

#[tauri::command]
pub fn chat_send(app: AppHandle, st: State<AppState>, req: ChatReq) -> Res<()> {
    let t = target(&st, &req)?;
    if t.paid {
        match st.settings().paid_policy {
            PaidPolicy::Block => return Err("this bills per token, and Subscription-only is on in Settings".into()),
            PaidPolicy::Warn if !req.confirm_paid => return Err("PAID:this model bills per token".into()),
            _ => {}
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    st.chats.lock().unwrap().insert(req.id.clone(), stop.clone());
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let mut tokens: Option<u64> = None;
        let mut msgs: Vec<Value> = vec![];
        if !req.system.trim().is_empty() {
            msgs.push(json!({"role": "system", "content": req.system}));
        }
        msgs.extend(req.messages.iter().map(|m| message_json(m, t.ollama)));
        let mut body = json!({"model": req.model, "messages": msgs, "stream": true});
        if t.ollama {
            match req.effort.as_str() {
                "" => {}
                "off" => body["think"] = json!(false),
                "on" => body["think"] = json!(true),
                e => body["think"] = json!(e),
            }
        } else {
            if !req.effort.is_empty() && req.effort != "off" && req.effort != "on" {
                body["reasoning_effort"] = json!(req.effort);
            }
            body["stream_options"] = json!({"include_usage": true});
        }
        let id = req.id.clone();
        let app2 = app.clone();
        let result = net::post_stream(&t.url, &body, t.key.as_deref(), &[], |line| {
            if stop.load(Ordering::SeqCst) {
                return false;
            }
            let line = line.trim();
            let data = line.strip_prefix("data:").map(str::trim).unwrap_or(line);
            if data.is_empty() || data == "[DONE]" {
                return true;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { return true };
            let (content, thinking) = if t.ollama {
                if let Some(n) = v["eval_count"].as_u64() {
                    tokens = Some(n);
                }
                (v["message"]["content"].as_str().unwrap_or("").to_string(), v["message"]["thinking"].as_str().unwrap_or("").to_string())
            } else {
                if let Some(n) = v["usage"]["completion_tokens"].as_u64() {
                    tokens = Some(n);
                }
                let d = &v["choices"][0]["delta"];
                let th = d["reasoning_content"].as_str().or_else(|| d["reasoning"].as_str()).unwrap_or("");
                (d["content"].as_str().unwrap_or("").to_string(), th.to_string())
            };
            if let Some(e) = v["error"].as_str().or_else(|| v["error"]["message"].as_str()) {
                let _ = app2.emit("chat-delta", Delta { id: id.clone(), content: format!("\n[error: {e}]"), thinking: String::new() });
                return false;
            }
            if !content.is_empty() || !thinking.is_empty() {
                let _ = app2.emit("chat-delta", Delta { id: id.clone(), content, thinking });
            }
            true
        });
        app.state::<AppState>().chats.lock().unwrap().remove(&req.id);
        let _ = app.emit("chat-done", Done { id: req.id, error: result.err().map(|e| e.to_string()), seconds: t0.elapsed().as_secs_f64(), tokens });
    });
    Ok(())
}

#[tauri::command]
pub fn chat_stop(st: State<AppState>, id: String) {
    if let Some(f) = st.chats.lock().unwrap().get(&id) {
        f.store(true, Ordering::SeqCst);
    }
}

// Saved chats: one JSON file each in the config folder. The window owns the shape.

fn chat_file(st: &AppState, id: &str) -> std::path::PathBuf {
    st.paths.chats_dir().join(format!("{}.json", acb_core::adapters::sanitize(id)))
}

#[tauri::command]
pub fn chat_save(st: State<AppState>, id: String, chat: Value) -> Res<()> {
    std::fs::create_dir_all(st.paths.chats_dir()).map_err(err)?;
    std::fs::write(chat_file(&st, &id), serde_json::to_string_pretty(&chat).map_err(err)?).map_err(err)
}

#[tauri::command]
pub fn chat_list(st: State<AppState>) -> Vec<Value> {
    let mut v: Vec<(u64, Value)> = std::fs::read_dir(st.paths.chats_dir())
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let m = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
                    let c: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
                    Some((m, json!({"id": c["id"], "title": c["title"], "model": c["model"], "server": c["server"], "modified": m})))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().map(|x| x.1).collect()
}

#[tauri::command]
pub fn chat_load(st: State<AppState>, id: String) -> Res<Value> {
    serde_json::from_str(&std::fs::read_to_string(chat_file(&st, &id)).map_err(err)?).map_err(err)
}

#[tauri::command]
pub fn chat_delete(st: State<AppState>, id: String) -> Res<()> {
    std::fs::remove_file(chat_file(&st, &id)).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
