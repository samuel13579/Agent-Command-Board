//! Paid-usage guard: would starting this tool bill per token? (generalises the original `nopaid.ps1`)
//! Each adapter lists what switches it to per-token billing: environment variables, settings files, a missing
//! subscription login. Values are never printed.

use crate::adapters::{expand, Adapter, Cost, Kind};
use crate::detect::env_set;
use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PaidCheck {
    pub id: String,
    /// true = starting it may bill per token
    pub paid: bool,
    /// Why (no secret values)
    pub reasons: Vec<String>,
    /// e.g. "subscription login", "local", "per-token API"
    pub billing: String,
}

pub fn check(a: &Adapter) -> PaidCheck {
    let mut reasons = vec![];
    for v in &a.paid.env {
        if env_set(v) {
            reasons.push(format!("{v} is set"));
        }
    }
    for f in &a.paid.files {
        let p = expand(&f.path);
        if let Ok(t) = std::fs::read_to_string(&p) {
            if Regex::new(&f.pattern).map(|re| re.is_match(&t)).unwrap_or(false) {
                reasons.push(f.why.clone());
            }
        }
    }
    if let Some(lf) = &a.paid.login_file {
        let p = expand(&lf.path);
        let ok = std::fs::read_to_string(&p).ok().map(|t| Regex::new(&lf.pattern).map(|re| re.is_match(&t)).unwrap_or(false)).unwrap_or(false);
        if !ok {
            reasons.push(lf.why.clone());
        }
    }
    let billing = match (&a.kind, &a.cost) {
        (Kind::Api, _) | (_, Cost::Api) => {
            reasons.push("per-token API".into());
            "per-token API".to_string()
        }
        (_, Cost::Local) | (Kind::Server, _) => "runs on this computer".into(),
        (_, Cost::Free) => "free".into(),
        (_, Cost::Subscription) => {
            if reasons.is_empty() {
                "subscription login".into()
            } else {
                "may bill per token".into()
            }
        }
        (_, Cost::Mixed) => "depends on its provider settings".into(),
    };
    PaidCheck { id: a.id.clone(), paid: !reasons.is_empty(), reasons, billing }
}

/// The old `bb.cmd nopaid` line: `nopaid claude: OK (subscription login)` / `nopaid claude: STOP <why>`.
pub fn nopaid_line(c: &PaidCheck) -> String {
    if c.paid {
        format!("nopaid {}: STOP {}. Do not run: ask the human.", c.id, c.reasons.join("; "))
    } else {
        format!("nopaid {}: OK ({})", c.id, c.billing)
    }
}
