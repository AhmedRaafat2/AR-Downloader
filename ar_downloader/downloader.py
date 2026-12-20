"""Multi-connection segmented download engine with pause/resume and queue support."""

from __future__ import annotations

import json
import os
import subprocess
import threading
import time
import urllib.parse
import uuid
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Callable

import requests

from .config import Settings, app_data_dir, load_settings
from .utils import category_for, filename_from_url, find_tool, sanitize_filename, unique_path

CHUNK_SIZE = 64 * 1024  # 64 KB
DEFAULT_HEADERS = {
    "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36"
}


class _TokenBucket:
    """Thread-safe global speed limiter in bytes/sec (0 = unlimited)."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._rate = 0.0
        self._tokens = 0.0
        self._last = time.monotonic()

    def set_limit_kbps(self, kbps: int) -> None:
        with self._lock:
            self._rate = max(0.0, float(kbps) * 1024.0)
            self._tokens = self._rate
            self._last = time.monotonic()

    def consume(self, amount: int, cancel_event: threading.Event) -> None:
        if amount <= 0:
            return
        while not cancel_event.is_set():
            with self._lock:
                if self._rate <= 0:
                    return
                now = time.monotonic()
                elapsed = max(0.0, now - self._last)
                self._last = now
                self._tokens = min(self._rate, self._tokens + elapsed * self._rate)
                if self._tokens >= amount:
                    self._tokens -= amount
                    return
                wait = (amount - self._tokens) / self._rate
            cancel_event.wait(min(wait, 0.2))


@dataclass
class DownloadItem:
    id: str
    url: str
    filename: str
    save_dir: str
    status: str = "queued"  # queued | downloading | paused | done | failed
    total_bytes: int = 0
    downloaded_bytes: int = 0
    speed_bps: float = 0.0
    error: str = ""
    audio_url: str = ""
    headers: dict[str, str] = field(default_factory=dict)
    referrer: str = ""
    connections: int = 8
    created_at: float = field(default_factory=time.time)
    final_path: str = ""

    @property
    def progress(self) -> float:
        if self.total_bytes <= 0:
            return 100.0 if self.status == "done" else 0.0
        return min(100.0, (self.downloaded_bytes / self.total_bytes) * 100.0)

    def to_public(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "url": self.url,
            "filename": self.filename,
            "saveDir": self.save_dir,
            "finalPath": self.final_path,
            "status": self.status,
            "totalBytes": self.total_bytes,
            "downloadedBytes": self.downloaded_bytes,
            "speedBps": round(self.speed_bps, 1),
            "progress": round(self.progress, 2),
            "error": self.error,
        }


def _probe_url(url: str, headers: dict[str, str], timeout: int = 15) -> tuple[int, bool, str]:
    """Return (content_length, supports_ranges, content_disposition)."""
    req_headers = {**DEFAULT_HEADERS, **headers}
    total = 0
    accept_ranges = False
    cd = ""
    try:
        r = requests.head(url, headers=req_headers, allow_redirects=True, timeout=timeout)
        if r.status_code < 400:
            total = int(r.headers.get("Content-Length") or 0)
            accept_ranges = "bytes" in (r.headers.get("Accept-Ranges") or "").lower()
            cd = r.headers.get("Content-Disposition") or ""
            if total > 0:
                return total, accept_ranges, cd
    except Exception:
        pass

    # Fallback: probe with Range: bytes=0-0
    try:
        probe_headers = {**req_headers, "Range": "bytes=0-0"}
        with requests.get(url, headers=probe_headers, stream=True, allow_redirects=True, timeout=timeout) as r:
            cd = r.headers.get("Content-Disposition") or cd
            if r.status_code == 206:
                accept_ranges = True
                cr = r.headers.get("Content-Range") or ""
                if "/" in cr:
                    tail = cr.split("/", 1)[1].strip()
                    if tail.isdigit():
                        total = int(tail)
            elif r.status_code < 400:
                total = int(r.headers.get("Content-Length") or 0)
    except Exception:
        pass
    return total, accept_ranges, cd


def _make_segments(total: int, count: int) -> list[dict[str, int]]:
    if total <= 0 or count <= 1:
        return [{"start": 0, "end": max(0, total - 1), "done": 0}]
    # Don't over-split tiny files (< 256 KB per connection)
    effective = max(1, min(count, total // (256 * 1024) or 1))
    size = total // effective
    segs = []
    pos = 0
    for i in range(effective):
        end = (total - 1) if i == effective - 1 else (pos + size - 1)
        segs.append({"start": pos, "end": end, "done": 0})
        pos = end + 1
    return segs


class DownloadManager:
    """Manages queued, active, paused, and finished downloads."""

    def __init__(self, settings: Settings | None = None, on_change: Callable[[], None] | None = None) -> None:
        self.settings = settings or load_settings()
        self._on_change = on_change
        self._lock = threading.RLock()
        self._items: dict[str, DownloadItem] = {}
        self._cancels: dict[str, threading.Event] = {}
        self._workers: dict[str, threading.Thread] = {}
        self._limiter = _TokenBucket()
        self._limiter.set_limit_kbps(self.settings.speed_limit_kbps)
        self._db_path = app_data_dir() / "downloads.json"
        self._load_state()

    def apply_settings(self, settings: Settings) -> None:
        with self._lock:
            self.settings = settings
            self._limiter.set_limit_kbps(settings.speed_limit_kbps)
            self._pump_queue()

    def _notify(self) -> None:
        if self._on_change:
            try:
                self._on_change()
            except Exception:
                pass

    def _save_state(self) -> None:
        with self._lock:
            payload = [asdict(item) for item in self._items.values()]
        try:
            self._db_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
        except Exception:
            pass

    def _load_state(self) -> None:
        if not self._db_path.exists():
            return
        try:
            raw_list = json.loads(self._db_path.read_text(encoding="utf-8"))
            for raw in raw_list:
                allowed = {k: v for k, v in raw.items() if k in DownloadItem.__dataclass_fields__}
                item = DownloadItem(**allowed)
                if item.status == "downloading":
                    item.status = "paused"
                    item.speed_bps = 0.0
                self._items[item.id] = item
        except Exception:
            pass

    def list_items(self) -> list[DownloadItem]:
        with self._lock:
            return sorted(self._items.values(), key=lambda x: x.created_at, reverse=True)

    def get_item(self, item_id: str) -> DownloadItem | None:
        with self._lock:
            return self._items.get(item_id)

    def add_download(
        self,
        url: str,
        filename: str = "",
        save_dir: str = "",
        headers: dict[str, str] | None = None,
        referrer: str = "",
        audio_url: str = "",
        start_now: bool = True,
    ) -> DownloadItem:
        url = url.strip()
        if not url.lower().startswith(("http://", "https://")):
            raise ValueError("Only http/https URLs are supported")

        clean_name = sanitize_filename(filename, strip_quality_tag=True) if filename else filename_from_url(url)
        target_dir = Path(save_dir) if save_dir else Path(self.settings.download_dir)
        if not save_dir and self.settings.auto_categorize:
            target_dir = target_dir / category_for(clean_name)
        target_dir.mkdir(parents=True, exist_ok=True)

        req_headers = dict(headers or {})
        if referrer and "Referer" not in req_headers and "referer" not in req_headers:
            req_headers["Referer"] = referrer

        item = DownloadItem(
            id=uuid.uuid4().hex[:12],
            url=url,
            filename=clean_name,
            save_dir=str(target_dir),
            status="queued" if start_now else "paused",
            audio_url=audio_url.strip(),
            headers=req_headers,
            referrer=referrer,
            connections=self.settings.max_connections,
        )
        with self._lock:
            self._items[item.id] = item
            self._save_state()
            if start_now:
                self._pump_queue()
        self._notify()
        return item

    def pause(self, item_id: str) -> None:
        with self._lock:
            item = self._items.get(item_id)
            if not item:
                return
            cancel = self._cancels.get(item_id)
            if cancel:
                cancel.set()
            if item.status in ("downloading", "queued"):
                item.status = "paused"
                item.speed_bps = 0.0
            self._save_state()
        self._notify()

    def resume(self, item_id: str) -> None:
        with self._lock:
            item = self._items.get(item_id)
            if not item or item.status == "done":
                return
            item.error = ""
            item.status = "queued"
            self._save_state()
            self._pump_queue()
        self._notify()

    def remove(self, item_id: str, delete_file: bool = False) -> None:
        with self._lock:
            item = self._items.pop(item_id, None)
            if not item:
                return
            cancel = self._cancels.pop(item_id, None)
            if cancel:
                cancel.set()
            self._save_state()
        part_path = Path(item.save_dir) / f"{item.filename}.part"
        state_path = Path(item.save_dir) / f"{item.filename}.ardl.json"
        for p in (part_path, state_path):
            if p.exists():
                try:
                    p.unlink()
                except Exception:
                    pass
        if delete_file and item.final_path and Path(item.final_path).exists():
            try:
                Path(item.final_path).unlink()
            except Exception:
                pass
        self._notify()

    def shutdown(self) -> None:
        with self._lock:
            for cancel in self._cancels.values():
                cancel.set()
            self._save_state()

    def _pump_queue(self) -> None:
        with self._lock:
            active = sum(1 for i in self._items.values() if i.status == "downloading")
            slots = self.settings.max_concurrent - active
            if slots <= 0:
                return
            queued = sorted(
                (i for i in self._items.values() if i.status == "queued"),
                key=lambda x: x.created_at,
            )
            for item in queued[:slots]:
                cancel = threading.Event()
                self._cancels[item.id] = cancel
                item.status = "downloading"
                item.speed_bps = 0.0
                t = threading.Thread(target=self._run_item, args=(item.id, cancel), daemon=True)
                self._workers[item.id] = t
                t.start()

    def _run_item(self, item_id: str, cancel: threading.Event) -> None:
        try:
            with self._lock:
                item = self._items.get(item_id)
                if not item:
                    return
                url = item.url
                audio_url = item.audio_url
                headers = dict(item.headers)
                save_dir = Path(item.save_dir)
                save_dir.mkdir(parents=True, exist_ok=True)
                conns = item.connections

            if audio_url:
                final_path = self._download_and_mux(item, url, audio_url, headers, save_dir, conns, cancel)
            else:
                final_path = self._download_single_target(item, url, headers, save_dir, item.filename, conns, cancel)

            if cancel.is_set():
                with self._lock:
                    if item_id in self._items:
                        self._items[item_id].status = "paused"
                        self._items[item_id].speed_bps = 0.0
            else:
                with self._lock:
                    if item_id in self._items:
                        it = self._items[item_id]
                        it.status = "done"
                        it.final_path = str(final_path)
                        it.filename = final_path.name
                        it.speed_bps = 0.0
                        if it.total_bytes <= 0 and final_path.exists():
                            it.total_bytes = final_path.stat().st_size
                        it.downloaded_bytes = it.total_bytes
        except Exception as exc:
            with self._lock:
                if item_id in self._items and not cancel.is_set():
                    it = self._items[item_id]
                    it.status = "failed"
                    it.error = str(exc)[:240]
                    it.speed_bps = 0.0
        finally:
            with self._lock:
                self._cancels.pop(item_id, None)
                self._workers.pop(item_id, None)
                self._save_state()
                self._pump_queue()
            self._notify()

    def _download_and_mux(
        self,
        item: DownloadItem,
        video_url: str,
        audio_url: str,
        headers: dict[str, str],
        save_dir: Path,
        conns: int,
        cancel: threading.Event,
    ) -> Path:
        ffmpeg = find_tool("ffmpeg")
        if not ffmpeg:
            raise RuntimeError("ffmpeg is required to merge separate video and audio streams")

        stem, ext = os.path.splitext(item.filename)
        if not ext:
            ext = ".mp4"
        tmp_video = save_dir / f".{item.id}.video{ext}"
        tmp_audio = save_dir / f".{item.id}.audio.m4a"
        final_path = unique_path(save_dir, f"{stem}{ext}")

        try:
            self._download_single_target(item, video_url, headers, save_dir, tmp_video.name, conns, cancel)
            if cancel.is_set():
                return final_path
            self._download_single_target(item, audio_url, headers, save_dir, tmp_audio.name, max(1, conns // 2), cancel)
            if cancel.is_set():
                return final_path

            cmd = [ffmpeg, "-y", "-i", str(tmp_video), "-i", str(tmp_audio), "-c", "copy", str(final_path)]
            kwargs: dict[str, Any] = {"capture_output": True, "text": True, "timeout": 600}
            if os.name == "nt":
                kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
            proc = subprocess.run(cmd, **kwargs)
            if proc.returncode != 0:
                raise RuntimeError(f"ffmpeg failed: {(proc.stderr or '')[:200]}")
            return final_path
        finally:
            for p in (tmp_video, tmp_audio):
                if p.exists():
                    try:
                        p.unlink()
                    except Exception:
                        pass

    def _download_single_target(
        self,
        item: DownloadItem,
        url: str,
        headers: dict[str, str],
        save_dir: Path,
        filename: str,
        conns: int,
        cancel: threading.Event,
    ) -> Path:
        total, supports_ranges, cd = _probe_url(url, headers)
        if filename == "download" and cd:
            filename = filename_from_url(url, cd)
            with self._lock:
                item.filename = filename

        part_path = save_dir / f"{filename}.part"
        state_path = save_dir / f"{filename}.ardl.json"

        # Load existing resume state if matching total size
        segments: list[dict[str, int]] = []
        if supports_ranges and total > 0 and state_path.exists() and part_path.exists():
            try:
                saved = json.loads(state_path.read_text(encoding="utf-8"))
                if saved.get("url") == url and int(saved.get("total", 0)) == total:
                    segments = saved.get("segments") or []
            except Exception:
                segments = []

        if not segments:
            segments = _make_segments(total, conns if (supports_ranges and total > 0) else 1)

        with self._lock:
            item.total_bytes = total
            item.downloaded_bytes = sum(s["done"] for s in segments)

        # Ensure .part file exists (pre-allocate sparse size for multi-segment writes)
        if not part_path.exists():
            with open(part_path, "wb") as f:
                if total > 0 and supports_ranges:
                    f.seek(total - 1)
                    f.write(b"\0")

        file_lock = threading.Lock()
        state_lock = threading.Lock()
        errors: list[Exception] = []
        meter_last_time = time.monotonic()
        meter_last_bytes = item.downloaded_bytes

        def save_seg_state() -> None:
            if not (supports_ranges and total > 0):
                return
            try:
                state_path.write_text(
                    json.dumps({"url": url, "total": total, "segments": segments}),
                    encoding="utf-8",
                )
            except Exception:
                pass

        def add_bytes(n: int) -> None:
            nonlocal meter_last_time, meter_last_bytes
            with self._lock:
                item.downloaded_bytes += n
                now = time.monotonic()
                dt = now - meter_last_time
                if dt >= 0.35:
                    delta = item.downloaded_bytes - meter_last_bytes
                    item.speed_bps = max(0.0, delta / dt)
                    meter_last_time = now
                    meter_last_bytes = item.downloaded_bytes

        def download_segment(seg: dict[str, int]) -> None:
            nonlocal errors
            req_headers = {**DEFAULT_HEADERS, **headers}
            start = seg["start"] + seg["done"]
            end = seg["end"]
            if total > 0 and supports_ranges and start > end:
                return
            if supports_ranges and total > 0:
                req_headers["Range"] = f"bytes={start}-{end}"

            write_pos = start if (supports_ranges and total > 0) else 0
            try:
                with requests.get(url, headers=req_headers, stream=True, allow_redirects=True, timeout=30) as r:
                    r.raise_for_status()
                    # If server ignored Range on a single fallback stream, restart from 0
                    mode = "r+b" if (supports_ranges and total > 0) else "wb"
                    with open(part_path, mode) as fh:
                        if supports_ranges and total > 0:
                            fh.seek(write_pos)
                        else:
                            seg["done"] = 0
                        last_flush = time.monotonic()
                        for chunk in r.iter_content(chunk_size=CHUNK_SIZE):
                            if cancel.is_set():
                                break
                            if not chunk:
                                continue
                            self._limiter.consume(len(chunk), cancel)
                            if cancel.is_set():
                                break
                            with file_lock:
                                fh.seek(write_pos)
                                fh.write(chunk)
                            n = len(chunk)
                            write_pos += n
                            with state_lock:
                                seg["done"] += n
                            add_bytes(n)
                            if time.monotonic() - last_flush >= 1.5:
                                save_seg_state()
                                last_flush = time.monotonic()
                        save_seg_state()
            except Exception as exc:
                errors.append(exc)
                cancel.set()

        if len(segments) == 1:
            download_segment(segments[0])
        else:
            threads = [threading.Thread(target=download_segment, args=(s,), daemon=True) for s in segments]
            for t in threads:
                t.start()
            for t in threads:
                t.join()

        if errors:
            raise errors[0]

        if cancel.is_set():
            save_seg_state()
            return part_path

        final_path = unique_path(save_dir, filename)
        os.replace(part_path, final_path)
        if state_path.exists():
            try:
                state_path.unlink()
            except Exception:
                pass
        return final_path
