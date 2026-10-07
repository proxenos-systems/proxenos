#!/bin/bash
# gortyn/6.5 producer-completion checkpoint (§4.1: P, D1, D2, F) — the completion procedure.
# Records the daemon instance, sends ONE graceful SIGTERM (sigterm.pl brackets it), retains that
# instance's "shutdown complete" and observed exit, waits (<= 120 s) for its replacement healthy on
# the pinned build, reopens the audit, then discovers the fence (harvest.mjs fence). A missing
# completion line, a forced kill, a crash or a quiet query is NOT the barrier; nothing here ever
# force-kills. Drops live fleet SSH streams through mac-dev for ~16 s.
#   checkpoint.sh <label> <earliest-covered-bookmark>
set -euo pipefail
. "$(dirname "$0")/rig.env"
label=$1 earliest=$2
C="$OPS/checkpoints/$label"
mkdir -p "$OPS/checkpoints"; mkdir "$C"
exec > >(tee -a "$C/checkpoint.log") 2>&1
hires() { perl -MTime::HiRes=time -e 'printf "%.6f\n", time'; }
dpid() { launchctl print "gui/$(id -u)/$LABEL" | awk '$1 == "pid" && $2 == "=" {print $3; exit}'; }
echo "# checkpoint $label start $(date -u +%FT%TZ) hires $(hires) earliest_bookmark=$earliest"
old=$(dpid); test -n "$old"
cur=$(readlink "$HOME/.proxenos/selfhost/bin/current")
echo "old instance pid=$old exe=$(ps -o comm= -p "$old") current=$cur"
case "$cur" in *"proxd-$PINNED_BUILD") ;; *) echo "ABORT: current is not the pinned build $PINNED_BUILD"; exit 2 ;; esac
off=$(stat -f %z "$PROXD_LOG")
echo "log offset $off"
set +e
perl "$RIG/sigterm.pl" "$old" "$PROXD_LOG" "$off" "$C/sigterm.json" "$C/polls.tsv"; src=$?
set -e
echo "sigterm.pl exit=$src (0 complete, 3 incomplete)"; jq -c '{send_ok, complete, U_complete_s, exit_poll_interval_s, complete_log_ts, drain_timeout_warn, replacement_before_complete}' "$C/sigterm.json"
if [ "$src" != 0 ]; then echo "INCOMPLETE: the old instance's shutdown was not observed complete — collection stops here, nothing force-killed"; exit 3; fi
echo "# waiting for the replacement (<= 120 s)"
t0=$(date +%s); new=""; healthy=""
while [ $(( $(date +%s) - t0 )) -le 120 ]; do
  p=$(dpid || true)
  if [ -n "$p" ] && [ "$p" != "$old" ]; then new=$p
    if [ "$(curl -s -m 2 "$HEALTHZ" || true)" = ok ]; then healthy=$(hires); break; fi
  fi
  sleep 0.5
done
echo "replacement pid=${new:-none} healthy_at=${healthy:-never} ($(date -u +%FT%TZ))"
if [ -z "$healthy" ]; then echo "INCOMPLETE: no healthy replacement within 120 s"; exit 4; fi
cur2=$(readlink "$HOME/.proxenos/selfhost/bin/current")
tail -c +"$((off + 1))" "$PROXD_LOG" | sed 's/\x1b\[[0-9;]*m//g' > "$C/log-slice.txt"
appr=$(grep -m1 'runtime approval: posture' "$C/log-slice.txt" || true)
img=$(grep -m1 -E 'macOS guest image (unpacked|up-to-date)' "$C/log-slice.txt" || true)
ready=$(grep -m1 'proxd: ready' "$C/log-slice.txt" || true)
echo "current=$cur2"; echo "startup: $appr" | cut -c1-400; echo "image: $img"
case "$cur2" in *"proxd-$PINNED_BUILD") ;; *) echo "FINDING: the replacement is not on the pinned build"; exit 5 ;; esac
case "$appr" in *"builds/$PINNED_BUILD/proxenos-approval"*) ;; *) echo "FINDING: the startup approval line does not name builds/$PINNED_BUILD"; exit 5 ;; esac
case "$img" in *"$PINNED_IMAGE"*|*"up-to-date"*) ;; *) echo "NOTE: the image line has not appeared yet or differs: $img" ;; esac
echo "ready: $ready" | cut -c1-200
n=$(bun "$RIG/harvest.mjs" newest); echo "audit reopened: newest sequence $n"
bun "$RIG/harvest.mjs" fence "$earliest" "$C/fence"
jq -n --arg label "$label" --argjson old "$old" --argjson new "$new" --arg healthy "$healthy" --argjson earliest "$earliest" \
  --slurpfile st "$C/sigterm.json" --slurpfile fe "$C/fence/fence.json" \
  '{label: $label, old_pid: $old, new_pid: $new, healthy_hires: ($healthy|tonumber), earliest_bookmark: $earliest, sigterm: $st[0] | del(.events), fence: $fe[0]}' > "$C/checkpoint.json"
echo "# checkpoint $label done $(date -u +%FT%TZ): fence $(jq .fence "$C/fence/fence.json")"
