//! Small HTTP helpers (local model servers and, on request, cloud APIs).

use anyhow::{anyhow, Result};
use serde_json::Value;
use std::time::Duration;

fn agent(timeout_ms: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_millis(timeout_ms.min(1500))))
        .timeout_global(Some(Duration::from_millis(timeout_ms)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// GET returning (status, body).
pub fn get(url: &str, timeout_ms: u64, bearer: Option<&str>) -> Result<(u16, String)> {
    let a = agent(timeout_ms);
    let mut req = a.get(url);
    if let Some(k) = bearer {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let mut resp = req.call().map_err(|e| anyhow!("{e}"))?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().read_to_string().unwrap_or_default();
    Ok((status, body))
}

pub fn get_json(url: &str, timeout_ms: u64, bearer: Option<&str>) -> Result<Value> {
    let (s, b) = get(url, timeout_ms, bearer)?;
    if s != 200 {
        return Err(anyhow!("HTTP {s} from {url}"));
    }
    Ok(serde_json::from_str(&b)?)
}

pub fn post_json(url: &str, body: &Value, timeout_ms: u64, bearer: Option<&str>) -> Result<Value> {
    let a = agent(timeout_ms);
    let mut req = a.post(url).header("Content-Type", "application/json");
    if let Some(k) = bearer {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let mut resp = req.send(serde_json::to_string(body)?).map_err(|e| anyhow!("{e}"))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        return Err(anyhow!("HTTP {status}: {}", text.chars().take(300).collect::<String>()));
    }
    Ok(serde_json::from_str(&text)?)
}

/// POST that streams the answer: `on_line` gets each line of the body (server-sent events or JSON lines).
/// Return false from `on_line` to stop early.
pub fn post_stream(url: &str, body: &Value, bearer: Option<&str>, extra_headers: &[(String, String)], mut on_line: impl FnMut(&str) -> bool) -> Result<()> {
    use std::io::BufRead;
    let a: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut req = a.post(url).header("Content-Type", "application/json");
    if let Some(k) = bearer {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    for (k, v) in extra_headers {
        req = req.header(k, v);
    }
    let resp = req.send(serde_json::to_string(body)?).map_err(|e| anyhow!("{e}"))?;
    let status = resp.status().as_u16();
    let mut body = resp.into_body();
    if status != 200 {
        let t = body.read_to_string().unwrap_or_default();
        return Err(anyhow!("HTTP {status}: {}", t.chars().take(400).collect::<String>()));
    }
    let reader = std::io::BufReader::new(body.into_reader());
    for line in reader.lines() {
        let line = line?;
        if !on_line(&line) {
            break;
        }
    }
    Ok(())
}

/// Joins a base address and a path without doubling slashes.
pub fn join(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}
