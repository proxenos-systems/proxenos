#!/usr/bin/env bash
# lp0141b.sh ROOT BUILD STEP — BUILD ∈ {preB,B}; the bundle is ROOT/BUILD/bundle.
# Steps: start | fresh (B only) | pair | after (B only) | stop.
set -euo pipefail
R="$1"; B="$2"; STEP="$3"
D="$R/$B"; BUN="$D/bundle"; ST="$D/state"; RUN="$D/run"; H="$D/home"; T="$D/t"
M="$H/.proxenos/recipes/lp-pi/harness"; F="$H/.proxenos/recipes/lp-pi-fresh"
cli()   { "$BUN/proxenos-test-client" --state-dir "$ST" "$@"; }
rid()   { jq -r .id "$T/register-$1.json"; }
note()  { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" >> "$T/steps.log"; }
modes() { if [ "$(uname)" = Darwin ]; then stat -f '%Sp %Lp %Su %N' "$@"; else stat -c '%A %a %U %n' "$@"; fi; }
case "$STEP" in
start)
  mkdir -m 700 "$ST" "$RUN" "$H" "$T"; mkdir "$D/ws-A" "$D/ws-B" "$D/ws-C"
  bus=""; [ "$(uname)" = Linux ] && bus="DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-unix:path=/run/user/$(id -u)/bus}"
  ( nohup env HOME="$H" XDG_RUNTIME_DIR="$RUN" TMPDIR="$RUN" $bus \
      sh -c 'echo $$ >"$1/proxd.pid"; exec "$2/proxd" --state-dir "$3" --backend memory --log-level info' \
      sh "$D" "$BUN" "$ST" >"$D/proxd.log" 2>&1 </dev/null & )
  i=0; until [ -s "$ST/socket-path" ]; do i=$((i+1)); [ $i -gt 180 ] && { echo "no socket-path in 180 s"; exit 3; }; sleep 1; done
  s="$(cat "$ST/socket-path")"
  case "$s" in "$RUN"/*) ;; *) echo "SOCKET NOT ISOLATED: $s"; kill -TERM "$(cat "$D/proxd.pid")"; exit 3;; esac
  note "proxd pid $(cat "$D/proxd.pid") socket $s"
  "$BUN/proxd" --version > "$T/proxd-version.txt"; shasum -a 256 "$BUN/proxd" "$BUN/proxenos-test-client" > "$T/sha256.txt" 2>/dev/null || sha256sum "$BUN/proxd" "$BUN/proxenos-test-client" > "$T/sha256.txt"
  cli recipe register --name lp-pi       --harness pi --tier container > "$T/register-lp-pi.json"
  cli recipe register --name lp-pi-fresh --harness pi --tier container > "$T/register-lp-pi-fresh.json"
  ;;
fresh)   # B only, BEFORE pair, so proxd creates all three levels
  [ ! -e "$H/.proxenos/recipes" ] || { echo "collection exists already"; exit 3; }
  note "fresh-1: omitted --harness"
  cli recipe launch "$(rid lp-pi-fresh)" --workspace "$D/ws-C" \
    --exec 'id; date -u +persist-%FT%TZ > /harness/persist.txt; ls -la /harness' > "$T/fresh-1.json"
  modes "$H/.proxenos/recipes" "$F" "$F/harness" > "$T/fresh-modes.txt"
  note "fresh-2: relaunch after fresh-1's destroy"
  cli recipe launch "$(rid lp-pi-fresh)" --workspace "$D/ws-C" \
    --exec 'cat /harness/persist.txt; ls /harness/.npm-global/bin' > "$T/fresh-2.json"
  ;;
pair)
  if [ "$B" = preB ]; then
    note "preB-omitted (shows why the pair's input is explicit)"
    { cli recipe launch "$(rid lp-pi)" --workspace "$D/ws-B" --exec 'true' \
        >"$T/preB-omitted.json" 2>"$T/preB-omitted.err" && echo exit=0 || echo "exit=$?"; } > "$T/preB-omitted.exit"
  fi
  (umask 077; mkdir -p "$M")                        # T4-shaped: every level 0700
  modes "$H/.proxenos/recipes" "$H/.proxenos/recipes/lp-pi" "$M" > "$T/pair-modes.txt"
  note "pair-A: explicit --harness, holds until release-P"
  cli recipe launch "$(rid lp-pi)" --workspace "$D/ws-A" --harness "$M" --exec-wall-ms 900000 \
    --exec 'date -u +A-%FT%TZ > /harness/marker-P && cat /harness/marker-P' \
    --exec 'while [ ! -e /harness/release-P ]; do sleep 1; done; echo released' \
    >"$T/pair-A.json" 2>"$T/pair-A.err" &
  apid=$!
  i=0; until [ -s "$M/marker-P" ]; do i=$((i+1)); [ $i -gt 600 ] && { echo "A wrote no marker in 600 s"; break; }; sleep 1; done
  cli sandbox list > "$T/pair-list-A-up.json"
  note "pair-B: the SAME explicit input"
  { cli recipe launch "$(rid lp-pi)" --workspace "$D/ws-B" --harness "$M" \
      --exec 'cat /harness/marker-P; date -u +B-%FT%TZ > /harness/marker-P-B' \
      >"$T/pair-B.json" 2>"$T/pair-B.err" && echo exit=0 || echo "exit=$?"; } > "$T/pair-B.exit"
  if [ "$B" = B ]; then
    note "pair-B-omitted: the default path while A holds"
    { cli recipe launch "$(rid lp-pi)" --workspace "$D/ws-B" --exec 'true' \
        >"$T/pair-B-omitted.json" 2>"$T/pair-B-omitted.err" && echo exit=0 || echo "exit=$?"; } > "$T/pair-B-omitted.exit"
  fi
  cli sandbox list > "$T/pair-list-after-B.json"
  : > "$M/release-P"; note "release-P touched"
  { wait "$apid" && echo exit=0 || echo "exit=$?"; } > "$T/pair-A.exit"
  ;;
after)   # B only: holder destroyed → the omitted path adopts the same folder
  cli recipe launch "$(rid lp-pi)" --workspace "$D/ws-B" \
    --exec 'cat /harness/marker-P /harness/marker-P-B 2>&1; ls -la /harness' > "$T/after.json"
  ;;
stop)
  cli sandbox list > "$T/final-list.json"
  [ "$(jq length "$T/final-list.json")" = 0 ] || { echo "ACTIVE SANDBOX LEFT — see CLEANUP"; exit 4; }
  cli query-audit --limit 10000 > "$T/audit.json"
  grep -E 'harness folder' "$D/proxd.log" > "$T/proxd-harness-lines.txt" || true
  p="$(cat "$D/proxd.pid")"; kill -TERM "$p"
  i=0; while kill -0 "$p" 2>/dev/null; do i=$((i+1)); [ $i -gt 30 ] && { echo "pid $p alive after 30 s"; exit 5; }; sleep 1; done
  note "proxd $p stopped"
  ;;
esac
