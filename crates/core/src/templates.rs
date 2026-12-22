//! Editable prompt templates. A template is Markdown with `{{variable}}`, `{{#if variable}}...{{/if}}` and
//! `{{#unless variable}}...{{/unless}}`. Lookup order for template `name` and agent `agent` (first found wins):
//! 1. `<board>/templates/<name>.<agent>.md`
//! 2. `<board>/templates/<name>.md`
//! 3. `<config>/templates/<name>.<agent>.md`
//! 4. `<config>/templates/<name>.md`
//! 5. built-in `templates/<name>.md` from the repo
//!
//! Rules (`templates/rules.toml`) are short blocks the user switches on and off; enabled ones fill `{{rules}}`.

use crate::settings::Paths;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const BUILTIN: &[(&str, &str)] = &[
    ("solo", include_str!("../../../templates/solo.md")),
    ("team", include_str!("../../../templates/team.md")),
    ("head", include_str!("../../../templates/head.md")),
    ("worker", include_str!("../../../templates/worker.md")),
    ("review", include_str!("../../../templates/review.md")),
    ("research", include_str!("../../../templates/research.md")),
    ("chat", include_str!("../../../templates/chat.md")),
    ("plan", include_str!("../../../templates/plan.md")),
];
pub const RULES: &str = include_str!("../../../templates/rules.toml");

/// What each template is for (shown in the app).
pub fn describe(name: &str) -> &'static str {
    match name {
        "solo" => "One agent does the whole task.",
        "team" => "Every picked agent gets the task and agrees a split on the board.",
        "head" => "The head splits the task, assigns workers, then reviews (team with a head).",
        "worker" => "Sent to each worker once the head is ready.",
        "review" => "Review someone else's work and report findings on the board.",
        "research" => "Research a question and write the findings to a note.",
        "chat" => "System prompt for chatting with one model.",
        "plan" => "Plan a task: the AI that asks questions, then writes the big prompt for the agents.",
        _ => "Your own template.",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub label: String,
    pub text: String,
    #[serde(default)]
    pub default_on: bool,
}

#[derive(Debug, Deserialize)]
struct RulesFile {
    rule: Vec<Rule>,
}

/// Built-in rules plus `<config>/templates/rules.toml` (same id = replace).
pub fn rules(paths: &Paths) -> Vec<Rule> {
    let mut list: Vec<Rule> = toml::from_str::<RulesFile>(RULES).map(|r| r.rule).unwrap_or_default();
    if let Ok(t) = std::fs::read_to_string(paths.templates_dir().join("rules.toml")) {
        if let Ok(user) = toml::from_str::<RulesFile>(&t) {
            for r in user.rule {
                list.retain(|x| x.id != r.id);
                list.push(r);
            }
        }
    }
    list
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateInfo {
    pub name: String,
    pub description: String,
    /// Where the text that would be used comes from: `built-in`, a file path.
    pub source: String,
    pub text: String,
    /// The user or board has its own copy.
    pub customized: bool,
}

/// Finds the text for a template (see the module doc for the order).
pub fn resolve(paths: &Paths, board_dir: Option<&Path>, name: &str, agent: Option<&str>) -> Result<TemplateInfo> {
    let mut cands: Vec<PathBuf> = vec![];
    for dir in [board_dir.map(|b| b.join("templates")), Some(paths.templates_dir())].into_iter().flatten() {
        if let Some(a) = agent {
            cands.push(dir.join(format!("{name}.{a}.md")));
        }
        cands.push(dir.join(format!("{name}.md")));
    }
    for c in cands {
        if let Ok(t) = std::fs::read_to_string(&c) {
            return Ok(TemplateInfo { name: name.into(), description: describe(name).into(), source: c.display().to_string(), text: t, customized: true });
        }
    }
    let t = BUILTIN.iter().find(|(n, _)| *n == name).map(|(_, t)| *t).ok_or_else(|| anyhow!("no template named '{name}'"))?;
    Ok(TemplateInfo { name: name.into(), description: describe(name).into(), source: "built-in".into(), text: t.into(), customized: false })
}

/// Every template name the user can pick: built-ins plus their own files.
pub fn list(paths: &Paths, board_dir: Option<&Path>) -> Vec<TemplateInfo> {
    let mut names: Vec<String> = BUILTIN.iter().map(|(n, _)| n.to_string()).collect();
    for dir in [Some(paths.templates_dir()), board_dir.map(|b| b.join("templates"))].into_iter().flatten() {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if let Some(stem) = n.strip_suffix(".md") {
                    if !stem.contains('.') && !names.iter().any(|x| x == stem) {
                        names.push(stem.to_string());
                    }
                }
            }
        }
    }
    names.iter().filter_map(|n| resolve(paths, board_dir, n, None).ok()).collect()
}

/// Saves the user's copy of a template (`scope`: `user` or a board folder).
pub fn save(paths: &Paths, board_dir: Option<&Path>, name: &str, agent: Option<&str>, text: &str) -> Result<PathBuf> {
    let clean: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if clean.is_empty() {
        return Err(anyhow!("template name needed"));
    }
    let dir = board_dir.map(|b| b.join("templates")).unwrap_or_else(|| paths.templates_dir());
    std::fs::create_dir_all(&dir)?;
    let f = match agent {
        Some(a) => dir.join(format!("{clean}.{a}.md")),
        None => dir.join(format!("{clean}.md")),
    };
    std::fs::write(&f, text)?;
    Ok(f)
}

/// Removes the user's copy so the next one down (or the built-in) is used again.
pub fn reset(paths: &Paths, board_dir: Option<&Path>, name: &str, agent: Option<&str>) -> Result<()> {
    let dir = board_dir.map(|b| b.join("templates")).unwrap_or_else(|| paths.templates_dir());
    let f = match agent {
        Some(a) => dir.join(format!("{name}.{a}.md")),
        None => dir.join(format!("{name}.md")),
    };
    if f.is_file() {
        std::fs::remove_file(f)?;
    }
    Ok(())
}

/// Fills in a template. Unknown variables become empty; `{{{{` writes a literal `{{`.
pub fn render(text: &str, vars: &BTreeMap<String, String>) -> String {
    let truthy = |k: &str| vars.get(k.trim()).map(|v| !v.trim().is_empty() && v != "false").unwrap_or(false);
    // Blocks first (innermost first, so nesting works).
    let mut s = text.replace("{{{{", "\u{0}");
    // Innermost first: the first closing tag and the nearest opening tag of the same kind before it.
    for _ in 0..200 {
        let ci_if = s.find("{{/if}}");
        let ci_un = s.find("{{/unless}}");
        let (ci, tag) = match (ci_if, ci_un) {
            (Some(a), Some(b)) if b < a => (b, "unless"),
            (Some(a), _) => (a, "if"),
            (None, Some(b)) => (b, "unless"),
            (None, None) => break,
        };
        let close_len = tag.len() + 5;
        let Some(oi) = s[..ci].rfind(&format!("{{{{#{tag} ")) else {
            s.replace_range(ci..ci + close_len, "");
            continue;
        };
        let Some(open_end) = s[oi..ci].find("}}").map(|j| oi + j + 2) else { break };
        let var = s[oi + 3 + tag.len()..open_end - 2].trim().to_string();
        let body = s[open_end..ci].to_string();
        let (yes, no) = match body.find("{{else}}") {
            Some(i) => (body[..i].to_string(), body[i + 8..].to_string()),
            None => (body, String::new()),
        };
        let keep = if tag == "if" { truthy(&var) } else { !truthy(&var) };
        s.replace_range(oi..ci + close_len, if keep { &yes } else { &no });
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("}}") {
            Some(j) => {
                let key = rest[i + 2..i + 2 + j].trim();
                out.push_str(vars.get(key).map(String::as_str).unwrap_or(""));
                rest = &rest[i + 2 + j + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    let out = out.replace('\u{0}', "{{");
    tidy(&out)
}

/// Collapses the blank lines left by removed blocks (at most one empty line in a row) and trims.
fn tidy(s: &str) -> String {
    let mut out = vec![];
    let mut blank = 0;
    for l in s.lines() {
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push(l.trim_end());
    }
    out.join("\n").trim().to_string()
}

/// One line for tools that can't take newlines (typing into a terminal, old terminal launchers).
pub fn one_line(s: &str) -> String {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Rough token count (4 characters per token): enough to warn when a small model's context is too short.
pub fn estimate_tokens(s: &str) -> usize {
    s.chars().count().div_ceil(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }
    #[test]
    fn variables_and_blocks() {
        let t = "Hi {{ name }}.\n\n{{#if skills}}Skills:\n{{skills}}{{/if}}\n\n\n{{#unless head}}solo{{else}}team{{/unless}} {{{{raw}}";
        assert_eq!(render(t, &v(&[("name", "Ann"), ("skills", "- a")])), "Hi Ann.\n\nSkills:\n- a\n\nsolo {{raw}}");
        assert_eq!(render(t, &v(&[("name", "Ann"), ("head", "claude")])), "Hi Ann.\n\nteam {{raw}}");
    }
    #[test]
    fn nested_blocks() {
        let t = "{{#if a}}A{{#if b}}B{{/if}}{{/if}}.";
        assert_eq!(render(t, &v(&[("a", "1"), ("b", "1")])), "AB.");
        assert_eq!(render(t, &v(&[("a", "1")])), "A.");
        assert_eq!(render(t, &v(&[])), ".");
    }
    #[test]
    fn builtins_and_rules_load() {
        let p = Paths::at(std::env::temp_dir().join("acb-tpl-none"));
        for (n, _) in BUILTIN {
            assert!(resolve(&p, None, n, None).is_ok());
        }
        assert!(rules(&p).iter().any(|r| r.id == "no-paid"));
    }
}
