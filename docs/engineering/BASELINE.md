# GENIO Desktop — Pre-Port Engineering Baseline

> **Phase:** Phase 0 (Baseline, branch, and CI preparation)
> **Snapshot date:** 2026-12-25 (from `genio-remake-main` workspace dated 2026-12-08)
> **Audit host:** Linux Mint 27 "Adrien" (`x86_64`, Ubuntu Resolute base)
> **Policy:** Do not delete this baseline after optimization. All Linux port and performance claims compare against this record.

---

## 1. Workspace Recovery Note

When inspected on 2026-12-25, 72 original workspace files had their trailing filename character stripped during archive extraction (e.g., `Cargo.tom` → `Cargo.toml`, `*.r` → `*.rs`, `popup.j` → `popup.js`, `icon_32x32.rgb` → `icon_32x32.rgba`, `*.jso` → `*.json`, `.gitignor` → `.gitignore`, `tools/leanrea/LICENS` → `LICENSE`). All file contents were intact (e.g., `icon_32x32.rgba` is 4,096 bytes = 32×32×4 RGBA). All 72 filenames were restored before any source modifications.

No `.git` directory or `Cargo.lock` existed in the supplied workspace snapshot.

---

## 2. Workspace Structure & Dependency Inventory

### 2.1 Crates (11 workspace members, Rust edition `2024`, version `0.1.0`)

| Crate | Purpose | Direct external dependencies |
|---|---|---|
| `genio-domain` | Config, errors, events, exam, job, provider, result types | `chrono`, `serde`, `serde_json`, `thiserror`, `uuid` |
| `genio-telemetry` | Rolling daily logs (`genio.log`), in-memory ring buffer (1000), secret redaction | `chrono`, `serde`, `serde_json`, `tracing`, `tracing-appender`, `tracing-subscriber` |
| `genio-secrets` | `SecretString` (zeroized), `SecretStore` trait, `WindowsCredentialStore`, `InMemorySecretStore` | `keyring`, `thiserror`, `zeroize` |
| `genio-parser` | Size-capped JSON envelope parser, HTML/URL sanitizer, PII/token redactor, SHA-256 hash | `chrono`, `hex`, `serde`, `serde_json`, `sha2`, `url`, `uuid` |
| `genio-storage` | Dedicated single-writer SQLite actor (WAL, bundled SQLite), migrations, CSV export | `chrono`, `rusqlite`, `serde`, `serde_json`, `tokio`, `uuid` |
| `genio-providers` | Gemini Native, OpenAI-Compatible, Custom REST AST template, SSE/NDJSON, redirect guard | `async-trait`, `futures-util`, `rand`, `reqwest`, `serde`, `serde_json`, `tokio`, `tokio-util`, `url` |
| `genio-ai` | Prompt modes (`QuickAnswer`, `Explain`, `DeepReview`), char-budget batching, live stream parser, answer validator | `chrono`, `serde`, `serde_json`, `tokio`, `tokio-util`, `uuid` |
| `genio-browser` | Loopback CDP (`127.0.0.1`) adapter, Edge/Chrome discovery, Shadow DOM `popup.js` injection | `async-trait`, `base64`, `chrono`, `futures-util`, `reqwest`, `serde`, `serde_json`, `tokio`, `tokio-tungstenite`, `tokio-util`, `url`, `uuid` |
| `genio-application` | `AppPaths`, `SingleInstanceGuard`, `AppController`, config migration, job/capture orchestration | `chrono`, `serde`, `serde_json`, `tokio`, `tokio-util`, `toml`, `uuid`, **`windows-sys` (unconditional)** |
| `genio-ui` | Native `eframe`/`egui` 0.38 desktop UI (topbar, sidebar, mini sidecar, 8 pages, provider editor, theme) | `chrono`, `eframe`, `egui`, `rfd`, `serde_json`, `tokio`, `uuid` |
| `genio-app` | Binary entry point (`genio-app`), Tokio 4-worker runtime, viewport setup (1280×800, min 1024×650) | `eframe`, `egui`, `tokio` |

### 2.2 Workspace `Cargo.toml` Dependency Highlights

- `eframe = { version = "0.38", default-features = true }`
- `egui = "0.38"`
- `keyring = { version = "3.6", features = ["windows-native"] }` ← **Windows-only backend feature**
- `reqwest = { version = "0.13", features = ["json", "rustls", "stream"] }`
- `rfd = "0.15"`
- `rusqlite = { version = "0.34", features = ["bundled"] }`
- `windows-sys = { version = "0.59", features = ["Win32_Foundation", "Win32_Security", "Win32_System_Threading"] }`
- Release profile: `opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `strip = true`
- `rust-toolchain.toml`: `channel = "stable"`, `components = ["rustfmt", "clippy"]`

---

## 3. Existing Pages, User Flows & Public Capabilities

All existing capabilities below must remain available through the Linux remake (never silently dropped):

### 3.1 Shell & Global Interactions (`crates/genio-ui/src/lib.rs`)
- **Top bar (50 px):** App brand, live status chip (AI solving / listening IOE / Ready / needs API key), default provider name, Always-on-Top pin toggle, Mini Sidecar mode toggle (`⚡ Chế độ gọn`), quick Start/Stop Listen button.
- **Mini Sidecar nav strip (34 px):** Quick jump across Results, Capture, Questions, Providers, Settings.
- **Sidebar (214 px expanded / 64 px collapsed, auto-collapses < 940 px):** MAIN (Overview, Capture, Questions, Results), WORKSPACE (History), CONFIG (AI Providers, Diagnostics, Settings), footer version + Browser CDP & AI Provider health dots.
- **Global drag-and-drop:** Dropping any `.json` file anywhere onto the window runs `preview_import_json` and navigates to Capture.
- **Auto-listen on startup:** When `capture.auto_listen_on_startup` is enabled and browsers are detected, starts CDP capture automatically.
- **Auto-jump to Quick Answer Board:** When `capture.auto_show_results_on_capture` is enabled and a new `BrowserCdp` exam arrives, opens `NavPage::Results` / `ResultTab::QuickBoard`.
- **Toast overlay:** Bottom-right transient overlay (~2.1 s).
- **Shutdown confirmation modal:** Prompts when closing with active AI jobs (`Cancel and close` / `Keep app open`).

### 3.2 Pages (`crates/genio-ui/src/pages.rs` — 2,345 lines; `provider_editor.rs` — 355 lines)

| Page (`NavPage`) | Core User Flows |
|---|---|
| `Overview` | Lifecycle chip, 3 status cards (Browser CDP, AI Provider, Performance & History), primary actions (Connect & Auto-Listen, Open Quick Answers, Capture/Import, Providers), recent 6 jobs with Open, recent 4 notifications with deep-link actions |
| `Capture` | 7-step capture timeline, View/Clear current capture, detected browser list, profile dir & allowed domains display, toggles (auto-listen, auto-analyze, auto-switch results, in-browser popup), Connect/Stop buttons, Copy redacted diagnostics, redacted Live Feed, Browser-free Import JSON (file picker via `rfd`, paste box, Validate, redacted preview, confirm to Questions) |
| `Questions` | Exam header + question/warning/duplicate chips, Provider & AnalysisMode selector, Analyze trigger, Re-import & Clear, split list + detail view with type badge, description, prompt, click-to-reveal media links (safe/unsafe scheme indicator), choices, collapsible source metadata |
| `Results` | Active job banner with elapsed time, animated progress bar, Cancel button; 4 tabs (`QuickBoard`, `Summary`, `PerQuestion`, `Diagnostics`); Copy All, Export CSV/JSON, Re-run failed items, Delete result with inline confirm, Re-solve with chosen mode/provider; QuickBoard quick-jump chips, review-only filter, 1/2-column toggle, matching pair arrow rows (click-to-copy), per-item Copy & Mark Reviewed |
| `History` | Search by title/ID, state filter, newest-first toggle, Apply query, multi-select checkboxes + batch delete, Clear All with confirmation, per-row Open & Delete |
| `Providers` | Add Gemini Native / OpenAI-Compatible / Custom REST, Import Profile JSON (strips secret, warns user), Duplicate profile modal (new key vs reuse key), profile cards (Edit, Set Default, Duplicate, Test, Export stripped JSON, Delete), last test result + redacted preview, right-pane `ProviderEditor` (General, Endpoint + final URL preview + insecure HTTP opt-in, Auth modes incl. masked API key / delete key, Request/Reliability timeouts/retries/temp/extra headers/whitelisted Custom REST JSON template + Test Template Render, Response stream format SSE/NDJSON + extractor path + Test Response Mapping) |
| `Logs` (Diagnostics) | Level/module/job/search filters, Preview & Export redacted diagnostics bundle (save to file), Copy Diagnostics, SQLite `PRAGMA integrity_check`, live reversed log viewer |
| `Settings` | Theme (Dark/Light/System), Language (Vi/En), UI Scale (0.9–1.5), Reduce Motion, Browser preference (`auto`/`edge`/`chrome`), auto-close/auto-listen/auto-analyze/auto-switch/popup toggles, allowed domains CSV, default analysis mode, malformed JSON repair toggle, max concurrent jobs (1–3), parallel AI batches (1–4), history retention (50–2000), raw payload debug retention, notification toggles, Clear Cache, Delete All Local Data (with confirm), data dir path, Save Settings |

---

## 4. Configuration Schema & Storage Schema

### 4.1 Configuration (`crates/genio-domain/src/config.rs`)

- **Current version:** `CURRENT_CONFIG_VERSION = 5`
- **File:** `config.toml` (written atomically via `config.toml.tmp` + `rename`; corrupt file backed up to `config.toml.corrupt`; migrations create `config.toml.bak-v<N>`)
- **Existing migrations (`crates/genio-application/src/lib.rs`):**
  - `v1 → v2`: appends `api-edu.go.vn`, `go.vn`, `vtconline.vn` to `capture.allowed_domains`
  - `v2 → v3`: sets `queue.max_parallel_batches = 3` if `<= 1`
  - `v3 → v4`: sets `capture.browser_popup_enabled = true`
  - `v4 → v5`: sets `stream_format = Sse` for `GeminiNative` / `OpenAiCompatible` profiles still on `None`
- **Top-level TOML keys:** `config_version`, `[app]`, `[storage]`, `[queue]`, `[capture]`, `[analysis]`, `[network]`, `[notifications]`, `default_provider_id`, `[[providers]]`
- **Windows-specific config key to migrate:** `app.start_with_windows` (must migrate cleanly to platform-neutral `app.start_on_login` while preserving deserialization of existing configs).
- **Security invariant:** `providers[].secret_ref` stores a key identifier (`genio/provider/<id>`), never a raw API key.

### 4.2 SQLite Storage (`crates/genio-storage/src/lib.rs`)

- **Current schema version:** `CURRENT_SCHEMA_VERSION = 1`
- **Pragmas:** `busy_timeout(5s)`, `PRAGMA foreign_keys = ON`, `PRAGMA journal_mode = WAL`, `PRAGMA quick_check(1)` on open
- **Corruption handling:** renames corrupt DB to `*.corrupt-<YYYYMMDDHHMMSS>`
- **Pre-migration backup:** copies `genio.db` to `genio.db.bak-v<ver>` when upgrading from `ver > 0`
- **Tables:**
  1. `schema_migrations (version PRIMARY KEY, applied_at)`
  2. `exam_snapshots (id, source, captured_at, source_exam_id, title, question_count, warnings_json, payload_hash, schema_fingerprint)` + `idx_exam_hash(payload_hash, captured_at)`
  3. `questions (exam_id, q_index, question_id, question_json)` (FK cascade)
  4. `analysis_jobs (id, exam_id, exam_title, provider_profile_id, provider_name, model, mode, state, created_at, started_at, finished_at, duration_ms, error_code, error_message)` + `idx_jobs_created(created_at DESC)`
  5. `analysis_batches (job_id, batch_index, state, attempt_count, duration_ms)` (FK cascade)
  6. `answer_items (job_id, question_id, question_index, suggested_choice_id, suggested_answer_display, explanation, validation_status, warnings_json, reviewed)` (FK cascade)

---

## 5. Complete Windows-Only Inventory (Port Blockers)

| Severity | Location | Symbol / Detail | Required Linux Port Action |
|---|---|---|---|
| **P0** | `Cargo.toml:30` | `keyring = { version = "3.6", features = ["windows-native"] }` | Add target-specific Linux Secret Service feature (verified against resolved `keyring` crate) while keeping Windows `windows-native` |
| **P0** | `crates/genio-application/Cargo.toml:23` | Unconditional `windows-sys = { workspace = true }` | Move to `[target.'cfg(windows)'.dependencies]` (or isolate inside `genio-platform`) |
| **P0** | `crates/genio-app/src/main.rs:23` | `AppPaths::default_windows()` | Replace with `AppPaths::default_for_current_platform()` (XDG on Linux, `%LOCALAPPDATA%\GenIO` on Windows) |
| **P0** | `crates/genio-application/src/lib.rs:39` | `AppPaths::default_windows()` + hardcoded `%LOCALAPPDATA%\GenIO` error string (`:190`) | Implement XDG Base Directory paths on Linux and platform-neutral messaging |
| **P0** | `crates/genio-application/src/lib.rs:68-113` | `SingleInstanceGuard` / `acquire_single_instance_lock()` is a no-op on `#[cfg(not(windows))]` | Implement kernel advisory `flock` lock in `$XDG_RUNTIME_DIR/genio/` (fallback XDG state dir) on Unix |
| **P0** | `crates/genio-application/src/lib.rs:20,209,460` | Direct `WindowsCredentialStore::new()` + Windows Credential Manager error text | Inject platform-created `Arc<dyn SecretStore>`; support Linux Secret Service with recoverable unavailable state |
| **P0** | `crates/genio-secrets/src/lib.rs:61-116,195` | Only `WindowsCredentialStore` implemented; smoke test unconditionally runs it | Add `LinuxSecretStore` / platform factory; gate platform smoke tests appropriately |
| **P0** | `crates/genio-browser/src/lib.rs:119-185,335-419` | `WindowsCdpBrowserAdapter`, Windows `C:\Program Files...` discovery, `msedge.exe`/`chrome.exe` strings | Rename to platform-neutral `ChromiumCdpBrowserAdapter` (alias if needed), add Linux browser discovery (`PATH` + standard install paths), process-group cleanup, `DevToolsActivePort` ephemeral port discovery |
| **P1** | `crates/genio-domain/src/config.rs:71,82` | `start_with_windows` | Add `start_on_login`, migrate/alias `start_with_windows` cleanly |
| **P1** | `crates/genio-providers/src/adapters.rs:216` & `crates/genio-ui/src/provider_editor.rs:77` | UI/error copy references "Credential Manager" | Use platform-neutral "Secure Key Storage" / localized equivalent |
| **P1** | `.github/workflows/ci.yml` | Windows-only PowerShell + Inno Setup CI | Keep untouched for Windows regression; add separate Linux CI & release workflows |
| **P1** | `crates/genio-app/src/main.rs:1` | `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` | Keep (no-op on Linux); add `[[bin]] name = "genio"` in `crates/genio-app/Cargo.toml` for Linux packaging |

---

## 6. Known Runtime, UI & Popup Technical Debt (Pre-Remake Behavior)

1. **Blocking shutdown on UI thread (`crates/genio-ui/src/lib.rs:124-127, 427-429`):**
   `GenioEguiApp::ui()` calls `self.rt.block_on(async move { c.shutdown().await; })` directly inside the egui frame callback both on immediate close and on modal confirm. Must be replaced with an async non-blocking shutdown state machine.
2. **Timer-based UI repaint loops (`crates/genio-ui/src/lib.rs:138-142, 442`):**
   Unconditional `request_repaint_after(90 ms)` during active jobs, `220 ms` whenever capture is listening, and `120 ms` while a toast is visible. Must shift to event-driven repaint notifications + bounded cadence.
3. **CDP port bind race & child cleanup (`crates/genio-browser/src/lib.rs:384-418, 456-470`):**
   Binds `127.0.0.1:0`, drops the `TcpListener`, then passes `--remote-debugging-port={p}` to Chromium (TOCTOU race). On stop, calls `child.kill().await` on the single spawned PID rather than terminating a dedicated Unix process group.
4. **Popup visual & DOM churn (`crates/genio-browser/src/popup.js`):**
   - Uses `backdrop-filter: blur(20px) saturate(145%)`, perpetual `ready-glow`/`solving-glow` box shadows, and `g-pulse` animation.
   - `setState(next)` calls `render()`, which clears `subEl.textContent = ""`, `navEl.textContent = ""`, and `bodyEl.textContent = ""` and rebuilds every card and event listener on every streaming progress update.
   - Registers global `window` `mousemove`/`mouseup` listeners without cleanup or Pointer Capture.
5. **Monolithic UI file & laptop viewport sizing:**
   - `crates/genio-ui/src/pages.rs` is 2,345 lines.
   - Main window defaults to `1280×800` with minimum `1024×650` (clips on 1366×768 with panels or 1024×600 netbooks/compact displays).
6. **Tokio worker threads (`crates/genio-app/src/main.rs:27`):**
   Hardcoded `.worker_threads(4)`; plan specifies benchmarking 2 vs 4 on ThinkPad X250-class dual-core hardware.

---

## 7. Build, CI & Measurement Baseline Status

| Item | Current Status | Notes |
|---|---|---|
| Existing Windows CI (`.github/workflows/ci.yml`) | Present, unmodified | Runs `security-hygiene`, `cargo clippy -- -D warnings`, `cargo test --workspace --all-targets`, `cargo build --release -p genio-app`, Inno Setup + portable ZIP on `windows-latest`. Not executed locally (Linux host). |
| `Cargo.lock` | **Missing** | Must be generated once Rust toolchain is installed locally. |
| Baseline Linux compile check | **Blocked on local toolchain** | Host (Linux Mint 27) currently lacks `rustup`/`rustc`/`cargo`, `git`, `node`, `xvfb`, and native Linux `-dev` headers (`libdbus-1-dev`, `libssl-dev`, `libxcb*-dev`, `libxkbcommon-dev`, `libx11-dev`, `libwayland-dev`, `libegl1-mesa-dev`, `libgl1-mesa-dev`, `libasound2-dev`, `libgtk-3-dev`). Expected compile errors before Phase 1: unconditional `windows-sys` in `genio-application` and Windows-only `keyring` backend feature. |
| Release binary size & `cargo tree` | **Pending toolchain** | To be appended immediately after toolchain setup + Phase 1 first build. |
| X250 RSS / CPU / startup / soak baseline | **Pending Linux build** | To be measured on target hardware in Phase 8 (`docs/benchmarks/linux-mint-x250.md`). |

---

## 8. Data & Configuration Rollback Plan

To guarantee zero silent data loss across all phases:

1. **Source rollback:** Initialize a clean Git repository on `main`, commit the restored untouched baseline, and tag `baseline-windows-v0.1.0` before beginning Phase 1. Every phase executes on a dedicated branch or sequential atomic commits so any phase can revert cleanly with `git revert` / `git reset`.
2. **Config rollback:**
   - Every config schema migration (`v5 → v6` for `start_on_login`, etc.) copies the pre-migration `config.toml` to `config.toml.bak-v<old_version>` before writing the upgraded file atomically (`*.tmp` → `rename`).
   - Users can restore prior config by copying `config.toml.bak-v<old_version>` back to `config.toml`.
   - Windows-to-Linux config migration is explicit opt-in with dry-run preview and strips all secrets; never auto-scans or overwrites existing Linux configs.
3. **Database rollback:**
   - Pre-migration backup uses SQLite's online backup API (or safe closed copy) to `genio.db.bak-v<old_version>` before running any schema DDL.
   - Corrupt database files are preserved as `genio.db.corrupt-<timestamp>`, never silently deleted.
4. **Package uninstall safety:**
   - `.deb` install, upgrade, and uninstall (`apt remove` / `apt purge`) never touch `~/.config/genio`, `~/.local/share/genio`, `~/.local/state/genio`, or `~/.cache/genio`.
5. **Secrets rollback:**
   - Credentials remain exclusively in OS-native vaults (Windows Credential Manager on Windows, Secret Service / GNOME Keyring on Linux). No plaintext fallback file is ever created.
