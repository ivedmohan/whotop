#!/bin/sh
# Smoke test for per-connection rates on Linux. Run as root:
#   sudo sh scripts/ebpf-smoke.sh [path/to/whotop]
# Starts a download, samples whotop once in text mode, and prints the curl row.
set -eu
BIN=${1:-target/release/whotop}
URL=${URL:-https://speed.cloudflare.com/__down?bytes=200000000}
[ "$(id -u)" -eq 0 ] || { echo "run as root (sudo), the eBPF attach needs CAP_BPF and CAP_NET_ADMIN"; exit 2; }
[ -x "$BIN" ] || { echo "no binary at $BIN (cargo build --release first)"; exit 2; }
# Throttled so the download outlives the sample even on a fast runner.
curl -sS -o /dev/null --limit-rate 2M "$URL" &
CURL=$!
sleep 1
OUT=$("$BIN" --once --interval 2)
kill "$CURL" 2>/dev/null || true
echo "$OUT" | head -8
echo "..."
echo "$OUT" | grep -E "^curl " || { echo "FAIL: no curl row with bytes"; echo "$OUT" | tail -3; exit 1; }
echo "$OUT" | tail -1
echo "$OUT" | grep -E "^curl " | grep -qv " -  *-  *-$" && echo "PASS: curl row has live bytes" || { echo "FAIL: curl row has no bytes"; exit 1; }
