# Tool Inventory (Development Machine)

Recorded during Phase 0 on 2026-12-08 (Windows x64).

| Tool | Status | Path / Notes |
|---|---|---|
| `git` | Available | `C:\Program Files\Git\cmd\git.exe` |
| `gh` | Available | `C:\Program Files\GitHub CLI\gh.exe` (authenticated) |
| `rg` (ripgrep) | Available | `C:\Users\Minato\AppData\Local\Microsoft\WinGet\Links\rg.exe` |
| `python` | Available | Python 3.12 (`C:\Users\Minato\AppData\Local\Programs\Python\Python312\python.exe`) |
| `node` / `npx` | Available | `D:\Program Files\nodejs\node.exe` |
| `rustc` / `cargo` | Missing locally | **Build and test run on GitHub Actions (`windows-latest`)** |
| `dumpbin` | Missing locally | Fallback: Python PE/PyInstaller CArchive reader |
| `llvm-readobj` | Missing locally | Fallback: Python PE/PyInstaller CArchive reader |
| `file` / `strings` | Missing locally | Fallback: PowerShell `Format-Hex` + `rg -uu` |
| `sqlite3` | Missing locally | Bundled in Rust via `rusqlite` (`features = ["bundled"]`) |
