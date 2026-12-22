//! Reading a terminal's recent output: strip colour codes and spot "waiting for your approval" prompts.

use regex::Regex;
use std::sync::LazyLock;

/// Cursor moves to a new row (`ESC[row;colH`, `ESC[nE`...): a full-screen repaint is made of these, so they count as
/// line breaks.
static ROW_MOVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[\d*(;\d*)?[Hf]|\x1b\[\d*[EF]|\x1b\[2J").unwrap());

static ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b\[[0-9;?<>=!]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[PX^_][^\x1b]*\x1b\\|\x1b[()*+][0-9A-Za-z]|\x1b[=>78DEHMNOZc]").unwrap()
});

/// Prompts most coding agents show when they wait for a yes/no from you.
pub const COMMON_APPROVAL: &[&str] = &[
    r"(?i)do you want to (proceed|continue|allow|run|make|apply|create|edit|delete)",
    r"(?i)\b(allow|approve|permit) (this|the|once|command|execution|tool|edit|action)\b",
    r"(?i)(waiting for|requires?|needs?) (your )?(approval|confirmation|permission)",
    r"(?i)\[(y/n|y/N|Y/n)\]|\((y/n|yes/no)\)",
    r"(?i)yes,? and (don't|do not) ask again",
    r"(?i)press enter to (confirm|approve|continue)",
];

/// Text without escape sequences, carriage returns folded the way a terminal shows them.
pub fn plain(raw: &str) -> String {
    let s = ROW_MOVE.replace_all(raw, "\n");
    let s = ANSI.replace_all(&s, "");
    s.split('\n')
        .map(|l| l.rsplit('\r').find(|p| !p.trim().is_empty()).unwrap_or("").trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compiled patterns: the common ones plus a tool's own.
pub fn approval_patterns(extra: &[String]) -> Vec<Regex> {
    COMMON_APPROVAL.iter().map(|p| p.to_string()).chain(extra.iter().cloned()).filter_map(|p| Regex::new(&p).ok()).collect()
}

/// How many of the last non-empty lines may sit below the question (the answer choices and a footer).
const BELOW: usize = 10;

/// The line asking for approval, if the bottom of the screen shows one.
pub fn needs_approval(tail_raw: &str, patterns: &[Regex]) -> Option<String> {
    let text = plain(tail_raw);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(BELOW);
    for l in lines[start..].iter().rev() {
        if patterns.iter().any(|p| p.is_match(l)) {
            let t: String = l.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '?' && c != '(' && c != ')').chars().take(160).collect();
            return Some(t);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_prompts_through_colour_codes() {
        let p = approval_patterns(&[]);
        let claude = "\x1b[1m\x1b[38;5;214mBash command\x1b[0m\r\n  npm install\r\n\x1b[2mDo you want to proceed?\x1b[0m\r\n\x1b[36m❯ 1. Yes\x1b[0m\r\n  2. No\r\n";
        assert_eq!(needs_approval(claude, &p).as_deref(), Some("Do you want to proceed?"));
        assert!(needs_approval("Overwrite file? [y/N] ", &p).is_some());
        assert!(needs_approval("Compiling... done.\r\nAll 12 tests passed\r\n> ", &p).is_none());
        let codex = approval_patterns(&["Would you like to (run|make|apply)".to_string()]);
        assert!(needs_approval("Would you like to run the following command?\n  $ cargo test", &codex).is_some());
    }

    #[test]
    fn an_answered_prompt_scrolled_up_no_longer_counts() {
        let p = approval_patterns(&[]);
        // A Windows console repaint: cursor home, then the whole screen with the answered question in the middle.
        let after = "\x1b[?25l\x1b[HWrite file hello.md\x1b[K\r\nDo you want to proceed?\x1b[K\r\n> 1. Yes\r\n  2. No\r\n1\r\napproved.\r\n> bb done\r\nposted 12\r\nAlso: usage\r\n> bb bye\r\nposted 13\r\nFINISHED.\r\n";
        assert!(needs_approval(after, &p).is_none());
        assert_eq!(plain("a\x1b[5;1Hb"), "a\nb");
    }

    #[test]
    fn carriage_returns_keep_the_last_text() {
        assert_eq!(plain("50%\r75%\r100%\nok"), "100%\nok");
    }

    #[test]
    fn antigravity_approval_and_question_prompts() {
        let a = crate::adapters::parse(include_str!("../../../adapters/antigravity.toml")).unwrap();
        let p = approval_patterns(&a.launch.approval_patterns);
        assert!(needs_approval("1. Yes, allow once\n2. Yes, and always allow 'bb.cmd'\n3. No, deny access\n", &p).is_some());
        assert!(needs_approval("Yes, run command\nNo, reject", &p).is_some());
        assert!(needs_approval("Accept this file edit?\n1. Yes, accept this change\n2. No, reject this change", &p).is_some());
        assert!(needs_approval("Which option do you prefer?\nYour answer: ", &p).is_some());
        assert!(needs_approval("Compiled 12 crates\nAll tests passed", &p).is_none());
    }
}
