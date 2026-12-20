//! Native messaging helper started by Chrome/Edge/Firefox for AR-Downloader.
//!
//! Protocol: 4-byte native-endian length prefix followed by UTF-8 JSON.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const DEFAULT_PORT: u16 = 9724;
const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

fn main() {
    let stdout = Arc::new(Mutex::new(std::io::stdout()));
    let mut stdin = std::io::stdin().lock();

    while let Some(msg) = read_message(&mut stdin) {
        let out = Arc::clone(&stdout);
        std::thread::spawn(move || {
            let reply = forward_message(&msg);
            write_message(&out, &reply);
        });
    }
}

fn read_message(input: &mut impl Read) -> Option<Value> {
    let mut len_buf = [0u8; 4];
    input.read_exact(&mut len_buf).ok()?;
    let len = u32::from_ne_bytes(len_buf) as usize;
    if len == 0 || len > MAX_MESSAGE_BYTES {
        return None;
    }
    let mut buf = vec![0u8; len];
    input.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn write_message(out: &Mutex<std::io::Stdout>, value: &Value) {
    let data = value.to_string();
    let bytes = data.as_bytes();
    if let Ok(mut w) = out.lock() {
        let _ = w.write_all(&(bytes.len() as u32).to_ne_bytes());
        let _ = w.write_all(bytes);
        let _ = w.flush();
    }
}

fn forward_message(msg: &Value) -> Value {
    let port = msg["port"].as_u64().unwrap_or(DEFAULT_PORT as u64) as u16;
    let path = msg["path"].as_str().unwrap_or("/health");
    let method = msg["method"].as_str().unwrap_or("GET");
    let url = format!("http://127.0.0.1:{port}{path}");

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };

    let req = if method.eq_ignore_ascii_case("POST") {
        client.post(&url).json(&msg["body"])
    } else {
        client.get(&url)
    };

    match req.send() {
        Ok(resp) => resp
            .json::<Value>()
            .unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() })),
        Err(e) => json!({ "ok": false, "error": format!("AR-Downloader unreachable: {e}") }),
    }
}
