"""Settings and paths management for AR-Downloader."""

from __future__ import annotations

import json
import os
from dataclasses import asdict, dataclass
from pathlib import Path


def app_data_dir() -> Path:
    base = os.environ.get("APPDATA") or os.path.expanduser("~")
    path = Path(base) / "AR-Downloader"
    path.mkdir(parents=True, exist_ok=True)
    return path


def default_download_dir() -> Path:
    path = Path.home() / "Downloads" / "AR-Downloader"
    path.mkdir(parents=True, exist_ok=True)
    return path


@dataclass
class Settings:
    download_dir: str = ""
    max_connections: int = 8
    max_concurrent: int = 3
    speed_limit_kbps: int = 0  # 0 = unlimited
    api_port: int = 9724
    auto_categorize: bool = True
    watch_clipboard: bool = True
    language: str = "ar"  # "ar" or "en"

    def __post_init__(self) -> None:
        if not self.download_dir:
            self.download_dir = str(default_download_dir())
        self.max_connections = max(1, min(16, int(self.max_connections)))
        self.max_concurrent = max(1, min(10, int(self.max_concurrent)))
        self.speed_limit_kbps = max(0, int(self.speed_limit_kbps))
        self.api_port = max(1024, min(65535, int(self.api_port)))
        if self.language not in ("ar", "en"):
            self.language = "ar"


def settings_path() -> Path:
    return app_data_dir() / "settings.json"


def load_settings() -> Settings:
    path = settings_path()
    if not path.exists():
        return Settings()
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        allowed = {k: v for k, v in raw.items() if k in Settings.__dataclass_fields__}
        return Settings(**allowed)
    except Exception:
        return Settings()


def save_settings(settings: Settings) -> None:
    path = settings_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(asdict(settings), ensure_ascii=False, indent=2), encoding="utf-8")
