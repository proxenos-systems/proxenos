#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# nativevm-hh runner (odin, own scratch only). Sourced by phase scripts; RUN must be set.
set -uo pipefail
S="$HOME/fleet/nativevm-hh"; : "${RUN:?}"; STATE="$RUN/state"; mkdir -p "$RUN/j" "$RUN/native"
TCB="$S/target/release/proxenos-test-client"
TC() { local sp; sp=$(cat "$STATE/socket-path" 2>/dev/null)
  case "$sp" in "$STATE"/*) ;; *) echo "REFUSE: socket '$sp' is not under $STATE" >&2; return 99;; esac
  "$TCB" --socket "$sp" "$@"; }
PI=0.80.2
CC=$(cat "$RUN/cc.pin" 2>/dev/null || echo unset)
NODEBIN=$(cat "$RUN/node.bin" 2>/dev/null || echo /nonexistent)

daemon_start() {
  if [ -s "$RUN/proxd.pid" ] && kill -0 "$(cat "$RUN/proxd.pid")" 2>/dev/null; then echo "daemon $(cat "$RUN/proxd.pid") already up"; return 0; fi
  mkdir -p "$STATE"
  ( cd "$RUN" && env -i HOME="$HOME" USER="$USER" LANG=C.UTF-8 PATH=/usr/local/bin:/usr/bin:/bin \
    DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$(id -u)/bus" \
    TMPDIR="$STATE" XDG_RUNTIME_DIR="$STATE" PROXENOS_SKIP_BACKEND_DOCTOR=1 \
    PROXENOS_FIRECRACKER_BINARY="$HOME/fc-spike/bin/firecracker" \
    setsid nohup "$S/target/release/proxd" --state-dir "$STATE" --log-level info --backend memory \
    >>"$RUN/proxd.log" 2>&1 < /dev/null & echo $! > "$RUN/proxd.pid" )
  for _ in $(seq 1 120); do [ -s "$STATE/socket-path" ] && TC open-session >/dev/null 2>&1 && break; sleep 1; done
  echo "daemon pid $(cat "$RUN/proxd.pid") up: $(TC open-session >/dev/null 2>&1 && echo yes || echo NO)"
}
daemon_stop() {
  local p; p=$(cat "$RUN/proxd.pid"); kill -TERM "$p" 2>/dev/null
  for _ in $(seq 1 30); do kill -0 "$p" 2>/dev/null || break; sleep 1; done
  kill -0 "$p" 2>/dev/null && echo "proxd $p still alive after 30 s" || echo "proxd $p stopped"
}
my_vmms() { pgrep -f -a "firecracker.*${STATE}" || true; }
pi_id() { TC recipe list | jq -r '.[] | select(.name=="pi") | .id' | head -1; }

# mkstep ARM ROOT FS REP STAGE... -> the shell text for one --exec step
mkstep() {
  local arm=$1 root=$2 fs=$3 rep=$4; shift 4
  sed -e "s|__ARM__|$arm|; s|__ROOT__|$root|; s|__FS__|$fs|; s|__REP__|$rep|; s|__CC__|$CC|; s|__PI__|$PI|" "$S/stages/prelude.sh"
  local f; for f in "$@"; do
    case "$f" in manifest:*) sed "s|__MW__|${f#manifest:}|g" "$S/stages/manifest.sh";; *) cat "$S/stages/$f";; esac
  done
}
extract() { # label json -> HH lines into hh.log
  jq -r '.steps[]?.stdout_base64 // empty' "$2" | while read -r b; do printf '%s' "$b" | base64 -d; echo; done \
    | grep '^HH' | sed "s|^|$1 |" | tee -a "$RUN/hh.log"
  jq -r --arg l "$1" '"STEPRC label=\($l) " + ([.steps[]? | "\(.exit_code)/\(.termination_reason)"] | join(",")) + " destroyed=\(.destroyed) ok=\(.all_steps_ok)"' "$2" | tee -a "$RUN/hh.log"
}
# vlaunch LABEL WORKSPACE("" = tmpfs) WALL_MS STEPTEXT...
vlaunch() {
  local label=$1 ws=$2 wall=$3; shift 3
  local args=(recipe launch "$(pi_id)" --exec-wall-ms "$wall"); [ -n "$ws" ] && args+=(--workspace "$ws")
  local s; for s in "$@"; do args+=(--exec "$s"); done
  local t0 t1 rc; t0=$(date +%s%N)
  TC "${args[@]}" > "$RUN/j/$label.json" 2> "$RUN/j/$label.err"; rc=$?; t1=$(date +%s%N)
  echo "LAUNCH label=$label rc=$rc host_ms=$(( (t1 - t0) / 1000000 )) setup_ms=$(jq -r '.launch.setup_report.wall_time_elapsed_ms // "na"' "$RUN/j/$label.json" 2>/dev/null) load=$(cut -d' ' -f1-3 /proc/loadavg)" | tee -a "$RUN/hh.log"
  extract "$label" "$RUN/j/$label.json"
}
# nrun LABEL ROOT STEPTEXT...  (host-native control, 2 CPUs, the guest's node)
nrun() {
  local label=$1 root=$2; shift 2; mkdir -p "$root"
  local s i=0; for s in "$@"; do
    i=$((i+1))
    env -i USER="$USER" LANG=C.UTF-8 PATH="$NODEBIN:/usr/local/bin:/usr/bin:/bin" taskset -c 0,1 bash -c "$s" > "$RUN/native/$label.$i.out" 2>&1
    echo "STEPRC label=$label step=$i rc=$?" | tee -a "$RUN/hh.log"
    grep '^HH' "$RUN/native/$label.$i.out" | sed "s|^|$label |" | tee -a "$RUN/hh.log"
  done
}

# host_cold F: flush and drop F's pages from the host page cache (no root needed) before a launch B.
host_cold() { python3 -I -c '
import os,sys
os.sync(); n=0
for d,_,fs in os.walk(sys.argv[1]):
  for f in fs:
    p=os.path.join(d,f)
    try:
      fd=os.open(p,os.O_RDONLY|os.O_NOFOLLOW); os.posix_fadvise(fd,0,0,os.POSIX_FADV_DONTNEED); os.close(fd); n+=1
    except OSError: pass
print("HOSTCOLD files=%d" % n)' "$1" | tee -a "$RUN/hh.log"; }
# host manifest of F/home (same fields as the in-guest one) -> digest line
host_manifest() { ( cd "$1/home" && find . -printf '%P|%y|%m|%s|%l|%T@\n' | grep -v '^w3\|^w8\|^w3s\|^$' | LC_ALL=C sort ) > "$RUN/host.manifest.$2"
  echo "HOSTMANIFEST label=$2 entries=$(wc -l < "$RUN/host.manifest.$2") meta=$(sha256sum "$RUN/host.manifest.$2" | cut -c1-16) content=$( cd "$1/home" && find . -type f ! -name 'w3*' ! -name 'w8*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16) cred_mode=$(stat -c %a "$1/home/.claude/.credentials.json" 2>/dev/null) link=$(readlink "$1/home/.pi/cred-link" 2>/dev/null)" | tee -a "$RUN/hh.log"; }

# detach PHASE_SCRIPT: run it under fleet-lock, fully detached; the log is $RUN/<phase>.log
