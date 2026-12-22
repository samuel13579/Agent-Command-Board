//! Who can post on a board: agents (each with a short code used in the log), the human and the board tool itself.
//!
//! Log lines carry a short code (`cl`, `cx`, `ag`, `hu`, `bd`, ...). Commands accept either the code or the name.
//! The built-in three keep the codes the original PowerShell tool uses, so existing boards read the same.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Member {
    pub code: String,
    pub name: String,
    /// Agents vote; the human and the board tool do not.
    pub voter: bool,
    /// Extra names that resolve to this member (e.g. `agy` for antigravity).
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Roster {
    pub members: Vec<Member>,
    /// The human's display name; `@<name>` in a question counts as addressed to the human.
    pub human_name: String,
}

pub const HUMAN: &str = "hu";
pub const BOARD: &str = "bd";

/// Names accepted by existing board tools even without an installed adapter.
pub fn legacy_aliases(name: &str) -> &'static [&'static str] {
    match name {
        "antigravity" => &["agy"],
        _ => &[],
    }
}

impl Roster {
    /// The three agents the original tool knows, plus the human and the board.
    pub fn classic() -> Self {
        let mut r = Roster { members: vec![], human_name: "human".into() };
        r.add_agent("cl", "claude", &[]);
        r.add_agent("cx", "codex", &[]);
        r.add_agent("ag", "antigravity", legacy_aliases("antigravity"));
        r
    }

    /// Only the human and the board: agents are added from settings.
    pub fn empty(human_name: &str) -> Self {
        Roster { members: vec![], human_name: if human_name.trim().is_empty() { "human".into() } else { human_name.trim().to_string() } }
    }

    pub fn add_agent(&mut self, code: &str, name: &str, aliases: &[&str]) {
        let code = code.to_ascii_lowercase();
        if self.members.iter().any(|m| m.code == code) {
            return;
        }
        self.members.push(Member {
            code,
            name: name.to_ascii_lowercase(),
            voter: true,
            aliases: aliases.iter().map(|a| a.to_ascii_lowercase()).collect(),
        });
    }

    /// Code for a name, alias or code (case-insensitive). `human`/`hu` and `board`/`bd` always resolve.
    pub fn code(&self, who: &str) -> Option<String> {
        let w = who.trim().to_ascii_lowercase();
        if w.is_empty() {
            return None;
        }
        if w == HUMAN || w == "human" || w == self.human_name.to_ascii_lowercase() {
            return Some(HUMAN.into());
        }
        if w == BOARD || w == "board" {
            return Some(BOARD.into());
        }
        self.members
            .iter()
            .find(|m| m.code == w || m.name == w || m.aliases.contains(&w))
            .map(|m| m.code.clone())
    }

    /// Display name for a code; unknown codes are shown as they are.
    pub fn name(&self, code: &str) -> String {
        match code {
            HUMAN => "human".into(),
            BOARD => "board".into(),
            _ => self.members.iter().find(|m| m.code == code).map(|m| m.name.clone()).unwrap_or_else(|| code.to_string()),
        }
    }

    pub fn voters(&self) -> Vec<String> {
        self.members.iter().filter(|m| m.voter).map(|m| m.code.clone()).collect()
    }

    pub fn is_agent(&self, code: &str) -> bool {
        self.members.iter().any(|m| m.code == code)
    }

    /// Keeps only the agents whose code or name is listed (a board's `agents:` line), in that order.
    pub fn restricted_to(&self, list: &[String]) -> Roster {
        let mut r = Roster { members: vec![], human_name: self.human_name.clone() };
        for item in list {
            if let Some(c) = self.code(item) {
                if let Some(m) = self.members.iter().find(|m| m.code == c) {
                    if !r.members.iter().any(|x| x.code == c) {
                        r.members.push(m.clone());
                    }
                }
            } else if item.len() >= 2 && item.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                // An agent this install doesn't know yet: keep its code so votes still count it.
                r.members.push(Member { code: item.to_ascii_lowercase(), name: item.to_ascii_lowercase(), voter: true, aliases: vec![] });
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_names_codes_aliases() {
        let r = Roster::classic();
        assert_eq!(r.code("Claude").as_deref(), Some("cl"));
        assert_eq!(r.code("agy").as_deref(), Some("ag"));
        assert_eq!(r.code("hu").as_deref(), Some("hu"));
        assert_eq!(r.code("nobody"), None);
        assert_eq!(r.name("cx"), "codex");
        assert_eq!(r.voters(), vec!["cl", "cx", "ag"]);
    }
}
