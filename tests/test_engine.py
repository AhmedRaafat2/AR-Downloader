"""Unit and integration tests for AR-Downloader."""

from __future__ import annotations

import os
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import requests

from ar_downloader.config import Settings
from ar_downloader.downloader import DownloadManager
from ar_downloader.server import LocalApiServer
from ar_downloader.utils import category_for, fmt_size, sanitize_filename, unique_path


class _RangeHandler(BaseHTTPRequestHandler):
    PAYLOAD = (b"AR-Downloader-Test-Block-" * 50000)  # ~1.25 MB

    def log_message(self, format, *args):
        return

    def do_HEAD(self):
        self.send_response(200)
        self.send_header("Content-Length", str(len(self.PAYLOAD)))
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Disposition", 'attachment; filename="sample [1080p].bin"')
        self.end_headers()

    def do_GET(self):
        rng = self.headers.get("Range")
        if rng and rng.startswith("bytes="):
            start_s, end_s = rng[6:].split("-", 1)
            start = int(start_s)
            end = int(end_s) if end_s else len(self.PAYLOAD) - 1
            chunk = self.PAYLOAD[start : end + 1]
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(self.PAYLOAD)}")
            self.send_header("Content-Length", str(len(chunk)))
            self.send_header("Accept-Ranges", "bytes")
            self.end_headers()
            self.wfile.write(chunk)
        else:
            self.send_response(200)
            self.send_header("Content-Length", str(len(self.PAYLOAD)))
            self.end_headers()
            self.wfile.write(self.PAYLOAD)


class TestAREngine(unittest.TestCase):
    def test_sanitize_filename_strips_quality_brackets(self):
        self.assertEqual(sanitize_filename("Cool Video [1080p].mp4"), "Cool Video.mp4")
        self.assertEqual(sanitize_filename("Cool Video (720p).mp4"), "Cool Video.mp4")
        self.assertEqual(sanitize_filename("A:B*C?.mkv"), "A_B_C_.mkv")

    def test_category_for(self):
        self.assertEqual(category_for("movie.mp4"), "Videos")
        self.assertEqual(category_for("song.mp3"), "Music")
        self.assertEqual(category_for("archive.zip"), "Archives")
        self.assertEqual(category_for("doc.pdf"), "Documents")
        self.assertEqual(category_for("setup.exe"), "Programs")
        self.assertEqual(category_for("data.xyz"), "Other")

    def test_fmt_size_never_shows_zero(self):
        self.assertEqual(fmt_size(0), "")
        self.assertEqual(fmt_size(None), "")
        self.assertEqual(fmt_size(2048), "2.0 KB")

    def test_unique_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            p1 = unique_path(d, "video [720p].mp4")
            self.assertEqual(p1.name, "video.mp4")
            p1.write_bytes(b"x")
            p2 = unique_path(d, "video.mp4")
            self.assertEqual(p2.name, "video (1).mp4")

    def test_multi_connection_download_and_api(self):
        srv = ThreadingHTTPServer(("127.0.0.1", 0), _RangeHandler)
        port = srv.server_address[1]
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()

        with tempfile.TemporaryDirectory() as tmp:
            settings = Settings(download_dir=tmp, max_connections=4, auto_categorize=False, api_port=0)
            mgr = DownloadManager(settings)
            item = mgr.add_download(url=f"http://127.0.0.1:{port}/video", filename="Test Video [1080p].mp4")
            self.assertEqual(item.filename, "Test Video.mp4")

            deadline = time.time() + 10
            while time.time() < deadline:
                cur = mgr.get_item(item.id)
                if cur and cur.status in ("done", "failed"):
                    break
                time.sleep(0.1)

            cur = mgr.get_item(item.id)
            self.assertIsNotNone(cur)
            self.assertEqual(cur.status, "done", f"Download failed: {cur.error}")
            self.assertEqual(Path(cur.final_path).read_bytes(), _RangeHandler.PAYLOAD)

            # Test local API server health endpoint
            api_srv = LocalApiServer(mgr, port=19724)
            self.assertTrue(api_srv.start())
            try:
                r = requests.get("http://127.0.0.1:19724/health", timeout=3)
                self.assertEqual(r.status_code, 200)
                self.assertTrue(r.json()["ok"])
                self.assertEqual(r.json()["app"], "AR-Downloader")
            finally:
                api_srv.stop()
                mgr.shutdown()

        srv.shutdown()
        srv.server_close()


if __name__ == "__main__":
    unittest.main()
