# Changelog

## v0.2.0 (2026-12-25) — Minato IOE (Linux Mint Premium Remake)

### Added
- **Minato IOE Brand & Packaging**: user-facing binary `minato-ioe`, `.deb` package `minato-ioe`, multi-resolution Graphite Night icons (`32`/`64`/`128`/`256` + `.ico`), `packaging/linux/minato-ioe.desktop`, and XDG paths under `minato-ioe/`.
- **`genio-platform` crate**: XDG Base Directory path resolution with private `0700`/`0600` permissions, kernel-managed `flock` single-instance lock (`File::try_lock`), XDG desktop autostart toggle, Linux Chromium/Chrome/Edge/Brave discovery (+ custom executable validation rejecting Firefox), and Unix process-group isolation/cleanup (`SIGTERM` → grace → `SIGKILL`).
- **Linux Secret Service integration** (`genio-secrets`): pure-Rust `sync-secret-service` + `crypto-rust` backend via `keyring`, explicit `SecretError::Unavailable` detection, off-thread `spawn_blocking` vault access, recoverable `SecretsUnavailable` UI banner with Retry, and zero plaintext fallback.
- **Config v6 & Portable Migration**: lossless migration of legacy `start_with_windows` → `start_on_login`, `low_resource_mode`, `custom_browser_path`, and secret-stripped Portable Config Export/Import with dry-run preview.
- **SQLite Online Backup & Pagination** (`genio-storage`): `rusqlite::backup::Backup` online backups before schema migrations and on-demand in Diagnostics, plus offset/limit history pagination.
- **Ephemeral Loopback CDP** (`genio-browser`): renamed to `ChromiumCdpBrowserAdapter`, launches with `--remote-debugging-port=0` and bounded `DevToolsActivePort` polling (eliminating the bind-drop TOCTOU race), loopback WebSocket verification, and clean popup teardown on capture stop.
- **Premium Desktop Design System** (`genio-ui`): WCAG-verified "Graphite Night" (dark) & "Cloud Paper" (light) tokens, shared component library (`components.rs`), modularized 8 pages (`pages/`), laptop-friendly viewport (`1180×740`, min `900×560`), event-driven repaints (0 Hz idle polling), and non-blocking async shutdown state machine (zero `block_on()` on the UI thread).
- **Redesigned Browser Popup** (`crates/genio-browser/src/popup.js` + `tests/popup/popup.test.mjs`): removed `backdrop-filter: blur` and perpetual glow animations, implemented compact pill/expanded panel, Pointer Events + Pointer Capture drag, rAF-coalesced keyed partial DOM rendering (preserving card DOM nodes on progress updates), `prefers-reduced-motion`, and automated Node DOM test suite.
- **GitHub Actions CI & Releases**: `--ci-smoke` deterministic headless GUI smoke mode, SHA-pinned `.github/workflows/linux-ci.yml`, `linux-release.yml`, `security-audit.yml`, and `dependabot.yml`.

## v0.1.0 (2026-12-08)

### Added
- Initial Rust single-binary desktop remake (`eframe`/`egui` 0.38, `tokio`, `reqwest`, `rusqlite`) for Windows.
