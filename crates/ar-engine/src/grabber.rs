//! HTML link grabber to collect downloadable file links from a web page.

use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrabbedLink {
    pub url: String,
    pub filename: String,
    pub category: String,
}

fn attr_url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)(?:href|src)\s*=\s*["']([^"'#]+)["']"#).expect("valid regex"))
}

pub async fn grab_links(client: &reqwest::Client, page_url: &str) -> Result<Vec<GrabbedLink>> {
    let base = Url::parse(page_url)?;
    let html = client.get(page_url).send().await?.error_for_status()?.text().await?;
    Ok(extract_links_from_html(&html, &base))
}

pub fn extract_links_from_html(html: &str, base: &Url) -> Vec<GrabbedLink> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cap in attr_url_re().captures_iter(html) {
        let raw = cap[1].trim();
        let Ok(resolved) = base.join(raw) else { continue };
        if resolved.scheme() != "http" && resolved.scheme() != "https" {
            continue;
        }
        let s = resolved.to_string();
        if !seen.insert(s.clone()) {
            continue;
        }
        let fname = crate::filename::filename_from_url(&s, None);
        let cat = crate::filename::category_for(&fname);
        if cat == "Other" {
            continue;
        }
        out.push(GrabbedLink {
            url: s,
            filename: fname,
            category: cat.to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_downloadable_links() {
        let html = r#"<a href="/files/app.zip">App</a><img src="/logo.png"><a href="https://cdn.example.com/v.mp4">Vid</a>"#;
        let base = Url::parse("https://example.com/page").unwrap();
        let found = extract_links_from_html(html, &base);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].category, "Archives");
        assert_eq!(found[1].category, "Videos");
    }
}
