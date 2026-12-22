//! Safe local file preview protocol (`preview://` / `http://preview.localhost`) and URL rewriting
//! for Markdown and HTML documents so relative, Windows-absolute, `file:///`, and space-containing
//! images, stylesheets, scripts, and media load reliably inside the preview window.

use crate::state::AppState;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager};

const MAX_ROOTS: usize = 32;

/// Tracks which local directories and individual files the `preview://` protocol is allowed to serve.
#[derive(Default)]
pub struct PreviewScope {
    pub roots: Vec<PathBuf>,
    pub files: HashSet<PathBuf>,
    pub active_doc_dir: Option<PathBuf>,
    pub active_fallback_roots: Vec<PathBuf>,
}

impl PreviewScope {
    pub fn allow_root(&mut self, dir: &Path) {
        let Ok(canon) = std::fs::canonicalize(dir) else {
            return;
        };
        if !canon.is_dir() {
            return;
        }
        if let Some(pos) = self.roots.iter().position(|r| r == &canon) {
            self.roots.remove(pos);
        }
        self.roots.push(canon);
        if self.roots.len() > MAX_ROOTS {
            let excess = self.roots.len() - MAX_ROOTS;
            self.roots.drain(..excess);
        }
    }

    pub fn allow_file(&mut self, file: &Path) {
        let Ok(canon) = std::fs::canonicalize(file) else {
            return;
        };
        if canon.is_file() {
            self.files.insert(canon);
        }
    }

    pub fn set_active_doc(&mut self, doc_dir: Option<&Path>, fallback_roots: &[PathBuf]) {
        self.active_doc_dir = doc_dir.and_then(|d| std::fs::canonicalize(d).ok()).filter(|p| p.is_dir());
        self.active_fallback_roots = fallback_roots
            .iter()
            .filter_map(|r| std::fs::canonicalize(r).ok())
            .filter(|p| p.is_dir())
            .collect();
    }

    pub fn is_allowed(&self, canonical_path: &Path) -> bool {
        if self.files.contains(canonical_path) {
            return true;
        }
        self.roots.iter().any(|r| canonical_path.starts_with(r))
    }
}

/// Origin for the custom `preview` URI scheme on this platform.
pub fn preview_origin() -> &'static str {
    if cfg!(any(target_os = "windows", target_os = "android")) {
        "http://preview.localhost"
    } else {
        "preview://localhost"
    }
}

/// Strips Windows verbatim prefixes (`\\?\` and `\\?\UNC\`) returned by `std::fs::canonicalize()`.
pub fn strip_verbatim_prefix(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    }
}

fn is_unreserved_segment_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'~')
}

fn percent_encode_segment(seg: &str, preserve_drive_colon: bool) -> String {
    if preserve_drive_colon {
        let bytes = seg.as_bytes();
        if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return seg.to_string();
        }
    }
    let mut out = String::with_capacity(seg.len());
    for &b in seg.as_bytes() {
        if is_unreserved_segment_byte(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_upper(b >> 4));
            out.push(hex_upper(b & 0x0f));
        }
    }
    out
}

fn hex_upper(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'A' + (n - 10)) as char,
        _ => '0',
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(10 + b - b'a'),
        b'A'..=b'F' => Some(10 + b - b'A'),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Encodes a local filesystem path as a `/fs/...` preview protocol path.
pub fn path_to_preview_path(path: &Path) -> String {
    let raw = strip_verbatim_prefix(path).replace('\\', "/");
    if let Some(unc) = raw.strip_prefix("//") {
        let segs: Vec<String> = unc
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|s| percent_encode_segment(s, false))
            .collect();
        return format!("/fs/unc/{}", segs.join("/"));
    }
    let trimmed = raw.trim_start_matches('/');
    let mut segs = Vec::new();
    for (idx, seg) in trimmed.split('/').filter(|s| !s.is_empty()).enumerate() {
        segs.push(percent_encode_segment(seg, idx == 0));
    }
    format!("/fs/{}", segs.join("/"))
}

/// Full `preview://` / `http://preview.localhost` URL with an mtime cache-buster when available.
pub fn path_to_preview_url(path: &Path) -> String {
    let p = path_to_preview_path(path);
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis());
    match mtime {
        Some(v) => format!("{}{p}?v={v}", preview_origin()),
        None => format!("{}{p}", preview_origin()),
    }
}

fn is_win_drive_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// Decodes a `/fs/...` URL path back into a filesystem path. Returns `None` for non-`/fs/` paths.
pub fn preview_path_to_fs(url_path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(url_path);
    if decoded.contains('\0') {
        return None;
    }
    if let Some(unc) = decoded.strip_prefix("/fs/unc/") {
        if unc.is_empty() {
            return None;
        }
        if cfg!(windows) {
            return Some(PathBuf::from(format!(r"\\{}", unc.replace('/', r"\"))));
        } else {
            return Some(PathBuf::from(format!("/{unc}")));
        }
    }
    let rest = decoded.strip_prefix("/fs/")?;
    if rest.is_empty() {
        return None;
    }
    if is_win_drive_abs(rest) {
        Some(PathBuf::from(rest))
    } else if cfg!(windows) && rest.len() == 2 && rest.as_bytes()[0].is_ascii_alphabetic() && rest.as_bytes()[1] == b':' {
        Some(PathBuf::from(format!("{rest}/")))
    } else {
        Some(PathBuf::from(format!("/{rest}")))
    }
}

/// Splits a raw reference into `(path_part, suffix)` where `suffix` starts at the first `?` or `#`.
fn split_query_frag(s: &str) -> (&str, &str) {
    let cut = s.find(['?', '#']).unwrap_or(s.len());
    (&s[..cut], &s[cut..])
}

fn is_remote_or_special(s: &str) -> bool {
    let lower = s.trim_start().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with('#')
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
        || lower.starts_with("javascript:")
        || lower.starts_with("about:")
        || lower.starts_with("preview:")
        || lower.starts_with("asset:")
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn strip_file_scheme(s: &str) -> Option<String> {
    let lower = s.to_ascii_lowercase();
    let rest = if lower.starts_with("file://localhost/") {
        &s["file://localhost/".len()..]
    } else if lower.starts_with("file:///") {
        &s["file:///".len()..]
    } else if lower.starts_with("file://") {
        &s["file://".len()..]
    } else {
        return None;
    };
    let decoded = percent_decode(rest);
    if is_win_drive_abs(&decoded) {
        Some(decoded)
    } else if let Some(after_slash) = decoded.strip_prefix('/') {
        if is_win_drive_abs(after_slash) {
            Some(after_slash.to_string())
        } else {
            Some(format!("/{after_slash}"))
        }
    } else if lower.starts_with("file://localhost/") || lower.starts_with("file:///") {
        Some(format!("/{decoded}"))
    } else {
        // UNC-style file://server/share/path
        Some(format!(r"\\{}", decoded.replace('/', r"\")))
    }
}

fn normalize_candidate(s: &str) -> String {
    let t = s.trim();
    let t = if t.starts_with('<') && t.ends_with('>') && t.len() >= 2 {
        &t[1..t.len() - 1]
    } else {
        t
    };
    let t = t.trim();
    if let Some(after_slash) = t.strip_prefix('/') {
        if is_win_drive_abs(after_slash) {
            return after_slash.to_string();
        }
    }
    if let Some(rest) = t.strip_prefix("~/").or_else(|| t.strip_prefix(r"~\")) {
        if let Some(home) = home_dir() {
            return home.join(rest.replace('/', std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned();
        }
    }
    t.to_string()
}

fn try_existing_file(candidate: &Path) -> Option<PathBuf> {
    if candidate.is_file() {
        std::fs::canonicalize(candidate).ok()
    } else {
        None
    }
}

fn resolve_single_variant(variant: &str, base_dir: &Path, fallback_roots: &[PathBuf]) -> Option<PathBuf> {
    let norm = normalize_candidate(variant);
    if norm.is_empty() || norm.contains('\0') {
        return None;
    }
    let p = Path::new(&norm);
    if p.is_absolute() || is_win_drive_abs(&norm) || norm.starts_with(r"\\") {
        return try_existing_file(p);
    }
    let rel_norm = norm.replace('\\', "/");
    let rel_trimmed = rel_norm.trim_start_matches('/');
    // First relative to the document's own directory.
    if let Some(found) = try_existing_file(&base_dir.join(&rel_norm)) {
        return Some(found);
    }
    if rel_trimmed != rel_norm {
        if let Some(found) = try_existing_file(&base_dir.join(rel_trimmed)) {
            return Some(found);
        }
    }
    // Then fallback roots (project dir, board dir).
    for root in fallback_roots {
        if let Some(found) = try_existing_file(&root.join(rel_trimmed)) {
            return Some(found);
        }
    }
    None
}

/// Resolves a local file reference from a Markdown or HTML document against `base_dir` and `fallback_roots`.
pub fn resolve_local_ref(raw: &str, base_dir: &Path, fallback_roots: &[PathBuf]) -> Option<PathBuf> {
    let trimmed = raw.trim();
    let trimmed = if trimmed.starts_with('<') && trimmed.ends_with('>') && trimmed.len() >= 2 {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    };
    if is_remote_or_special(trimmed) {
        return None;
    }
    if let Some(fs_path) = strip_file_scheme(trimmed) {
        let (path_only, _) = split_query_frag(&fs_path);
        return resolve_single_variant(path_only, base_dir, fallback_roots)
            .or_else(|| resolve_single_variant(&fs_path, base_dir, fallback_roots));
    }
    let (path_only, _) = split_query_frag(trimmed);
    let decoded = percent_decode(path_only);
    if let Some(found) = resolve_single_variant(&decoded, base_dir, fallback_roots) {
        return Some(found);
    }
    if decoded != path_only {
        if let Some(found) = resolve_single_variant(path_only, base_dir, fallback_roots) {
            return Some(found);
        }
    }
    // Handle literal `#` or `%` in filenames where splitting at `#` truncated the name.
    if path_only.len() < trimmed.len() {
        let decoded_full = percent_decode(trimmed);
        if let Some(found) = resolve_single_variant(&decoded_full, base_dir, fallback_roots) {
            return Some(found);
        }
        if decoded_full != trimmed {
            if let Some(found) = resolve_single_variant(trimmed, base_dir, fallback_roots) {
                return Some(found);
            }
        }
    }
    None
}

// ---------- Markdown rewriting ----------

/// Checks if a line opens or closes a fenced code block (up to 3 leading spaces, then 3+ `` ` `` or `~`).
fn fence_marker(line: &str) -> Option<(char, usize)> {
    let trimmed = line.strip_prefix("   ").or_else(|| line.strip_prefix("  ")).or_else(|| line.strip_prefix(' ')).unwrap_or(line);
    let mut chars = trimmed.chars();
    let ch = chars.next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let mut count = 1;
    while chars.next() == Some(ch) {
        count += 1;
    }
    if count >= 3 {
        Some((ch, count))
    } else {
        None
    }
}

/// Parses the target and optional title inside `![alt](...)`.
/// Returns `(target, title_with_leading_space)`.
fn parse_md_link_dest(inner: &str) -> (&str, &str) {
    let t = inner.trim();
    if let Some(rest) = t.strip_prefix('<') {
        if let Some(close) = rest.find('>') {
            return (&rest[..close], rest[close + 1..].trim_end());
        }
    }
    // Check for trailing quoted or parenthesized title: `path "title"`, `path 'title'`, `path (title)`.
    if let Some(last) = t.chars().last() {
        if matches!(last, '"' | '\'' | ')') {
            let opener = if last == ')' { '(' } else { last };
            let without_last = &t[..t.len() - last.len_utf8()];
            if let Some(open_pos) = without_last.rfind(opener) {
                let prefix = &without_last[..open_pos];
                if prefix.ends_with(' ') || prefix.ends_with('\t') {
                    let target = prefix.trim_end();
                    let title_start = target.len();
                    if !target.is_empty() {
                        return (target, &t[title_start..]);
                    }
                }
            }
        }
    }
    (t, "")
}

/// Finds the matching `)` for a `(` starting at `start_idx`, respecting balanced parens and `<...>`.
fn find_matching_paren(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = open_idx + 1;
    let mut depth = 1usize;
    let mut in_angle = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'<' if depth == 1 && !in_angle => in_angle = true,
            b'>' if in_angle => in_angle = false,
            b'(' if !in_angle => depth += 1,
            b')' if !in_angle => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Rewrites `![alt](target)` images, reference definitions `[id]: target`, and raw HTML media tags
/// on a single non-code text segment.
fn rewrite_md_segment(seg: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) -> String {
    let mut out = String::with_capacity(seg.len());
    let bytes = seg.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Inline Markdown image `![alt](target)`
        if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if let Some(alt_end) = find_closing_bracket(seg, i + 1) {
                if alt_end + 1 < bytes.len() && bytes[alt_end + 1] == b'(' {
                    if let Some(paren_end) = find_matching_paren(seg, alt_end + 1) {
                        let inner = &seg[alt_end + 2..paren_end];
                        let (target, title) = parse_md_link_dest(inner);
                        if let Some(resolved) = resolve_local_ref(target, base_dir, fallback_roots) {
                            scope.allow_file(&resolved);
                            let url = path_to_preview_url(&resolved);
                            out.push_str(&seg[i..alt_end + 2]);
                            out.push_str(&url);
                            out.push_str(title);
                            out.push(')');
                            i = paren_end + 1;
                            continue;
                        }
                        out.push_str(&seg[i..=paren_end]);
                        i = paren_end + 1;
                        continue;
                    }
                }
            }
        }
        // Raw HTML media tags `<img ...>`, `<source ...>`, `<video ...>`, `<audio ...>`
        if bytes[i] == b'<' {
            if let Some(tag_end) = find_tag_end(seg, i) {
                let tag = &seg[i..=tag_end];
                if is_md_media_tag(tag) {
                    let rewritten = rewrite_html_tag(tag, base_dir, fallback_roots, scope, true);
                    out.push_str(&rewritten);
                    i = tag_end + 1;
                    continue;
                }
            }
        }
        let ch = seg[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn find_closing_bracket(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = open_idx + 1;
    let mut depth = 1usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn find_tag_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn tag_name(tag: &str) -> &str {
    let rest = tag.strip_prefix('<').unwrap_or(tag).trim_start();
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').unwrap_or(rest.len());
    &rest[..end]
}

fn is_md_media_tag(tag: &str) -> bool {
    let name = tag_name(tag).to_ascii_lowercase();
    matches!(name.as_str(), "img" | "source" | "video" | "audio")
}

/// Processes a non-fenced Markdown line, skipping inline code spans `` `...` ``.
fn rewrite_md_line(line: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) -> String {
    // Reference-style definition: `[label]: target "optional title"`
    let trimmed_start = line.trim_start();
    if trimmed_start.starts_with('[') && !trimmed_start.starts_with("![") {
        let lead_len = line.len() - trimmed_start.len();
        if let Some(close) = find_closing_bracket(trimmed_start, 0) {
            if trimmed_start[close + 1..].starts_with(':') {
                let after_colon = &trimmed_start[close + 2..];
                let ws_len = after_colon.len() - after_colon.trim_start().len();
                let dest_and_title = after_colon.trim_start();
                let (target, title) = parse_md_link_dest(dest_and_title);
                if let Some(resolved) = resolve_local_ref(target, base_dir, fallback_roots) {
                    scope.allow_file(&resolved);
                    let url = path_to_preview_url(&resolved);
                    return format!(
                        "{}{}{}{}{}",
                        &line[..lead_len],
                        &trimmed_start[..close + 2],
                        &after_colon[..ws_len],
                        url,
                        title
                    );
                }
            }
        }
    }

    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut seg_start = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut ticks = 0;
            while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            // Find matching closing backtick run of the same exact length.
            let mut j = i + ticks;
            let mut found_end = None;
            while j < bytes.len() {
                if bytes[j] == b'`' {
                    let mut close_ticks = 0;
                    while j + close_ticks < bytes.len() && bytes[j + close_ticks] == b'`' {
                        close_ticks += 1;
                    }
                    if close_ticks == ticks {
                        found_end = Some(j + close_ticks);
                        break;
                    }
                    j += close_ticks;
                } else {
                    j += 1;
                }
            }
            if let Some(end) = found_end {
                out.push_str(&rewrite_md_segment(&line[seg_start..i], base_dir, fallback_roots, scope));
                out.push_str(&line[i..end]);
                i = end;
                seg_start = end;
                continue;
            }
            i += ticks;
            continue;
        }
        i += 1;
    }
    if seg_start < line.len() {
        out.push_str(&rewrite_md_segment(&line[seg_start..], base_dir, fallback_roots, scope));
    }
    out
}

/// Rewrites local image/media URLs in Markdown to `preview://` / `http://preview.localhost` URLs
/// and registers each resolved file in `scope`. Skips fenced code blocks and inline code spans.
pub fn prepare_markdown(md: &str, file_path: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) -> String {
    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));
    let mut out = String::with_capacity(md.len() + 64);
    let mut in_fence: Option<(char, usize)> = None;

    for chunk in md.split_inclusive('\n') {
        let (line, nl) = match chunk.strip_suffix('\n') {
            Some(l) => (l, "\n"),
            None => (chunk, ""),
        };
        let (line_no_cr, cr) = match line.strip_suffix('\r') {
            Some(l) => (l, "\r"),
            None => (line, ""),
        };

        if let Some((fch, flen)) = in_fence {
            out.push_str(line_no_cr);
            out.push_str(cr);
            out.push_str(nl);
            if let Some((mch, mlen)) = fence_marker(line_no_cr) {
                if mch == fch && mlen >= flen {
                    in_fence = None;
                }
            }
            continue;
        }
        if let Some(marker) = fence_marker(line_no_cr) {
            in_fence = Some(marker);
            out.push_str(line_no_cr);
            out.push_str(cr);
            out.push_str(nl);
            continue;
        }
        out.push_str(&rewrite_md_line(line_no_cr, base_dir, fallback_roots, scope));
        out.push_str(cr);
        out.push_str(nl);
    }
    out
}

// ---------- HTML & CSS scanning/rewriting ----------

fn should_rewrite_html_ref(raw: &str) -> bool {
    let t = raw.trim();
    if is_remote_or_special(t) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("file://") {
        return true;
    }
    if is_win_drive_abs(t) || t.starts_with("~/") || t.starts_with(r"~\") {
        return true;
    }
    if let Some(after) = t.strip_prefix('/') {
        if is_win_drive_abs(after) {
            return true;
        }
    }
    // Relative path with Windows backslashes.
    t.contains('\\')
}

fn rewrite_html_ref_value(
    raw: &str,
    base_dir: &Path,
    fallback_roots: &[PathBuf],
    scope: &mut PreviewScope,
    full_url: bool,
) -> String {
    if is_remote_or_special(raw) {
        return raw.to_string();
    }
    if full_url {
        if let Some(resolved) = resolve_local_ref(raw, base_dir, fallback_roots) {
            scope.allow_file(&resolved);
            if is_doc_or_style(&resolved) {
                if let Some(parent) = resolved.parent() {
                    scope.allow_root(parent);
                }
            }
            return path_to_preview_url(&resolved);
        }
        return raw.to_string();
    }

    // HTML/CSS mode: register resolved file in scope if it exists, and rewrite only non-standard refs.
    if let Some(resolved) = resolve_local_ref(raw, base_dir, fallback_roots) {
        scope.allow_file(&resolved);
        if is_doc_or_style(&resolved) {
            if let Some(parent) = resolved.parent() {
                scope.allow_root(parent);
            }
        }
        if should_rewrite_html_ref(raw) {
            let lower = raw.trim().to_ascii_lowercase();
            let is_abs_or_file = lower.starts_with("file://")
                || is_win_drive_abs(raw.trim())
                || raw.trim().starts_with("~/")
                || raw.trim().starts_with(r"~\")
                || raw.trim().strip_prefix('/').is_some_and(is_win_drive_abs);
            if is_abs_or_file {
                return path_to_preview_path(&resolved);
            }
            return raw.replace('\\', "/");
        }
        return raw.to_string();
    }
    if raw.contains('\\') && !is_win_drive_abs(raw.trim()) {
        return raw.replace('\\', "/");
    }
    raw.to_string()
}

fn is_doc_or_style(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("css" | "html" | "htm")
    )
}

fn rewrite_srcset(value: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope, full_url: bool) -> String {
    let mut parts = Vec::new();
    for item in value.split(',') {
        let lead = item.len() - item.trim_start().len();
        let trail = item.len() - item.trim_end().len();
        let trimmed = item.trim();
        if trimmed.is_empty() {
            parts.push(item.to_string());
            continue;
        }
        let split_at = trimmed.find(|c: char| c.is_ascii_whitespace()).unwrap_or(trimmed.len());
        let url = &trimmed[..split_at];
        let desc = &trimmed[split_at..];
        let new_url = rewrite_html_ref_value(url, base_dir, fallback_roots, scope, full_url);
        parts.push(format!("{}{new_url}{desc}{}", &item[..lead], &item[item.len() - trail..]));
    }
    parts.join(",")
}

/// Rewrites `url(...)` values inside CSS text.
pub fn rewrite_css_for_protocol(css: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 4 <= bytes.len() && css[i..i + 4].eq_ignore_ascii_case("url(") {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'-' && bytes[i - 1] != b'_';
            if prev_ok {
                let start = i + 4;
                let mut j = start;
                let mut quote: Option<u8> = None;
                while j < bytes.len() {
                    let b = bytes[j];
                    if let Some(q) = quote {
                        if b == b'\\' {
                            j += 1;
                        } else if b == q {
                            quote = None;
                        }
                    } else if b == b'"' || b == b'\'' {
                        quote = Some(b);
                    } else if b == b')' {
                        break;
                    }
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b')' {
                    let raw_inner = &css[start..j];
                    let trimmed = raw_inner.trim();
                    let (qchar, val) = if (trimmed.starts_with('"') && trimmed.ends_with('"') || trimmed.starts_with('\'') && trimmed.ends_with('\'')) && trimmed.len() >= 2 {
                        (Some(&trimmed[..1]), &trimmed[1..trimmed.len() - 1])
                    } else {
                        (None, trimmed)
                    };
                    let new_val = rewrite_html_ref_value(val, base_dir, fallback_roots, scope, false);
                    out.push_str(&css[i..start]);
                    if let Some(q) = qchar {
                        out.push_str(q);
                        out.push_str(&new_val);
                        out.push_str(q);
                    } else {
                        out.push_str(&new_val);
                    }
                    out.push(')');
                    i = j + 1;
                    continue;
                }
            }
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn rewrite_html_tag(tag: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope, full_url: bool) -> String {
    let bytes = tag.as_bytes();
    let mut out = String::with_capacity(tag.len());
    let mut i = 0;
    // Skip past tag name.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
        i += 1;
    }
    out.push_str(&tag[..i]);

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            out.push(bytes[i] as char);
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            out.push_str(&tag[i..]);
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'>' && bytes[i] != b'/' {
            i += 1;
        }
        let attr_name = &tag[name_start..i];
        out.push_str(attr_name);

        let ws_start = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            out.push_str(&tag[ws_start..i]);
            continue;
        }
        out.push_str(&tag[ws_start..=i]); // includes '='
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            out.push(bytes[i] as char);
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let (quote, val_start, val_end, next_i) = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            let s = i + 1;
            let mut e = s;
            while e < bytes.len() && bytes[e] != q {
                e += 1;
            }
            (Some(q as char), s, e, if e < bytes.len() { e + 1 } else { e })
        } else {
            let s = i;
            let mut e = s;
            while e < bytes.len() && !bytes[e].is_ascii_whitespace() && bytes[e] != b'>' {
                e += 1;
            }
            (None, s, e, e)
        };
        let val = &tag[val_start..val_end];
        let lower_attr = attr_name.to_ascii_lowercase();
        let new_val = if lower_attr == "srcset" {
            rewrite_srcset(val, base_dir, fallback_roots, scope, full_url)
        } else if matches!(lower_attr.as_str(), "src" | "href" | "poster" | "data") {
            rewrite_html_ref_value(val, base_dir, fallback_roots, scope, full_url)
        } else if lower_attr == "style" && !full_url {
            rewrite_css_for_protocol(val, base_dir, fallback_roots, scope)
        } else {
            val.to_string()
        };
        if let Some(q) = quote {
            out.push(q);
            out.push_str(&new_val);
            out.push(q);
        } else {
            out.push_str(&new_val);
        }
        i = next_i;
    }
    out
}

fn process_html(html: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Skip HTML comments verbatim.
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    let stop = i + 4 + end + 3;
                    out.push_str(&html[i..stop]);
                    i = stop;
                    continue;
                }
            }
            if let Some(tag_end) = find_tag_end(html, i) {
                let tag = &html[i..=tag_end];
                let tname = tag_name(tag).to_ascii_lowercase();
                if tname == "style" && !tag.starts_with("</") {
                    out.push_str(tag);
                    i = tag_end + 1;
                    let lower_rest = html[i..].to_ascii_lowercase();
                    if let Some(close_rel) = lower_rest.find("</style") {
                        let css_body = &html[i..i + close_rel];
                        out.push_str(&rewrite_css_for_protocol(css_body, base_dir, fallback_roots, scope));
                        i += close_rel;
                    }
                    continue;
                }
                if tname == "script" && !tag.starts_with("</") {
                    out.push_str(&rewrite_html_tag(tag, base_dir, fallback_roots, scope, false));
                    i = tag_end + 1;
                    let lower_rest = html[i..].to_ascii_lowercase();
                    if let Some(close_rel) = lower_rest.find("</script") {
                        out.push_str(&html[i..i + close_rel]);
                        i += close_rel;
                    }
                    continue;
                }
                if !tag.starts_with("</") && !tag.starts_with("<!") && !tag.starts_with("<?") {
                    out.push_str(&rewrite_html_tag(tag, base_dir, fallback_roots, scope, false));
                    i = tag_end + 1;
                    continue;
                }
                out.push_str(tag);
                i = tag_end + 1;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Scans an HTML file and registers any local referenced assets (including `../` and absolute paths) in `scope`.
pub fn register_html_refs(html: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) {
    let _ = process_html(html, base_dir, fallback_roots, scope);
}

/// Rewrites `file:///`, Windows drive absolute paths, `~/`, and backslash relative paths inside HTML for `preview://`.
pub fn rewrite_html_for_protocol(html: &str, base_dir: &Path, fallback_roots: &[PathBuf], scope: &mut PreviewScope) -> String {
    process_html(html, base_dir, fallback_roots, scope)
}

// ---------- Protocol handler ----------

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs" | "cjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("avif") => "image/avif",
        Some("pdf") => "application/pdf",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("wasm") => "application/wasm",
        Some("xml") => "application/xml; charset=utf-8",
        Some("txt" | "md" | "markdown" | "log" | "csv" | "toml") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn response(status: u16, content_type: &str, body: Vec<u8>) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*")
        .body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

fn relative_from(child: &Path, base: &Path) -> Option<PathBuf> {
    let mut c_comps = child.components();
    let mut b_comps = base.components();
    loop {
        match (b_comps.next(), c_comps.next()) {
            (None, Some(first)) => {
                let mut rel = PathBuf::new();
                rel.push(first.as_os_str());
                for rest in c_comps {
                    rel.push(rest.as_os_str());
                }
                return Some(rel);
            }
            (None, None) => return None,
            (Some(bc), Some(cc)) => match (bc, cc) {
                (Component::Prefix(bp), Component::Prefix(cp))
                    if bp.as_os_str().to_string_lossy().eq_ignore_ascii_case(&cp.as_os_str().to_string_lossy()) => {}
                (Component::Normal(bn), Component::Normal(cn))
                    if !cfg!(windows) && bn == cn
                        || cfg!(windows) && bn.to_string_lossy().eq_ignore_ascii_case(&cn.to_string_lossy()) => {}
                (a, b) if a == b => {}
                _ => return None,
            },
            (Some(_), None) => return None,
        }
    }
}

fn strip_prefix_for_cmp(p: &Path) -> PathBuf {
    PathBuf::from(strip_verbatim_prefix(p))
}

/// Serves local files registered in `AppState::preview` for the `preview` custom URI scheme.
pub fn handle(app: &AppHandle, req: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    if req.method() == tauri::http::Method::OPTIONS {
        return tauri::http::Response::builder()
            .status(204)
            .header("Access-Control-Allow-Origin", "*")
            .header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")
            .header("Access-Control-Allow-Headers", "*")
            .body(Vec::new())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
    }

    let url_path = req.uri().path();
    let st = app.state::<AppState>();
    let (candidate, fallback_roots, active_doc_dir) = {
        let scope = st.preview.lock().unwrap();
        let fb = scope.active_fallback_roots.clone();
        let doc_dir = scope.active_doc_dir.clone();
        let cand = if url_path.starts_with("/fs/") {
            let direct = preview_path_to_fs(url_path);
            match direct {
                Some(p) if p.is_file() => Some(p),
                Some(p) => {
                    // Fallback: if relative ref resolved under active_doc_dir wasn't found, try fallback roots.
                    let p_norm = strip_prefix_for_cmp(&p);
                    let mut found = None;
                    if let Some(ref dd) = doc_dir {
                        let dd_norm = strip_prefix_for_cmp(dd);
                        if let Some(rel) = relative_from(&p_norm, &dd_norm) {
                            for root in &fb {
                                let alt = root.join(&rel);
                                if alt.is_file() {
                                    found = Some(alt);
                                    break;
                                }
                            }
                        }
                    }
                    found.or(Some(p))
                }
                None => None,
            }
        } else {
            // Root-relative path in HTML (e.g. `/assets/logo.png`).
            let rel = percent_decode(url_path.trim_start_matches('/'));
            if rel.contains('\0') || rel.is_empty() {
                None
            } else {
                let mut found = None;
                if let Some(ref dd) = doc_dir {
                    let c = dd.join(&rel);
                    if c.is_file() {
                        found = Some(c);
                    }
                }
                if found.is_none() {
                    for root in &fb {
                        let c = root.join(&rel);
                        if c.is_file() {
                            found = Some(c);
                            break;
                        }
                    }
                }
                found
            }
        };
        (cand, fb, doc_dir)
    };

    let Some(path) = candidate else {
        return response(404, "text/plain; charset=utf-8", b"Not found".to_vec());
    };
    if !path.is_file() {
        return response(404, "text/plain; charset=utf-8", b"Not found".to_vec());
    }
    let Ok(canonical) = std::fs::canonicalize(&path) else {
        return response(404, "text/plain; charset=utf-8", b"Not found".to_vec());
    };
    let allowed = st.preview.lock().unwrap().is_allowed(&canonical);
    if !allowed {
        return response(403, "text/plain; charset=utf-8", b"Forbidden".to_vec());
    }
    let Ok(raw_bytes) = std::fs::read(&canonical) else {
        return response(500, "text/plain; charset=utf-8", b"Could not read file".to_vec());
    };
    let mime = mime_for(&canonical);
    let ext = canonical.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let body = match ext.as_str() {
        "html" | "htm" => {
            let text = String::from_utf8_lossy(&raw_bytes);
            let base = canonical.parent().or(active_doc_dir.as_deref()).unwrap_or_else(|| Path::new("."));
            let mut scope = st.preview.lock().unwrap();
            rewrite_html_for_protocol(&text, base, &fallback_roots, &mut scope).into_bytes()
        }
        "css" => {
            let text = String::from_utf8_lossy(&raw_bytes);
            let base = canonical.parent().or(active_doc_dir.as_deref()).unwrap_or_else(|| Path::new("."));
            let mut scope = st.preview.lock().unwrap();
            rewrite_css_for_protocol(&text, base, &fallback_roots, &mut scope).into_bytes()
        }
        _ => raw_bytes,
    };
    if req.method() == tauri::http::Method::HEAD {
        return tauri::http::Response::builder()
            .status(200)
            .header("Content-Type", mime)
            .header("Content-Length", body.len().to_string())
            .header("Cache-Control", "no-store")
            .header("Access-Control-Allow-Origin", "*")
            .body(Vec::new())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
    }
    response(200, mime, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_file(p: &Path, bytes: &[u8]) {
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(p, bytes).unwrap();
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("acb-preview-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrip_preview_path_encoding() {
        let p = Path::new(r"E:\My Folder\sub dir\pic #1 100% café.png");
        let encoded = path_to_preview_path(p);
        assert!(encoded.starts_with("/fs/E:/My%20Folder/sub%20dir/"));
        assert!(encoded.contains("%23"));
        assert!(encoded.contains("%25"));
        let decoded = preview_path_to_fs(&encoded).unwrap();
        assert_eq!(decoded.to_string_lossy().replace('\\', "/"), "E:/My Folder/sub dir/pic #1 100% café.png");

        let verbatim = Path::new(r"\\?\E:\Work\shot.png");
        assert_eq!(path_to_preview_path(verbatim), "/fs/E:/Work/shot.png");
    }

    #[test]
    fn scope_allows_only_registered_roots_and_files() {
        let dir = temp_dir("scope");
        let inside = dir.join("root").join("ok.png");
        let explicit = dir.join("other").join("ref.png");
        let secret = dir.join("secret").join("nope.png");
        mk_file(&inside, b"1");
        mk_file(&explicit, b"2");
        mk_file(&secret, b"3");

        let mut scope = PreviewScope::default();
        scope.allow_root(&dir.join("root"));
        scope.allow_file(&explicit);

        assert!(scope.is_allowed(&std::fs::canonicalize(&inside).unwrap()));
        assert!(scope.is_allowed(&std::fs::canonicalize(&explicit).unwrap()));
        assert!(!scope.is_allowed(&std::fs::canonicalize(&secret).unwrap()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_markdown_rewrites_local_refs_and_skips_code_and_remote() {
        let dir = temp_dir("md");
        let board_notes = dir.join("board").join("notes");
        let proj_docs = dir.join("project").join("docs");
        let doc = board_notes.join("report.md");
        let rel_img = board_notes.join("img.png");
        let space_img = board_notes.join("my photo.png");
        let win_sub = board_notes.join("sub").join("_underscore").join("pic.png");
        let shared_img = dir.join("board").join("shared").join("pic.jpg");
        let proj_img = proj_docs.join("arch.png");

        for f in [&doc, &rel_img, &space_img, &win_sub, &shared_img, &proj_img] {
            mk_file(f, b"png");
        }

        let abs_win = strip_verbatim_prefix(&std::fs::canonicalize(&rel_img).unwrap());
        let slash_abs = format!("/{}", abs_win.replace('\\', "/"));
        let file_url = format!("file:///{}", abs_win.replace('\\', "/").replace(' ', "%20"));

        let md = format!(
            "![rel](./img.png)\n\
             ![shared](../shared/pic.jpg)\n\
             ![space](my photo.png)\n\
             ![angle](<my photo.png>)\n\
             ![win](sub\\_underscore\\pic.png)\n\
             ![abs]({abs_win})\n\
             ![slashabs]({slash_abs})\n\
             ![fileurl]({file_url})\n\
             ![proj](docs/arch.png)\n\
             ![ref][logo]\n\
             <img src=\"img.png\" alt=\"raw\">\n\
             <source srcset=\"img.png 1x, sub/\\_underscore/pic.png 2x\">\n\
             ![web](https://example.com/a.png)\n\
             ![data](data:image/png;base64,AAA)\n\
             `![inline](./img.png)`\n\
             ```md\n\
             ![fenced](./img.png)\n\
             ```\n\
             [logo]: ./img.png\n"
        );

        let mut scope = PreviewScope::default();
        let out = prepare_markdown(&md, &doc, &[dir.join("project"), dir.join("board")], &mut scope);
        let origin = preview_origin();

        assert!(out.contains(&format!("![rel]({origin}/fs/")));
        assert!(out.contains(&format!("![shared]({origin}/fs/")));
        assert!(out.contains(&format!("![space]({origin}/fs/")));
        assert!(out.contains(&format!("![angle]({origin}/fs/")));
        assert!(out.contains(&format!("![win]({origin}/fs/")));
        assert!(out.contains(&format!("![abs]({origin}/fs/")));
        assert!(out.contains(&format!("![slashabs]({origin}/fs/")));
        assert!(out.contains(&format!("![fileurl]({origin}/fs/")));
        assert!(out.contains(&format!("![proj]({origin}/fs/")));
        assert!(out.contains(&format!("<img src=\"{origin}/fs/")));
        assert!(out.contains(&format!("<source srcset=\"{origin}/fs/")));
        assert!(out.contains(&format!("[logo]: {origin}/fs/")));

        assert!(out.contains("![web](https://example.com/a.png)"));
        assert!(out.contains("![data](data:image/png;base64,AAA)"));
        assert!(out.contains("`![inline](./img.png)`"));
        assert!(out.contains("```md\n![fenced](./img.png)\n```"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rewrite_html_handles_file_urls_abs_paths_backslashes_and_css() {
        let dir = temp_dir("html");
        let img = dir.join("images").join("hero.png");
        let ext = dir.join("extra").join("badge.png");
        mk_file(&img, b"img");
        mk_file(&ext, b"ext");

        let ext_win = strip_verbatim_prefix(&std::fs::canonicalize(&ext).unwrap());
        let ext_file = format!("file:///{}", ext_win.replace('\\', "/"));

        let html = format!(
            "<html><head><style>.a {{ background: url('{ext_win}'); }}</style></head>\
             <body>\
             <img src=\"images/hero.png\">\
             <img src=\"images\\hero.png\">\
             <img src=\"{ext_win}\">\
             <img src=\"{ext_file}\">\
             <img srcset=\"images\\hero.png 1x, https://example.com/x.png 2x\">\
             </body></html>"
        );

        let mut scope = PreviewScope::default();
        let out = rewrite_html_for_protocol(&html, &dir, &[], &mut scope);

        assert!(out.contains("<img src=\"images/hero.png\">"));
        assert!(!out.contains("images\\hero.png"));
        assert!(out.contains("src=\"/fs/"));
        assert!(out.contains("url('/fs/"));
        assert!(out.contains("https://example.com/x.png 2x"));
        assert!(scope.is_allowed(&std::fs::canonicalize(&ext).unwrap()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
