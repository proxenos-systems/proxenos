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

echo "# relay-sample pid=$PID iface=$IFACE interval=${INTERVAL}s" >"$OUT"
while kill -0 "$PID" 2>/dev/null; do
    TS="$(date +%s)"
    read -r CPU RSS < <(ps -o %cpu=,rss= -p "$PID")
    RX="$(cat "/sys/class/net/$IFACE/statistics/rx_bytes")"
    TX="$(cat "/sys/class/net/$IFACE/statistics/tx_bytes")"
    echo "$TS,$CPU,$RSS,$RX,$TX" >>"$OUT"
    sleep "$INTERVAL"
done
