//! Magnet and `.torrent` handling helper for AR-Downloader.
//!
//! Uses `aria2c` from `tools/` or `PATH` when available to download torrents/magnets cleanly.

use crate::tools::find_tool;
use anyhow::{anyhow, Result};
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

pub fn is_magnet_or_torrent(input: &str) -> bool {
    let low = input.trim().to_ascii_lowercase();
    low.starts_with("magnet:?") || low.ends_with(".torrent")
}

#[cfg(windows)]
fn hide_window(cmd: &mut Command) {
    cmd.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn hide_window(_cmd: &mut Command) {}

pub async fn download_with_aria2c(target: &str, save_dir: &Path) -> Result<()> {
    let bin = find_tool("aria2c")
        .ok_or_else(|| anyhow!("aria2c not found. Place aria2c in tools/ or PATH to enable torrent/magnet downloads."))?;
    tokio::fs::create_dir_all(save_dir).await?;
    let mut cmd = Command::new(bin);
    cmd.args(["--seed-time=0", "--dir"])
        .arg(save_dir)
        .arg(target)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let out = cmd.output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("aria2c failed: {}", err.trim()));
    }
    Ok(())
}
