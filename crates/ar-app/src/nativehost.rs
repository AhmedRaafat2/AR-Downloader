//! Register `ar-host.exe` as a Native Messaging Host for Chrome, Edge, and Firefox on Windows.

use anyhow::{anyhow, Result};
use serde_json::json;

pub const HOST_NAME: &str = "com.ahmedraafat.ardownloader";

#[cfg(windows)]
pub fn register_native_host() -> Result<()> {
    let exe_dir = std::env::current_exe()?
        .parent()
        .ok_or_else(|| anyhow!("Cannot locate executable directory"))?
        .to_path_buf();
    let host_exe = exe_dir.join("ar-host.exe");
    let data_dir = ar_engine::store::default_data_dir();
    std::fs::create_dir_all(&data_dir)?;

    let chrome_manifest = json!({
        "name": HOST_NAME,
        "description": "AR-Downloader native messaging bridge",
        "path": host_exe,
        "type": "stdio",
        "allowed_origins": ["chrome-extension://*/"]
    });
    let firefox_manifest = json!({
        "name": HOST_NAME,
        "description": "AR-Downloader native messaging bridge",
        "path": host_exe,
        "type": "stdio",
        "allowed_extensions": ["ar-downloader@ahmedraafat.dev"]
    });

    let chrome_path = data_dir.join("ar-host.chrome.json");
    let firefox_path = data_dir.join("ar-host.firefox.json");
    std::fs::write(&chrome_path, serde_json::to_string_pretty(&chrome_manifest)?)?;
    std::fs::write(&firefox_path, serde_json::to_string_pretty(&firefox_manifest)?)?;

    for (key, path) in [
        (format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{HOST_NAME}"), &chrome_path),
        (format!(r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\{HOST_NAME}"), &chrome_path),
        (format!(r"HKCU\Software\Mozilla\NativeMessagingHosts\{HOST_NAME}"), &firefox_path),
    ] {
        let _ = std::process::Command::new("reg")
            .args(["add", &key, "/ve", "/t", "REG_SZ", "/d", &path.display().to_string(), "/f"])
            .status();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn register_native_host() -> Result<()> {
    Ok(())
}
