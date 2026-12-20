//! Windows startup registration helper using `reg.exe` (no extra dependencies).

#[cfg(windows)]
pub fn set_enabled(enable: bool) {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let name = "AR-Downloader";
    if enable {
        if let Ok(exe) = std::env::current_exe() {
            let val = format!("\"{}\"", exe.display());
            let _ = std::process::Command::new("reg")
                .args(["add", key, "/v", name, "/t", "REG_SZ", "/d", &val, "/f"])
                .status();
        }
    } else {
        let _ = std::process::Command::new("reg")
            .args(["delete", key, "/v", name, "/f"])
            .status();
    }
}

#[cfg(not(windows))]
pub fn set_enabled(_enable: bool) {}
