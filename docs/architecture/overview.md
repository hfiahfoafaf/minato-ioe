# Minato IOE Architecture Overview

Minato IOE separates **cross-platform runtime** (`crates/*`) from **packaging** (`packaging/*`) and **development tooling** (`tools/*`). Internal Rust crate names remain `genio-*`; the packaged desktop binary and Debian package are named `minato-ioe`.

## Crate Dependency Graph

```text
genio-app          -> genio-ui, genio-application, genio-domain, genio-secrets, genio-telemetry
genio-ui           -> genio-application, genio-domain, genio-providers, genio-storage, genio-telemetry
genio-application  -> genio-domain, genio-platform, genio-parser, genio-providers, genio-secrets, genio-storage, genio-ai, genio-browser, genio-telemetry
genio-ai           -> genio-domain, genio-providers, genio-secrets, genio-storage, genio-telemetry
genio-providers    -> genio-domain, genio-secrets, genio-telemetry
genio-browser      -> genio-domain, genio-platform, genio-telemetry
genio-platform     -> genio-secrets (plus target-gated libc on Unix, windows-sys on Windows)
genio-parser       -> genio-domain
genio-storage      -> genio-domain (rusqlite bundled + online backup)
genio-secrets      -> (target-gated keyring: sync-secret-service+crypto-rust on Linux, windows-native on Windows; zeroize)
genio-telemetry    -> (tracing)
genio-domain       -> (pure OS-agnostic types: serde, uuid, chrono, thiserror)
```

## Runtime Data Flow
1. **Platform & Secrets**: `genio-platform` resolves XDG paths on Linux (or `%LOCALAPPDATA%\GenIO` on Windows), acquires a kernel advisory `flock` / Windows mutex single-instance lock, manages XDG autostart, and supplies the OS-native `SecretStore` (Linux Secret Service / Windows Credential Manager) executed off the UI thread.
2. **Capture / Import**: `genio-browser` (`ChromiumCdpBrowserAdapter`) launches an isolated Chromium-family process group with `--remote-debugging-port=0` on `127.0.0.1` + dedicated profile, or `Import JSON` works fully offline.
3. **Parse & Redact**: `genio-parser` enforces size limits, validates exam envelopes, sanitizes HTML/URLs, redacts PII/tokens, and computes deterministic `payload_hash`.
4. **Storage**: `genio-storage` runs a dedicated single-writer WAL SQLite actor with online backups (`rusqlite::backup::Backup`), paginated history queries, and startup `Interrupted` recovery.
5. **AI Execution**: `genio-ai` batches by character budget, dispatches via `genio-providers` (`ProviderRouter`), parses structured JSON/streams, and validates every `question_id` and choice.
6. **UI & Popup**: `genio-ui` renders with `eframe`/`egui` (`glow` backend), event-driven repaints, and a non-blocking async shutdown state machine; `popup.js` renders a keyed Shadow DOM overlay without blur/glow churn.
