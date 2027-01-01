#!/bin/sh
# Smoke test for per-connection rates on Linux. Run as root:
#   sudo sh scripts/ebpf-smoke.sh [path/to/whotop]
# Serves a file over loopback, downloads it throttled, samples whotop once in
# text mode, and checks the curl row shows live bytes. Self-contained: no
# internet needed.
set -u
BIN=${1:-target/release/whotop}
PORT=${PORT:-18080}
[ "$(id -u)" -eq 0 ] || { echo "run as root (sudo), the eBPF attach needs CAP_BPF and CAP_NET_ADMIN"; exit 2; }
[ -x "$BIN" ] || { echo "no binary at $BIN (cargo build --release first)"; exit 2; }
DIR=$(mktemp -d)
dd if=/dev/zero of="$DIR/blob" bs=1M count=300 status=none
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$DIR" >/dev/null 2>&1 &
SRV=$!
sleep 1
curl -sS -o /dev/null --limit-rate 4M "http://127.0.0.1:$PORT/blob" &
CURL=$!
sleep 1
echo "== sockets before sampling (ss)"
ss -tnp 2>/dev/null | grep -E "curl|python" | head -4
OUT=$("$BIN" --once --interval 2)
kill "$CURL" "$SRV" 2>/dev/null
rm -rf "$DIR"
echo "== whotop --once"
echo "$OUT" | head -1
echo "$OUT" | grep -E "^(process|curl|python)" | head -6
echo "$OUT" | tail -1
if ! echo "$OUT" | grep -E "^curl " | grep -qE " [0-9][0-9.]*[kMGTB]/s"; then
  echo "== raw map (--bpf-dump, 2 s of fresh loopback traffic)"
  python3 -m http.server "$PORT" --bind 127.0.0.1 --directory /tmp >/dev/null 2>&1 & SRV2=$!
  dd if=/dev/zero of=/tmp/blob2 bs=1M count=50 status=none; sleep 1
  curl -sS -o /dev/null --limit-rate 4M "http://127.0.0.1:$PORT/blob2" & CURL2=$!
  "$BIN" --bpf-dump
  kill "$CURL2" "$SRV2" 2>/dev/null; rm -f /tmp/blob2
fi
ROW=$(echo "$OUT" | grep -E "^curl " | head -1)
[ -n "$ROW" ] || { echo "FAIL: no curl row"; exit 1; }
echo "$ROW" | grep -qE " [0-9][0-9.]*[kMGTB]/s" || { echo "FAIL: curl row has no live rate"; exit 1; }
echo "PASS: curl row has live bytes"
