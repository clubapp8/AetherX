#!/usr/bin/env bash
# Usage: ./test.sh <path-to-aether> <operator-name>   (needs curl)
BIN=$1; NAME=${2:-unknown}; TIMEOUT=${TIMEOUT:-90}; PORT=${PORT:-18190}
[ -x "$BIN" ] || { echo "usage: $0 <path-to-aether> <operator-name>"; exit 1; }
BIN=$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")
DIR=$(cd "$(dirname "$0")" && pwd)
RUN="$DIR/run"; OUT="$DIR/results/$NAME-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$RUN" "$OUT"; cd "$RUN" || exit 1   # one folder = one WARP identity
PID=
trap '[ -n "$PID" ] && kill "$PID" 2>/dev/null; exit 130' INT TERM
echo "method,result,seconds" > "$OUT/summary.csv"
while IFS='|' read -r m args; do
  # shellcheck disable=SC2086
  "$BIN" $args --bind 127.0.0.1:$PORT --ip v4 --scan balanced --no-quick-reconnect \
    </dev/null >"$OUT/$m.log" 2>&1 &
  PID=$!; start=$(date +%s); res=FAIL
  while [ $(($(date +%s)-start)) -lt "$TIMEOUT" ] && kill -0 "$PID" 2>/dev/null; do
    if curl -s -m 8 --socks5-hostname 127.0.0.1:$PORT https://www.cloudflare.com/cdn-cgi/trace 2>/dev/null \
        | grep -Eq 'warp=(on|plus)'; then res=OK; break; fi
    sleep 2
  done
  sec=$(($(date +%s)-start))
  kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; PID=
  echo "$m,$res,$sec" | tee -a "$OUT/summary.csv"
done <<'LIST'
auto|--masque --auto
h3|--masque
h2|--masque --h2
h2-nosni|--masque --h2 --masque-sni none
h2-frag|--masque --h2 --fragment
h2-frag-tls|--masque --h2 --fragment --fragment-mode tls
ech|--masque --ech auto
wg|--wg
gool|--gool
LIST
echo "Results: $OUT"
