"""Local HTTP API bridge between the browser extension and AR-Downloader."""

from __future__ import annotations

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Callable

from . import __app_name__, __version__
from .downloader import DownloadManager
from .utils import resolve_video_exact


def _make_handler(manager: DownloadManager, on_added: Callable[[], None] | None):
    class ApiHandler(BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: Any) -> None:
            return  # keep console clean

        def _send_json(self, code: int, payload: dict[str, Any]) -> None:
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Access-Control-Allow-Headers", "Content-Type, X-AR-Downloader")
            self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
            self.end_headers()
            self.wfile.write(body)

        def _read_json(self) -> dict[str, Any]:
            length = int(self.headers.get("Content-Length") or 0)
            if length <= 0 or length > 2 * 1024 * 1024:
                return {}
            raw = self.rfile.read(length)
            return json.loads(raw.decode("utf-8"))

        def do_OPTIONS(self) -> None:
            self._send_json(200, {"ok": True})

        def do_GET(self) -> None:
            if self.path == "/health":
                self._send_json(200, {"ok": True, "app": __app_name__, "version": __version__})
                return
            if self.path == "/downloads":
                items = [i.to_public() for i in manager.list_items()]
                self._send_json(200, {"ok": True, "items": items})
                return
            self._send_json(404, {"ok": False, "error": "Not found"})

        def do_POST(self) -> None:
            try:
                data = self._read_json()
            except Exception:
                self._send_json(400, {"ok": False, "error": "Invalid JSON"})
                return

            if self.path == "/add":
                url = str(data.get("url") or "").strip()
                if not url:
                    self._send_json(400, {"ok": False, "error": "Missing url"})
                    return
                try:
                    item = manager.add_download(
                        url=url,
                        filename=str(data.get("fileName") or ""),
                        referrer=str(data.get("referrer") or ""),
                        audio_url=str(data.get("audioUrl") or ""),
                        headers=data.get("headers") if isinstance(data.get("headers"), dict) else None,
                    )
                    if on_added:
                        on_added()
                    self._send_json(200, {"ok": True, "id": item.id, "fileName": item.filename})
                except Exception as exc:
                    self._send_json(400, {"ok": False, "error": str(exc)})
                return

            if self.path == "/resolve":
                url = str(data.get("url") or "").strip()
                if not url:
                    self._send_json(400, {"ok": False, "error": "Missing url"})
                    return
                result = resolve_video_exact(url)
                self._send_json(200 if result.get("ok") else 400, result)
                return

            self._send_json(404, {"ok": False, "error": "Not found"})

    return ApiHandler


class LocalApiServer:
    def __init__(self, manager: DownloadManager, port: int = 9724, on_added: Callable[[], None] | None = None) -> None:
        self.manager = manager
        self.port = port
        self._server: ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None
        self._on_added = on_added

    def start(self) -> bool:
        try:
            handler = _make_handler(self.manager, self._on_added)
            self._server = ThreadingHTTPServer(("127.0.0.1", self.port), handler)
            self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)
            self._thread.start()
            return True
        except OSError:
            self._server = None
            return False

    def stop(self) -> None:
        if self._server:
            try:
                self._server.shutdown()
                self._server.server_close()
            except Exception:
                pass
            self._server = None
