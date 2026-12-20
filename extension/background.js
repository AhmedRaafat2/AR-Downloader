// AR-Downloader background service worker (by Ahmed Raafat).
// Clean filenames (no [720p]/[1080p] brackets) & exact file sizes only.

const DEFAULTS = { port: 9724, enabled: true };
const TAB_MEDIA = new Map();

function cleanTitle(raw) {
  return (
    String(raw || "video")
      .replace(/^\(\d+\)\s*/, "")
      .replace(/\s*-\s*YouTube\s*$/i, "")
      .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
      .replace(/\s*[\[(]\d{3,4}p\d*[\])]\s*$/i, "")
      .trim()
      .slice(0, 140) || "video"
  );
}

function buildFileName(title, ext) {
  const safeExt = String(ext || "mp4").replace(/[^a-z0-9]/gi, "").toLowerCase() || "mp4";
  return `${cleanTitle(title)}.${safeExt}`;
}

async function getConfig() {
  return chrome.storage.local.get(DEFAULTS);
}

async function apiRequest(path, method = "GET", body = null) {
  const { port } = await getConfig();
  const opts = {
    method,
    headers: { "Content-Type": "application/json", "X-AR-Downloader": "1" },
  };
  if (body !== null) opts.body = JSON.stringify(body);
  const res = await fetch(`http://127.0.0.1:${port}${path}`, opts);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  return data;
}

function headerValue(headers, name) {
  const target = name.toLowerCase();
  const hit = (headers || []).find((h) => (h.name || "").toLowerCase() === target);
  return hit ? String(hit.value || "") : "";
}

function extFromMime(mime) {
  const m = String(mime || "").toLowerCase();
  if (m.includes("webm")) return "webm";
  if (m.includes("x-matroska") || m.includes("mkv")) return "mkv";
  if (m.includes("mpeg")) return "mp3";
  if (m.includes("mp4") || m.includes("m4a")) return m.startsWith("audio/") ? "m4a" : "mp4";
  return "mp4";
}

function qualityFromUrl(url) {
  try {
    const p = new URL(url).pathname;
    const m = /(?:^|[^0-9])(4320|2160|1440|1080|720|576|540|480|360|240|144)p?(?=[^0-9]|$)/i.exec(p);
    return m ? `${m[1]}p` : "";
  } catch {
    return "";
  }
}

function recordMedia(tabId, entry) {
  if (tabId < 0) return;
  let list = TAB_MEDIA.get(tabId);
  if (!list) {
    list = [];
    TAB_MEDIA.set(tabId, list);
  }
  if (list.some((x) => x.url === entry.url)) return;
  list.push(entry);
  while (list.length > 20) list.shift();
  chrome.tabs.sendMessage(tabId, { type: "ardl-media", items: list }).catch(() => {});
}

// Capture direct video/audio responses with exact Content-Length / Content-Range size
if (typeof chrome !== "undefined" && chrome.webRequest) {
  chrome.webRequest.onHeadersReceived.addListener(
    (details) => {
      if (details.tabId < 0 || details.statusCode >= 400) return;
      const mime = headerValue(details.responseHeaders, "content-type");
      if (!/^(video|audio)\//i.test(mime)) return;
      if (/mpegurl|dash\+xml/i.test(mime)) return;

      let exactSize = 0;
      const contentRange = headerValue(details.responseHeaders, "content-range");
      const crMatch = /\/(\d+)\s*$/.exec(contentRange);
      if (crMatch) exactSize = Number(crMatch[1]);
      else if (!headerValue(details.responseHeaders, "content-encoding")) {
        exactSize = Number(headerValue(details.responseHeaders, "content-length")) || 0;
      }
      if (exactSize > 0 && exactSize < 256 * 1024) return; // skip tiny sound effects / ads

      const ext = extFromMime(mime);
      const quality = qualityFromUrl(details.url);
      recordMedia(details.tabId, {
        url: details.url,
        audioUrl: "",
        ext,
        quality,
        label: quality ? `${quality} · ${ext.toUpperCase()}` : ext.toUpperCase(),
        size: exactSize, // exact byte size only, 0 if unknown
      });
    },
    { urls: ["<all_urls>"], types: ["media", "xmlhttprequest"] },
    ["responseHeaders"]
  );
}

if (typeof chrome !== "undefined" && chrome.tabs) {
  chrome.tabs.onRemoved.addListener((tabId) => TAB_MEDIA.delete(tabId));
  chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
    if (changeInfo.url) {
      TAB_MEDIA.delete(tabId);
      chrome.tabs.sendMessage(tabId, { type: "ardl-media", items: [] }).catch(() => {});
    }
  });
}

if (typeof chrome !== "undefined" && chrome.runtime) {
  chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
    if (!msg || !msg.type) return;

    if (msg.type === "ardl-health") {
      apiRequest("/health")
        .then((data) => sendResponse({ ok: true, ...data }))
        .catch((err) => sendResponse({ ok: false, error: err.message }));
      return true;
    }

    if (msg.type === "ardl-get-media") {
      const tabId = sender.tab ? sender.tab.id : -1;
      sendResponse({ ok: true, items: TAB_MEDIA.get(tabId) || [] });
      return;
    }

    if (msg.type === "ardl-resolve") {
      apiRequest("/resolve", "POST", { url: msg.url })
        .then((data) => sendResponse(data))
        .catch((err) => sendResponse({ ok: false, error: err.message }));
      return true;
    }

    if (msg.type === "ardl-playlist") {
      apiRequest("/playlist", "POST", { url: msg.url })
        .then((data) => sendResponse(data))
        .catch((err) => sendResponse({ ok: false, error: err.message }));
      return true;
    }

    if (msg.type === "ardl-subtitles") {
      apiRequest("/subtitles", "POST", {
        url: msg.url,
        lang: msg.lang || "en",
        format: msg.format || "srt",
      })
        .then((data) => sendResponse(data))
        .catch((err) => sendResponse({ ok: false, error: err.message }));
      return true;
    }

    if (msg.type === "ardl-download") {
      const fileName = buildFileName(msg.title, msg.ext);
      apiRequest("/add", "POST", {
        url: msg.url,
        audioUrl: msg.audioUrl || "",
        fileName,
        referrer: msg.referrer || (sender.tab ? sender.tab.url : ""),
        clip: msg.clip || null,
      })
        .then((data) => sendResponse({ ok: true, fileName, ...data }))
        .catch((err) => sendResponse({ ok: false, error: err.message }));
      return true;
    }
  });
}

if (typeof module !== "undefined") {
  module.exports = { cleanTitle, buildFileName, extFromMime, qualityFromUrl };
}
