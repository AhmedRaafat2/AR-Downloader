//! Core download manager: multi-connection segmented HTTP, resume, HLS, A/V mux, queues, and persistence.

use crate::filename::{category_for, filename_from_url, sanitize_filename, unique_path};
use crate::ftp;
use crate::hls;
use crate::limiter::SpeedLimiter;
use crate::model::{
    AppSettings, DownloadId, DownloadKind, DownloadRecord, DownloadStatus, EngineEvent, NewDownload, Segment,
};
use crate::scheduler;
use crate::store;
use crate::torrent;
use crate::ytdlp;
use anyhow::{anyhow, Result};
use chrono::{Timelike, Utc};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, RANGE, REFERER, USER_AGENT};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::runtime::Handle;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

struct Entry {
    rec: DownloadRecord,
    limiter: Arc<SpeedLimiter>,
    cancel: Option<CancellationToken>,
}

struct Inner {
    settings: AppSettings,
    entries: BTreeMap<DownloadId, Entry>,
    global_limiter: Arc<SpeedLimiter>,
}

pub struct Manager {
    inner: Arc<Mutex<Inner>>,
    rt: Handle,
    client: reqwest::Client,
    events: broadcast::Sender<EngineEvent>,
}

impl Manager {
    pub fn new(rt: Handle) -> Arc<Self> {
        let settings = store::load_settings();
        let global_limiter = Arc::new(SpeedLimiter::new(settings.global_speed_limit_kbps));
        let client = build_client(settings.proxy_url.as_deref());

        let mut entries = BTreeMap::new();
        for mut rec in store::load_downloads() {
            if rec.status == DownloadStatus::Downloading {
                rec.status = DownloadStatus::Paused;
                rec.speed_bps = 0.0;
            }
            let limiter = Arc::new(SpeedLimiter::new(rec.speed_limit_kbps));
            entries.insert(rec.id.clone(), Entry { rec, limiter, cancel: None });
        }

        let (events, _) = broadcast::channel(128);
        let mgr = Arc::new(Self {
            inner: Arc::new(Mutex::new(Inner {
                settings,
                entries,
                global_limiter,
            })),
            rt,
            client,
            events,
        });
        mgr.spawn_scheduler();
        mgr
    }

    fn spawn_scheduler(self: &Arc<Self>) {
        let mgr = Arc::clone(self);
        self.rt.spawn(async move {
            let mut last_tick: Option<(u32, u32)> = None;
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let now = chrono::Local::now();
                let hm = (now.hour(), now.minute());
                if last_tick == Some(hm) {
                    continue;
                }
                last_tick = Some(hm);
                let settings = mgr.settings();
                for q in settings.queues {
                    if !q.schedule.enabled {
                        continue;
                    }
                    if scheduler::parse_hhmm(&q.schedule.start_at) == Some(hm) {
                        mgr.start_all();
                    }
                    if scheduler::parse_hhmm(&q.schedule.stop_at) == Some(hm) {
                        mgr.pause_all();
                        scheduler::run_after_done(q.schedule.after_done);
                    }
                }
            }
        });
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.events.subscribe()
    }

    pub fn settings(&self) -> AppSettings {
        self.inner.lock().unwrap().settings.clone()
    }

    pub fn update_settings(&self, new_settings: AppSettings) -> Result<()> {
        store::save_settings(&new_settings)?;
        {
            let mut inner = self.inner.lock().unwrap();
            inner.global_limiter.set_limit_kbps(new_settings.global_speed_limit_kbps);
            inner.settings = new_settings;
        }
        Ok(())
    }

    pub fn list(&self) -> Vec<DownloadRecord> {
        let inner = self.inner.lock().unwrap();
        let mut out: Vec<DownloadRecord> = inner.entries.values().map(|e| e.rec.clone()).collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        out
    }

    pub fn get(&self, id: &str) -> Option<DownloadRecord> {
        self.inner.lock().unwrap().entries.get(id).map(|e| e.rec.clone())
    }

    pub fn add(self: &Arc<Self>, req: NewDownload) -> Result<DownloadRecord> {
        let url = req.url.trim().to_string();
        let low = url.to_ascii_lowercase();
        let is_torrent = torrent::is_magnet_or_torrent(&url);
        if !low.starts_with("http://") && !low.starts_with("https://") && !low.starts_with("ftp://") && !is_torrent {
            return Err(anyhow!("Only http/https/ftp/magnet URLs are supported"));
        }

        let settings = self.settings();
        let filename = match req.filename.as_deref() {
            Some(name) if !name.trim().is_empty() => sanitize_filename(name),
            _ if is_torrent => "torrent_download".into(),
            _ => filename_from_url(&url, None),
        };
        let mut save_dir = req.save_dir.clone().unwrap_or_else(|| settings.download_dir.clone());
        if req.save_dir.is_none() && settings.auto_categorize {
            save_dir = save_dir.join(category_for(&filename));
        }
        std::fs::create_dir_all(&save_dir)?;

        let kind = if is_torrent {
            DownloadKind::Torrent
        } else if low.starts_with("ftp://") {
            DownloadKind::Ftp
        } else if low.contains(".m3u8") {
            DownloadKind::Hls
        } else if req.audio_url.is_some() || req.clip.is_some() {
            DownloadKind::Media
        } else {
            DownloadKind::Http
        };

        let rec = DownloadRecord {
            id: Uuid::new_v4().simple().to_string()[..12].to_string(),
            url,
            audio_url: req.audio_url.filter(|s| !s.trim().is_empty()),
            filename,
            save_dir,
            final_path: None,
            kind,
            status: if req.start_now { DownloadStatus::Queued } else { DownloadStatus::Paused },
            total_bytes: 0,
            downloaded_bytes: 0,
            speed_bps: 0.0,
            connections: settings.max_connections.clamp(1, 32),
            speed_limit_kbps: req.speed_limit_kbps,
            queue_name: req.queue_name.unwrap_or_else(|| "Main".into()),
            headers: req.headers,
            referrer: req.referrer,
            subtitles: req.subtitles,
            clip: req.clip,
            error: None,
            retries: 0,
            created_at: Utc::now(),
        };

        {
            let mut inner = self.inner.lock().unwrap();
            let limiter = Arc::new(SpeedLimiter::new(rec.speed_limit_kbps));
            inner.entries.insert(rec.id.clone(), Entry { rec: rec.clone(), limiter, cancel: None });
            persist_locked(&inner);
        }
        self.pump_queue();
        Ok(rec)
    }

    pub fn add_batch(self: &Arc<Self>, urls: &[String]) -> usize {
        let mut added = 0;
        for u in urls {
            let trimmed = u.trim();
            if trimmed.is_empty() {
                continue;
            }
            if self
                .add(NewDownload {
                    url: trimmed.to_string(),
                    start_now: true,
                    ..Default::default()
                })
                .is_ok()
            {
                added += 1;
            }
        }
        added
    }

    pub fn export_urls(&self, path: &Path) -> Result<()> {
        let lines: Vec<String> = self.list().into_iter().map(|r| r.url).collect();
        std::fs::write(path, lines.join("\n"))?;
        Ok(())
    }

    pub fn import_urls(self: &Arc<Self>, path: &Path) -> Result<usize> {
        let text = std::fs::read_to_string(path)?;
        let urls: Vec<String> = text.lines().map(|l| l.trim().to_string()).collect();
        Ok(self.add_batch(&urls))
    }

    pub fn pause(&self, id: &str) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(entry) = inner.entries.get_mut(id) {
            if let Some(cancel) = entry.cancel.take() {
                cancel.cancel();
            }
            if matches!(entry.rec.status, DownloadStatus::Downloading | DownloadStatus::Queued) {
                entry.rec.status = DownloadStatus::Paused;
                entry.rec.speed_bps = 0.0;
            }
            persist_locked(&inner);
        }
    }

    pub fn resume(self: &Arc<Self>, id: &str) {
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(entry) = inner.entries.get_mut(id) {
                if entry.rec.status == DownloadStatus::Done {
                    return;
                }
                entry.rec.error = None;
                entry.rec.status = DownloadStatus::Queued;
                persist_locked(&inner);
            }
        }
        self.pump_queue();
    }

    pub fn remove(&self, id: &str, delete_file: bool) {
        let removed = {
            let mut inner = self.inner.lock().unwrap();
            let entry = inner.entries.remove(id);
            persist_locked(&inner);
            entry
        };
        if let Some(mut entry) = removed {
            if let Some(cancel) = entry.cancel.take() {
                cancel.cancel();
            }
            let part = entry.rec.save_dir.join(format!("{}.part", entry.rec.filename));
            let state = entry.rec.save_dir.join(format!("{}.ardl.json", entry.rec.filename));
            let _ = std::fs::remove_file(part);
            let _ = std::fs::remove_file(state);
            if delete_file {
                if let Some(fp) = entry.rec.final_path {
                    let _ = std::fs::remove_file(fp);
                }
            }
        }
    }

    pub fn pause_all(&self) {
        let mut inner = self.inner.lock().unwrap();
        for entry in inner.entries.values_mut() {
            if let Some(c) = entry.cancel.take() {
                c.cancel();
            }
            if matches!(entry.rec.status, DownloadStatus::Downloading | DownloadStatus::Queued) {
                entry.rec.status = DownloadStatus::Paused;
                entry.rec.speed_bps = 0.0;
            }
        }
        persist_locked(&inner);
    }

    pub fn start_all(self: &Arc<Self>) {
        {
            let mut inner = self.inner.lock().unwrap();
            for entry in inner.entries.values_mut() {
                if matches!(entry.rec.status, DownloadStatus::Paused | DownloadStatus::Failed) {
                    entry.rec.error = None;
                    entry.rec.status = DownloadStatus::Queued;
                }
            }
            persist_locked(&inner);
        }
        self.pump_queue();
    }

    pub fn shutdown(&self) {
        self.pause_all();
    }

    fn pump_queue(self: &Arc<Self>) {
        let to_start: Vec<(String, CancellationToken)> = {
            let mut inner = self.inner.lock().unwrap();
            let active = inner
                .entries
                .values()
                .filter(|e| e.rec.status == DownloadStatus::Downloading)
                .count();
            let slots = inner.settings.max_concurrent.saturating_sub(active);
            if slots == 0 {
                return;
            }
            let mut queued: Vec<(chrono::DateTime<Utc>, String)> = inner
                .entries
                .values()
                .filter(|e| e.rec.status == DownloadStatus::Queued)
                .map(|e| (e.rec.created_at, e.rec.id.clone()))
                .collect();
            queued.sort_by_key(|(t, _)| *t);

            let mut out = Vec::new();
            for (_, id) in queued.into_iter().take(slots) {
                if let Some(entry) = inner.entries.get_mut(&id) {
                    let cancel = CancellationToken::new();
                    entry.rec.status = DownloadStatus::Downloading;
                    entry.rec.speed_bps = 0.0;
                    entry.cancel = Some(cancel.clone());
                    out.push((id, cancel));
                }
            }
            persist_locked(&inner);
            out
        };

        for (id, cancel) in to_start {
            let mgr = Arc::clone(self);
            self.rt.spawn(async move {
                mgr.run_download(id, cancel).await;
            });
        }
    }

    async fn run_download(self: Arc<Self>, id: String, cancel: CancellationToken) {
        let (rec, item_limiter, global_limiter) = {
            let inner = self.inner.lock().unwrap();
            let Some(e) = inner.entries.get(&id) else { return };
            (e.rec.clone(), Arc::clone(&e.limiter), Arc::clone(&inner.global_limiter))
        };

        let result = match rec.kind {
            DownloadKind::Ftp => {
                let out_path = unique_path(&rec.save_dir, &rec.filename);
                ftp::download_ftp(&rec.url, &out_path).await.map(|bytes| (out_path, bytes))
            }
            DownloadKind::Torrent => torrent::download_with_aria2c(&rec.url, &rec.save_dir)
                .await
                .map(|()| (rec.save_dir.clone(), 0)),
            DownloadKind::Hls => {
                let out_path = unique_path(&rec.save_dir, &rec.filename);
                hls::download_hls_stream(&self.client, &rec.url, &out_path, &cancel)
                    .await
                    .map(|bytes| (out_path, bytes))
            }
            DownloadKind::Http | DownloadKind::Media => {
                let headers = build_headers(&rec.headers, rec.referrer.as_deref());
                if let Some(audio_url) = rec.audio_url.clone() {
                    self.download_and_mux(
                        &id,
                        &rec,
                        &audio_url,
                        headers,
                        item_limiter,
                        global_limiter,
                        &cancel,
                    )
                    .await
                } else {
                    self.download_http_segmented(
                        &id,
                        &rec.url,
                        &rec.save_dir,
                        &rec.filename,
                        rec.connections,
                        headers,
                        item_limiter,
                        global_limiter,
                        &cancel,
                    )
                    .await
                }
            }
        };

        let mut finish_event = None;
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(entry) = inner.entries.get_mut(&id) {
                entry.cancel = None;
                entry.rec.speed_bps = 0.0;
                if cancel.is_cancelled() {
                    entry.rec.status = DownloadStatus::Paused;
                } else {
                    match result {
                        Ok((final_path, bytes)) => {
                            entry.rec.status = DownloadStatus::Done;
                            entry.rec.filename = final_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&entry.rec.filename)
                                .to_string();
                            entry.rec.final_path = Some(final_path);
                            if entry.rec.total_bytes == 0 {
                                entry.rec.total_bytes = bytes;
                            }
                            entry.rec.downloaded_bytes = entry.rec.total_bytes;
                            finish_event = Some(EngineEvent::Completed(id.clone()));
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            entry.rec.status = DownloadStatus::Failed;
                            entry.rec.error = Some(msg.clone());
                            finish_event = Some(EngineEvent::Failed(id.clone(), msg));
                        }
                    }
                }
            }
            persist_locked(&inner);
        }

        if let Some(ev) = finish_event {
            let _ = self.events.send(ev);
        }
        self.pump_queue();
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_and_mux(
        &self,
        id: &str,
        rec: &DownloadRecord,
        audio_url: &str,
        headers: HeaderMap,
        item_limiter: Arc<SpeedLimiter>,
        global_limiter: Arc<SpeedLimiter>,
        cancel: &CancellationToken,
    ) -> Result<(PathBuf, u64)> {
        let tmp_video_name = format!(".{id}.video.tmp");
        let tmp_audio_name = format!(".{id}.audio.tmp");
        let (v_path, _) = self
            .download_http_segmented(
                id,
                &rec.url,
                &rec.save_dir,
                &tmp_video_name,
                rec.connections,
                headers.clone(),
                Arc::clone(&item_limiter),
                Arc::clone(&global_limiter),
                cancel,
            )
            .await?;
        if cancel.is_cancelled() {
            return Ok((v_path, 0));
        }
        let (a_path, _) = self
            .download_http_segmented(
                id,
                audio_url,
                &rec.save_dir,
                &tmp_audio_name,
                (rec.connections / 2).max(1),
                headers,
                item_limiter,
                global_limiter,
                cancel,
            )
            .await?;
        if cancel.is_cancelled() {
            let _ = std::fs::remove_file(&v_path);
            let _ = std::fs::remove_file(&a_path);
            return Ok((v_path, 0));
        }

        let final_path = unique_path(&rec.save_dir, &rec.filename);
        let mux_res = ytdlp::mux_av(&v_path, &a_path, &final_path).await;
        let _ = std::fs::remove_file(&v_path);
        let _ = std::fs::remove_file(&a_path);
        mux_res?;

        let final_out = if let Some(clip) = &rec.clip {
            let clipped = unique_path(&rec.save_dir, &format!("clip_{}", rec.filename));
            ytdlp::cut_clip(&final_path, &clipped, clip).await?;
            let _ = std::fs::remove_file(&final_path);
            clipped
        } else {
            final_path
        };

        let size = tokio::fs::metadata(&final_out).await.map(|m| m.len()).unwrap_or(0);
        Ok((final_out, size))
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_http_segmented(
        &self,
        id: &str,
        url: &str,
        save_dir: &Path,
        filename: &str,
        connections: u8,
        headers: HeaderMap,
        item_limiter: Arc<SpeedLimiter>,
        global_limiter: Arc<SpeedLimiter>,
        cancel: &CancellationToken,
    ) -> Result<(PathBuf, u64)> {
        let (total, accept_ranges, cd) = probe_url(&self.client, url, &headers).await;
        let resolved_name = if filename == "download" {
            filename_from_url(url, cd.as_deref())
        } else {
            filename.to_string()
        };

        let part_path = save_dir.join(format!("{resolved_name}.part"));
        let state_path = save_dir.join(format!("{resolved_name}.ardl.json"));

        let mut segments = if accept_ranges && total > 0 && state_path.exists() && part_path.exists() {
            load_segments(&state_path, url, total).unwrap_or_default()
        } else {
            Vec::new()
        };
        if segments.is_empty() {
            segments = make_segments(total, if accept_ranges && total > 0 { connections } else { 1 });
        }

        let initial_done: u64 = segments.iter().map(|s| s.done).sum();
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(e) = inner.entries.get_mut(id) {
                e.rec.total_bytes = total;
                e.rec.downloaded_bytes = initial_done;
            }
        }

        if !part_path.exists() {
            let f = tokio::fs::File::create(&part_path).await?;
            if accept_ranges && total > 0 {
                f.set_len(total).await?;
            }
        }

        let seg_state = Arc::new(Mutex::new(segments.clone()));
        let meter = Arc::new(Mutex::new((Instant::now(), initial_done)));
        let mut handles = Vec::new();

        for (idx, seg) in segments.into_iter().enumerate() {
            if accept_ranges && total > 0 && seg.start + seg.done > seg.end {
                continue;
            }
            let client = self.client.clone();
            let url_s = url.to_string();
            let headers_c = headers.clone();
            let part_c = part_path.clone();
            let state_c = state_path.clone();
            let seg_state_c = Arc::clone(&seg_state);
            let inner_c = Arc::clone(&self.inner);
            let id_c = id.to_string();
            let meter_c = Arc::clone(&meter);
            let item_lim = Arc::clone(&item_limiter);
            let glob_lim = Arc::clone(&global_limiter);
            let cancel_c = cancel.clone();

            handles.push(tokio::spawn(async move {
                let mut req = client.get(&url_s).headers(headers_c);
                let mut write_pos = 0u64;
                if accept_ranges && total > 0 {
                    let start = seg.start + seg.done;
                    req = req.header(RANGE, format!("bytes={start}-{}", seg.end));
                    write_pos = start;
                }
                let mut resp = req.send().await?.error_for_status()?;
                let mut file = tokio::fs::OpenOptions::new().write(true).create(true).open(&part_c).await?;
                if accept_ranges && total > 0 {
                    file.seek(std::io::SeekFrom::Start(write_pos)).await?;
                }
                let mut last_flush = Instant::now();
                while let Some(chunk) = resp.chunk().await? {
                    if cancel_c.is_cancelled() {
                        break;
                    }
                    let n = chunk.len();
                    item_lim.acquire(n).await;
                    glob_lim.acquire(n).await;
                    file.write_all(&chunk).await?;
                    write_pos += n as u64;
                    {
                        let mut st = seg_state_c.lock().unwrap();
                        st[idx].done += n as u64;
                        let total_done: u64 = st.iter().map(|s| s.done).sum();
                        if let Ok(mut inner) = inner_c.lock() {
                            if let Some(entry) = inner.entries.get_mut(&id_c) {
                                entry.rec.downloaded_bytes = total_done;
                                let mut m = meter_c.lock().unwrap();
                                let dt = m.0.elapsed().as_secs_f64();
                                if dt >= 0.35 {
                                    entry.rec.speed_bps = total_done.saturating_sub(m.1) as f64 / dt;
                                    *m = (Instant::now(), total_done);
                                }
                            }
                        }
                        if accept_ranges && total > 0 && last_flush.elapsed() >= Duration::from_secs(2) {
                            save_segments(&state_c, &url_s, total, &st);
                            last_flush = Instant::now();
                        }
                    }
                }
                file.flush().await?;
                if accept_ranges && total > 0 {
                    let st = seg_state_c.lock().unwrap();
                    save_segments(&state_c, &url_s, total, &st);
                }
                Result::<()>::Ok(())
            }));
        }

        for h in handles {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    cancel.cancel();
                    return Err(e);
                }
                Err(e) => {
                    cancel.cancel();
                    return Err(anyhow!("worker panicked: {e}"));
                }
            }
        }

        if cancel.is_cancelled() {
            return Ok((part_path, 0));
        }

        let final_path = unique_path(save_dir, &resolved_name);
        tokio::fs::rename(&part_path, &final_path).await?;
        let _ = tokio::fs::remove_file(&state_path).await;
        let final_size = tokio::fs::metadata(&final_path).await.map(|m| m.len()).unwrap_or(total);
        Ok((final_path, final_size))
    }
}

fn build_client(proxy_url: Option<&str>) -> reqwest::Client {
    let mut b = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent(DEFAULT_UA);
    if let Some(p) = proxy_url.filter(|s| !s.trim().is_empty()) {
        if let Ok(proxy) = reqwest::Proxy::all(p) {
            b = b.proxy(proxy);
        }
    }
    b.build().unwrap_or_else(|_| reqwest::Client::new())
}

fn build_headers(extra: &HashMap<String, String>, referrer: Option<&str>) -> HeaderMap {
    let mut map = HeaderMap::new();
    map.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
    if let Some(r) = referrer.filter(|s| !s.trim().is_empty()) {
        if let Ok(v) = HeaderValue::from_str(r) {
            map.insert(REFERER, v);
        }
    }
    for (k, v) in extra {
        if let (Ok(name), Ok(val)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
            map.insert(name, val);
        }
    }
    map
}

async fn probe_url(client: &reqwest::Client, url: &str, headers: &HeaderMap) -> (u64, bool, Option<String>) {
    if let Ok(resp) = client.head(url).headers(headers.clone()).send().await {
        if resp.status().is_success() {
            let total = resp
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let accept_ranges = resp
                .headers()
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase().contains("bytes"))
                .unwrap_or(false);
            let cd = resp
                .headers()
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            if total > 0 {
                return (total, accept_ranges, cd);
            }
        }
    }
    if let Ok(resp) = client.get(url).headers(headers.clone()).header(RANGE, "bytes=0-0").send().await {
        let cd = resp
            .headers()
            .get(CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        if resp.status().as_u16() == 206 {
            let total = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.rsplit('/').next())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            return (total, true, cd);
        }
        let total = resp
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        return (total, false, cd);
    }
    (0, false, None)
}

fn make_segments(total: u64, count: u8) -> Vec<Segment> {
    if total == 0 || count <= 1 {
        return vec![Segment {
            start: 0,
            end: total.saturating_sub(1),
            done: 0,
        }];
    }
    let max_by_size = (total / (256 * 1024)).max(1) as usize;
    let eff = (count as usize).min(max_by_size).max(1);
    let chunk = total / eff as u64;
    let mut out = Vec::with_capacity(eff);
    let mut pos = 0u64;
    for i in 0..eff {
        let end = if i == eff - 1 { total - 1 } else { pos + chunk - 1 };
        out.push(Segment { start: pos, end, done: 0 });
        pos = end + 1;
    }
    out
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedSegs {
    url: String,
    total: u64,
    segments: Vec<Segment>,
}

fn save_segments(path: &Path, url: &str, total: u64, segments: &[Segment]) {
    let data = SavedSegs {
        url: url.to_string(),
        total,
        segments: segments.to_vec(),
    };
    if let Ok(json) = serde_json::to_string(&data) {
        let _ = std::fs::write(path, json);
    }
}

fn load_segments(path: &Path, url: &str, total: u64) -> Option<Vec<Segment>> {
    let text = std::fs::read_to_string(path).ok()?;
    let data: SavedSegs = serde_json::from_str(&text).ok()?;
    if data.url == url && data.total == total {
        Some(data.segments)
    } else {
        None
    }
}

fn persist_locked(inner: &Inner) {
    let list: Vec<DownloadRecord> = inner.entries.values().map(|e| e.rec.clone()).collect();
    let _ = store::save_downloads(&list);
}
