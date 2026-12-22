//! Pictures pasted into the app (Ctrl+V of a screenshot or a copied image). Each one is saved as a temporary file so
//! agents, which can only open files, get a path to look at. Old ones are cleaned up by themselves.

use crate::boards::{err, Res};
use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tauri::ipc::{InvokeBody, Request};
use tauri::State;

const MAX_PASTE: usize = 30_000_000;
const KEEP: Duration = Duration::from_secs(14 * 24 * 3600);
const PREFIX: &str = "pasted-";

/// The file type, from the picture's own first bytes (never from what the clipboard claims).
fn image_ext(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("gif")
    } else if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some("webp")
    } else if b.starts_with(b"BM") {
        Some("bmp")
    } else {
        None
    }
}

/// Deletes pictures this module saved more than `keep` ago. Anything else in the folder is left alone.
fn prune(dir: &Path, keep: Duration) {
    let Some(cutoff) = SystemTime::now().checked_sub(keep) else { return };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = e.file_name().to_string_lossy().starts_with(PREFIX);
        let old = e.metadata().is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t < cutoff));
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn save(dir: &Path, bytes: &[u8]) -> Res<PathBuf> {
    use std::io::Write;
    if bytes.len() > MAX_PASTE {
        return Err("that picture is too large to paste (30 MB at most)".into());
    }
    let ext = image_ext(bytes).ok_or("the clipboard does not hold a picture this app can read (PNG, JPEG, GIF, WebP or BMP)")?;
    std::fs::create_dir_all(dir).map_err(err)?;
    prune(dir, KEEP);
    let stamp = chrono::Local::now().format("%m%d-%H%M%S").to_string();
    for n in 1..1000 {
        let name = if n == 1 { format!("{PREFIX}{stamp}.{ext}") } else { format!("{PREFIX}{stamp}-{n}.{ext}") };
        let path = dir.join(name);
        // create_new: two pictures pasted in the same second never overwrite each other.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => return f.write_all(bytes).map(|_| path).map_err(err),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        }
    }
    Err("could not find a free file name for the picture".into())
}

/// Saves a pasted picture (the request body is its raw bytes) and returns the file's path.
#[tauri::command]
pub fn save_pasted_image(st: State<AppState>, request: Request) -> Res<String> {
    let bytes = match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        // The page falls back to JSON when the fast channel is not available: the bytes come as a list of numbers.
        InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(err)?,
    };
    save(&st.paths.pasted_dir(), &bytes).map(|p| p.display().to_string())
}

/// Opens the system's own "select an area" screenshot tool; the picture lands on the clipboard, ready to paste.
#[tauri::command]
pub async fn take_screenshot() -> Res<()> {
    #[cfg(windows)]
    let r = std::process::Command::new("explorer.exe").arg("ms-screenclip:").spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("screencapture").args(["-i", "-c"]).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r: std::io::Result<std::process::Child> = Err(std::io::Error::other("use your system's screenshot key, copy the picture, then paste it here"));
    let mut child = r.map_err(err)?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("acb-pasted-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn saves_pictures_and_refuses_the_rest() {
        let d = scratch("save");
        let png = b"\x89PNG\r\n\x1a\nrest";
        let a = save(&d, png).unwrap();
        let b = save(&d, png).unwrap();
        assert_ne!(a, b, "same second, two files");
        assert_eq!(a.extension().unwrap(), "png");
        assert_eq!(std::fs::read(&b).unwrap(), png);
        assert_eq!(save(&d, &[0xff, 0xd8, 0xff, 0xe0]).unwrap().extension().unwrap(), "jpg");
        assert!(save(&d, b"<svg onload=x>").is_err());
        assert!(save(&d, b"").is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn prunes_only_its_own_old_files() {
        let d = scratch("prune");
        std::fs::create_dir_all(&d).unwrap();
        for f in ["pasted-old.png", "mine.png"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        prune(&d, KEEP);
        assert!(d.join("pasted-old.png").exists(), "recent pictures stay");
        std::thread::sleep(Duration::from_millis(30));
        prune(&d, Duration::from_millis(1));
        assert!(!d.join("pasted-old.png").exists());
        assert!(d.join("mine.png").exists(), "files the user put there stay");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
