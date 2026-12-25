# Third-Party Notices & SBOM Summary

Minato IOE is built with Rust and open-source crates. Development-only LeanREA documentation is excluded from the application binary and Linux/Windows packages, and its MIT notice is included below for attribution.

## Vendored Upstream Attribution (Development Toolkit)
- **LeanREA** (`https://github.com/aicodeking/leanrea`) — MIT License, Copyright (c) 2026 AICodeKing.

## Core Runtime Dependencies (Rust Crates)
- `eframe` / `egui` (Glow/OpenGL backend, X11 + Wayland + AccessKit) — MIT OR Apache-2.0
- `tokio` / `tokio-util` — MIT
- `reqwest` (with `rustls`) — MIT OR Apache-2.0
- `rusqlite` (with bundled SQLite + online backup API, Public Domain) — MIT
- `serde` / `serde_json` / `toml` — MIT OR Apache-2.0
- `keyring` (`sync-secret-service` + `crypto-rust` on Linux; `windows-native` on Windows) — MIT OR Apache-2.0
- `tokio-tungstenite` — MIT
- `tracing` / `tracing-subscriber` / `tracing-appender` — MIT
- `zeroize` — MIT OR Apache-2.0
- `rfd` (XDG Desktop Portal on Linux; native dialogs on Windows) — MIT
- `chrono` / `uuid` / `sha2` / `hex` / `url` / `thiserror` / `async-trait` / `rand` — MIT OR Apache-2.0
- `libc` (Unix target only) — MIT OR Apache-2.0
- `windows-sys` (Windows target only) — MIT OR Apache-2.0
