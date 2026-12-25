# Building PPSidecar

PPSidecar is a native Windows desktop app written in Rust using [Anomaly Rune](https://github.com/anomalyco/rune). No Node.js is required to build or run the app.

## Requirements

- Windows 10 or Windows 11 (x64)
- [Rust](https://rustup.rs/) (stable toolchain, MSVC)
- Visual Studio Build Tools (C++ workload + Windows 10/11 SDK for `rc.exe`)
- WebView2 Runtime (pre-installed on Windows 11 and modern Windows 10)

## Quick build (release)

Run the included PowerShell script from the repository root:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```

The script automatically:

1. Stops any running `PPSidecar` processes so the output file isn't locked.
2. Runs `cargo build --release`.
3. Copies the finished executable to `bin\PPSidecar.exe`.

The build script `build.rs` automatically embeds `assets/icon.ico` and Windows file metadata (Product Name, Version, Company `ASDK`, Copyright) using `rc.exe`.

## Development checks

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
```

## Headless UI snapshots

Debug builds include Rune's headless `--snap` flag for inspecting views without launching a live window:

```powershell
cargo build
$exe = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory + "\debug\ppsidecar.exe"
& $exe --snap home.png --scene home --size 520x700 --scale 1.25
```

Available scenes include: `home`, `home-ppro-open`, `home-warn`, `home-bridge`, `media`, `media-shimmer`, `media-cards`, `media-lightbox`, `media-gifs`, `browser`, `settings`, `settings-browser`, `settings-storage`, `settings-dock`, `settings-about`, `sidebar`, and `zoom`.
