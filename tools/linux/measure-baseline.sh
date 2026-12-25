#!/usr/bin/env bash
set -euo pipefail

# Minato IOE — Real-Device Linux Mint Performance Measurement Script
# Reports app-only RSS/CPU separately from Chromium-family browser process trees.

BIN="${1:-minato-ioe}"
DURATION_SECS="${2:-60}"

echo "=== Host Environment ==="
cat /etc/os-release | grep -E '^(PRETTY_NAME|VERSION_ID|UBUNTU_CODENAME)=' || true
uname -a
echo "Desktop: ${XDG_CURRENT_DESKTOP:-unknown} | Session: ${XDG_SESSION_TYPE:-unknown}"
lscpu | grep -E 'Model name|CPU\(s\):' || true
free -h
glxinfo -B 2>/dev/null | grep -E 'OpenGL renderer|OpenGL version|Device:' || true

echo ""
echo "=== Binary Audit ==="
BIN_PATH="$(command -v "$BIN" || echo "$BIN")"
stat -c '%s bytes  %n' "$BIN_PATH"
ldd "$BIN_PATH"

echo ""
echo "=== Process Sampling (${DURATION_SECS}s) ==="
echo "Launch Minato IOE in another terminal or let this script attach to a running PID."
PID="$(pgrep -xo minato-ioe || true)"
if [[ -z "$PID" ]]; then
  echo "No running 'minato-ioe' process found. Start 'minato-ioe' first, then re-run this script."
  exit 1
fi

echo "Attached to Minato IOE PID=$PID"
grep -E 'Name|VmRSS|VmHWM|Threads' "/proc/$PID/status"
echo "--- Sampling every 5 seconds ---"
SAMPLES=$(( DURATION_SECS / 5 ))
for ((i = 1; i <= SAMPLES; i++)); do
  if [[ ! -d "/proc/$PID" ]]; then
    echo "Minato IOE exited early."
    break
  fi
  APP_LINE="$(ps -p "$PID" -o %cpu,%mem,rss,etime --no-headers)"
  BROWSER_RSS_KB="$(ps -eo comm,rss --no-headers | awk '$1 ~ /^(chrome|chromium|msedge|brave)/ { sum += $2 } END { print sum + 0 }')"
  printf '[%02d/%02d] Minato IOE: %s | Browser-tree RSS: %d KB\n' "$i" "$SAMPLES" "$APP_LINE" "$BROWSER_RSS_KB"
  sleep 5
done

echo ""
echo "=== Final Peak Memory ==="
grep -E 'VmRSS|VmHWM' "/proc/$PID/status" || true
pstree -ap "$PID" 2>/dev/null || true
