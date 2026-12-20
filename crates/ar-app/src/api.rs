//! Local HTTP API bridge for AR-Downloader browser extensions (`127.0.0.1`).

use ar_engine::{grabber, ytdlp, ClipRange, Manager, NewDownload};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};
use tokio::runtime::Handle;

pub fn start_api_server(mgr: Arc<Manager>, rt: Handle, port: u16) -> Option<std::thread::JoinHandle<()>> {
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).ok()?;
    Some(std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let mgr_c = Arc::clone(&mgr);
            let rt_c = rt.clone();
            std::thread::spawn(move || handle_request(req, mgr_c, rt_c));
        }
    }))
}

fn json_response(status: u16, body: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    let bytes = body.to_string().into_bytes();
    let mut resp = Response::from_data(bytes).with_status_code(status);
    for (k, v) in [
        ("Content-Type", "application/json; charset=utf-8"),
        ("Access-Control-Allow-Origin", "*"),
        ("Access-Control-Allow-Headers", "Content-Type, X-AR-Downloader"),
        ("Access-Control-Allow-Methods", "GET, POST, OPTIONS"),
    ] {
        if let Ok(h) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            resp = resp.with_header(h);
        }
    }
    resp
}

fn read_json_body(req: &mut Request) -> Value {
    let mut buf = String::new();
    let _ = req.as_reader().take(2 * 1024 * 1024).read_to_string(&mut buf);
    serde_json::from_str(&buf).unwrap_or(Value::Null)
}

fn handle_request(mut req: Request, mgr: Arc<Manager>, rt: Handle) {
    if req.method() == &Method::Options {
        let _ = req.respond(json_response(200, json!({ "ok": true })));
        return;
    }

    let path = req.url().split('?').next().unwrap_or("/").to_string();
    match (req.method(), path.as_str()) {
        (&Method::Get, "/health") => {
            let _ = req.respond(json_response(
                200,
                json!({
                    "ok": true,
                    "app": "AR-Downloader",
                    "version": env!("CARGO_PKG_VERSION"),
                    "author": "Ahmed Raafat"
                }),
            ));
        }
        (&Method::Get, "/downloads") => {
            let list = mgr.list();
            let _ = req.respond(json_response(200, json!({ "ok": true, "items": list })));
        }
        (&Method::Post, "/add") => {
            let data = read_json_body(&mut req);
            let url = data["url"].as_str().unwrap_or("").trim().to_string();
            if url.is_empty() {
                let _ = req.respond(json_response(400, json!({ "ok": false, "error": "Missing url" })));
                return;
            }
            let mut headers = HashMap::new();
            if let Some(obj) = data["headers"].as_object() {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        headers.insert(k.clone(), s.to_string());
                    }
                }
            }
            let clip = data["clip"].as_object().and_then(|c| {
                let start_sec = c.get("start")?.as_f64()?;
                let end_sec = c.get("end")?.as_f64()?;
                let exact = c.get("exact").and_then(|v| v.as_bool()).unwrap_or(false);
                if end_sec > start_sec {
                    Some(ClipRange { start_sec, end_sec, exact })
                } else {
                    None
                }
            });
            let new_dl = NewDownload {
                url,
                filename: data["fileName"].as_str().map(|s| s.to_string()),
                audio_url: data["audioUrl"].as_str().filter(|s| !s.is_empty()).map(|s| s.to_string()),
                headers,
                referrer: data["referrer"].as_str().map(|s| s.to_string()),
                subtitles: data["subs"].as_str().map(|s| s.to_string()),
                clip,
                start_now: true,
                ..Default::default()
            };
            match mgr.add(new_dl) {
                Ok(rec) => {
                    let _ = req.respond(json_response(
                        200,
                        json!({ "ok": true, "id": rec.id, "fileName": rec.filename }),
                    ));
                }
                Err(e) => {
                    let _ = req.respond(json_response(400, json!({ "ok": false, "error": e.to_string() })));
                }
            }
        }
        (&Method::Post, "/resolve") => {
            let data = read_json_body(&mut req);
            let url = data["url"].as_str().unwrap_or("").trim().to_string();
            if url.is_empty() {
                let _ = req.respond(json_response(400, json!({ "ok": false, "error": "Missing url" })));
                return;
            }
            match rt.block_on(ytdlp::inspect_video(&url)) {
                Ok(info) => {
                    let _ = req.respond(json_response(
                        200,
                        json!({
                            "ok": true,
                            "title": info.title,
                            "duration": info.duration_sec,
                            "options": info.options,
                            "subtitles": info.subtitles
                        }),
                    ));
                }
                Err(e) => {
                    let _ = req.respond(json_response(400, json!({ "ok": false, "error": e.to_string() })));
                }
            }
        }
        (&Method::Post, "/playlist") => {
            let data = read_json_body(&mut req);
            let url = data["url"].as_str().unwrap_or("").trim().to_string();
            match rt.block_on(ytdlp::inspect_playlist(&url)) {
                Ok(entries) => {
                    let _ = req.respond(json_response(200, json!({ "ok": true, "entries": entries })));
                }
                Err(e) => {
                    let _ = req.respond(json_response(400, json!({ "ok": false, "error": e.to_string() })));
                }
            }
        }
        (&Method::Post, "/subtitles") => {
            let data = read_json_body(&mut req);
            let url = data["url"].as_str().unwrap_or("").trim().to_string();
            let lang = data["lang"].as_str().unwrap_or("en").trim().to_string();
            let fmt = data["format"].as_str().unwrap_or("srt").trim().to_string();
            let dir = mgr.settings().download_dir.join("Subtitles");
            match rt.block_on(ytdlp::download_subtitles(&url, &lang, &fmt, &dir)) {
                Ok(saved) => {
                    let _ = req.respond(json_response(200, json!({ "ok": true, "dir": saved })));
                }
                Err(e) => {
                    let _ = req.respond(json_response(400, json!({ "ok": false, "error": e.to_string() })));
                }
            }
        }
        (&Method::Post, "/grab") => {
            let data = read_json_body(&mut req);
            let url = data["url"].as_str().unwrap_or("").trim().to_string();
            let client = mgr.client().clone();
            match rt.block_on(grabber::grab_links(&client, &url)) {
                Ok(links) => {
                    let _ = req.respond(json_response(200, json!({ "ok": true, "links": links })));
                }
                Err(e) => {
                    let _ = req.respond(json_response(400, json!({ "ok": false, "error": e.to_string() })));
                }
            }
        }
        _ => {
            let _ = req.respond(json_response(404, json!({ "ok": false, "error": "Not found" })));
        }
    }
}
