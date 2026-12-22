//! Opening a command in the operating system's own terminal (when the user prefers it to the app's tabs).
//! A small launcher script carries the folder, environment and arguments, so any prompt text survives quoting:
//! Windows: PowerShell script in Windows Terminal (or a console window); macOS: Terminal.app; Linux: the first
//! terminal found (x-terminal-emulator, gnome-terminal, konsole, kitty, alacritty, xfce4-terminal, xterm).

use anyhow::{anyhow, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn script_dir() -> PathBuf {
    let d = std::env::temp_dir().join("agent-command-board-launch");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn stamp() -> String {
    format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
}

/// PowerShell single-quoted literal.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
/// One argument quoted for a Windows command line (the rules programs' C runtimes use to split it back):
/// quotes become `\"`, backslashes before a quote or the closing quote are doubled.
pub fn win_quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '\n', '\r', '"', '\u{0b}']) {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for ch in a.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(ch);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}
/// POSIX shell single-quoted literal.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Opens `program args` in a new terminal window or tab, in `cwd`, with extra `env`. Returns a short description.
pub fn open_external(cwd: &Path, program: &str, args: &[String], env: &BTreeMap<String, String>, title: &str) -> Result<String> {
    if cfg!(windows) {
        open_windows(cwd, program, args, env, title)
    } else if cfg!(target_os = "macos") {
        open_mac(cwd, program, args, env)
    } else {
        open_linux(cwd, program, args, env, title)
    }
}

fn open_windows(cwd: &Path, program: &str, args: &[String], env: &BTreeMap<String, String>, title: &str) -> Result<String> {
    let mut s = String::from("$ErrorActionPreference = 'Continue'\r\n");
    s += &format!("$Host.UI.RawUI.WindowTitle = {}\r\n", ps_quote(title));
    s += &format!("Set-Location -LiteralPath {}\r\n", ps_quote(&cwd.display().to_string()));
    for (k, v) in env {
        if v.is_empty() {
            s += &format!("Remove-Item Env:{k} -ErrorAction SilentlyContinue\r\n");
        } else {
            s += &format!("$env:{k} = {}\r\n", ps_quote(v));
        }
    }
    if !program.is_empty() {
        // Not `& program args`: Windows PowerShell 5.1 drops the escaping of `"` inside arguments it passes to
        // programs, so a prompt with quotes arrives split into many arguments. Build the command line with the
        // standard Windows rules here and start the program directly, in this console, waiting for it.
        let line: Vec<String> = args.iter().map(|a| win_quote(a)).collect();
        s += "$psi = New-Object System.Diagnostics.ProcessStartInfo\r\n";
        s += &format!("$psi.FileName = {}\r\n", ps_quote(program));
        s += &format!("$psi.Arguments = {}\r\n", ps_quote(&line.join(" ")));
        s += "$psi.UseShellExecute = $false\r\n";
        s += "$psi.WorkingDirectory = (Get-Location).Path\r\n";
        s += "$proc = [System.Diagnostics.Process]::Start($psi)\r\n";
        s += "$proc.WaitForExit()\r\n";
    }
    let f = script_dir().join(format!("launch-{}.ps1", stamp()));
    // UTF-8 with BOM so Windows PowerShell 5.1 reads non-ASCII prompt text correctly.
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(s.as_bytes());
    std::fs::write(&f, bytes)?;
    let shell = if which::which("pwsh").is_ok() { "pwsh" } else { "powershell" };
    let ps_args = ["-NoLogo", "-NoExit", "-ExecutionPolicy", "Bypass", "-File"];
    if let Ok(wt) = which::which("wt") {
        let mut c = Command::new(wt);
        c.args(["-w", "agent-command-board", "new-tab", "-d"]).arg(cwd).args(["--title", title, "--", shell]).args(ps_args).arg(&f);
        c.spawn()?;
        return Ok(format!("opened a Windows Terminal tab '{title}'"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(shell);
        c.args(ps_args).arg(&f).current_dir(cwd).creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
        c.spawn()?;
    }
    Ok(format!("opened a PowerShell window '{title}'"))
}

fn sh_script(cwd: &Path, program: &str, args: &[String], env: &BTreeMap<String, String>) -> String {
    let mut s = String::from("#!/bin/sh\n");
    s += &format!("cd {} || exit 1\n", sh_quote(&cwd.display().to_string()));
    for (k, v) in env {
        if v.is_empty() {
            s += &format!("unset {k}\n");
        } else {
            s += &format!("export {k}={}\n", sh_quote(v));
        }
    }
    if !program.is_empty() {
        let argv: Vec<String> = args.iter().map(|a| sh_quote(a)).collect();
        s += &format!("{} {}\n", sh_quote(program), argv.join(" "));
    }
    s += "exec \"${SHELL:-/bin/sh}\"\n";
    s
}

fn write_exec(name: &str, body: &str) -> Result<PathBuf> {
    let f = script_dir().join(name);
    std::fs::write(&f, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(f)
}

fn open_mac(cwd: &Path, program: &str, args: &[String], env: &BTreeMap<String, String>) -> Result<String> {
    let f = write_exec(&format!("launch-{}.command", stamp()), &sh_script(cwd, program, args, env))?;
    Command::new("open").args(["-a", "Terminal"]).arg(&f).spawn()?;
    Ok("opened Terminal".into())
}

fn open_linux(cwd: &Path, program: &str, args: &[String], env: &BTreeMap<String, String>, title: &str) -> Result<String> {
    let f = write_exec(&format!("launch-{}.sh", stamp()), &sh_script(cwd, program, args, env))?;
    let fs = f.display().to_string();
    let candidates: Vec<(&str, Vec<String>)> = vec![
        ("x-terminal-emulator", vec!["-e".into(), fs.clone()]),
        ("gnome-terminal", vec!["--title".into(), title.into(), "--".into(), fs.clone()]),
        ("konsole", vec!["-e".into(), fs.clone()]),
        ("kitty", vec!["--title".into(), title.into(), fs.clone()]),
        ("alacritty", vec!["-e".into(), fs.clone()]),
        ("wezterm", vec!["start".into(), "--".into(), fs.clone()]),
        ("xfce4-terminal", vec!["-x".into(), fs.clone()]),
        ("xterm", vec!["-e".into(), fs.clone()]),
    ];
    for (t, a) in candidates {
        if which::which(t).is_ok() {
            Command::new(t).args(&a).current_dir(cwd).spawn()?;
            return Ok(format!("opened {t}"));
        }
    }
    Err(anyhow!("no terminal program found; switch to the built-in terminal in Settings"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_quoting_keeps_prompts_whole() {
        assert_eq!(win_quote("plain"), "plain");
        assert_eq!(win_quote(""), "\"\"");
        assert_eq!(win_quote("two words"), "\"two words\"");
        assert_eq!(win_quote(r#"say "hi" now"#), r#""say \"hi\" now""#);
        assert_eq!(win_quote(r"C:\my dir\"), r#""C:\my dir\\""#);
        assert_eq!(win_quote(r#"a\"b"#), r#""a\\\"b""#);
    }
    #[test]
    fn quoting() {
        assert_eq!(ps_quote("it's \"x\"; y"), "'it''s \"x\"; y'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
    }
}
