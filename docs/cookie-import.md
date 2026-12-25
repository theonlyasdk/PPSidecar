# Browser Cookie Import

PPSidecar can copy cookies from an installed desktop browser into the built-in WebView2 browser (`Settings → Browser`).

## How it works

Implemented in pure Rust (`src/browser/cookies.rs`) with zero external dependencies using built-in Windows system libraries:

- **`winsqlite3.dll`** — Reads a temporary copy of the source browser's cookie database (along with `-wal` / `-shm` files if present) so locked, running browsers can still be scanned safely.
- **`crypt32.dll`** — Decrypts the Chromium master key via `CryptUnprotectData` (DPAPI).
- **`bcrypt.dll`** — Decrypts Chromium `v10`/`v11` cookie values using AES-256-GCM (and strips the 32-byte domain hash header on Chromium schema v24+).
- **WebView2 CookieManager** — Injects imported cookies through `ICoreWebView2_2::CookieManager()`.

## Supported browsers

### Chromium family
Google Chrome (Stable, Beta, Dev, Canary), Chromium, **Cromite**, Ungoogled Chromium, Thorium, Supermium, Helium, Iridium, Microsoft Edge (Stable, Beta, Dev, Canary), Brave (Stable, Beta, Nightly), Vivaldi (Stable, Snapshot), Opera (Stable, GX, Crypto, Air, Neon), Arc, Dia, Comet, Yandex, Cent Browser, Slimjet, Epic, SRWare Iron, Maxthon, CocCoc, Naver Whale, Sidekick, Wavebox, Blisk, Ghost Browser, SigmaOS, and Catsxp.

### Gecko family
Firefox, **Waterfox**, LibreWolf, Floorp, Zen Browser, Mullvad Browser, Tor Browser, Pale Moon, Basilisk, SeaMonkey, Mercury, FireDragon, IceCat, Pulse, Ghostery, and Camoufox.

## App-Bound Encryption (`v20`)

Recent Chromium builds on Windows may encrypt certain cookies with App-Bound Encryption (`v20` prefix), which cannot be decrypted with standard user DPAPI. PPSidecar skips those entries and reports the count in the status line after importing.
