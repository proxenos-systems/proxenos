#!/bin/bash
# gortyn/8.5 L3: mac-dev serves its agent for L3 ONLY (operator ruling 2026-10-22, C1 + (i)).
#   macdev-serve.sh on    add `serve_agent = true` under [mesh], kickstart, show the serve lines
#   macdev-serve.sh off   remove that one line again, kickstart, show the ready line
# OPERATOR-run (`!`). The config is copied aside first; only the one line changes.
set -euo pipefail
L=/Users/dustin/workspace/proxenos/.claude/worktrees/gortyn-8.5/.claude/l3-live
C=~/.proxenos/selfhost/state/config.toml; LOG=~/.proxenos/selfhost/logs/proxd.out.log; SVC=gui/$(id -u)/systems.proxenos.dogfood
mode=${1:?usage: macdev-serve.sh on|off}; ts=$(date -u +%Y%m%dT%H%M%SZ)
cp -p "$C" "$L/macdev-config.toml.before-$mode-$ts"
case "$mode" in
  on)  grep -q '^serve_agent' "$C" && { echo "ABORT: serve_agent already present"; exit 3; }
       python3 - "$C" <<'PY'
import sys; p=sys.argv[1]; s=open(p).read(); a="[mesh]\n"
assert s.count(a)==1, "[mesh] not found exactly once"
open(p,"w").write(s.replace(a, a+"# gortyn/8.5 L3 only (operator ruling 2026-10-22): removed after L3.\nserve_agent = true\n"))
PY
  ;;
  off) grep -q '^serve_agent = true$' "$C" || { echo "ABORT: no serve_agent line"; exit 3; }
       python3 - "$C" <<'PY'
import sys; p=sys.argv[1]; s=open(p).read()
b="# gortyn/8.5 L3 only (operator ruling 2026-10-22): removed after L3.\nserve_agent = true\n"
assert s.count(b)==1, "the L3 lines not found exactly once"
open(p,"w").write(s.replace(b, ""))
PY
  ;;
  *) echo "usage: macdev-serve.sh on|off" >&2; exit 2 ;;
esac
diff "$L/macdev-config.toml.before-$mode-$ts" "$C" || true
lines=$(wc -l < "$LOG"); t=$(date -u +%FT%TZ)
launchctl kickstart -k "$SVC"; echo "kickstarted $t"
for i in $(seq 1 60); do sleep 1; tail -n +$((lines+1)) "$LOG" | sed 's/\x1b\[[0-9;]*m//g' | grep -q 'proxd: ready' && break; done
tail -n +$((lines+1)) "$LOG" | sed 's/\x1b\[[0-9;]*m//g' | grep -E 'proxd: ready|serve_agent|WARN|ERROR' | head -12
echo "## $mode done $(date -u +%FT%TZ)" | tee -a "$L/macdev-serve.log"
