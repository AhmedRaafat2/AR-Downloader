//! Locate and optionally download external media tools (`yt-dlp`, `ffmpeg`).

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

pub fn tools_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("tools");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    crate::store::default_data_dir().join("tools")
}

pub fn find_tool(name: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let local = tools_dir().join(&exe_name);
    if local.exists() {
        return Some(local);
    }
    if let Ok(path_var) = std::env::var("PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for dir in path_var.split(sep) {
            let p = Path::new(dir).join(&exe_name);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// Download the latest official `yt-dlp.exe` into `tools/`.
pub async fn download_ytdlp(client: &reqwest::Client) -> Result<PathBuf> {
    let dir = tools_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let target = dir.join(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" });
    let url = if cfg!(windows) {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    };
    let resp = client.get(url).send().await?.error_for_status()?;
    let bytes = resp.bytes().await?;
    if bytes.is_empty() {
        return Err(anyhow!("Downloaded yt-dlp binary was empty"));
    }
    tokio::fs::write(&target, &bytes).await?;
    Ok(target)
}

/// Download and extract a Windows `ffmpeg.exe` build into `tools/` using PowerShell's `Expand-Archive`.
pub async fn download_ffmpeg(client: &reqwest::Client) -> Result<PathBuf> {
    if !cfg!(windows) {
        return Err(anyhow!("Auto-download of ffmpeg is currently configured for Windows; install via package manager."));
    }
    let dir = tools_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let zip_path = dir.join("ffmpeg-download.zip");
    let extract_dir = dir.join("ffmpeg-tmp");
    let target = dir.join("ffmpeg.exe");

    let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
    let resp = client.get(url).send().await?.error_for_status()?;
    let bytes = resp.bytes().await?;
    if bytes.is_empty() {
        return Err(anyhow!("Downloaded ffmpeg archive was empty"));
    }
    tokio::fs::write(&zip_path, &bytes).await?;

    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    tokio::fs::create_dir_all(&extract_dir).await?;

    let script = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force; $exe = Get-ChildItem -Path '{}' -Filter 'ffmpeg.exe' -Recurse | Select-Object -First 1; if (-not $exe) {{ exit 1 }}; Copy-Item $exe.FullName '{}' -Force",
        zip_path.display(),
        extract_dir.display(),
        extract_dir.display(),
        target.display()
    );
    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-Command", &script]);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().await?;
    let _ = tokio::fs::remove_file(&zip_path).await;
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;
    if !out.status.success() || !target.exists() {
        return Err(anyhow!("Failed to extract ffmpeg.exe"));
    }
    Ok(target)
}
