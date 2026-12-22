//! Skills and notes the user writes once and hands to any agent.
//!
//! Skills use the open Agent Skills format: a folder with `SKILL.md` (front matter `name` and `description`, then
//! the instructions). They live in `<config>/library/skills/<name>/`. "Install" copies a skill into an agent's
//! own skills folder (e.g. `~/.claude/skills`) and leaves a marker file, so uninstall only ever removes copies
//! this app made. Agents without a skills folder get the skill's path in their prompt instead.
//! Notes are Markdown files (`<config>/library/notes/` and each board's `notes/`) attached to a dispatch.

use crate::adapters::{expand, Adapter};
use crate::settings::Paths;
use crate::templates::estimate_tokens;
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const MARKER: &str = ".installed-by-agent-command-board";

/// Starter skills shipped with the app (copied into the library once, then the user's to edit).
pub const STARTERS: &[(&str, &str)] = &[
    ("board-basics", include_str!("../../../library/skills/board-basics/SKILL.md")),
    ("review-files", include_str!("../../../library/skills/review-files/SKILL.md")),
    ("small-steps", include_str!("../../../library/skills/small-steps/SKILL.md")),
    ("prompt-planning", include_str!("../../../library/skills/prompt-planning/SKILL.md")),
    ("board-pulse", include_str!("../../../library/skills/board-pulse/SKILL.md")),
];
/// The board rules every agent can read (written to the boards folder as PROTOCOL.md if missing).
pub const PROTOCOL: &str = include_str!("../../../library/PROTOCOL.md");

#[derive(Debug, Clone, Serialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
    pub file: PathBuf,
    pub tokens: usize,
    /// Adapter ids whose skills folder has this skill.
    pub installed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub name: String,
    pub title: String,
    pub path: PathBuf,
    /// `library` or the board name
    pub scope: String,
    pub tokens: usize,
    pub modified: u64,
}

/// Copies the starter skills into the library the first time (never overwrites).
pub fn seed(paths: &Paths) -> Result<()> {
    for (name, text) in STARTERS {
        let dir = paths.skills_dir().join(name);
        if !dir.join("SKILL.md").exists() {
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("SKILL.md"), text)?;
        }
    }
    fs::create_dir_all(paths.notes_dir())?;
    Ok(())
}

/// Writes the board rules file into a boards folder if it has none. Returns its path.
pub fn ensure_protocol(boards_dir: &Path) -> Option<PathBuf> {
    let f = boards_dir.join("PROTOCOL.md");
    if !f.exists() {
        fs::create_dir_all(boards_dir).ok()?;
        fs::write(&f, PROTOCOL).ok()?;
    }
    Some(f)
}

/// `name` and `description` from SKILL.md front matter.
pub fn front_matter(text: &str) -> (String, String) {
    let t = text.trim_start_matches('\u{feff}');
    let (mut name, mut desc) = (String::new(), String::new());
    if let Some(rest) = t.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            for line in rest[..end].lines() {
                if let Some(v) = line.strip_prefix("name:") {
                    name = unquote(v);
                } else if let Some(v) = line.strip_prefix("description:") {
                    desc = unquote(v);
                }
            }
        }
    }
    (name, desc)
}
fn unquote(v: &str) -> String {
    v.trim().trim_matches('"').trim_matches('\'').to_string()
}

pub fn skills(paths: &Paths, adapters: &[Adapter]) -> Vec<Skill> {
    let mut out = vec![];
    let Ok(rd) = fs::read_dir(paths.skills_dir()) else { return out };
    for e in rd.flatten() {
        let dir = e.path();
        let file = dir.join("SKILL.md");
        let Ok(text) = fs::read_to_string(&file) else { continue };
        let (n, description) = front_matter(&text);
        let name = if n.is_empty() { e.file_name().to_string_lossy().to_string() } else { n };
        let folder = e.file_name().to_string_lossy().to_string();
        // One name per skills folder (variants like claude-local share their base tool's folder).
        let mut seen_dirs: Vec<String> = vec![];
        let mut installed = vec![];
        for a in adapters.iter().filter(|a| !a.skills.dir.is_empty()) {
            let d = expand(&a.skills.dir);
            if seen_dirs.contains(&d) {
                continue;
            }
            seen_dirs.push(d.clone());
            if Path::new(&d).join(&folder).join("SKILL.md").is_file() {
                installed.push(a.id.clone());
            }
        }
        out.push(Skill { name, description, tokens: estimate_tokens(&text), dir, file, installed });
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    out
}

pub fn valid_name(name: &str) -> Result<String> {
    let n = name.trim().to_ascii_lowercase().replace(' ', "-");
    if n.is_empty() || n.len() > 64 || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("skill names use lowercase letters, digits and dashes (max 64)");
    }
    Ok(n)
}

/// Creates or replaces a skill. `body` is the instructions (front matter is written for you).
pub fn save_skill(paths: &Paths, name: &str, description: &str, body: &str) -> Result<PathBuf> {
    let n = valid_name(name)?;
    let dir = paths.skills_dir().join(&n);
    fs::create_dir_all(&dir)?;
    let desc = description.replace('\n', " ");
    let text = format!("---\nname: {n}\ndescription: {}\n---\n\n{}\n", desc.trim(), strip_front_matter(body).trim());
    fs::write(dir.join("SKILL.md"), text)?;
    Ok(dir)
}

pub fn strip_front_matter(text: &str) -> &str {
    let t = text.trim_start_matches('\u{feff}');
    if let Some(rest) = t.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let after = &rest[end + 4..];
            return after.strip_prefix('\n').or_else(|| after.strip_prefix("\r\n")).unwrap_or(after);
        }
    }
    t
}

pub fn delete_skill(paths: &Paths, name: &str) -> Result<()> {
    let dir = paths.skills_dir().join(valid_name(name)?);
    if dir.is_dir() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Copies an existing skills folder (any agent's) into the library.
pub fn import_skill(paths: &Paths, from: &Path) -> Result<String> {
    let text = fs::read_to_string(from.join("SKILL.md")).map_err(|_| anyhow!("no SKILL.md in {}", from.display()))?;
    let (n, _) = front_matter(&text);
    let folder = from.file_name().unwrap_or_default().to_string_lossy().to_string();
    let name = valid_name(if n.is_empty() { &folder } else { &n })?;
    copy_dir(from, &paths.skills_dir().join(&name))?;
    let _ = fs::remove_file(paths.skills_dir().join(&name).join(MARKER));
    Ok(name)
}

/// Copies a skill into an agent's skills folder.
pub fn install(paths: &Paths, name: &str, a: &Adapter) -> Result<PathBuf> {
    if a.skills.dir.is_empty() {
        bail!("{} has no skills folder: the skill is passed in its prompt instead", a.name);
    }
    let src = paths.skills_dir().join(valid_name(name)?);
    if !src.join("SKILL.md").is_file() {
        bail!("no skill '{name}' in the library");
    }
    let dest = PathBuf::from(expand(&a.skills.dir)).join(src.file_name().unwrap());
    if dest.exists() && !dest.join(MARKER).exists() {
        bail!("{} already has its own skill named '{name}' (not made by this app): left alone", a.name);
    }
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    copy_dir(&src, &dest)?;
    fs::write(dest.join(MARKER), "Copied from the Agent Command Board library. Edit the library copy; reinstall to update.\n")?;
    Ok(dest)
}

/// Removes a copy this app installed (never a skill the user put there themselves).
pub fn uninstall(name: &str, a: &Adapter) -> Result<()> {
    let dest = PathBuf::from(expand(&a.skills.dir)).join(valid_name(name)?);
    if !dest.exists() {
        return Ok(());
    }
    if !dest.join(MARKER).exists() {
        bail!("'{name}' in {} was not installed by this app: left alone", a.name);
    }
    fs::remove_dir_all(dest)?;
    Ok(())
}

pub(crate) fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t)?;
        } else {
            fs::copy(&p, &t)?;
        }
    }
    Ok(())
}

pub fn notes(paths: &Paths, board: Option<&crate::board::Board>) -> Vec<Note> {
    let mut out = vec![];
    let mut dirs = vec![(paths.notes_dir(), "library".to_string())];
    if let Some(b) = board {
        dirs.push((b.notes_dir(), b.name.clone()));
    }
    for (dir, scope) in dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "md") {
                continue;
            }
            let text = fs::read_to_string(&p).unwrap_or_default();
            let title = text.lines().find(|l| l.starts_with('#')).map(|l| l.trim_start_matches('#').trim().to_string()).unwrap_or_default();
            let modified = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            out.push(Note { name: e.file_name().to_string_lossy().to_string(), title, tokens: estimate_tokens(&text), path: p, scope: scope.clone(), modified });
        }
    }
    out.sort_by_key(|n| std::cmp::Reverse(n.modified));
    out
}

pub fn save_note(paths: &Paths, name: &str, text: &str) -> Result<PathBuf> {
    let mut n: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
    if n.is_empty() {
        bail!("note name needed");
    }
    if !n.ends_with(".md") {
        n.push_str(".md");
    }
    fs::create_dir_all(paths.notes_dir())?;
    let f = paths.notes_dir().join(n);
    fs::write(&f, text)?;
    Ok(f)
}

/// Lines for a prompt: where each picked skill is for this agent (its installed copy, else the library copy).
pub fn skills_block(picked: &[Skill], a: Option<&Adapter>) -> String {
    picked
        .iter()
        .map(|s| {
            let folder = s.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let path = a
                .filter(|a| !a.skills.dir.is_empty())
                .map(|a| PathBuf::from(expand(&a.skills.dir)).join(&folder).join("SKILL.md"))
                .filter(|p| p.is_file())
                .unwrap_or_else(|| s.file.clone());
            format!("- {}: {} ({})", s.name, s.description, path.display())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn front_matter_and_names() {
        let (n, d) = front_matter("---\nname: my-skill\ndescription: \"Does X\"\n---\nbody");
        assert_eq!((n.as_str(), d.as_str()), ("my-skill", "Does X"));
        assert_eq!(strip_front_matter("---\nname: a\n---\nbody"), "body");
        assert!(valid_name("Bad Name!").is_err());
        assert_eq!(valid_name("Good Name").unwrap(), "good-name");
        for (n, t) in STARTERS {
            assert_eq!(front_matter(t).0, *n);
        }
    }
}
