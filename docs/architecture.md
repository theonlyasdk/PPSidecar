# Architecture Overview

PPSidecar is structured as a single-binary Rust desktop application built on Anomaly's Rune GPU UI framework.

## Directory layout

```text
src/
├── main.rs               App entry point, global shortcut, tray & dock watcher
├── config.rs             JSON settings persistence (%LOCALAPPDATA%\ASDK\PPSidecar\config.json)
├── state.rs              Application state, async search, caching, lightbox & event draining
├── cache.rs              Local disk cache, image magic-byte sniffing, import queue
├── browser/
│   ├── mod.rs            URL normalization
│   ├── webview2.rs       Embedded Edge WebView2 host, bounds syncing & cookie injection
│   └── cookies.rs        Pure-Rust multi-browser cookie reader (DPAPI + AES-GCM + winsqlite3)
├── platform/
│   ├── mod.rs
│   ├── win32.rs          Win32 window styling, Premiere detection, registry & URL launcher
│   ├── docking.rs        Edge docking geometry, slide animation & hover-collapse hysteresis
│   ├── tray.rs           System tray menu and icon
│   └── bridge.rs         Embedded CEP bridge assets and auto-installer
├── providers/
│   ├── mod.rs            Search orchestration, dedup & scoring
│   ├── bing.rs           Bing Images / Animated GIF search
│   ├── openverse.rs      Openverse API search
│   ├── wikimedia.rs      Wikimedia Commons API search
│   ├── tenor.rs          Tenor GIF search
│   └── giphy.rs          Giphy GIF search
└── ui/
    ├── mod.rs            Root layout, overhang rules, overlays & headless tests
    ├── shell.rs          Titlebar breadcrumbs, pinned bar, left rail, banners & toasts
    ├── home.rs           Search composer, autocomplete & tool cards
    ├── media_grid.rs     Media cards, shimmer overlay, GIF hover playback & lightbox
    ├── browser.rs        WebView2 toolbar, layout-sync viewport & downloads bar
    ├── settings.rs       Compact searchable settings, resizable rail & About page
    ├── components.rs     Typography scale (`Paint`) and shared setting rows
    └── icons.rs          Locally bundled Lucide icons (v1.96.0) + PPSidecar vector mark

premiere-bridge/          CEP extension bundled into the executable via `include_str!`
scripts/build.ps1         Release build & deploy helper
build.rs                  Windows PE icon and version metadata embedding
```

## Key design choices

- **Zero Node.js runtime** — The desktop shell, HTTP fetching, image validation, cache, and cookie importer are all pure Rust. Only the tiny CEP panel inside Adobe Premiere Pro runs JS inside Adobe's host runtime.
- **Strict typography & theme** — Uses `rune_theme_opencode::kit(true)` with `Inter` and `FontSmoothing::WindfoilChromium`.
- **Automatic Premiere Pro awareness** — The background dock watcher polls for a running Premiere Pro window every second. Docking UI only appears while Premiere Pro is open, removing window overhang in standalone mode.
- **Data location** — Defaults to `%LOCALAPPDATA%\ASDK\PPSidecar`. Users can override the root directory from **Settings → Storage** with instant autosave.
