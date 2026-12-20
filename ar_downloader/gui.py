"""Desktop GUI for AR-Downloader built with Tkinter / ttk."""

from __future__ import annotations

import os
import subprocess
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox, ttk

from . import __app_name__, __author__, __version__
from .config import Settings, load_settings, save_settings
from .downloader import DownloadManager
from .server import LocalApiServer
from .utils import fmt_eta, fmt_size, fmt_speed

TEXTS = {
    "ar": {
        "title": f"{__app_name__} v{__version__} — {__author__}",
        "add": "➕ إضافة رابط",
        "pause": "⏸ إيقاف مؤقت",
        "resume": "▶ استئناف",
        "remove": "🗑 حذف",
        "open_folder": "📁 فتح المجلد",
        "settings": "⚙ الإعدادات",
        "lang": "English",
        "col_name": "اسم الملف",
        "col_size": "الحجم",
        "col_progress": "التقدم",
        "col_speed": "السرعة",
        "col_eta": "المتبقي",
        "col_status": "الحالة",
        "status_queued": "في الانتظار",
        "status_downloading": "جاري التحميل",
        "status_paused": "متوقف مؤقتًا",
        "status_done": "مكتمل",
        "status_failed": "فشل",
        "api_ok": "الخادم المحلي يعمل على المنفذ",
        "api_err": "تعذر تشغيل الخادم المحلي على المنفذ",
        "add_title": "إضافة تحميل جديد",
        "url_label": "الرابط (URL):",
        "name_label": "اسم الملف (اختياري):",
        "start_btn": "بدء التحميل",
        "cancel_btn": "إلغاء",
        "settings_title": "الإعدادات",
        "dir_label": "مجلد الحفظ:",
        "browse": "استعراض",
        "conns_label": "عدد الاتصالات للملف:",
        "concurrent_label": "التحميلات المتزامنة:",
        "limit_label": "حد السرعة (KB/s، 0 = مفتوح):",
        "port_label": "منفذ الإضافة المحلي:",
        "categorize_label": "تصنيف تلقائي للملفات حسب النوع",
        "clipboard_label": "مراقبة الحافظة للروابط",
        "save_btn": "حفظ",
        "saved_msg": "تم حفظ الإعدادات بنجاح.",
    },
    "en": {
        "title": f"{__app_name__} v{__version__} — {__author__}",
        "add": "➕ Add URL",
        "pause": "⏸ Pause",
        "resume": "▶ Resume",
        "remove": "🗑 Remove",
        "open_folder": "📁 Open Folder",
        "settings": "⚙ Settings",
        "lang": "العربية",
        "col_name": "File Name",
        "col_size": "Size",
        "col_progress": "Progress",
        "col_speed": "Speed",
        "col_eta": "ETA",
        "col_status": "Status",
        "status_queued": "Queued",
        "status_downloading": "Downloading",
        "status_paused": "Paused",
        "status_done": "Done",
        "status_failed": "Failed",
        "api_ok": "Local API running on port",
        "api_err": "Failed to start Local API on port",
        "add_title": "Add New Download",
        "url_label": "URL:",
        "name_label": "File name (optional):",
        "start_btn": "Start Download",
        "cancel_btn": "Cancel",
        "settings_title": "Settings",
        "dir_label": "Download folder:",
        "browse": "Browse",
        "conns_label": "Connections per file:",
        "concurrent_label": "Concurrent downloads:",
        "limit_label": "Speed limit (KB/s, 0 = unlimited):",
        "port_label": "Extension API port:",
        "categorize_label": "Auto-categorize files by type",
        "clipboard_label": "Watch clipboard for links",
        "save_btn": "Save",
        "saved_msg": "Settings saved.",
    },
}


def _open_path(path: str) -> None:
    if not path or not os.path.exists(path):
        return
    if os.name == "nt":
        os.startfile(path)  # type: ignore[attr-defined]
    else:
        subprocess.Popen(["xdg-open", path])


class AppWindow:
    def __init__(self) -> None:
        self.settings: Settings = load_settings()
        self.root = tk.Tk()
        self.root.geometry("920x520")
        self.root.minsize(720, 380)
        self.root.configure(bg="#f4f6f9")
        self._last_clip = ""

        self.manager = DownloadManager(self.settings)
        self.api = LocalApiServer(self.manager, port=self.settings.api_port)
        self.api_ok = self.api.start()

        self._setup_style()
        self._build_ui()
        self._refresh_table()
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)
        self.root.after(400, self._tick)

    def _tr(self, key: str) -> str:
        return TEXTS[self.settings.language][key]

    def _setup_style(self) -> None:
        style = ttk.Style(self.root)
        try:
            style.theme_use("clam")
        except tk.TclError:
            pass
        style.configure("Treeview", rowheight=28, font=("Segoe UI", 10), background="#ffffff", fieldbackground="#ffffff")
        style.configure("Treeview.Heading", font=("Segoe UI", 10, "bold"), background="#e9eef5")
        style.configure("Toolbar.TButton", padding=(10, 6), font=("Segoe UI", 9, "bold"))

    def _build_ui(self) -> None:
        for child in self.root.winfo_children():
            child.destroy()

        self.root.title(self._tr("title"))

        top = tk.Frame(self.root, bg="#1d4ed8", padx=12, pady=10)
        top.pack(fill=tk.X)
        tk.Label(top, text=f"⬇ {__app_name__}", fg="white", bg="#1d4ed8", font=("Segoe UI", 14, "bold")).pack(side=tk.LEFT)
        tk.Label(top, text=f"by {__author__}", fg="#dbeafe", bg="#1d4ed8", font=("Segoe UI", 9)).pack(side=tk.LEFT, padx=(8, 0), pady=(4, 0))

        bar = ttk.Frame(self.root, padding=(10, 8))
        bar.pack(fill=tk.X)
        ttk.Button(bar, text=self._tr("add"), style="Toolbar.TButton", command=self._open_add_dialog).pack(side=tk.LEFT, padx=3)
        ttk.Button(bar, text=self._tr("pause"), style="Toolbar.TButton", command=self._pause_selected).pack(side=tk.LEFT, padx=3)
        ttk.Button(bar, text=self._tr("resume"), style="Toolbar.TButton", command=self._resume_selected).pack(side=tk.LEFT, padx=3)
        ttk.Button(bar, text=self._tr("remove"), style="Toolbar.TButton", command=self._remove_selected).pack(side=tk.LEFT, padx=3)
        ttk.Button(bar, text=self._tr("open_folder"), style="Toolbar.TButton", command=self._open_selected_folder).pack(side=tk.LEFT, padx=3)
        ttk.Button(bar, text=self._tr("settings"), style="Toolbar.TButton", command=self._open_settings_dialog).pack(side=tk.RIGHT, padx=3)
        ttk.Button(bar, text=self._tr("lang"), style="Toolbar.TButton", command=self._toggle_lang).pack(side=tk.RIGHT, padx=3)

        table_frame = ttk.Frame(self.root, padding=(10, 0, 10, 8))
        table_frame.pack(fill=tk.BOTH, expand=True)

        cols = ("name", "size", "progress", "speed", "eta", "status")
        self.tree = ttk.Treeview(table_frame, columns=cols, show="headings", selectmode="extended")
        headings = {
            "name": (self._tr("col_name"), 340),
            "size": (self._tr("col_size"), 100),
            "progress": (self._tr("col_progress"), 85),
            "speed": (self._tr("col_speed"), 105),
            "eta": (self._tr("col_eta"), 80),
            "status": (self._tr("col_status"), 120),
        }
        for col, (label, width) in headings.items():
            self.tree.heading(col, text=label)
            self.tree.column(col, width=width, anchor=tk.W if col == "name" else tk.CENTER)

        scroll = ttk.Scrollbar(table_frame, orient=tk.VERTICAL, command=self.tree.yview)
        self.tree.configure(yscrollcommand=scroll.set)
        self.tree.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        scroll.pack(side=tk.RIGHT, fill=tk.Y)

        status_text = f"{self._tr('api_ok') if self.api_ok else self._tr('api_err')} {self.settings.api_port}"
        self.status_bar = tk.Label(self.root, text=status_text, bg="#e9eef5", fg="#334155", anchor=tk.W, padx=10, pady=4, font=("Segoe UI", 9))
        self.status_bar.pack(fill=tk.X, side=tk.BOTTOM)

    def _toggle_lang(self) -> None:
        self.settings.language = "en" if self.settings.language == "ar" else "ar"
        save_settings(self.settings)
        self._build_ui()
        self._refresh_table()

    def _selected_ids(self) -> list[str]:
        return list(self.tree.selection())

    def _pause_selected(self) -> None:
        for item_id in self._selected_ids():
            self.manager.pause(item_id)
        self._refresh_table()

    def _resume_selected(self) -> None:
        for item_id in self._selected_ids():
            self.manager.resume(item_id)
        self._refresh_table()

    def _remove_selected(self) -> None:
        for item_id in self._selected_ids():
            self.manager.remove(item_id, delete_file=False)
        self._refresh_table()

    def _open_selected_folder(self) -> None:
        ids = self._selected_ids()
        if ids:
            item = self.manager.get_item(ids[0])
            if item:
                _open_path(item.save_dir)
                return
        _open_path(self.settings.download_dir)

    def _open_add_dialog(self, initial_url: str = "") -> None:
        dlg = tk.Toplevel(self.root)
        dlg.title(self._tr("add_title"))
        dlg.geometry("500x190")
        dlg.transient(self.root)
        dlg.grab_set()

        frame = ttk.Frame(dlg, padding=14)
        frame.pack(fill=tk.BOTH, expand=True)

        ttk.Label(frame, text=self._tr("url_label")).pack(anchor=tk.W)
        url_var = tk.StringVar(value=initial_url)
        url_entry = ttk.Entry(frame, textvariable=url_var, width=62)
        url_entry.pack(fill=tk.X, pady=(2, 10))
        url_entry.focus_set()

        ttk.Label(frame, text=self._tr("name_label")).pack(anchor=tk.W)
        name_var = tk.StringVar()
        ttk.Entry(frame, textvariable=name_var, width=62).pack(fill=tk.X, pady=(2, 14))

        def submit() -> None:
            url = url_var.get().strip()
            if not url:
                return
            try:
                self.manager.add_download(url=url, filename=name_var.get().strip())
                dlg.destroy()
                self._refresh_table()
            except Exception as exc:
                messagebox.showerror(__app_name__, str(exc), parent=dlg)

        btns = ttk.Frame(frame)
        btns.pack(fill=tk.X)
        ttk.Button(btns, text=self._tr("start_btn"), command=submit).pack(side=tk.RIGHT, padx=4)
        ttk.Button(btns, text=self._tr("cancel_btn"), command=dlg.destroy).pack(side=tk.RIGHT)

    def _open_settings_dialog(self) -> None:
        dlg = tk.Toplevel(self.root)
        dlg.title(self._tr("settings_title"))
        dlg.geometry("480x320")
        dlg.transient(self.root)
        dlg.grab_set()

        frame = ttk.Frame(dlg, padding=14)
        frame.pack(fill=tk.BOTH, expand=True)

        dir_var = tk.StringVar(value=self.settings.download_dir)
        conns_var = tk.StringVar(value=str(self.settings.max_connections))
        conc_var = tk.StringVar(value=str(self.settings.max_concurrent))
        limit_var = tk.StringVar(value=str(self.settings.speed_limit_kbps))
        port_var = tk.StringVar(value=str(self.settings.api_port))
        cat_var = tk.BooleanVar(value=self.settings.auto_categorize)
        clip_var = tk.BooleanVar(value=self.settings.watch_clipboard)

        ttk.Label(frame, text=self._tr("dir_label")).grid(row=0, column=0, sticky=tk.W, pady=4)
        ttk.Entry(frame, textvariable=dir_var, width=34).grid(row=0, column=1, sticky=tk.EW, padx=6)
        ttk.Button(frame, text=self._tr("browse"), command=lambda: dir_var.set(filedialog.askdirectory(initialdir=dir_var.get()) or dir_var.get())).grid(row=0, column=2)

        for row_idx, (label_key, var) in enumerate(
            [
                ("conns_label", conns_var),
                ("concurrent_label", conc_var),
                ("limit_label", limit_var),
                ("port_label", port_var),
            ],
            start=1,
        ):
            ttk.Label(frame, text=self._tr(label_key)).grid(row=row_idx, column=0, sticky=tk.W, pady=4)
            ttk.Entry(frame, textvariable=var, width=16).grid(row=row_idx, column=1, sticky=tk.W, padx=6)

        ttk.Checkbutton(frame, text=self._tr("categorize_label"), variable=cat_var).grid(row=5, column=0, columnspan=3, sticky=tk.W, pady=4)
        ttk.Checkbutton(frame, text=self._tr("clipboard_label"), variable=clip_var).grid(row=6, column=0, columnspan=3, sticky=tk.W, pady=4)
        frame.columnconfigure(1, weight=1)

        def save() -> None:
            try:
                updated = Settings(
                    download_dir=dir_var.get().strip(),
                    max_connections=int(conns_var.get()),
                    max_concurrent=int(conc_var.get()),
                    speed_limit_kbps=int(limit_var.get()),
                    api_port=int(port_var.get()),
                    auto_categorize=cat_var.get(),
                    watch_clipboard=clip_var.get(),
                    language=self.settings.language,
                )
            except ValueError:
                messagebox.showerror(__app_name__, "Please enter valid numbers.", parent=dlg)
                return
            self.settings = updated
            save_settings(updated)
            self.manager.apply_settings(updated)
            messagebox.showinfo(__app_name__, self._tr("saved_msg"), parent=dlg)
            dlg.destroy()

        btns = ttk.Frame(frame)
        btns.grid(row=7, column=0, columnspan=3, sticky=tk.E, pady=(14, 0))
        ttk.Button(btns, text=self._tr("save_btn"), command=save).pack(side=tk.RIGHT, padx=4)
        ttk.Button(btns, text=self._tr("cancel_btn"), command=dlg.destroy).pack(side=tk.RIGHT)

    def _refresh_table(self) -> None:
        selected = set(self.tree.selection())
        existing = set(self.tree.get_children())
        items = self.manager.list_items()
        seen = set()

        for item in items:
            seen.add(item.id)
            eta = None
            if item.status == "downloading" and item.total_bytes > 0 and item.speed_bps > 0:
                eta = (item.total_bytes - item.downloaded_bytes) / item.speed_bps
            values = (
                item.filename,
                fmt_size(item.total_bytes) or "--",
                f"{item.progress:.1f}%",
                fmt_speed(item.speed_bps) if item.status == "downloading" else "--",
                fmt_eta(eta) if item.status == "downloading" else "--",
                self._tr(f"status_{item.status}") if f"status_{item.status}" in TEXTS[self.settings.language] else item.status,
            )
            if item.id in existing:
                self.tree.item(item.id, values=values)
            else:
                self.tree.insert("", tk.END, iid=item.id, values=values)

        for old_id in existing - seen:
            self.tree.delete(old_id)
        for sid in selected & seen:
            self.tree.selection_add(sid)

    def _check_clipboard(self) -> None:
        if not self.settings.watch_clipboard:
            return
        try:
            text = self.root.clipboard_get().strip()
        except Exception:
            return
        if not text or text == self._last_clip:
            return
        self._last_clip = text
        if text.lower().startswith(("http://", "https://")) and any(
            text.lower().split("?", 1)[0].endswith(ext)
            for ext in (".zip", ".rar", ".7z", ".exe", ".msi", ".mp4", ".mkv", ".pdf", ".mp3", ".iso")
        ):
            self._open_add_dialog(initial_url=text)

    def _tick(self) -> None:
        self._refresh_table()
        self._check_clipboard()
        self.root.after(450, self._tick)

    def _on_close(self) -> None:
        self.api.stop()
        self.manager.shutdown()
        self.root.destroy()

    def run(self) -> None:
        self.root.mainloop()


def launch() -> None:
    AppWindow().run()
