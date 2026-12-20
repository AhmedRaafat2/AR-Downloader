//! Async token-bucket speed limiter (0 = unlimited).

use std::sync::Mutex;
use std::time::{Duration, Instant};

struct BucketState {
    rate_bps: f64,
    tokens: f64,
    last: Instant,
}

pub struct SpeedLimiter {
    state: Mutex<BucketState>,
}

impl SpeedLimiter {
    pub fn new(limit_kbps: u64) -> Self {
        let rate = (limit_kbps as f64) * 1024.0;
        Self {
            state: Mutex::new(BucketState {
                rate_bps: rate,
                tokens: rate,
                last: Instant::now(),
            }),
        }
    }

    pub fn set_limit_kbps(&self, limit_kbps: u64) {
        if let Ok(mut s) = self.state.lock() {
            s.rate_bps = (limit_kbps as f64) * 1024.0;
            s.tokens = s.rate_bps;
            s.last = Instant::now();
        }
    }

    pub async fn acquire(&self, bytes: usize) {
        if bytes == 0 {
            return;
        }
        loop {
            let wait = {
                let Ok(mut s) = self.state.lock() else { return };
                if s.rate_bps <= 0.0 {
                    return;
                }
                let now = Instant::now();
                let elapsed = now.duration_since(s.last).as_secs_f64();
                s.last = now;
                s.tokens = (s.tokens + elapsed * s.rate_bps).min(s.rate_bps);
                let needed = bytes as f64;
                if s.tokens >= needed {
                    s.tokens -= needed;
                    return;
                }
                Duration::from_secs_f64(((needed - s.tokens) / s.rate_bps).min(0.25))
            };
            tokio::time::sleep(wait).await;
        }
    }
}
