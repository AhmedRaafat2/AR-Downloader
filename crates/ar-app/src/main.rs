#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod autostart;
mod nativehost;

use ar_engine::{
    fmt_duration, fmt_size, fmt_speed, grabber, selfupdate, tools, AppSettings, ClipRange, DownloadStatus, Manager,
    NewDownload, QueueDef, Schedule,
};
use eframe::egui;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

struct ArApp {
    mgr: Arc<Manager>,
    rt: Arc<Runtime>,
    api_ok: bool,
    status_msg: Arc<Mutex<String>>,

    // Clipboard watcher
    last_clip: String,
    last_clip_check: Instant,

    // Dialog states
    show_add: bool,
    add_url: String,
    add_name: String,
    add_limit: String,
    add_clip_start: String,
    add_clip_end: String,

    show_batch: bool,
    batch_text: String,

    show_grabber: bool,
    grab_url: String,
    grab_results: Arc<Mutex<Vec<grabber::GrabbedLink>>>,

    show_settings: bool,
    settings_buf: AppSettings,
    settings_conns: String,
    settings_conc: String,
    settings_limit: String,
    settings_port: String,
    settings_proxy: String,
    new_queue_name: String,
}

impl ArApp {
    fn new(mgr: Arc<Manager>, rt: Arc<Runtime>, api_ok: bool) -> Self {
        let s = mgr.settings();
        Self {
            settings_conns: s.max_connections.to_string(),
            settings_conc: s.max_concurrent.to_string(),
            settings_limit: s.global_speed_limit_kbps.to_string(),
            settings_port: s.api_port.to_string(),
            settings_proxy: s.proxy_url.clone().unwrap_or_default(),
            settings_buf: s,
            mgr,
            rt,
            api_ok,
            status_msg: Arc::new(Mutex::new(String::new())),
            last_clip: String::new(),
            last_clip_check: Instant::now(),
            show_add: false,
            add_url: String::new(),
            add_name: String::new(),
            add_limit: "0".into(),
            add_clip_start: String::new(),
            add_clip_end: String::new(),
            show_batch: false,
            batch_text: String::new(),
            show_grabber: false,
            grab_url: String::new(),
            grab_results: Arc::new(Mutex::new(Vec::new())),
            show_settings: false,
            new_queue_name: String::new(),
        }
    }

    fn poll_clipboard(&mut self) {
        if !self.mgr.settings().watch_clipboard || self.last_clip_check.elapsed() < Duration::from_millis(1200) {
            return;
        }
        self.last_clip_check = Instant::now();
        let Ok(mut cb) = arboard::Clipboard::new() else { return };
        let Ok(text) = cb.get_text() else { return };
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed == self.last_clip {
            return;
        }
        self.last_clip = trimmed.to_string();
        let low = trimmed.to_ascii_lowercase();
        let clean = low.split('?').next().unwrap_or(&low);
        let matches_ext = [".zip", ".rar", ".7z", ".exe", ".msi", ".mp4", ".mkv", ".pdf", ".mp3", ".iso", ".torrent"]
            .iter()
            .any(|ext| clean.ends_with(ext));
        if (low.starts_with("http://") || low.starts_with("https://") || low.starts_with("magnet:?")) && matches_ext {
            self.add_url = trimmed.to_string();
            self.show_add = true;
            self.set_status("Detected downloadable link from clipboard.");
        }
    }

    fn set_status(&self, msg: impl Into<String>) {
        if let Ok(mut g) = self.status_msg.lock() {
            *g = msg.into();
        }
    }
}

impl eframe::App for ArApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_clipboard();
        ctx.request_repaint_after(std::time::Duration::from_millis(350));

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("⬇ AR-Downloader");
                ui.label("by Ahmed Raafat");
                ui.separator();

                if ui.button("➕ Add URL").clicked() {
                    self.show_add = true;
                }
                if ui.button("📋 Batch Add").clicked() {
                    self.show_batch = true;
                }
                if ui.button("🔎 Grabber").clicked() {
                    self.show_grabber = true;
                }
                if ui.button("▶ Start All").clicked() {
                    self.mgr.start_all();
                }
                if ui.button("⏸ Pause All").clicked() {
                    self.mgr.pause_all();
                }
                if ui.button("📁 Folder").clicked() {
                    let dir = self.mgr.settings().download_dir;
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that(dir);
                }
                if ui.button("⚙ Settings").clicked() {
                    let s = self.mgr.settings();
                    self.settings_conns = s.max_connections.to_string();
                    self.settings_conc = s.max_concurrent.to_string();
                    self.settings_limit = s.global_speed_limit_kbps.to_string();
                    self.settings_port = s.api_port.to_string();
                    self.settings_proxy = s.proxy_url.clone().unwrap_or_default();
                    self.settings_buf = s;
                    self.show_settings = true;
                }
                if ui.button("⬇ Export").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_file_name("urls.txt").save_file() {
                        match self.mgr.export_urls(&p) {
                            Ok(()) => self.set_status("Exported URL list."),
                            Err(e) => self.set_status(format!("Export failed: {e}")),
                        }
                    }
                }
                if ui.button("⬆ Import").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                        match self.mgr.import_urls(&p) {
                            Ok(n) => self.set_status(format!("Imported {n} URLs.")),
                            Err(e) => self.set_status(format!("Import failed: {e}")),
                        }
                    }
                }
            });
        });

        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let port = self.mgr.settings().api_port;
                let api_text = if self.api_ok {
                    format!("API: 127.0.0.1:{port} (connected)")
                } else {
                    format!("API: 127.0.0.1:{port} (unavailable)")
                };
                ui.label(api_text);
                ui.separator();
                let msg = self.status_msg.lock().map(|s| s.clone()).unwrap_or_default();
                if !msg.is_empty() {
                    ui.label(msg);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let items = self.mgr.list();
            if items.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label("No downloads yet. Click 'Add URL' or use the browser extension.");
                });
                return;
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("downloads_grid")
                    .striped(true)
                    .num_columns(7)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.strong("File");
                        ui.strong("Size");
                        ui.strong("Progress");
                        ui.strong("Speed");
                        ui.strong("ETA");
                        ui.strong("Status");
                        ui.strong("Actions");
                        ui.end_row();

                        for item in items {
                            ui.label(&item.filename);
                            let size_label = if item.total_bytes > 0 {
                                fmt_size(item.total_bytes)
                            } else {
                                "--".into()
                            };
                            ui.label(size_label);
                            ui.add(
                                egui::ProgressBar::new(item.progress_pct() / 100.0)
                                    .desired_width(120.0)
                                    .show_percentage(),
                            );
                            ui.label(if item.status == DownloadStatus::Downloading {
                                fmt_speed(item.speed_bps)
                            } else {
                                "--".into()
                            });
                            ui.label(
                                item.eta_seconds()
                                    .map(fmt_duration)
                                    .unwrap_or_else(|| "--".into()),
                            );
                            let st_text = match item.status {
                                DownloadStatus::Queued => "Queued",
                                DownloadStatus::Downloading => "Downloading",
                                DownloadStatus::Paused => "Paused",
                                DownloadStatus::Done => "Done",
                                DownloadStatus::Failed => "Failed",
                            };
                            ui.label(st_text);

                            ui.horizontal(|ui| {
                                if item.status == DownloadStatus::Downloading || item.status == DownloadStatus::Queued {
                                    if ui.small_button("Pause").clicked() {
                                        self.mgr.pause(&item.id);
                                    }
                                } else if item.status != DownloadStatus::Done {
                                    if ui.small_button("Resume").clicked() {
                                        self.mgr.resume(&item.id);
                                    }
                                } else if ui.small_button("Open").clicked() {
                                    if let Some(p) = &item.final_path {
                                        let _ = open::that(p);
                                    }
                                }
                                if ui.small_button("Folder").clicked() {
                                    let _ = open::that(&item.save_dir);
                                }
                                if ui.small_button("Delete").clicked() {
                                    self.mgr.remove(&item.id, false);
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
        });

        // Add URL dialog
        if self.show_add {
            egui::Window::new("Add Download")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("URL:");
                    ui.text_edit_singleline(&mut self.add_url);
                    ui.label("File name (optional):");
                    ui.text_edit_singleline(&mut self.add_name);
                    ui.label("Speed limit (KB/s, 0 = unlimited):");
                    ui.text_edit_singleline(&mut self.add_limit);
                    ui.horizontal(|ui| {
                        ui.label("Clip start (s):");
                        ui.add(egui::TextEdit::singleline(&mut self.add_clip_start).desired_width(60.0));
                        ui.label("end (s):");
                        ui.add(egui::TextEdit::singleline(&mut self.add_clip_end).desired_width(60.0));
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Start").clicked() {
                            let clip = match (self.add_clip_start.trim().parse::<f64>(), self.add_clip_end.trim().parse::<f64>()) {
                                (Ok(s), Ok(e)) if e > s => Some(ClipRange {
                                    start_sec: s,
                                    end_sec: e,
                                    exact: false,
                                }),
                                _ => None,
                            };
                            let req = NewDownload {
                                url: self.add_url.trim().to_string(),
                                filename: (!self.add_name.trim().is_empty()).then(|| self.add_name.trim().to_string()),
                                speed_limit_kbps: self.add_limit.trim().parse().unwrap_or(0),
                                clip,
                                start_now: true,
                                ..Default::default()
                            };
                            match self.mgr.add(req) {
                                Ok(_) => {
                                    self.add_url.clear();
                                    self.add_name.clear();
                                    self.show_add = false;
                                }
                                Err(e) => self.set_status(format!("Error: {e}")),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_add = false;
                        }
                    });
                });
        }

        // Batch Add dialog
        if self.show_batch {
            egui::Window::new("Batch Add URLs")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("One URL per line:");
                    ui.add(egui::TextEdit::multiline(&mut self.batch_text).desired_rows(8).desired_width(420.0));
                    ui.horizontal(|ui| {
                        if ui.button("Add All").clicked() {
                            let lines: Vec<String> = self.batch_text.lines().map(|s| s.to_string()).collect();
                            let n = self.mgr.add_batch(&lines);
                            self.set_status(format!("Added {n} downloads."));
                            self.batch_text.clear();
                            self.show_batch = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_batch = false;
                        }
                    });
                });
        }

        // Grabber dialog
        if self.show_grabber {
            egui::Window::new("Page Grabber")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Page URL:");
                        ui.text_edit_singleline(&mut self.grab_url);
                        if ui.button("Scan").clicked() {
                            let url = self.grab_url.trim().to_string();
                            let client = self.mgr.client().clone();
                            let results = Arc::clone(&self.grab_results);
                            let status = Arc::clone(&self.status_msg);
                            self.rt.spawn(async move {
                                match grabber::grab_links(&client, &url).await {
                                    Ok(links) => {
                                        if let Ok(mut s) = status.lock() {
                                            *s = format!("Grabber found {} links.", links.len());
                                        }
                                        if let Ok(mut g) = results.lock() {
                                            *g = links;
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut s) = status.lock() {
                                            *s = format!("Grabber error: {e}");
                                        }
                                    }
                                }
                            });
                        }
                    });

                    let links = self.grab_results.lock().map(|g| g.clone()).unwrap_or_default();
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for link in &links {
                            ui.horizontal(|ui| {
                                ui.label(format!("[{}] {}", link.category, link.filename));
                                if ui.small_button("Download").clicked() {
                                    let _ = self.mgr.add(NewDownload {
                                        url: link.url.clone(),
                                        filename: Some(link.filename.clone()),
                                        start_now: true,
                                        ..Default::default()
                                    });
                                }
                            });
                        }
                    });
                    if ui.button("Close").clicked() {
                        self.show_grabber = false;
                    }
                });
        }

        // Settings dialog
        if self.show_settings {
            egui::Window::new("Settings")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Download folder:");
                        ui.label(self.settings_buf.download_dir.display().to_string());
                        if ui.button("Browse").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.settings_buf.download_dir = dir;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Max connections:");
                        ui.text_edit_singleline(&mut self.settings_conns);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Max concurrent:");
                        ui.text_edit_singleline(&mut self.settings_conc);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Global speed limit (KB/s):");
                        ui.text_edit_singleline(&mut self.settings_limit);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Local API port:");
                        ui.text_edit_singleline(&mut self.settings_port);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Proxy URL:");
                        ui.text_edit_singleline(&mut self.settings_proxy);
                    });
                    ui.checkbox(&mut self.settings_buf.auto_categorize, "Auto-categorize files");
                    ui.checkbox(&mut self.settings_buf.watch_clipboard, "Watch clipboard for links");
                    ui.checkbox(&mut self.settings_buf.auto_start_windows, "Start with Windows");

                    ui.horizontal(|ui| {
                        if ui.button("Install / Update yt-dlp").clicked() {
                            let client = self.mgr.client().clone();
                            let status = Arc::clone(&self.status_msg);
                            self.rt.spawn(async move {
                                match tools::download_ytdlp(&client).await {
                                    Ok(p) => {
                                        if let Ok(mut s) = status.lock() {
                                            *s = format!("yt-dlp saved to {}", p.display());
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut s) = status.lock() {
                                            *s = format!("yt-dlp download failed: {e}");
                                        }
                                    }
                                }
                            });
                        }
                        if ui.button("Install / Update ffmpeg").clicked() {
                            let client = self.mgr.client().clone();
                            let status = Arc::clone(&self.status_msg);
                            self.rt.spawn(async move {
                                match tools::download_ffmpeg(&client).await {
                                    Ok(p) => {
                                        if let Ok(mut s) = status.lock() {
                                            *s = format!("ffmpeg saved to {}", p.display());
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut s) = status.lock() {
                                            *s = format!("ffmpeg download failed: {e}");
                                        }
                                    }
                                }
                            });
                        }
                        if ui.button("Register Native Host").clicked() {
                            match nativehost::register_native_host() {
                                Ok(()) => self.set_status("Registered native messaging host."),
                                Err(e) => self.set_status(format!("Native host error: {e}")),
                            }
                        }
                    });

                    if ui.button("Check for Updates").clicked() {
                        let client = self.mgr.client().clone();
                        let status = Arc::clone(&self.status_msg);
                        self.rt.spawn(async move {
                            match selfupdate::check_for_updates(&client, env!("CARGO_PKG_VERSION")).await {
                                Ok(info) if info.is_newer => {
                                    if let Ok(mut s) = status.lock() {
                                        *s = format!("New version available: {}", info.latest_tag);
                                    }
                                    let _ = open::that(&info.release_url);
                                }
                                Ok(info) => {
                                    if let Ok(mut s) = status.lock() {
                                        *s = format!("Up to date ({})", info.current_version);
                                    }
                                }
                                Err(e) => {
                                    if let Ok(mut s) = status.lock() {
                                        *s = format!("Update check failed: {e}");
                                    }
                                }
                            }
                        });
                    }

                    ui.separator();
                    ui.strong("Queues & Schedules");
                    for q in &mut self.settings_buf.queues {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut q.schedule.enabled, &q.name);
                            ui.label("Start:");
                            ui.add(egui::TextEdit::singleline(&mut q.schedule.start_at).desired_width(52.0));
                            ui.label("Stop:");
                            ui.add(egui::TextEdit::singleline(&mut q.schedule.stop_at).desired_width(52.0));
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.new_queue_name).desired_width(120.0));
                        if ui.button("Add Queue").clicked() {
                            let name = self.new_queue_name.trim().to_string();
                            if !name.is_empty() && !self.settings_buf.queues.iter().any(|q| q.name == name) {
                                self.settings_buf.queues.push(QueueDef {
                                    name,
                                    max_concurrent: 2,
                                    schedule: Schedule::default(),
                                });
                                self.new_queue_name.clear();
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            self.settings_buf.max_connections = self.settings_conns.trim().parse().unwrap_or(8).clamp(1, 32);
                            self.settings_buf.max_concurrent = self.settings_conc.trim().parse().unwrap_or(3).clamp(1, 16);
                            self.settings_buf.global_speed_limit_kbps = self.settings_limit.trim().parse().unwrap_or(0);
                            self.settings_buf.api_port = self.settings_port.trim().parse().unwrap_or(9724);
                            self.settings_buf.proxy_url = (!self.settings_proxy.trim().is_empty())
                                .then(|| self.settings_proxy.trim().to_string());
                            autostart::set_enabled(self.settings_buf.auto_start_windows);
                            let _ = self.mgr.update_settings(self.settings_buf.clone());
                            self.set_status("Settings saved.");
                            self.show_settings = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_settings = false;
                        }
                    });
                });
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.mgr.shutdown();
    }
}

fn main() -> eframe::Result<()> {
    let rt = Arc::new(Runtime::new().expect("failed to start Tokio runtime"));
    let mgr = Manager::new(rt.handle().clone());
    let port = mgr.settings().api_port;
    let api_ok = api::start_api_server(Arc::clone(&mgr), rt.handle().clone(), port).is_some();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 560.0])
            .with_title("AR-Downloader — Ahmed Raafat"),
        ..Default::default()
    };

    eframe::run_native(
        "AR-Downloader",
        options,
        Box::new(move |_cc| Ok(Box::new(ArApp::new(mgr, rt, api_ok)))),
    )
}
