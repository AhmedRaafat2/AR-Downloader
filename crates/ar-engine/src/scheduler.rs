//! Queue scheduler helpers and post-completion system actions.

use crate::model::AfterDone;

pub fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let (h, m) = raw.trim().split_once(':')?;
    let hour = h.parse::<u32>().ok()?;
    let min = m.parse::<u32>().ok()?;
    if hour < 24 && min < 60 {
        Some((hour, min))
    } else {
        None
    }
}

pub fn run_after_done(action: AfterDone) {
    match action {
        AfterDone::None => {}
        AfterDone::Exit => std::process::exit(0),
        AfterDone::Sleep => {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .spawn();
            }
        }
        AfterDone::Shutdown => {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("shutdown")
                    .args(["/s", "/t", "30"])
                    .spawn();
            }
        }
    }
}
