# Premiere Pro Bridge

PPSidecar bundles a lightweight Adobe CEP extension (`com.asdk.ppsidecar.bridge`) directly inside the executable.

## Auto-installation

When PPSidecar detects Adobe Premiere Pro without the bridge installed, it offers a one-click **Install** button in the top banner (and in **Settings → Storage → Premiere Bridge**).

Installing performs two actions:

1. Extracts the embedded extension files to:
   ```text
   %APPDATA%\Adobe\CEP\extensions\com.asdk.ppsidecar.bridge\
   ```
2. Sets `PlayerDebugMode = "1"` under `HKCU\Software\Adobe\CSXS.10` through `CSXS.15` so Premiere Pro loads the unsigned local extension.

## Files

- `CSXS/manifest.xml` — Extension metadata targeting Premiere Pro (`PPRO`, `14.0+`)
- `index.html` — Minimal bridge panel UI
- `client.js` — Polls `import-queue.json` and calls ExtendScript when new downloads arrive
- `host.jsx` — Finds or creates the `PPSidecar` bin and calls `app.project.importFiles(...)`

## Usage in Premiere Pro

1. Restart Adobe Premiere Pro after installing the bridge.
2. Open **Window → Extensions → PPSidecar Bridge**.
3. Open a project; queued browser downloads will import into the `PPSidecar` bin automatically.

## Known limitation

`client.js` currently watches the default `%LOCALAPPDATA%\ASDK\PPSidecar\BrowserDownloads\import-queue.json` path even if a custom **Storage root** is set in Settings.
