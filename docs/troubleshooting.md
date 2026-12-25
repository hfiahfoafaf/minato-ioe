# Troubleshooting Guide (Minato IOE — Linux Mint & Windows)

## 1. "Secure Key Storage is unavailable" (`SecretsUnavailable`)
- **Cause:** On Linux Mint (Xfce or Cinnamon), the desktop Secret Service daemon (`gnome-keyring-daemon` or KWallet) is locked, not running, or not installed. Minato IOE intentionally **never** falls back to plaintext files for API keys.
- **Fix:**
  1. Ensure `gnome-keyring` is installed: `sudo apt install gnome-keyring libpam-gnome-keyring`
  2. Unlock your login keyring (or log out and back in if using auto-login without unlocking the default keyring).
  3. Click **Retry Secret Service** in Minato IOE Overview, AI Providers, or Diagnostics.

## 2. Browser Capture cannot detect a browser (`NO_BROWSER_FOUND`)
- **Cause:** Minato IOE requires a Chromium-family browser supporting Chrome DevTools Protocol (`google-chrome`, `chromium`, `chromium-browser`, `microsoft-edge`, or `brave-browser`). Firefox is intentionally not listed.
- **Fix:**
  - Install Chromium or Chrome (`sudo apt install chromium` or official `.deb`), then click **Rescan** in Capture; OR
  - Enter the full executable path in Capture / Settings → Custom executable; OR
  - Use **Import JSON** (file picker, drag-and-drop, or paste JSON) — works completely without any browser.

## 3. Native File Picker unavailable on Linux Mint
- **Cause:** `rfd` uses XDG Desktop Portal by default on Linux.
- **Fix:** Ensure `xdg-desktop-portal` and `xdg-desktop-portal-gtk` are installed (`sudo apt install xdg-desktop-portal xdg-desktop-portal-gtk`). As an immediate fallback, paste JSON directly into Capture or drag-and-drop a `.json` file onto the Minato IOE window.

## 4. CDP Startup Timeout (`CDP_PORT_TIMEOUT` / `CDP_CONNECT_TIMEOUT`)
- **Cause:** The dedicated browser profile (`~/.local/share/minato-ioe/browser-profile`) failed to write `DevToolsActivePort` within the timeout, or a Snap/Flatpak sandbox restricted access to `--user-data-dir`.
- **Fix:** Prefer a native `.deb` Chromium/Chrome installation over sandboxed browser packages, close stuck browser sessions via **Stop Capture**, or use **Import JSON**.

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
