# Minato IOE (Linux Mint & Windows Native Desktop)

Lightweight native desktop application written in Rust (`eframe`/`egui` with Glow/OpenGL, `tokio`, `reqwest`, `rusqlite`, OS-native Secret Service / Credential Manager) built first-class for **Linux Mint 27 “Adrien”** and **Linux Mint 22.3 “Zena”** while preserving Windows compatibility.

## Workspace Layout
Internal Rust crates preserve the `genio-*` modular workspace while packaging the user-facing application as **`minato-ioe`** (**Minato IOE**):

- `crates/genio-domain`: Pure domain types, state machines, config v6 schema (portable export/migration), error contracts
- `crates/genio-telemetry`: `tracing` daily rolling logs (`minato-ioe.log`) + recursive secret redaction
- `crates/genio-secrets`: `SecretStore` trait, Linux Secret Service (`sync-secret-service` + `crypto-rust`), Windows Credential Manager, recoverable `Unavailable` detection
- `crates/genio-platform`: OS abstraction layer — XDG Base Directory paths, kernel advisory `flock` / Windows mutex single-instance lock, XDG autostart, Linux/Windows multi-browser discovery (Firefox/Gecko + Chromium families), Unix process-group tree cleanup
- `crates/genio-parser`: Size-capped JSON envelope parser, HTML/URL sanitizer, PII redactor, SHA-256 hash
- `crates/genio-storage`: Dedicated SQLite writer actor (`rusqlite` bundled + online backup API), paginated history queries, migrations, crash recovery
- `crates/genio-providers`: Gemini Native, OpenAI-Compatible, Custom REST (whitelisted JSON AST templates), SSE/NDJSON streaming, cross-origin redirect protection
- `crates/genio-ai`: Prompt modes (`QuickAnswer`, `Explain`, `DeepReview`), character-budget batching, live stream parser, strict validation
- `crates/genio-browser`: Loopback-only (`127.0.0.1`) multi-browser capture adapter — Chromium/Chrome/Edge/Brave/Vivaldi/Opera via CDP (`--remote-debugging-port=0` / `DevToolsActivePort`) and Firefox/LibreWolf/Floorp/Zen/Waterfox via W3C WebDriver BiDi (`--remote-debugging-port 0` / `WebDriverBiDiServer.json`), dedicated isolated profiles, and keyed Shadow DOM popup (`popup.js`)
- `crates/genio-application`: Command/state controller, async off-thread keyring access, config migration (`v1`–`v6`), graceful shutdown
- `crates/genio-ui`: Native `eframe`/`egui` desktop interface with "Graphite Night" / "Cloud Paper" design system, modular pages, event-driven repaints, and non-blocking async shutdown state machine
- `crates/genio-app`: Single binary entry point (`minato-ioe`) with `--ci-smoke`, `--version`, and `cargo-deb` Linux packaging metadata

## Linux Mint Installation

### Option 1: Debian Package (Recommended)
```bash
sudo apt install ./minato-ioe_*_amd64.deb
```
Uninstall cleanly without removing your data (`~/.config/minato-ioe`, `~/.local/share/minato-ioe`):
```bash
sudo apt remove minato-ioe
```

### Option 2: Portable Archive
Extract `minato-ioe-linux-x86_64.tar.gz` and run `./minato-ioe`.

### XDG Locations on Linux
- Config: `~/.config/minato-ioe/config.toml`
- Data & SQLite DB: `~/.local/share/minato-ioe/minato-ioe.db`
- Dedicated Browser Profiles: `~/.local/share/minato-ioe/browser-profile/` (Chromium) and `~/.local/share/minato-ioe/browser-profile-firefox/` (Firefox/Gecko)
- Logs & State: `~/.local/state/minato-ioe/logs/`
- Cache: `~/.cache/minato-ioe/`
- Runtime Lock: `$XDG_RUNTIME_DIR/minato-ioe/minato-ioe.lock`
- Autostart Entry: `~/.config/autostart/minato-ioe.desktop`

## CI / Build & Test (GitHub Actions)
- **Linux CI** (`.github/workflows/linux-ci.yml`, `ubuntu-24.04` Noble baseline): hygiene, `rustfmt`, `clippy -D warnings`, Rust unit/integration tests, Node popup DOM tests, release build (Glow-only, verified no `wgpu`), `ldd` audit, Xvfb software-GL `--ci-smoke`, `cargo-deb` `.deb` build + clean install/uninstall check, portable `.tar.gz`, and `SHA256SUMS.txt`.
- **Windows Regression CI** (`.github/workflows/ci.yml`): preserved on `windows-latest`.
- **Security Audit** (`.github/workflows/security-audit.yml`): weekly + manifest-triggered `cargo audit`.
- **Release Automation** (`.github/workflows/linux-release.yml`): triggered on `v*.*.*` tags.
