<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/banner-light.png" />
    <img alt="PPSidecar" src="docs/assets/banner-dark.png" width="540" />
  </picture>
</p>

<p align="center">
  <strong>A fast, clean side panel for Adobe Premiere Pro.</strong><br />
  Find images, GIFs, and web assets without leaving your edit.
</p>

<p align="center">
  <a href="https://github.com/theonlyasdk/PPSidecar/releases">Download</a> ·
  <a href="#setup">Setup</a> ·
  <a href="docs/building.md">Docs</a> ·
  <a href="#license">MIT License</a>
</p>

<p align="center">
  <img src="docs/assets/bento.png" alt="PPSidecar overview" width="100%" />
</p>

## What it does

- **Search media fast** — Find images, transparent PNGs, and animated GIFs in one place.
- **Hover to preview** — Point at a GIF to play it. Double-click any item to view it larger.
- **Built-in browser** — Browse sites right next to your timeline and bring over your existing logins.
- **Docks to Premiere** — Snaps to the edge of Premiere Pro when it's open, or floats anywhere.
- **Custom pinned bar** — Right-click any tab to keep only the tools you use.

## Setup

1. **Download** `PPSidecar.exe` from the [Releases](https://github.com/theonlyasdk/PPSidecar/releases) page.
2. **Run** the app. No installer is required.
3. **Connect to Premiere** — If Premiere Pro is installed, click **Install** on the banner at the top to add the Bridge panel automatically.
4. **Restart Premiere Pro** once, then open **Window → Extensions → PPSidecar Bridge**.

> **Tip:** Press `Ctrl + Shift + K` anytime to show or hide PPSidecar.

## Using your browser logins

1. Open **Settings → Browser**.
2. Pick your everyday browser (Chrome, Edge, Brave, Firefox, Waterfox, Cromite, and more).
3. Click **Import**.

## Settings at a glance

- **Zoom** — Scale the interface from `80%` to `150%`.
- **Docking** — Appears automatically while Premiere Pro is open.
- **Storage** — Pick where cached images and downloads live. Changes save automatically.

## Docs

Technical details and developer guides live in [`docs/`](docs/):

- [Building from source](docs/building.md)
- [Architecture overview](docs/architecture.md)
- [Premiere Pro Bridge](docs/premiere-bridge.md)
- [Browser cookie import](docs/cookie-import.md)

## License

PPSidecar is open source and released under the [MIT License](LICENSE).

Made by [ASDK](https://github.com/theonlyasdk).
