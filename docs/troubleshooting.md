# Troubleshooting Guide (Minato IOE — Linux Mint & Windows)

## 1. "Secure Key Storage is unavailable" (`SecretsUnavailable`)
- **Cause:** On Linux Mint (Xfce or Cinnamon), the desktop Secret Service daemon (`gnome-keyring-daemon` or KWallet) is locked, not running, or not installed. Minato IOE intentionally **never** falls back to plaintext files for API keys.
- **Fix:**
  1. Ensure `gnome-keyring` is installed: `sudo apt install gnome-keyring libpam-gnome-keyring`
  2. Unlock your login keyring (or log out and back in if using auto-login without unlocking the default keyring).
  3. Click **Retry Secret Service** in Minato IOE Overview, AI Providers, or Diagnostics.

## 2. Browser Capture cannot detect a browser (`NO_BROWSER_FOUND`)
- **Cause:** No supported browser executable was found on `PATH` or standard install locations. Minato IOE supports **Firefox / Firefox ESR / LibreWolf / Floorp / Zen / Waterfox** (via W3C WebDriver BiDi) and **Chrome / Chromium / Edge / Brave / Vivaldi / Opera** (via CDP).
- **Fix:**
  - Install Firefox (`sudo apt install firefox`, preinstalled on Linux Mint) or Chromium/Chrome, then click **Rescan** in Capture; OR
  - Click **Browse...** (or type the full executable path) in Capture → Custom browser path; OR
  - Use **Import JSON** (file picker, drag-and-drop, or paste JSON) — works completely without any browser.

## 3. Native File Picker unavailable on Linux Mint
- **Cause:** `rfd` uses XDG Desktop Portal by default on Linux.
- **Fix:** Ensure `xdg-desktop-portal` and `xdg-desktop-portal-gtk` are installed (`sudo apt install xdg-desktop-portal xdg-desktop-portal-gtk`). As an immediate fallback, paste JSON directly into Capture or drag-and-drop a `.json` file onto the Minato IOE window.

## 4. Browser Startup Timeout (`CDP_PORT_TIMEOUT` / `BIDI_PORT_TIMEOUT`)
- **Cause:** The dedicated browser profile (`~/.local/share/minato-ioe/browser-profile` for Chromium or `~/.local/share/minato-ioe/browser-profile-firefox` for Firefox) failed to expose its loopback remote debugging port within the timeout, or a Snap/Flatpak sandbox restricted profile access.
- **Fix:** Prefer a native `.deb` Firefox or Chromium/Chrome installation over sandboxed packages, verify Firefox is version `>= 129` (WebDriver BiDi support), close stuck Minato IOE browser windows via **Stop Capture**, or use **Import JSON**.

## 5. OpenGL / Software Rendering on Older Intel GPUs (ThinkPad X250 / HD 5500)
- **Cause:** Minato IOE uses the lightweight `egui_glow` OpenGL backend by default.
- **Fix:** Ensure Mesa drivers are installed (`libgl1-mesa-dri`, `libegl-mesa0`). To test software rendering explicitly:
  ```bash
  LIBGL_ALWAYS_SOFTWARE=1 minato-ioe
  ```
- To benchmark Tokio worker count on dual-core CPUs:
  ```bash
  GENIO_TOKIO_WORKERS=2 minato-ioe
  ```

## 6. Database Backup & Corruption Recovery
- Minato IOE runs `PRAGMA quick_check(1)` at startup. Corrupted database files are renamed to `minato-ioe.db.corrupt-<timestamp>` inside `~/.local/share/minato-ioe/` (never silently deleted).
- You can create an on-demand consistent SQLite snapshot anytime from **Diagnostics → Backup Database**.

## 7. Exporting Diagnostics Safely
- Open **Diagnostics**, click **Preview & Export** or **Copy Diagnostics**. All API keys, Bearer tokens, cookies, and personal account fields are redacted before display or export.
