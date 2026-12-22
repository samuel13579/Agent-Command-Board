//! Core of Agent Command Board: everything that is not UI, shared by the desktop app and the `acb` CLI.
//!
//! - [`board`] / [`analysis`] / [`summary`]: the bot board file format (compatible with the original PowerShell tool)
//! - [`roster`]: agent codes and names
//! - [`settings`]: where things live and the user's choices
//! - [`adapters`] / [`detect`] / [`models`]: which AI tools exist, how to start them, which models and thinking levels
//! - [`templates`] / [`library`]: editable prompts, skills and notes
//! - [`dispatch`]: building the prompt and the command line for each agent
//! - [`track`] / [`usage`] / [`cost`]: track record, token usage, paid-usage guard

pub mod adapters;
pub mod analysis;
pub mod board;
pub mod cost;
pub mod detect;
pub mod dispatch;
pub mod library;
pub mod models;
pub mod net;
pub mod roster;
pub mod screen;
pub mod settings;
pub mod summary;
pub mod templates;
pub mod terminal;
pub mod track;
pub mod usage;

/// Display name. Kept in one place so a rename touches few files (see docs/NAMING.md).
pub const APP_NAME: &str = "Agent Command Board";
/// Folder name for settings and data.
pub const APP_DIR: &str = "agent-command-board";
/// The folder name used before the app was renamed (v0.1); copied to `APP_DIR` when the app first starts.
pub const OLD_APP_DIR: &str = "ai-command-center";
/// The command-line tool's name.
pub const CLI_NAME: &str = "acb";
