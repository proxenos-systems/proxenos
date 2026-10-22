#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# harness-image runner, AVF (mac-dev; macOS bash 3.2 + BSD tools host-side). Sourced; RUN must be set; D selects the daemon.
set -uo pipefail
S="$HOME/hi/avf"; : "${RUN:?}"; D=${D:-1}
SPLICE="$HOME/workspace/proxenos/.claude/worktrees/rr-harness-image-splice"
STATE="$HOME/hi/s$D"           # short: SUN_LEN (104 on macOS)
DHOME="$HOME/hi/h"             # the scratch daemons' HOME: collection $DHOME/.proxenos/recipes, never ~/.proxenos
CTL="$RUN/ctl.$D"
mkdir -p "$RUN/j" "$RUN/img-archive" "$DHOME"
TCB="$S/bin/proxenos-test-client"; PROXD="$S/bin/proxd"
TC() { local sp; sp=$(cat "$STATE/socket-path" 2>/dev/null)
  case "$sp" in "$STATE"/*) ;; *) echo "REFUSE: socket '$sp' is not under $STATE" >&2; return 99;; esac
  "$TCB" --socket "$sp" "$@"; }
PI=0.80.2
CC=$(cat "$RUN/cc.pin" 2>/dev/null || echo unset)
nowns() { python3 -c 'import time;print(time.time_ns())'; }
ctl() { printf '%s\n' "$@" > "$CTL.tmp" && mv "$CTL.tmp" "$CTL"; echo "CTL d=$D $*" | tee -a "$RUN/hh.log"; }
proxd_pid() { pgrep -f "^$PROXD --state-dir $STATE " | head -1; }
daemon_start() {
  # Never reuse a daemon: it may read another run's ctl (macOS has no /proc to check).
  if [ -n "$(proxd_pid)" ]; then daemon_stop; fi
  mkdir -p "$STATE"; [ -e "$CTL" ] || ctl mode=off
  ( cd "$RUN" && env -i HOME="$DHOME" USER="$USER" LANG=en_US.UTF-8 PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    TMPDIR="$STATE/" PROXENOS_SPLICE_IMAGE_CTL="$CTL" \
    nohup "$PROXD" --state-dir "$STATE" --log-level info --backend memory >>"$RUN/proxd.$D.log" 2>&1 < /dev/null & )
  for _ in $(seq 1 180); do [ -s "$STATE/socket-path" ] && TC open-session >/dev/null 2>&1 && break; sleep 1; done
  echo "$(proxd_pid)" > "$RUN/proxd.$D.pid"
  echo "daemon $D pid $(cat "$RUN/proxd.$D.pid") up: $(TC open-session >/dev/null 2>&1 && echo yes || echo NO)" | tee -a "$RUN/hh.log"
}
daemon_stop() {
  local p; p=$(proxd_pid); [ -n "$p" ] || { echo "daemon $D not running"; return 0; }; kill -TERM "$p"
  for _ in $(seq 1 30); do kill -0 "$p" 2>/dev/null || break; sleep 1; done
  kill -0 "$p" 2>/dev/null && echo "proxd $p still alive after 30 s" || echo "proxd $D $p stopped"
}
my_vms() { pgrep -f "com.apple.Virtualization.VirtualMachine" | wc -l | tr -d ' '; }
pi_id() { TC recipe list | jq -r '.[] | select(.name=="pi") | .id' | head -1; }
img_path() { local d="$DHOME/.proxenos/recipes/$(pi_id)"; mkdir -p "$d"; chmod 700 "$DHOME/.proxenos" "$DHOME/.proxenos/recipes" "$d"; echo "$d/harness_image"; }
vfs_dir() { find "$DHOME/.proxenos/recipes" -mindepth 2 -maxdepth 2 -type d -name harness 2>/dev/null | head -1; }
img_alloc() { local f=$1; [ -e "$f" ] && echo $(( $(stat -f %b "$f") * 512 )) || echo absent; }
img_retire() { local f; f=$(img_path); [ -e "$f" ] && mv "$f" "$RUN/img-archive/$1.img" && echo "IMGRETIRE label=$1 alloc=$(img_alloc "$RUN/img-archive/$1.img")" | tee -a "$RUN/hh.log"; return 0; }
vfs_retire() { local f; f=$(vfs_dir); [ -n "$f" ] && mv "$f" "$RUN/img-archive/$1.vfs" && echo "VFSRETIRE label=$1" | tee -a "$RUN/hh.log"; return 0; }
imgsz() { local f; f=$(img_path); echo "IMGSZ label=$1 alloc=$(img_alloc "$f") apparent=$(stat -f %z "$f" 2>/dev/null)" | tee -a "$RUN/hh.log"; }
lockprobe() { python3 -c 'import fcntl,os,sys
fd=os.open(sys.argv[1],os.O_RDONLY)
try: fcntl.flock(fd,fcntl.LOCK_EX|fcntl.LOCK_NB); print("free")
except OSError: print("held")' "$1" 2>/dev/null || echo absent; }
arm_cfg() { local a=$1; shift; case $a in
  img) ctl mode=on "image=$(img_path)" attach=path lazy=1 lock=off "$@";;   # VZ holds its own exclusive lock; ours makes VZ refuse the attach (measured)
  *) ctl mode=off;; esac; }
arm_fs() { case $1 in img*) echo ext4;; vfs) echo virtiofs;; esac; }
TAIL='echo "$(cat "$HOME/.hh-u" 2>/dev/null)" > "$HOME/w8_tail.txt"; hh w=w6_tail_written'
mkstep() {
  local arm=$1 root=$2 fs=$3 rep=$4; shift 4
  sed -e "s|__ARM__|$arm|; s|__ROOT__|$root|; s|__FS__|$fs|; s|__REP__|$rep|; s|__CC__|$CC|; s|__PI__|$PI|" "$S/stages/prelude.sh"
  local f; for f in "$@"; do
    case "$f" in
      manifest:*) sed "s|__MW__|${f#manifest:}|g" "$S/stages/manifest.sh";;
      w4.sh) awk -v js="$S/stages/w4.js" '/^__W4JS__$/{while((getline l < js)>0) print l; next} {print}' "$S/stages/w4.sh";;
      *) cat "$S/stages/$f";;
    esac
  done
}
extract() {
  jq -r '.steps[]?.stdout_base64 // empty' "$2" | while read -r b; do printf '%s' "$b" | base64 -d; echo; done \
    | grep '^HH' | sed "s|^|$1 |" | tee -a "$RUN/hh.log"
  jq -r --arg l "$1" '"STEPRC label=\($l) " + ([.steps[]? | "\(.exit_code)/\(.termination_reason)"] | join(",")) + " destroyed=\(.destroyed) ok=\(.all_steps_ok)"' "$2" | tee -a "$RUN/hh.log"
}
vlaunch() {
  local label=$1 ws=$2 wall=$3; shift 3
  # AVF binds every role: a launch without a workspace gets an empty scratch one.
  [ -n "$ws" ] || { ws="$RUN/ws/$label"; mkdir -p "$ws"; }
  local args=(recipe launch "$(pi_id)" --exec-wall-ms "$wall" --workspace "$ws")
  local s; for s in "$@"; do args+=(--exec "$s"); done
  local t0 t1 rc; t0=$(nowns)
  TC "${args[@]}" > "$RUN/j/$label.json" 2> "$RUN/j/$label.err"; rc=$?; t1=$(nowns)
  echo "LAUNCH label=$label d=$D rc=$rc host_ms=$(( (t1 - t0) / 1000000 )) setup_ms=$(jq -r '.launch.setup_report.wall_time_elapsed_ms // "na"' "$RUN/j/$label.json" 2>/dev/null) setup_rc=$(jq -r '.launch.setup_report.exit_code // "na"' "$RUN/j/$label.json" 2>/dev/null) load=$(sysctl -n vm.loadavg | tr -d '{}' | xargs) vms=$(my_vms) err=$(head -c 300 "$RUN/j/$label.err" | tr '\n' ' ')" | tee -a "$RUN/hh.log"
  extract "$label" "$RUN/j/$label.json"
}
