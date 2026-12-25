Minato IOE — Portable Linux x86_64 Archive
==========================================

Quick Start
-----------
1. Extract this archive to a user-owned folder (for example ~/Applications/minato-ioe).
2. Run:
     ./minato-ioe

Runtime Requirements (Linux Mint 22.3 / Linux Mint 27 / Ubuntu 24.04+)
----------------------------------------------------------------------
- OpenGL 3.0+ (Mesa / Intel HD Graphics 5500+ or software llvmpipe fallback)
- Desktop Secret Service daemon (gnome-keyring or kwallet) for secure API key storage
- XDG Desktop Portal (xdg-desktop-portal-gtk) for native file picker dialogs
- Optional for browser capture: Chromium, Google Chrome, Microsoft Edge, or Brave
  (Import JSON works completely offline without any browser installed)

User Data Locations (XDG Base Directory Specification)
------------------------------------------------------
- Config:  ~/.config/minato-ioe/config.toml
- Data/DB: ~/.local/share/minato-ioe/minato-ioe.db
- Profile: ~/.local/share/minato-ioe/browser-profile/
- Logs:    ~/.local/state/minato-ioe/logs/
- Cache:   ~/.cache/minato-ioe/

For native desktop menu integration and automatic dependency resolution,
prefer installing the `.deb` package:
  sudo apt install ./minato-ioe_*_amd64.deb
