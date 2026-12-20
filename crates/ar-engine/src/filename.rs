//! Filename sanitization, quality-bracket stripping, categorization, and collision handling.

use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use url::Url;

fn quality_bracket_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\s*[\[(]\d{3,4}p\d*[\])]\s*$").expect("valid regex"))
}

fn invalid_chars_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[<>:"/\\|?*\x00-\x1f]"#).expect("valid regex"))
}

/// Sanitize a filename for Windows/POSIX and remove trailing `[1080p]` / `(720p)` quality brackets.
pub fn sanitize_filename(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "download".into();
    }
    let (stem_raw, ext_raw) = match trimmed.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.contains('/') && !e.contains('\\') => (s, format!(".{e}")),
        _ => (trimmed, String::new()),
    };
    let stem = invalid_chars_re().replace_all(stem_raw, "_");
    let stem = quality_bracket_re().replace(&stem, "");
    let stem = stem.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let stem: String = if stem.is_empty() {
        "download".into()
    } else {
        stem.chars().take(150).collect()
    };
    let ext = invalid_chars_re().replace_all(&ext_raw, "");
    format!("{stem}{ext}")
}

/// Extract a clean filename from `Content-Disposition` or URL path.
pub fn filename_from_url(raw_url: &str, content_disposition: Option<&str>) -> String {
    if let Some(cd) = content_disposition {
        if let Some(idx) = cd.to_ascii_lowercase().find("filename*=") {
            let rest = &cd[idx + 10..];
            let val = rest.split(';').next().unwrap_or("").trim().trim_matches('"');
            if let Some(after) = val.rsplit('\'').next() {
                let decoded = url::form_urlencoded::parse(format!("k={after}").as_bytes())
                    .find(|(k, _)| k == "k")
                    .map(|(_, v)| v.into_owned())
                    .unwrap_or_else(|| after.to_string());
                if !decoded.trim().is_empty() {
                    return sanitize_filename(&decoded);
                }
            }
        }
        if let Some(idx) = cd.to_ascii_lowercase().find("filename=") {
            let rest = &cd[idx + 9..];
            let val = rest.split(';').next().unwrap_or("").trim().trim_matches('"');
            if !val.is_empty() {
                return sanitize_filename(val);
            }
        }
    }
    if let Ok(u) = Url::parse(raw_url) {
        if let Some(seg) = u.path_segments().and_then(|s| s.last()) {
            let decoded = url::form_urlencoded::parse(format!("k={seg}").as_bytes())
                .find(|(k, _)| k == "k")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_else(|| seg.to_string());
            if !decoded.trim().is_empty() {
                return sanitize_filename(&decoded);
            }
        }
    }
    "download".into()
}

pub fn category_for(filename: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "wmv" | "m4v" | "ts" => "Videos",
        "mp3" | "m4a" | "aac" | "flac" | "wav" | "ogg" | "opus" | "wma" => "Music",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "csv" | "epub" => "Documents",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" => "Archives",
        "exe" | "msi" | "apk" | "dmg" | "deb" | "rpm" | "appimage" => "Programs",
        _ => "Other",
    }
}

pub fn unique_path(dir: &Path, filename: &str) -> PathBuf {
    let clean = sanitize_filename(filename);
    let candidate = dir.join(&clean);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (clean.clone(), String::new()),
    };
    let mut n = 1u32;
    loop {
        let next = dir.join(format!("{stem} ({n}){ext}"));
        if !next.exists() {
            return next;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_quality_brackets() {
        assert_eq!(sanitize_filename("Movie Title [1080p].mp4"), "Movie Title.mp4");
        assert_eq!(sanitize_filename("Clip (720p60).mkv"), "Clip.mkv");
        assert_eq!(sanitize_filename("A:B*C?.zip"), "A_B_C_.zip");
    }

    #[test]
    fn categorizes_correctly() {
        assert_eq!(category_for("film.mp4"), "Videos");
        assert_eq!(category_for("song.mp3"), "Music");
        assert_eq!(category_for("report.pdf"), "Documents");
        assert_eq!(category_for("backup.7z"), "Archives");
        assert_eq!(category_for("installer.exe"), "Programs");
        assert_eq!(category_for("blob.bin"), "Other");
    }
}
