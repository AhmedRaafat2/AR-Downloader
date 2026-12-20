// AR-Downloader floating video overlay (by Ahmed Raafat).
// Displays exact file sizes next to each quality (never approximate).

(() => {
  if (window.__arDownloaderLoaded) return;
  window.__arDownloaderLoaded = true;

  let enabled = true;
  let captured = [];
  let activeHost = null;
  let activeRoot = null;
  let activeVideo = null;
  let menuOpen = false;
  let resolvedOptions = null;
  let resolvedSubtitles = [];
  let resolvedTitle = "";
  let activeTab = "video"; // "video" | "subs" | "clip"
  let clipStart = 0;
  let clipEnd = 30;
  let clipExact = false;
  let statusNote = "";
  let resolving = false;

  function fmtExactSize(bytes) {
    if (!bytes || bytes <= 0) return "";
    const units = ["B", "KB", "MB", "GB"];
    let n = Number(bytes);
    let idx = 0;
    while (n >= 1024 && idx < units.length - 1) {
      n /= 1024;
      idx++;
    }
    return `${n.toFixed(idx ? 1 : 0)} ${units[idx]}`;
  }

  function makeEl(tag, props = {}, ...children) {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) {
      if (k === "text") node.textContent = v;
      else if (k === "class") node.className = v;
      else node.setAttribute(k, v);
    }
    for (const c of children) if (c) node.append(c);
    return node;
  }

  function buildOverlay() {
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;z-index:2147483647;top:0;left:0;pointer-events:none;";
    const root = host.attachShadow({ mode: "closed" });

    const style = makeEl("style", {
      text: `
        * { box-sizing: border-box; font-family: "Segoe UI", system-ui, sans-serif; }
        .wrap { pointer-events: auto; display: inline-flex; flex-direction: column; align-items: flex-end; }
        .btn {
          background: #1d4ed8; color: #fff; border: 1px solid rgba(255,255,255,.25);
          border-radius: 6px; padding: 5px 10px; font-size: 12px; font-weight: 600;
          cursor: pointer; box-shadow: 0 3px 10px rgba(0,0,0,.28); display: flex; align-items: center; gap: 6px;
        }
        .btn:hover { background: #1e40af; }
        .menu {
          margin-top: 5px; width: 290px; max-height: 300px; overflow-y: auto;
          background: #ffffff; color: #0f172a; border: 1px solid #cbd5e1;
          border-radius: 8px; box-shadow: 0 8px 24px rgba(0,0,0,.26);
        }
        .head {
          padding: 7px 10px; background: #f1f5f9; border-bottom: 1px solid #e2e8f0;
          font-size: 12px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
        }
        .row {
          padding: 8px 10px; border-bottom: 1px solid #f1f5f9; display: flex;
          align-items: center; gap: 8px; cursor: pointer; font-size: 12px;
        }
        .row:last-child { border-bottom: 0; }
        .row:hover { background: #eff6ff; }
        .label { font-weight: 600; color: #0f172a; }
        .size { margin-left: auto; font-weight: 700; color: #1d4ed8; white-space: nowrap; font-size: 11.5px; }
        .note { padding: 9px 10px; font-size: 12px; color: #334155; }
        .note.err { color: #b91c1c; }
        .tabs { display: flex; border-bottom: 1px solid #e2e8f0; background: #f8fafc; }
        .tab { flex: 1; text-align: center; padding: 6px 4px; font-size: 11px; font-weight: 600; cursor: pointer; color: #475569; border-bottom: 2px solid transparent; }
        .tab.on { color: #1d4ed8; border-bottom-color: #1d4ed8; background: #fff; }
        .panel { padding: 9px 10px; font-size: 12px; display: flex; flex-direction: column; gap: 6px; }
        .panel input[type="number"], .panel select { padding: 4px 6px; border: 1px solid #cbd5e1; border-radius: 4px; font-size: 12px; }
        .go { background: #1d4ed8; color: #fff; border: 0; border-radius: 5px; padding: 6px 8px; font-weight: 600; cursor: pointer; }
        .go:hover { background: #1e40af; }
      `,
    });

    const wrap = makeEl("div", { class: "wrap" });
    const btn = makeEl("button", { class: "btn", type: "button", text: "⬇ AR-Downloader" });
    const menu = makeEl("div", { class: "menu", hidden: "" });

    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      menuOpen = !menuOpen;
      renderMenu();
      if (menuOpen && !resolvedOptions && !resolving) {
        resolving = true;
        statusNote = "Checking available qualities…";
        renderMenu();
        chrome.runtime.sendMessage({ type: "ardl-resolve", url: location.href }, (res) => {
          resolving = false;
          if (!chrome.runtime.lastError && res && res.ok && Array.isArray(res.options) && res.options.length) {
            resolvedOptions = res.options;
            resolvedSubtitles = Array.isArray(res.subtitles) ? res.subtitles : [];
            resolvedTitle = res.title || document.title;
            statusNote = "";
          } else {
            statusNote = captured.length ? "" : "Open AR-Downloader (with yt-dlp) to inspect qualities.";
          }
          renderMenu();
        });
      }
    });

    wrap.append(btn, menu);
    root.append(style, wrap);
    document.documentElement.append(host);
    activeHost = host;
    activeRoot = root;
  }

  function currentList() {
    if (resolvedOptions && resolvedOptions.length) return resolvedOptions;
    return captured;
  }

  function renderMenu() {
    if (!activeRoot) return;
    const menu = activeRoot.querySelector(".menu");
    menu.hidden = !menuOpen;
    if (!menuOpen) return;
    menu.replaceChildren();

    const list = currentList();
    menu.append(makeEl("div", { class: "head", text: resolvedTitle || document.title || "Video" }));

    const tabsBar = makeEl("div", { class: "tabs" });
    const addTab = (key, label) => {
      const t = makeEl("div", { class: `tab${activeTab === key ? " on" : ""}`, text: label });
      t.addEventListener("click", (e) => {
        e.stopPropagation();
        activeTab = key;
        renderMenu();
      });
      tabsBar.append(t);
    };
    addTab("video", "Video");
    if (resolvedSubtitles.length) addTab("subs", "Subtitles");
    if (list.length) addTab("clip", "Clip");
    menu.append(tabsBar);

    if (statusNote) {
      menu.append(makeEl("div", { class: "note", text: statusNote }));
      if (!list.length && activeTab === "video") return;
    }

    if (activeTab === "subs") {
      const panel = makeEl("div", { class: "panel" });
      const langSel = makeEl("select");
      for (const s of resolvedSubtitles) {
        langSel.append(makeEl("option", { value: s.code, text: `${s.name}${s.auto ? " (auto)" : ""}` }));
      }
      const fmtSel = makeEl("select", {}, makeEl("option", { value: "srt", text: "SRT" }), makeEl("option", { value: "vtt", text: "VTT" }));
      const goBtn = makeEl("button", { class: "go", type: "button", text: "Download Subtitles" });
      goBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        chrome.runtime.sendMessage(
          { type: "ardl-subtitles", url: location.href, lang: langSel.value, format: fmtSel.value },
          (res) => {
            statusNote = !chrome.runtime.lastError && res && res.ok ? "Subtitles saved." : `Error: ${(res && res.error) || "failed"}`;
            renderMenu();
          }
        );
      });
      panel.append(langSel, fmtSel, goBtn);
      menu.append(panel);
      return;
    }

    if (activeTab === "clip") {
      const panel = makeEl("div", { class: "panel" });
      const startIn = makeEl("input", { type: "number", min: "0", value: String(clipStart), placeholder: "Start (sec)" });
      const endIn = makeEl("input", { type: "number", min: "1", value: String(clipEnd), placeholder: "End (sec)" });
      const exactChk = makeEl("input", { type: "checkbox" });
      exactChk.checked = clipExact;
      startIn.addEventListener("change", () => (clipStart = Number(startIn.value) || 0));
      endIn.addEventListener("change", () => (clipEnd = Number(endIn.value) || 30));
      exactChk.addEventListener("change", () => (clipExact = exactChk.checked));
      const exactRow = makeEl("label", { style: "display:flex;gap:6px;align-items:center;" }, exactChk, makeEl("span", { text: "Exact cut (re-encode)" }));
      const goBtn = makeEl("button", { class: "go", type: "button", text: "Download Clip" });
      goBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        const first = list[0];
        if (!first) return;
        chrome.runtime.sendMessage(
          {
            type: "ardl-download",
            url: first.videoUrl || first.url,
            audioUrl: first.audioUrl || "",
            title: first.title || resolvedTitle || document.title,
            ext: first.ext || "mp4",
            referrer: location.href,
            clip: { start: Number(startIn.value) || 0, end: Number(endIn.value) || 30, exact: exactChk.checked },
          },
          (res) => {
            statusNote = !chrome.runtime.lastError && res && res.ok ? `Sent clip: ${res.fileName}` : `Error: ${(res && res.error) || "failed"}`;
            renderMenu();
          }
        );
      });
      panel.append(makeEl("span", { text: "From / To (seconds):" }), startIn, endIn, exactRow, goBtn);
      menu.append(panel);
      return;
    }

    if (/[?&]list=/.test(location.search)) {
      const plBtn = makeEl("div", { class: "row" }, makeEl("span", { class: "label", text: "📑 Load Playlist" }));
      plBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        chrome.runtime.sendMessage({ type: "ardl-playlist", url: location.href }, (res) => {
          statusNote = !chrome.runtime.lastError && res && res.ok ? `Playlist found: ${(res.entries || []).length} videos.` : `Error: ${(res && res.error) || "failed"}`;
          renderMenu();
        });
      });
      menu.append(plBtn);
    }

    if (!list.length) {
      menu.append(makeEl("div", { class: "note", text: "No downloadable streams detected yet." }));
      return;
    }

    for (const opt of list) {
      const exact = fmtExactSize(opt.size);
      const row = makeEl(
        "div",
        { class: "row", role: "button", tabindex: "0" },
        makeEl("span", { class: "label", text: opt.label || `${opt.quality || "Video"} · ${(opt.ext || "mp4").toUpperCase()}` }),
        exact ? makeEl("span", { class: "size", text: exact }) : null
      );
      row.addEventListener("click", (e) => {
        e.stopPropagation();
        chrome.runtime.sendMessage(
          {
            type: "ardl-download",
            url: opt.videoUrl || opt.url,
            audioUrl: opt.audioUrl || "",
            title: opt.title || resolvedTitle || document.title,
            ext: opt.ext || "mp4",
            referrer: location.href,
          },
          (res) => {
            if (chrome.runtime.lastError || !res || !res.ok) {
              statusNote = `Error: ${(res && res.error) || "AR-Downloader is not running."}`;
            } else {
              statusNote = `Sent: ${res.fileName}`;
            }
            renderMenu();
          }
        );
      });
      menu.append(row);
    }
  }

  function findMainVideo() {
    let best = null;
    let bestArea = 0;
    for (const v of document.querySelectorAll("video")) {
      const r = v.getBoundingClientRect();
      if (r.width < 180 || r.height < 120) continue;
      const area = r.width * r.height;
      if (area > bestArea) {
        bestArea = area;
        best = v;
      }
    }
    return best;
  }

  function positionOverlay() {
    if (!enabled) {
      if (activeHost) activeHost.style.display = "none";
      return;
    }
    const v = findMainVideo();
    if (!v) {
      if (activeHost) activeHost.style.display = "none";
      return;
    }
    if (!activeHost) buildOverlay();
    if (v !== activeVideo) {
      activeVideo = v;
    }
    const r = v.getBoundingClientRect();
    activeHost.style.display = "";
    activeHost.style.top = `${Math.max(8, r.top + 10)}px`;
    activeHost.style.left = `${Math.max(8, r.right - 140)}px`;
  }

  chrome.storage.local.get({ enabled: true }, (cfg) => {
    enabled = cfg.enabled !== false;
    positionOverlay();
  });
  chrome.storage.onChanged.addListener((changes) => {
    if (changes.enabled) {
      enabled = changes.enabled.newValue !== false;
      positionOverlay();
    }
  });

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg && msg.type === "ardl-media") {
      captured = Array.isArray(msg.items) ? msg.items : [];
      if (menuOpen) renderMenu();
    }
  });

  chrome.runtime.sendMessage({ type: "ardl-get-media" }, (res) => {
    if (!chrome.runtime.lastError && res && Array.isArray(res.items)) {
      captured = res.items;
    }
  });

  document.addEventListener("click", () => {
    if (menuOpen) {
      menuOpen = false;
      renderMenu();
    }
  });

  setInterval(positionOverlay, 800);
  window.addEventListener("scroll", positionOverlay, { passive: true });
  window.addEventListener("resize", positionOverlay, { passive: true });
})();
