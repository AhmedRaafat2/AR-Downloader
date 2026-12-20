//! JSON persistence for AR-Downloader settings and download records.

use crate::model::{AppSettings, DownloadRecord};
use anyhow::Result;
use std::path::PathBuf;

pub fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "AhmedRaafat", "AR-Downloader")
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("data"))
}

pub fn settings_path() -> PathBuf {
    default_data_dir().join("settings.json")
}

pub fn downloads_path() -> PathBuf {
    default_data_dir().join("downloads.json")
}

pub fn load_settings() -> AppSettings {
    let p = settings_path();
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<()> {
    let p = settings_path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(settings)?;
    std::fs::write(p, json)?;
    Ok(())
}

pub fn load_downloads() -> Vec<DownloadRecord> {
    let p = downloads_path();
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<DownloadRecord>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_downloads(records: &[DownloadRecord]) -> Result<()> {
    let p = downloads_path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(records)?;
    std::fs::write(p, json)?;
    Ok(())
}
