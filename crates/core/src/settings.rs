//! Where things live, and the user's choices.
//!
//! Config folder: `ACB_HOME` if set; else `<exe folder>/data` when a file named `portable` sits next to the
//! program; else the OS standard (Windows `%APPDATA%\agent-command-board`, macOS
//! `~/Library/Application Support/agent-command-board`, Linux `~/.config/agent-command-board`).

use crate::roster::Roster;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
}

impl Paths {
    pub fn detect() -> Paths {
        if let Ok(h) = std::env::var("ACB_HOME") {
            if !h.trim().is_empty() {
                return Paths { config: PathBuf::from(h) };
            }
        }
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            if dir.join("portable").exists() {
                return Paths { config: dir.join("data") };
            }
        }
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        Self::in_base(&base)
    }
    /// Until the app has copied an earlier version's folder, keep reading that one.
    fn in_base(base: &Path) -> Paths {
        let (new, old) = (base.join(crate::APP_DIR), base.join(crate::OLD_APP_DIR));
        Paths { config: if !new.exists() && old.join("settings.json").is_file() { old } else { new } }
    }
    /// Copies the settings folder of a version from before the rename to its new place. The old folder stays as a
    /// backup. Called when the app starts; does nothing for a new install, `ACB_HOME` or a portable copy.
    pub fn adopt_old_folder(self) -> Paths {
        if self.config.file_name().is_none_or(|n| n != crate::OLD_APP_DIR) {
            return self;
        }
        let new = self.config.with_file_name(crate::APP_DIR);
        let tmp = self.config.with_file_name(format!("{}.copying-{}", crate::APP_DIR, std::process::id()));
        // Copy beside it, then rename: a half-finished copy is never used.
        match crate::library::copy_dir(&self.config, &tmp).and_then(|_| Ok(std::fs::rename(&tmp, &new)?)) {
            Ok(()) => Paths { config: new },
            Err(e) => {
                eprintln!("could not copy the old settings folder: {e}");
                self
            }
        }
    }
    pub fn at(dir: impl Into<PathBuf>) -> Paths {
        Paths { config: dir.into() }
    }
    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.json")
    }
    pub fn adapters_dir(&self) -> PathBuf {
        self.config.join("adapters")
    }
    pub fn templates_dir(&self) -> PathBuf {
        self.config.join("templates")
    }
    pub fn skills_dir(&self) -> PathBuf {
        self.config.join("library").join("skills")
    }
    pub fn notes_dir(&self) -> PathBuf {
        self.config.join("library").join("notes")
    }
    pub fn pending_dir(&self) -> PathBuf {
        self.config.join("pending")
    }
    pub fn chats_dir(&self) -> PathBuf {
        self.config.join("chats")
    }
    /// Pictures pasted into the app; temporary, old ones are removed.
    pub fn pasted_dir(&self) -> PathBuf {
        self.config.join("pasted")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.config.join("logs")
    }
}

/// One agent on the user's team: which adapter, its board code, and its default model / thinking level.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AgentSlot {
    pub adapter: String,
    pub code: String,
    pub enabled: bool,
    pub model: String,
    pub effort: String,
    /// For agents driven by a local server: its address (empty = the server's default).
    pub endpoint: String,
    /// Full path to the program when it isn't on PATH.
    pub exe: String,
}

/// A model server the user linked by hand (any OpenAI-compatible address, local or remote).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomServer {
    pub id: String,
    pub name: String,
    pub base_url: String,
    /// `openai` or `ollama`
    pub api: String,
    /// Name of an environment variable holding its key (never the key itself).
    pub key_env: String,
    /// true if it bills per token
    pub paid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum PaidPolicy {
    /// Never start anything that would bill per token (API keys, paid fallbacks).
    Block,
    /// Ask first.
    Warn,
    /// No checks.
    Allow,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Folder holding the boards.
    pub boards_dir: String,
    /// How agents should call you ("human" if empty).
    pub user_name: String,
    pub agents: Vec<AgentSlot>,
    pub paid_policy: PaidPolicy,
    /// `builtin` (terminal tabs inside the app) or `external` (the OS terminal).
    pub terminal: String,
    /// `dark`, `light` or `system`
    pub theme: String,
    pub font_size: u32,
    /// Action id -> key combination; missing = default.
    pub keybindings: BTreeMap<String, String>,
    /// Template used when you dispatch.
    pub template: String,
    /// Rule blocks added to every prompt (ids from the rules file).
    pub rules: Vec<String>,
    pub notifications: bool,
    pub muted_notices: Vec<String>,
    pub muted_boards: Vec<String>,
    pub categories: Vec<String>,
    /// Finished the setup wizard.
    pub onboarded: bool,
    /// Server id -> address, when not the default.
    pub endpoints: BTreeMap<String, String>,
    pub custom_servers: Vec<CustomServer>,
    /// Skills attached to every dispatch.
    pub default_skills: Vec<String>,
    /// Model picked last per adapter (the dispatch bar remembers it).
    pub last_models: BTreeMap<String, String>,
    pub last_efforts: BTreeMap<String, String>,
    /// Start the app hidden in the tray when the computer starts (set by the user).
    pub start_minimized: bool,
    /// Closing the window keeps the app in the tray (notifications keep coming).
    pub close_to_tray: bool,
    /// Agents ticked last time in the dispatch panel, the head picked, and whether the head also works.
    pub last_picks: Vec<String>,
    pub last_head: String,
    pub last_head_works: bool,
    /// Permission mode picked last per adapter.
    pub last_permissions: BTreeMap<String, String>,
    /// Offer permission modes that skip approvals (`bypassPermissions`, `--yolo`...). Off by default.
    pub allow_risky_permissions: bool,
    /// Minutes after which an idle agent session counts as stale: its prompt cache has expired, so continuing it
    /// re-reads the whole history at full price. Finished sessions that idle this long are closed, and a new task
    /// starts a fresh session instead of reusing a stale one. 0 = never.
    pub stale_minutes: u32,
    /// Flash the terminal tab and notify when an agent waits for you to approve something.
    pub approval_alerts: bool,
    /// Documents used or opened lately, newest first (the dispatch panel offers them as quick references).
    pub recent_docs: Vec<String>,
    /// Board name -> skills / note files ticked last time in the dispatch panel for that board.
    pub last_skills: BTreeMap<String, Vec<String>>,
    pub last_notes: BTreeMap<String, Vec<String>>,
    /// Agents check back in on the board every this many minutes while working (todo, usage, status). 0 = off.
    pub pulse_minutes: u32,
    /// Agent (adapter id) -> its own pulse minutes (0 = off for that agent); missing = `pulse_minutes`.
    pub pulse_overrides: BTreeMap<String, u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            boards_dir: default_boards_dir().display().to_string(),
            user_name: String::new(),
            agents: vec![],
            paid_policy: PaidPolicy::Block,
            terminal: "builtin".into(),
            theme: "dark".into(),
            font_size: 14,
            keybindings: BTreeMap::new(),
            template: "team".into(),
            rules: ["try-steps", "plain-done", "stay-in-scope", "ask-before-delete", "no-commit", "runreq", "short-records"].iter().map(|s| s.to_string()).collect(),
            notifications: true,
            muted_notices: vec![],
            muted_boards: vec![],
            categories: crate::dispatch::CATEGORIES.iter().map(|c| c.to_string()).collect(),
            onboarded: false,
            endpoints: BTreeMap::new(),
            custom_servers: vec![],
            default_skills: vec![],
            last_models: BTreeMap::new(),
            last_efforts: BTreeMap::new(),
            start_minimized: false,
            close_to_tray: true,
            last_picks: vec![],
            last_head: String::new(),
            last_head_works: true,
            last_permissions: BTreeMap::new(),
            allow_risky_permissions: false,
            stale_minutes: 5,
            approval_alerts: true,
            recent_docs: vec![],
            last_skills: BTreeMap::new(),
            last_notes: BTreeMap::new(),
            pulse_minutes: 5,
            pulse_overrides: BTreeMap::new(),
        }
    }
}

pub fn default_boards_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("ai-boards")
}

impl Settings {
    pub fn load(paths: &Paths) -> Settings {
        let (settings, warning) = Self::load_checked(paths);
        if let Some(warning) = warning {
            eprintln!("{warning}");
        }
        settings
    }

    pub fn load_checked(paths: &Paths) -> (Self, Option<String>) {
        match Self::read_checked(paths) {
            Ok(result) => result,
            Err(_) => (
                Self::default(),
                Some(
                    "Could not read or back up settings.json. Using defaults. Saving is blocked until the file can be read and backed up."
                        .into(),
                ),
            ),
        }
    }

    /// Never include invalid JSON (possibly containing credentials) in diagnostics.
    fn read_checked(paths: &Paths) -> Result<(Self, Option<String>)> {
        use std::io::{ErrorKind, Write};
        let path = paths.settings_file();
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(e.into()),
        };
        if let Ok(settings) = serde_json::from_slice(&bytes) {
            return Ok((settings, None));
        }
        for i in 0..1000 {
            let backup = path.with_extension(format!("invalid-{i}.json"));
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&backup) {
                Ok(mut file) => {
                    file.write_all(&bytes)?;
                    file.sync_all()?;
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    if std::fs::read(&backup)? != bytes {
                        continue;
                    }
                }
                Err(e) => return Err(e.into()),
            }
            return Ok((Self::default(), Some(format!("Settings could not be parsed. Using defaults. A copy is at {}. To restore, repair the copy and save it as settings.json with the app closed.", backup.display()))));
        }
        anyhow::bail!("No available settings backup name")
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        std::fs::create_dir_all(&paths.config)?;
        // Recheck on save in case another program changed the file after startup.
        Self::read_checked(paths)?;
        let tmp = paths.settings_file().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, paths.settings_file())?;
        Ok(())
    }

    /// Categories are single words in the assignment record and in the prompt.
    pub fn work_categories(&self) -> Vec<String> {
        let mut result = Vec::new();
        for raw in &self.categories {
            let word = raw.trim().to_ascii_lowercase();
            if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) && !result.contains(&word) {
                result.push(word);
            }
        }
        if result.is_empty() {
            return crate::dispatch::CATEGORIES.iter().map(|c| c.to_string()).collect();
        }
        result
    }

    pub fn human_name(&self) -> String {
        if self.user_name.trim().is_empty() {
            "human".into()
        } else {
            self.user_name.trim().to_string()
        }
    }

    /// The agents on the team, as board codes: the classic three when the boards folder has the original tool,
    /// then every enabled agent.
    pub fn roster(&self) -> Roster {
        let mut r = Roster::empty(&self.human_name());
        // Boards from the original tool always have its three agents (its bb.ps1 knows only them).
        if Path::new(&self.boards_dir).join("_tool").join("bb-lib.ps1").is_file() {
            r.members = Roster::classic().members;
        }
        for s in self.agents.iter().filter(|s| s.enabled) {
            r.add_agent(&s.code, &s.adapter, crate::roster::legacy_aliases(&s.adapter));
        }
        r
    }

    /// The roster for one board: its PROJECT.md `agents:` line wins when present.
    pub fn roster_for(&self, board: &crate::board::Board) -> Roster {
        let all = self.roster();
        if board.agents.is_empty() {
            all
        } else {
            all.restricted_to(&board.agents)
        }
    }

    /// Minutes between board check-ins for one agent (0 = off).
    pub fn pulse_for(&self, adapter: &str) -> u32 {
        self.pulse_overrides.get(adapter).copied().unwrap_or(self.pulse_minutes)
    }

    pub fn slot(&self, adapter: &str) -> Option<&AgentSlot> {
        self.agents.iter().find(|s| s.adapter == adapter)
    }

    pub fn home(&self) -> crate::board::Home {
        crate::board::Home::new(&self.boards_dir)
    }

    /// Endpoint for a server adapter (user override or its default).
    pub fn endpoint_for(&self, server: &crate::adapters::Adapter) -> String {
        self.endpoints.get(&server.id).cloned().or_else(|| server.server.as_ref().map(|s| s.base_url.clone())).unwrap_or_default()
    }

    /// True when the original PowerShell board tool lives in the boards folder (bots keep using its bb.cmd).
    pub fn legacy_tool(&self) -> bool {
        Path::new(&self.boards_dir).join("_tool").join("bb.ps1").is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrupt_settings_are_preserved_before_save() {
        let dir = std::env::temp_dir().join(format!("acb-settings-{}-{}", std::process::id(), chrono::Utc::now().timestamp_micros()));
        std::fs::create_dir(&dir).unwrap();
        let paths = Paths::at(&dir);
        std::fs::write(paths.settings_file(), b"private\xff").unwrap();
        let (settings, warning) = Settings::load_checked(&paths);
        let warning = warning.unwrap();
        assert!(warning.contains("invalid-0") && !warning.contains("private"));
        std::fs::write(paths.settings_file(), b"{").unwrap();
        settings.save(&paths).unwrap();
        assert_eq!(std::fs::read(dir.join("settings.invalid-0.json")).unwrap(), b"private\xff");
        assert_eq!(std::fs::read(dir.join("settings.invalid-1.json")).unwrap(), b"{");
        assert!(Settings::load_checked(&paths).1.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn settings_from_before_the_rename_carry_over() {
        let base = std::env::temp_dir().join(format!("acb-rename-{}", std::process::id()));
        let old = base.join(crate::OLD_APP_DIR);
        assert_eq!(Paths::in_base(&base).config, base.join(crate::APP_DIR));
        std::fs::create_dir_all(old.join("library")).unwrap();
        std::fs::write(old.join("settings.json"), r#"{"user_name":"Ann"}"#).unwrap();
        std::fs::write(old.join("library").join("a.md"), "note").unwrap();
        assert_eq!(Paths::in_base(&base).config, old);
        let p = Paths::in_base(&base).adopt_old_folder();
        assert_eq!(p.config, base.join(crate::APP_DIR));
        assert_eq!(Settings::load(&p).user_name, "Ann");
        assert!(p.config.join("library").join("a.md").is_file() && old.join("settings.json").is_file());
        assert_eq!(Paths::in_base(&base).config, p.config);
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn roster_from_slots() {
        let mut s = Settings { boards_dir: "/nonexistent".into(), ..Default::default() };
        s.agents.push(AgentSlot { adapter: "claude".into(), code: "cl".into(), enabled: true, ..Default::default() });
        s.agents.push(AgentSlot { adapter: "aider".into(), code: "ai".into(), enabled: false, ..Default::default() });
        let r = s.roster();
        assert_eq!(r.voters(), vec!["cl"]);
        assert_eq!(r.code("claude").as_deref(), Some("cl"));
    }
    #[test]
    fn pulse_defaults_to_five_minutes_with_overrides() {
        let mut s = Settings::default();
        assert_eq!(s.pulse_for("claude"), 5);
        s.pulse_overrides.insert("claude".into(), 0);
        s.pulse_overrides.insert("codex".into(), 10);
        assert_eq!((s.pulse_for("claude"), s.pulse_for("codex"), s.pulse_for("other")), (0, 10, 5));
    }
    #[test]
    fn old_settings_files_get_the_new_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(s.pulse_minutes, 5);
        assert!(s.recent_docs.is_empty());
        assert!(s.muted_boards.is_empty() && s.muted_notices.is_empty());
        let mut s = s;
        s.categories.clear();
        assert_eq!(s.work_categories(), crate::dispatch::CATEGORIES);
        s.categories = vec![" QA ".into(), "qa".into(), "bad]".into(), "sales_ops".into(), "qa-team".into()];
        assert_eq!(s.work_categories(), ["qa", "sales_ops", "qa-team"]);
    }
    #[test]
    fn legacy_boards_keep_the_classic_three() {
        let dir = std::env::temp_dir().join(format!("acb-legacy-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("_tool")).unwrap();
        std::fs::write(dir.join("_tool").join("bb-lib.ps1"), "").unwrap();
        let mut s = Settings { boards_dir: dir.display().to_string(), ..Default::default() };
        assert_eq!(s.roster().voters(), vec!["cl", "cx", "ag"]);
        s.agents.push(AgentSlot { adapter: "gemini".into(), code: "gm".into(), enabled: true, ..Default::default() });
        assert_eq!(s.roster().voters(), vec!["cl", "cx", "ag", "gm"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
