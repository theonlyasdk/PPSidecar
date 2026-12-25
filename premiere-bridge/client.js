// PPSidecar Premiere Pro CEP Auto-Import Bridge
(function () {
  const fs = require("fs");
  const path = require("path");

  const statusEl = document.getElementById("status");
  const folderEl = document.getElementById("folder");
  const listEl = document.getElementById("list");
  const toggleBtn = document.getElementById("toggle");

  let enabled = true;
  let busy = false;
  const recent = [];
  const importedIds = new Set();

  function getDefaultRoot() {
    const base = process.env.LOCALAPPDATA || process.env.TEMP || ".";
    return path.join(base, "ASDK", "PPSidecar");
  }

  function getConfigPath() {
    return path.join(getDefaultRoot(), "config.json");
  }

  // Respects custom Storage root configured in PPSidecar Settings -> Storage.
  function getQueuePath() {
    let root = getDefaultRoot();
    try {
      const cfgPath = getConfigPath();
      if (fs.existsSync(cfgPath)) {
        const cfg = JSON.parse(fs.readFileSync(cfgPath, "utf8"));
        const override = typeof cfg.overrideRoot === "string" ? cfg.overrideRoot.trim() : "";
        if (override) {
          root = path.join(override, "ASDK", "PPSidecar");
        }
      }
    } catch {
      // Fall back to default root if config.json is mid-write.
    }
    return path.join(root, "BrowserDownloads", "import-queue.json");
  }

  function writeQueueAtomic(qPath, queue) {
    const dir = path.dirname(qPath);
    const tmp = path.join(dir, `import-queue.cep-${process.pid}-${Date.now()}.tmp`);
    const json = JSON.stringify(queue, null, 2);
    fs.writeFileSync(tmp, json, "utf8");
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        fs.renameSync(tmp, qPath);
        return;
      } catch {
        // Brief retry if PPSidecar is reading/replacing concurrently.
      }
    }
    try {
      fs.writeFileSync(qPath, json, "utf8");
    } finally {
      try {
        if (fs.existsSync(tmp)) fs.unlinkSync(tmp);
      } catch {}
    }
  }

  function evalHost(script) {
    return new Promise((resolve) => {
      if (window.__adobe_cep__ && typeof window.__adobe_cep__.evalScript === "function") {
        window.__adobe_cep__.evalScript(script, (res) => resolve(String(res || "")));
      } else {
        resolve("NO_CEP");
      }
    });
  }

  function renderRecent() {
    listEl.innerHTML = "";
    if (!recent.length) {
      const li = document.createElement("li");
      li.className = "muted";
      li.textContent = "Waiting for browser downloads…";
      listEl.appendChild(li);
      return;
    }
    for (const item of recent.slice(0, 12)) {
      const li = document.createElement("li");
      li.textContent = item;
      listEl.appendChild(li);
    }
  }

  async function poll() {
    if (!enabled || busy) return;
    const qPath = getQueuePath();
    folderEl.textContent = path.dirname(qPath);
    if (!fs.existsSync(qPath)) return;

    busy = true;
    try {
      const raw = fs.readFileSync(qPath, "utf8");
      const queue = JSON.parse(raw);
      const items = Array.isArray(queue.items) ? queue.items : [];
      const pending = items.filter(
        (it) =>
          it &&
          it.id &&
          !it.imported &&
          !importedIds.has(it.id) &&
          it.localPath &&
          fs.existsSync(it.localPath),
      );
      if (!pending.length) return;

      const binName = typeof queue.binName === "string" && queue.binName ? queue.binName : "PPSidecar";
      const paths = pending.map((p) => p.localPath);
      // Pass native ES3 literals directly so host.jsx never depends on JSON.parse.
      const res = await evalHost(`ppsImportFiles(${JSON.stringify(binName)}, ${JSON.stringify(paths)})`);
      if (res === "OK") {
        const doneIds = new Set(pending.map((p) => p.id));
        for (const id of doneIds) importedIds.add(id);

        // Re-read latest queue before writing so items added during import aren't lost.
        let latest = queue;
        try {
          if (fs.existsSync(qPath)) {
            const parsed = JSON.parse(fs.readFileSync(qPath, "utf8"));
            if (Array.isArray(parsed.items)) latest = parsed;
          }
        } catch {}
        for (const it of latest.items) {
          if (it && doneIds.has(it.id)) it.imported = true;
        }
        writeQueueAtomic(qPath, latest);

        for (const p of pending) {
          recent.unshift(`Imported → ${binName}: ${p.fileName}`);
        }
        statusEl.textContent = `Imported ${pending.length} file(s) into "${binName}" bin`;
        renderRecent();
      } else if (res === "NO_PROJECT") {
        statusEl.textContent = "Open a Premiere project to auto-import";
      } else {
        statusEl.textContent = `Bridge: ${res}`;
      }
    } catch {
      // Ignore transient mid-write read errors.
    } finally {
      busy = false;
    }
  }

  toggleBtn.onclick = () => {
    enabled = !enabled;
    toggleBtn.textContent = enabled ? "Auto-import: ON" : "Auto-import: OFF";
    statusEl.textContent = enabled ? "Watching for PPSidecar downloads…" : "Paused";
  };

  renderRecent();
  setInterval(poll, 800);
})();
