//! yt-dlp integration for inspecting video formats, playlists, and subtitles.
//!
//! IMPORTANT: Strictly returns **exact** byte sizes (`filesize`) only.
//! Approximate values (`filesize_approx`) and bitrate-based estimates are never shown.

use crate::filename::sanitize_filename;
use crate::model::{fmt_size, ClipRange};
use crate::tools::find_tool;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub code: String,
    pub name: String,
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaOption {
    pub label: String,
    pub quality: String,
    pub ext: String,
    /// Exact file size in bytes (0 = exact size not provided by server).
    pub size: u64,
    pub size_text: String,
    pub video_url: String,
    pub audio_url: Option<String>,
    pub format_id: String,
    pub title: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaInfo {
    pub title: String,
    pub duration_sec: u64,
    pub options: Vec<MediaOption>,
    pub subtitles: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistEntry {
    pub title: String,
    pub url: String,
    pub duration_sec: u64,
}

fn exact_u64(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_f64().filter(|n| *n > 0.0).map(|n| n as u64))
        .unwrap_or(0)
}

#[cfg(windows)]
fn hide_window(cmd: &mut Command) {
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}

#[cfg(not(windows))]
fn hide_window(_cmd: &mut Command) {}

/// Inspect a single video URL and return its exact-size formats and subtitle tracks.
pub async fn inspect_video(url: &str) -> Result<MediaInfo> {
    let bin = find_tool("yt-dlp").ok_or_else(|| anyhow!("yt-dlp not found"))?;
    let mut cmd = Command::new(bin);
    cmd.args(["--no-playlist", "--no-warnings", "--dump-single-json", url])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);

    let out = cmd.output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("yt-dlp failed: {}", err.trim()));
    }
    let json: Value = serde_json::from_slice(&out.stdout)?;
    Ok(parse_media_info(&json, url))
}

/// Inspect a playlist URL and return its entries.
pub async fn inspect_playlist(url: &str) -> Result<Vec<PlaylistEntry>> {
    let bin = find_tool("yt-dlp").ok_or_else(|| anyhow!("yt-dlp not found"))?;
    let mut cmd = Command::new(bin);
    cmd.args(["--flat-playlist", "--no-warnings", "--dump-single-json", url])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);

    let out = cmd.output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("yt-dlp playlist failed: {}", err.trim()));
    }
    let json: Value = serde_json::from_slice(&out.stdout)?;
    let mut items = Vec::new();
    if let Some(entries) = json["entries"].as_array() {
        for e in entries {
            let entry_url = e["url"]
                .as_str()
                .or_else(|| e["webpage_url"].as_str())
                .unwrap_or("")
                .to_string();
            if entry_url.is_empty() {
                continue;
            }
            let title = e["title"].as_str().unwrap_or("video").to_string();
            let duration_sec = exact_u64(&e["duration"]);
            items.push(PlaylistEntry {
                title,
                url: entry_url,
                duration_sec,
            });
        }
    }
    Ok(items)
}

/// Mux separate video and audio files into `output` using ffmpeg stream copy.
pub async fn mux_av(video_path: &Path, audio_path: &Path, output: &Path) -> Result<()> {
    let bin = find_tool("ffmpeg").ok_or_else(|| anyhow!("ffmpeg not found"))?;
    let mut cmd = Command::new(bin);
    cmd.args(["-y", "-i"])
        .arg(video_path)
        .arg("-i")
        .arg(audio_path)
        .args(["-c", "copy"])
        .arg(output)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let out = cmd.output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("ffmpeg mux failed: {}", err.trim()));
    }
    Ok(())
}

/// Cut a clip range from a local media file into `output`.
pub async fn cut_clip(input: &Path, output: &Path, clip: &ClipRange) -> Result<()> {
    let bin = find_tool("ffmpeg").ok_or_else(|| anyhow!("ffmpeg not found"))?;
    let start = format!("{:.3}", clip.start_sec.max(0.0));
    let end = format!("{:.3}", clip.end_sec.max(clip.start_sec + 0.1));
    let mut cmd = Command::new(bin);
    cmd.args(["-y", "-ss", &start, "-to", &end, "-i"]).arg(input);
    if clip.exact {
        cmd.args(["-c:v", "libx264", "-c:a", "aac"]);
    } else {
        cmd.args(["-c", "copy"]);
    }
    cmd.arg(output).stdout(Stdio::null()).stderr(Stdio::piped());
    hide_window(&mut cmd);
    let out = cmd.output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("ffmpeg clip failed: {}", err.trim()));
    }
    Ok(())
}

/// Download a subtitle track using yt-dlp into `save_dir`.
pub async fn download_subtitles(url: &str, lang: &str, format: &str, save_dir: &Path) -> Result<PathBuf> {
    let bin = find_tool("yt-dlp").ok_or_else(|| anyhow!("yt-dlp not found"))?;
    tokio::fs::create_dir_all(save_dir).await?;
    let mut cmd = Command::new(bin);
    cmd.args([
        "--skip-download",
        "--write-subs",
        "--write-auto-subs",
        "--sub-langs",
        lang,
        "--sub-format",
        format,
        "-P",
    ])
    .arg(save_dir)
    .arg(url)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let out = cmd.output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("subtitle download failed: {}", err.trim()));
    }
    Ok(save_dir.to_path_buf())
}

pub fn parse_media_info(info: &Value, source_url: &str) -> MediaInfo {
    let title = sanitize_filename(info["title"].as_str().unwrap_or("video"));
    let duration_sec = exact_u64(&info["duration"]);
    let raw_formats = info["formats"].as_array().cloned().unwrap_or_default();

    struct AudioTrack {
        url: String,
        ext: String,
        abr: f64,
        exact_size: u64,
    }

    let mut audios: Vec<AudioTrack> = Vec::new();
    for f in &raw_formats {
        if f["has_drm"].as_bool() == Some(true) {
            continue;
        }
        let Some(u) = f["url"].as_str() else { continue };
        let vcodec = f["vcodec"].as_str().unwrap_or("none");
        let acodec = f["acodec"].as_str().unwrap_or("none");
        if vcodec == "none" && acodec != "none" {
            audios.push(AudioTrack {
                url: u.to_string(),
                ext: f["ext"].as_str().unwrap_or("m4a").to_ascii_lowercase(),
                abr: f["abr"].as_f64().unwrap_or(0.0),
                // Exact `filesize` ONLY — never `filesize_approx`
                exact_size: exact_u64(&f["filesize"]),
            });
        }
    }
    audios.sort_by(|a, b| {
        b.abr
            .partial_cmp(&a.abr)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.exact_size.cmp(&a.exact_size))
    });

    let mut videos: Vec<&Value> = raw_formats
        .iter()
        .filter(|f| {
            f["has_drm"].as_bool() != Some(true)
                && f["url"].as_str().is_some()
                && f["vcodec"].as_str().unwrap_or("none") != "none"
                && exact_u64(&f["height"]) > 0
        })
        .collect();
    videos.sort_by(|a, b| {
        exact_u64(&b["height"])
            .cmp(&exact_u64(&a["height"]))
            .then(exact_u64(&b["fps"]).cmp(&exact_u64(&a["fps"])))
            .then(exact_u64(&b["filesize"]).cmp(&exact_u64(&a["filesize"])))
    });

    let mut seen = std::collections::HashSet::new();
    let mut options = Vec::new();
    for f in videos {
        let h = exact_u64(&f["height"]);
        let fps = exact_u64(&f["fps"]);
        let raw_ext = f["ext"].as_str().unwrap_or("mp4").to_ascii_lowercase();
        let ext = if raw_ext == "webm" || raw_ext == "mkv" { raw_ext } else { "mp4".into() };
        let quality = if fps > 30 { format!("{h}p{fps}") } else { format!("{h}p") };
        let key = format!("{quality}|{ext}");
        if seen.contains(&key) {
            continue;
        }
        let acodec = f["acodec"].as_str().unwrap_or("none");
        let vsize = exact_u64(&f["filesize"]); // exact ONLY
        let vurl = f["url"].as_str().unwrap_or("").to_string();
        let format_id = f["format_id"].as_str().unwrap_or("").to_string();

        if acodec != "none" {
            seen.insert(key);
            options.push(MediaOption {
                label: format!("{quality} · {}", ext.to_ascii_uppercase()),
                quality,
                ext,
                size: vsize,
                size_text: fmt_size(vsize),
                video_url: vurl,
                audio_url: None,
                format_id,
                title: title.clone(),
                source_url: source_url.to_string(),
            });
        } else if let Some(audio) = audios
            .iter()
            .find(|a| if ext == "webm" { a.ext == "webm" } else { a.ext == "m4a" || a.ext == "mp4" })
            .or_else(|| audios.first())
        {
            // Only show combined size if BOTH video and audio have exact sizes
            let total = if vsize > 0 && audio.exact_size > 0 { vsize + audio.exact_size } else { 0 };
            seen.insert(key);
            options.push(MediaOption {
                label: format!("{quality} · {}", ext.to_ascii_uppercase()),
                quality,
                ext,
                size: total,
                size_text: fmt_size(total),
                video_url: vurl,
                audio_url: Some(audio.url.clone()),
                format_id,
                title: title.clone(),
                source_url: source_url.to_string(),
            });
        }
    }

    if let Some(a) = audios.first() {
        options.push(MediaOption {
            label: format!("Audio · {}", a.ext.to_ascii_uppercase()),
            quality: "audio".into(),
            ext: a.ext.clone(),
            size: a.exact_size,
            size_text: fmt_size(a.exact_size),
            video_url: a.url.clone(),
            audio_url: None,
            format_id: String::new(),
            title: title.clone(),
            source_url: source_url.to_string(),
        });
    }

    let mut subtitles = Vec::new();
    for (field, is_auto) in [("subtitles", false), ("automatic_captions", true)] {
        if let Some(map) = info[field].as_object() {
            for code in map.keys() {
                if subtitles.len() >= 40 {
                    break;
                }
                subtitles.push(SubtitleTrack {
                    code: code.clone(),
                    name: code.clone(),
                    auto: is_auto,
                });
            }
        }
    }

    MediaInfo {
        title,
        duration_sec,
        options,
        subtitles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn omits_approximate_sizes() {
        let sample = json!({
            "title": "Demo [1080p]",
            "duration": 120,
            "formats": [
                {"format_id": "22", "url": "https://example.com/720.mp4", "ext": "mp4", "height": 720, "vcodec": "avc1", "acodec": "mp4a", "filesize_approx": 9999999},
                {"format_id": "18", "url": "https://example.com/360.mp4", "ext": "mp4", "height": 360, "vcodec": "avc1", "acodec": "mp4a", "filesize": 12345678}
            ]
        });
        let info = parse_media_info(&sample, "https://example.com/watch");
        assert_eq!(info.title, "Demo");
        let f720 = info.options.iter().find(|o| o.quality == "720p").unwrap();
        let f360 = info.options.iter().find(|o| o.quality == "360p").unwrap();
        assert_eq!(f720.size, 0);
        assert_eq!(f720.size_text, "");
        assert_eq!(f360.size, 12345678);
    }
}
