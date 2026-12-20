//! Native HLS (`.m3u8`) playlist parser and segment downloader.

use anyhow::{anyhow, Result};
use std::path::Path;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Debug, Clone)]
pub struct HlsVariant {
    pub url: String,
    pub height: u32,
    pub bandwidth: u64,
}

pub fn parse_master_variants(playlist: &str, base_url: &str) -> Vec<HlsVariant> {
    let base = Url::parse(base_url).ok();
    let lines: Vec<&str> = playlist.lines().map(str::trim).collect();
    let mut out = Vec::new();
    for i in 0..lines.len() {
        if !lines[i].starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let attrs = lines[i];
        let mut uri = "";
        for line in &lines[i + 1..] {
            if !line.is_empty() && !line.starts_with('#') {
                uri = line;
                break;
            }
        }
        if uri.is_empty() {
            continue;
        }
        let resolved = match &base {
            Some(b) => b.join(uri).map(|u| u.to_string()).unwrap_or_else(|_| uri.to_string()),
            None => uri.to_string(),
        };
        let height = attrs
            .split(',')
            .find_map(|p| p.trim().strip_prefix("RESOLUTION="))
            .and_then(|r| r.split('x').nth(1))
            .and_then(|h| h.parse::<u32>().ok())
            .unwrap_or(0);
        let bandwidth = attrs
            .split(',')
            .find_map(|p| p.trim().strip_prefix("BANDWIDTH="))
            .and_then(|b| b.parse::<u64>().ok())
            .unwrap_or(0);
        out.push(HlsVariant {
            url: resolved,
            height,
            bandwidth,
        });
    }
    out.sort_by(|a, b| b.height.cmp(&a.height).then(b.bandwidth.cmp(&a.bandwidth)));
    out
}

pub fn parse_media_segments(playlist: &str, base_url: &str) -> Vec<String> {
    let base = Url::parse(base_url).ok();
    playlist
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|uri| match &base {
            Some(b) => b.join(uri).map(|u| u.to_string()).unwrap_or_else(|_| uri.to_string()),
            None => uri.to_string(),
        })
        .collect()
}

pub async fn download_hls_stream(
    client: &reqwest::Client,
    playlist_url: &str,
    output_path: &Path,
    cancel: &CancellationToken,
) -> Result<u64> {
    let text = client.get(playlist_url).send().await?.error_for_status()?.text().await?;
    let variants = parse_master_variants(&text, playlist_url);
    let (media_url, media_text) = if let Some(best) = variants.first() {
        let t = client.get(&best.url).send().await?.error_for_status()?.text().await?;
        (best.url.clone(), t)
    } else {
        (playlist_url.to_string(), text)
    };

    let segments = parse_media_segments(&media_text, &media_url);
    if segments.is_empty() {
        return Err(anyhow!("No segments found in HLS playlist"));
    }

    let mut out = tokio::fs::File::create(output_path).await?;
    let mut total_written = 0u64;
    for seg_url in segments {
        if cancel.is_cancelled() {
            return Ok(total_written);
        }
        let bytes = client.get(&seg_url).send().await?.error_for_status()?.bytes().await?;
        out.write_all(&bytes).await?;
        total_written += bytes.len() as u64;
    }
    out.flush().await?;
    Ok(total_written)
}
