const statusEl = document.getElementById("status");
const enabledEl = document.getElementById("enabled");
const portEl = document.getElementById("port");
const saveEl = document.getElementById("save");

function checkHealth() {
  chrome.runtime.sendMessage({ type: "ardl-health" }, (res) => {
    if (!chrome.runtime.lastError && res && res.ok) {
      statusEl.className = "status ok";
      statusEl.textContent = `Connected (${res.app} v${res.version})`;
    } else {
      statusEl.className = "status err";
      statusEl.textContent = "AR-Downloader app is not running";
    }
  });
}

chrome.storage.local.get({ enabled: true, port: 9724 }, (cfg) => {
  enabledEl.checked = cfg.enabled !== false;
  portEl.value = cfg.port || 9724;
  checkHealth();
});

saveEl.addEventListener("click", () => {
  const port = Math.max(1024, Math.min(65535, Number(portEl.value) || 9724));
  portEl.value = port;
  chrome.storage.local.set({ enabled: enabledEl.checked, port }, checkHealth);
});
