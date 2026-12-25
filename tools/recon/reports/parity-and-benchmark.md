# GenIO Parity & Benchmark Report

Recorded from Phase 0 LeanREA inventory and Windows x64 CI release build (`Run #47940222359`).

## 1. Legacy vs. Remake Size Comparison (Observed)

| Metric | Legacy GenIO Bundle | GenIO Rust Remake (v0.1.0) |
|---|---|---|
| Architecture | 6 PyInstaller 3.13 EXEs + Python + Node + Playwright + Chromium | 1 native Rust executable (`GenIO.exe`) |
| File count in package | ~686 files | 4 files in portable ZIP (`GenIO.exe` + 3 docs) |
| Uncompressed footprint | ~789 MB (legacy `d:\GenIO` workspace) | **17 MB** (`GenIO.exe`, release `opt-level="s"`, thin LTO) |
| Portable archive size | ~340 MB (reported legacy RAR) | **7.70 MB** (`GenIO-Portable-x64.zip`) |
| Secret storage | Plaintext `api.inp` | Windows Credential Manager (`SecretStore`) |
| IPC / pipeline | 1s file mtime polling (`data.out` / `answer.out`) | Event-driven Tokio channels + SQLite Storage Actor |

## 2. Behavior Parity Matrix

| Legacy Behavior (`seen`) | Parity Verification |
|---|---|
| Receive `getinfo` JSON (`data.game.question`) | Verified in `genio-parser` against sanitized golden fixtures (`valid_variable_exam.json`, `single_question.json`, `variable_choices.json`, `future_variant.json`) |
| Strip/prevent account & token leakage | Verified by `payload_hash_ignores_account_token_and_user_fields` and `fifty_job_stability_and_security_canary_scan` |
| Gemini `generateContent` + `x-goog-api-key` | Verified in `genio-providers` mock HTTP tests + OpenAI-compatible + Custom REST + SSE streaming |
| Unbounded single-text output | Replaced by schema-validated `ParsedAnswerSet` + `NeedsReview` safety gates in `genio-ai` |
| Desktop UI window | Replaced by `eframe`/`egui` native UI with 8 views, async commands, and graceful shutdown |

## 3. Caveats
- Cold/warm interactive GUI startup and RSS memory metrics on physical Windows 10/11 hardware should be measured on the target desktop using `GenIO.exe` from the CI release artifacts (GitHub Actions runners are headless CI VMs).
