//! Check GitHub Releases for newer AR-Downloader versions.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const REPO_LATEST_API: &str = "https://api.github.com/repos/AhmedRaafat2/AR-Downloader/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_tag: String,
    pub release_url: String,
    pub is_newer: bool,
}

pub async fn check_for_updates(client: &reqwest::Client, current_version: &str) -> Result<UpdateInfo> {
    let resp = client
        .get(REPO_LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?;
    let json: Value = resp.json().await?;
    let latest_tag = json["tag_name"].as_str().unwrap_or("").to_string();
    let release_url = json["html_url"].as_str().unwrap_or("").to_string();
    let is_newer = !latest_tag.is_empty() && !latest_tag.contains(current_version);
    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_tag,
        release_url,
        is_newer,
    })
}

/// Download an update asset and verify its SHA-256 digest before accepting it.
pub async fn download_and_verify(
    client: &reqwest::Client,
    asset_url: &str,
    expected_sha256: &str,
    dest: &std::path::Path,
) -> Result<()> {
    let resp = client.get(asset_url).send().await?.error_for_status()?;
    let bytes = resp.bytes().await?;
    tokio::fs::write(dest, &bytes).await?;
    if !expected_sha256.trim().is_empty() {
        let ok = crate::checksum::verify_sha256(dest, expected_sha256)?;
        if !ok {
            let _ = tokio::fs::remove_file(dest).await;
            return Err(anyhow::anyhow!("SHA-256 verification failed for downloaded update"));
        }
    }
    Ok(())
}
