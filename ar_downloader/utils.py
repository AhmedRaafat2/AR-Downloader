"""Filename helpers, formatting, auto-categories, and exact yt-dlp metadata."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import urllib.parse
from pathlib import Path
from typing import Any

CATEGORIES: dict[str, set[str]] = {
    "Videos": {".mp4", ".mkv", ".webm", ".avi", ".mov", ".flv", ".wmv", ".m4v", ".ts"},
    "Music": {".mp3", ".m4a", ".aac", ".flac", ".wav", ".ogg", ".opus", ".wma"},
    "Documents": {".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".txt", ".csv", ".epub"},
    "Archives": {".zip", ".rar", ".7z", ".tar", ".gz", ".bz2", ".xz", ".iso"},
    "Programs": {".exe", ".msi", ".apk", ".dmg", ".deb", ".rpm", ".appimage"},
}

INVALID_CHARS_RE = re.compile(r'[<>:"/\\|?*\x00-\x1f]')
# Strip any trailing quality brackets like " [1080p]" or " (720p)" when requested
QUALITY_BRACKET_RE = re.compile(r"\s*[\[(]\d{3,4}p\d*[\])]\s*$", re.IGNORECASE)


def sanitize_filename(name: str, strip_quality_tag: bool = True) -> str:
    """Make a filename safe for Windows and optionally drop trailing [720p]/(1080p)."""
    raw = (name or "download").strip()
    if "." in raw:
        stem, ext = os.path.splitext(raw)
    else:
        stem, ext = raw, ""
    stem = INVALID_CHARS_RE.sub("_", stem).strip(" .")
    ext = INVALID_CHARS_RE.sub("", ext)
    if strip_quality_tag:
        stem = QUALITY_BRACKET_RE.sub("", stem).strip(" .")
    if not stem:
        stem = "download"
    stem = stem[:150]
    return f"{stem}{ext}"


def filename_from_url(url: str, content_disposition: str = "") -> str:
    """Extract a clean filename from Content-Disposition or URL path."""
    if content_disposition:
        m_star = re.search(r"filename\*\s*=\s*[\w-]+'[^']*'([^;]+)", content_disposition, re.I)
        if m_star:
            return sanitize_filename(urllib.parse.unquote(m_star.group(1).strip().strip('"')))
        m_plain = re.search(r'filename\s*=\s*"?([^";]+)"?', content_disposition, re.I)
        if m_plain:
            return sanitize_filename(m_plain.group(1).strip())
    parsed = urllib.parse.urlparse(url)
    candidate = os.path.basename(urllib.parse.unquote(parsed.path))
    return sanitize_filename(candidate or "download")


def category_for(filename: str) -> str:
    ext = os.path.splitext(filename)[1].lower()
    for category, exts in CATEGORIES.items():
        if ext in exts:
            return category
    return "Other"


def unique_path(directory: Path, filename: str) -> Path:
    """Return a non-colliding path inside directory (file (1).ext, file (2).ext)."""
    directory.mkdir(parents=True, exist_ok=True)
    clean = sanitize_filename(filename)
    candidate = directory / clean
    if not candidate.exists():
        return candidate
    stem, ext = os.path.splitext(clean)
    counter = 1
    while True:
        candidate = directory / f"{stem} ({counter}){ext}"
        if not candidate.exists():
            return candidate
        counter += 1


def fmt_size(num_bytes: int | None) -> str:
    if not num_bytes or num_bytes <= 0:
        return ""
    value = float(num_bytes)
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if value < 1024.0 or unit == "TB":
            return f"{value:.1f} {unit}" if unit != "B" else f"{int(value)} B"
        value /= 1024.0
    return ""


def fmt_speed(bytes_per_sec: float) -> str:
    if bytes_per_sec <= 0:
        return "0 B/s"
    return f"{fmt_size(int(bytes_per_sec))}/s"


def fmt_eta(seconds: float | None) -> str:
    if seconds is None or seconds < 0:
        return "--"
    sec = int(seconds)
    h, rem = divmod(sec, 3600)
    m, s = divmod(rem, 60)
    if h > 0:
        return f"{h:d}:{m:02d}:{s:02d}"
    return f"{m:02d}:{s:02d}"


def find_tool(name: str) -> str | None:
    """Find yt-dlp or ffmpeg in local tools/ folder or on PATH."""
    exe = f"{name}.exe" if os.name == "nt" else name
    local = Path(__file__).resolve().parent.parent / "tools" / exe
    if local.exists():
        return str(local)
    return shutil.which(name)


def resolve_video_exact(url: str, timeout: int = 25) -> dict[str, Any]:
    """
    Use yt-dlp to inspect available formats for a video URL.
    IMPORTANT: Only exact byte sizes (`filesize`) are returned.
    Approximate sizes (`filesize_approx`) and bitrate estimates are strictly omitted.
    """
    ytdlp = find_tool("yt-dlp")
    if not ytdlp:
        return {"ok": False, "error": "yt-dlp not found"}

    cmd = [ytdlp, "--no-playlist", "--no-warnings", "--dump-single-json", url]
    kwargs: dict[str, Any] = {"capture_output": True, "text": True, "timeout": timeout}
    if os.name == "nt":
        kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    try:
        proc = subprocess.run(cmd, **kwargs)
    except Exception as exc:
        return {"ok": False, "error": str(exc)}

    if proc.returncode != 0 or not proc.stdout.strip():
        return {"ok": False, "error": (proc.stderr or "Failed to inspect video").strip()[:240]}

    try:
        info = json.loads(proc.stdout)
    except json.JSONDecodeError:
        return {"ok": False, "error": "Invalid yt-dlp response"}

    title = sanitize_filename(str(info.get("title") or "video"))
    formats_raw = info.get("formats") or []

    # Best exact-size audio track per container (for video-only DASH formats)
    audios: list[dict[str, Any]] = []
    for f in formats_raw:
        if f.get("has_drm") or not f.get("url"):
            continue
        vcodec = f.get("vcodec") or "none"
        acodec = f.get("acodec") or "none"
        if vcodec == "none" and acodec != "none":
            exact_size = f.get("filesize")
            audios.append(
                {
                    "url": f["url"],
                    "ext": (f.get("ext") or "m4a").lower(),
                    "abr": f.get("abr") or 0,
                    "size": int(exact_size) if isinstance(exact_size, (int, float)) and exact_size > 0 else 0,
                }
            )
    audios.sort(key=lambda a: (a["abr"], a["size"]), reverse=True)

    seen: set[str] = set()
    options: list[dict[str, Any]] = []

    videos = [
        f
        for f in formats_raw
        if not f.get("has_drm") and f.get("url") and (f.get("vcodec") or "none") != "none"
    ]
    videos.sort(
        key=lambda f: (int(f.get("height") or 0), int(f.get("fps") or 0), int(f.get("filesize") or 0)),
        reverse=True,
    )

    for f in videos:
        height = int(f.get("height") or 0)
        if height <= 0:
            continue
        ext = (f.get("ext") or "mp4").lower()
        if ext not in ("mp4", "webm", "mkv"):
            ext = "mp4"
        acodec = f.get("acodec") or "none"
        fps = int(f.get("fps") or 0)
        quality = f"{height}p{fps if fps > 30 else ''}"
        key = f"{quality}|{ext}"
        if key in seen:
            continue

        raw_vsize = f.get("filesize")
        vsize = int(raw_vsize) if isinstance(raw_vsize, (int, float)) and raw_vsize > 0 else 0

        if acodec != "none":
            seen.add(key)
            options.append(
                {
                    "label": f"{quality} · {ext.upper()}",
                    "quality": quality,
                    "ext": ext,
                    "size": vsize,  # 0 means unknown exact size (never approximate)
                    "videoUrl": f["url"],
                    "audioUrl": None,
                    "sourceUrl": url,
                    "title": title,
                    "formatId": f.get("format_id") or "",
                }
            )
        elif audios:
            match_audio = next((a for a in audios if (ext == "webm" and a["ext"] == "webm") or (ext != "webm" and a["ext"] in ("m4a", "mp4"))), audios[0])
            # Only report total size when BOTH video and audio have exact byte sizes
            total_size = (vsize + match_audio["size"]) if (vsize > 0 and match_audio["size"] > 0) else 0
            seen.add(key)
            options.append(
                {
                    "label": f"{quality} · {ext.upper()}",
                    "quality": quality,
                    "ext": ext,
                    "size": total_size,
                    "videoUrl": f["url"],
                    "audioUrl": match_audio["url"],
                    "sourceUrl": url,
                    "title": title,
                    "formatId": f.get("format_id") or "",
                }
            )

    if audios:
        best_a = audios[0]
        options.append(
            {
                "label": f"Audio · {best_a['ext'].upper()}",
                "quality": "audio",
                "ext": best_a["ext"],
                "size": best_a["size"],  # exact only
                "videoUrl": best_a["url"],
                "audioUrl": None,
                "sourceUrl": url,
                "title": title,
                "formatId": "",
            }
        )

    return {"ok": True, "title": title, "options": options}
