# GenIO Windows Overlay for LeanREA

This overlay adapts [SKILL.md](./SKILL.md) for Windows 10/11 x64 reverse engineering and contract verification of legacy GenIO artifacts. It is **development-only** and must never be bundled into the GenIO desktop application or runtime.

## 1. Safety & Read-Only Rules
1. Never modify or execute untrusted legacy `.exe` binaries on the primary dev machine (`--execute-target` is forbidden).
2. Always copy target files to `%TEMP%\re\<session>` before inspection.
3. Never read, print, log, or commit `api.inp`, raw `token`, `cookie`, `AccountId`, `AccountName`, `FullName`, or credentials.
4. Every claim in `tools/recon/reports/recon-report.md` must carry `seen`, `inferred`, or `unknown` with source and locator.

## 2. Windows Target Router

| Target | Cheapest Inventory (Run First) | Deep Analysis (Only If Needed) |
|---|---|---|
| Any file | `Get-Item`, `Get-FileHash -Algorithm SHA256`, `Format-Hex -Count 16` | Magic bytes verification (`4D 5A` PE, `7B` JSON, `53 51 4C 69` SQLite) |
| Windows PE (`*.exe`, `*.dll`) | `dumpbin /headers /imports` or `llvm-readobj --file-headers --coff-imports` | `rg -uu -a` bounded string slices; PyInstaller check |
| PyInstaller EXE | Check tail for `MEI\x0c\x0b\x0a\x0b\x0e` cookie, TOC, `pyver` | Extract `s` / `m` / `M` entries to `%TEMP%\re\...`; inspect `marshal` + `dis` |
| Python `.pyc` / marshalled code | Inspect `co_names`, `co_consts`, nested `CodeType` | Targeted `dis.dis` per function (never dump unbounded output) |
| JSON payload | Size check, top-level keys, depth-bounded redacted schema | `tools/recon/scripts/windows/sanitize_fixture.py` -> golden fixture |
| SQLite DB | Copy DB + `-wal`; open read-only (`mode=ro`) | `.schema`, `LIMIT 20` |
| Web / CDP | Discover Edge/Chrome binary version; loopback `127.0.0.1` only | Observe `Network.responseReceived` on allowlisted domain only |

## 3. Contract-to-Rust Parity Flow
1. Record observation in `tools/recon/reports/recon-report.md` (`seen` / `inferred` / `unknown`).
2. Extract minimal I/O contract into `tools/recon/schemas/`.
3. Generate sanitized JSON fixtures in `tests/fixtures/sanitized/` (zero real tokens/PII).
4. Write Rust unit/integration/parity tests against sanitized fixtures.
5. Implement minimal Rust module until tests pass.
