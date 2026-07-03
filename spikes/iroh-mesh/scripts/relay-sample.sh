#!/bin/bash
# relay-sample.sh — H3c on-box resource sampler (byzantion/1.1, M1.1 Stage B).
#
#   relay-sample.sh <out.csv> [interface] [interval_s]
#
# Samples the relay-server process CPU%/RSS plus the interface byte counters
# once per interval until killed, as CSV:
#
#   epoch_s,cpu_pct,rss_kb,rx_bytes,tx_bytes
#
# Run on the relay box for the duration of an `m11-load` run, then feed the
# CSV to `proxd-mesh-probe m11-load --relay-sample <out.csv>` (rsync it back)
# so the H3c record composes client-side throughput with relay-side cost.
set -euo pipefail

OUT="${1:?usage: relay-sample.sh <out.csv> [interface] [interval_s]}"
IFACE="${2:-$(ip route show default | awk '{print $5; exit}')}"
INTERVAL="${3:-1}"

PID="$(pgrep -x relay-server | head -1)"
if [ -z "$PID" ]; then
    echo "relay-server is not running" >&2
    exit 1
fi

# CPU% is computed as a per-interval DELTA from /proc/<pid>/stat (utime+stime
# ticks), NOT `ps -o %cpu` — ps reports the lifetime average, which reads ~0%
# for a long-idle standing relay no matter the load during the sample window.
HZ="$(getconf CLK_TCK)"
cpu_ticks() { awk '{print $14 + $15}' "/proc/$PID/stat"; }

echo "# relay-sample pid=$PID iface=$IFACE interval=${INTERVAL}s" >"$OUT"
PREV_TICKS="$(cpu_ticks)"
while kill -0 "$PID" 2>/dev/null; do
    sleep "$INTERVAL"
    TICKS="$(cpu_ticks 2>/dev/null)" || break
    TS="$(date +%s)"
    CPU="$(awk -v d="$((TICKS - PREV_TICKS))" -v hz="$HZ" -v i="$INTERVAL" \
        'BEGIN { printf "%.1f", d * 100 / (hz * i) }')"
    PREV_TICKS="$TICKS"
    RSS="$(ps -o rss= -p "$PID" | tr -d ' ')"
    RX="$(cat "/sys/class/net/$IFACE/statistics/rx_bytes")"
    TX="$(cat "/sys/class/net/$IFACE/statistics/tx_bytes")"
    echo "$TS,$CPU,$RSS,$RX,$TX" >>"$OUT"
done
