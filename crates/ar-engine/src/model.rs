//! Core data models and formatting helpers for AR-Downloader.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub type DownloadId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadKind {
    Http,
    Hls,
    Media,
    Ftp,
    Torrent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AfterDone {
    None,
    Exit,
    Sleep,
    Shutdown,
}

impl Default for AfterDone {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    pub start: u64,
    pub end: u64,
    pub done: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipRange {
    pub start_sec: f64,
    pub end_sec: f64,
    pub exact: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: DownloadId,
    pub url: String,
    pub audio_url: Option<String>,
    pub filename: String,
    pub save_dir: PathBuf,
    pub final_path: Option<PathBuf>,
    pub kind: DownloadKind,
    pub status: DownloadStatus,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub speed_bps: f64,
    pub connections: u8,
    pub speed_limit_kbps: u64,
    pub queue_name: String,
    pub headers: HashMap<String, String>,
    pub referrer: Option<String>,
    pub subtitles: Option<String>,
    pub clip: Option<ClipRange>,
    pub error: Option<String>,
    pub retries: u32,
    pub created_at: DateTime<Utc>,
}

impl DownloadRecord {
    pub fn progress_pct(&self) -> f32 {
        if self.total_bytes == 0 {
            return if self.status == DownloadStatus::Done { 100.0 } else { 0.0 };
        }
        ((self.downloaded_bytes as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32
    }

    pub fn eta_seconds(&self) -> Option<u64> {
        if self.status != DownloadStatus::Downloading || self.total_bytes == 0 || self.speed_bps <= 1.0 {
            return None;
        }
        let rem = self.total_bytes.saturating_sub(self.downloaded_bytes);
        Some((rem as f64 / self.speed_bps).ceil() as u64)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schedule {
    pub enabled: bool,
    /// 24-hour "HH:MM"
    pub start_at: String,
    /// 24-hour "HH:MM"
    pub stop_at: String,
    pub after_done: AfterDone,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            start_at: "02:00".into(),
            stop_at: "07:00".into(),
            after_done: AfterDone::None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueDef {
    pub name: String,
    pub max_concurrent: usize,
    pub schedule: Schedule,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub download_dir: PathBuf,
    pub max_connections: u8,
    pub max_concurrent: usize,
    pub global_speed_limit_kbps: u64,
    pub api_port: u16,
    pub auto_categorize: bool,
    pub watch_clipboard: bool,
    pub auto_start_windows: bool,
    pub language: String,
    pub proxy_url: Option<String>,
    pub queues: Vec<QueueDef>,
}

impl Default for AppSettings {
    fn default() -> Self {
        let dl = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(|p| p.join("AR-Downloader")))
            .unwrap_or_else(|| PathBuf::from("downloads"));
        Self {
            download_dir: dl,
            max_connections: 8,
            max_concurrent: 3,
            global_speed_limit_kbps: 0,
            api_port: 9724,
            auto_categorize: true,
            watch_clipboard: true,
            auto_start_windows: false,
            language: "ar".into(),
            proxy_url: None,
            queues: vec![QueueDef {
                name: "Main".into(),
                max_concurrent: 3,
                schedule: Schedule::default(),
            }],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewDownload {
    pub url: String,
    pub filename: Option<String>,
    pub save_dir: Option<PathBuf>,
    pub audio_url: Option<String>,
    pub headers: HashMap<String, String>,
    pub referrer: Option<String>,
    pub subtitles: Option<String>,
    pub clip: Option<ClipRange>,
    pub queue_name: Option<String>,
    pub start_now: bool,
    pub speed_limit_kbps: u64,
}

impl Default for NewDownload {
    fn default() -> Self {
        Self {
            url: String::new(),
            filename: None,
            save_dir: None,
            audio_url: None,
            headers: HashMap::new(),
            referrer: None,
            subtitles: None,
            clip: None,
            queue_name: None,
            start_now: true,
            speed_limit_kbps: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EngineEvent {
    Completed(DownloadId),
    Failed(DownloadId, String),
    QueueFinished(String),
}

pub fn fmt_size(bytes: u64) -> String {
    if bytes == 0 {
        return String::new();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

pub fn fmt_speed(bps: f64) -> String {
    if bps <= 0.0 {
        return "0 B/s".into();
    }
    format!("{}/s", fmt_size(bps as u64))
}

pub fn fmt_duration(seconds: u64) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
