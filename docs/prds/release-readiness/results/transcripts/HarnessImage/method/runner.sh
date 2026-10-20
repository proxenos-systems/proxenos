#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# harness-image runner (odin, own scratch only). Sourced by phase scripts; RUN must be set; D selects the daemon (1|2).
set -uo pipefail
S="$HOME/fleet/harness-image"; : "${RUN:?}"; D=${D:-1}
STATE="$HOME/hi/s$D"           # short: SUN_LEN
DHOME="$HOME/hi/h"             # the scratch daemons' HOME = one shared collection ($DHOME/.proxenos/recipes)
CTL="$RUN/ctl.$D"
mkdir -p "$RUN/j" "$RUN/native" "$RUN/img-archive" "$DHOME"
TCB="$S/target/release/proxenos-test-client"
TC() { local sp; sp=$(cat "$STATE/socket-path" 2>/dev/null)
  case "$sp" in "$STATE"/*) ;; *) echo "REFUSE: socket '$sp' is not under $STATE" >&2; return 99;; esac
  "$TCB" --socket "$sp" "$@"; }
PI=0.80.2
CC=$(cat "$RUN/cc.pin" 2>/dev/null || echo unset)
NODEBIN=$(cat "$RUN/node.bin" 2>/dev/null || echo /nonexistent)

# ctl KEY=VAL...: the splice control file for daemon D (read at every create).
ctl() { printf '%s\n' "$@" > "$CTL.tmp" && mv "$CTL.tmp" "$CTL"; echo "CTL d=$D $*" | tee -a "$RUN/hh.log"; }
proxd_pid() { pgrep -f "^$S/target/release/proxd --state-dir $STATE " | head -1; }
daemon_start() {
  if [ -n "$(proxd_pid)" ]; then
    # A daemon left by another run reads THAT run's ctl: restart it rather than sample on the wrong control.
    if tr '\0' '\n' < "/proc/$(proxd_pid)/environ" | grep -qx "PROXENOS_SPLICE_IMAGE_CTL=$CTL"; then echo "daemon $D $(proxd_pid) already up"; return 0; fi
    echo "daemon $D $(proxd_pid) reads another run's ctl: restarting" | tee -a "$RUN/hh.log"; daemon_stop
  fi
  mkdir -p "$STATE"; [ -e "$CTL" ] || ctl mode=off
  ( cd "$RUN" && env -i HOME="$DHOME" USER="$USER" LANG=C.UTF-8 PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin \
    DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$(id -u)/bus" \
    TMPDIR="$STATE" XDG_RUNTIME_DIR="$STATE" PROXENOS_SKIP_BACKEND_DOCTOR=1 \
    PROXENOS_FIRECRACKER_BINARY="$HOME/fc-spike/bin/firecracker" PROXENOS_SPLICE_IMAGE_CTL="$CTL" \
    setsid nohup "$S/target/release/proxd" --state-dir "$STATE" --log-level info --backend memory \
    >>"$RUN/proxd.$D.log" 2>&1 < /dev/null & )
  for _ in $(seq 1 120); do [ -s "$STATE/socket-path" ] && TC open-session >/dev/null 2>&1 && break; sleep 1; done
  echo "$(proxd_pid)" > "$RUN/proxd.$D.pid"
  echo "daemon $D pid $(cat "$RUN/proxd.$D.pid") up: $(TC open-session >/dev/null 2>&1 && echo yes || echo NO)" | tee -a "$RUN/hh.log"
}
daemon_stop() {
  local p; p=$(proxd_pid); [ -n "$p" ] || { echo "daemon $D not running"; return 0; }; kill -TERM "$p"
  for _ in $(seq 1 30); do kill -0 "$p" 2>/dev/null || break; sleep 1; done
  kill -0 "$p" 2>/dev/null && echo "proxd $p still alive after 30 s" || echo "proxd $D $p stopped"
}
my_vmms() { pgrep -f -a "firecracker.*${STATE}/" || true; }
pi_id() { TC recipe list | jq -r '.[] | select(.name=="pi") | .id' | head -1; }
img_path() { local d="$DHOME/.proxenos/recipes/$(pi_id)"; mkdir -p -m 700 "$d"; echo "$d/harness_image"; }
img_alloc() { local f=$1; [ -e "$f" ] && echo $(( $(stat -c %b "$f") * $(stat -c %B "$f") )) || echo absent; }
# img_retire LABEL: purge = move the image aside (the design's manual delete; the bench keeps it as evidence).
img_retire() { local f; f=$(img_path); [ -e "$f" ] && mv "$f" "$RUN/img-archive/$1.img" && echo "IMGRETIRE label=$1 alloc=$(img_alloc "$RUN/img-archive/$1.img")" | tee -a "$RUN/hh.log"; return 0; }
imgsz() { local f; f=$(img_path); echo "IMGSZ label=$1 alloc=$(img_alloc "$f") apparent=$(stat -c %s "$f" 2>/dev/null) attrs=$(lsattr -d "$f" 2>/dev/null | cut -d' ' -f1)" | tee -a "$RUN/hh.log"; }

# mkstep ARM ROOT FS REP STAGE... -> the shell text for one --exec step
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
extract() { # label json -> HH lines into hh.log
  jq -r '.steps[]?.stdout_base64 // empty' "$2" | while read -r b; do printf '%s' "$b" | base64 -d; echo; done \
    | grep '^HH' | sed "s|^|$1 |" | tee -a "$RUN/hh.log"
  jq -r --arg l "$1" '"STEPRC label=\($l) " + ([.steps[]? | "\(.exit_code)/\(.termination_reason)"] | join(",")) + " destroyed=\(.destroyed) ok=\(.all_steps_ok)"' "$2" | tee -a "$RUN/hh.log"
}
# vlaunch LABEL WORKSPACE("" = none) WALL_MS STEPTEXT...
vlaunch() {
  local label=$1 ws=$2 wall=$3; shift 3
  local args=(recipe launch "$(pi_id)" --exec-wall-ms "$wall"); [ -n "$ws" ] && args+=(--workspace "$ws")
  local s; for s in "$@"; do args+=(--exec "$s"); done
  local t0 t1 rc; t0=$(date +%s%N)
  TC "${args[@]}" > "$RUN/j/$label.json" 2> "$RUN/j/$label.err"; rc=$?; t1=$(date +%s%N)
  echo "LAUNCH label=$label d=$D rc=$rc host_ms=$(( (t1 - t0) / 1000000 )) setup_ms=$(jq -r '.launch.setup_report.wall_time_elapsed_ms // "na"' "$RUN/j/$label.json" 2>/dev/null) setup_rc=$(jq -r '.launch.setup_report.exit_code // "na"' "$RUN/j/$label.json" 2>/dev/null) load=$(cut -d' ' -f1-3 /proc/loadavg) err=$(head -c 300 "$RUN/j/$label.err" | tr '\n' ' ')" | tee -a "$RUN/hh.log"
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

# host_cold_img: flush and drop the image's pages from odin's page cache (no root needed) before a launch.
host_cold_img() { local f; f=$(img_path); [ -e "$f" ] || return 0; python3 -I -c '
import os,sys
fd=os.open(sys.argv[1],os.O_RDONLY|os.O_NOFOLLOW); os.fsync(fd); os.posix_fadvise(fd,0,0,os.POSIX_FADV_DONTNEED); os.close(fd)
print("HOSTCOLD image=1")' "$f" | tee -a "$RUN/hh.log"; }
# arm_cfg ARM [extra ctl keys]: the splice control for an arm.
arm_cfg() { local a=$1; shift; case $a in
  imgu) ctl mode=on "image=$(img_path)" cache=Unsafe attach=fd nocow=1 lazy=1 "$@";;
  imgw) ctl mode=on "image=$(img_path)" cache=Writeback attach=fd nocow=1 lazy=1 "$@";;
  *) ctl mode=off;; esac; }
arm_fs() { case $1 in img*) echo ext4;; tmpfs) echo tmpfs;; share) echo 9p;; esac; }
TAIL='echo "$(cat "$HOME/.hh-u" 2>/dev/null)" > "$HOME/w8_tail.txt"; hh w=w6_tail_written'
