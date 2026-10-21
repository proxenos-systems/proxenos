#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# harness-image runner, HCS (mjolnir; git-bash host-side, Windows python -I for JSON — no jq). Sourced; RUN
# (a C:/... path) must be set; D selects the daemon. Runs UNELEVATED (limited.ps1); every path is under
# C:/Users/Public/proxenos-hi; the scratch pipes are proxenos-hi-<D> (never the live seat's \\.\pipe\proxenos).
set -uo pipefail
export MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'
HI=C:/Users/Public/proxenos-hi; : "${RUN:?}"; D=${D:-1}
BIN=${BIN:-$HI/bin/f2177919}
H=$HI/state/h; COLL=$H/AppData/Local/proxenos-recipes
S=$HI/runs/m; CTL=$RUN/ctl.$D
# msys mkdir cannot stat C:\Users\Public under the restricted token (its ACL grants INTERACTIVE; an
# ssh-derived token is NETWORK), so directories are made by Windows python.
mkd() { python -I -c 'import os,sys
for d in sys.argv[1:]: os.makedirs(d, exist_ok=True)' "$@"; }
mkd "$RUN/j" "$RUN/ws" "$HI/img-archive"
TC() { "$BIN/proxenos-test-client.exe" --pipe "\\\\.\\pipe\\proxenos-hi-$D" "$@"; }
PY() { python -I "$@"; }
win() { cygpath -w "$1"; }
PI=0.80.2
CC=$(cat "$RUN/cc.pin" 2>/dev/null || echo unset)
nowns() { date +%s%N; }
ctl() { printf '%s\n' "$@" > "$CTL.tmp" && mv -f "$CTL.tmp" "$CTL"; echo "CTL d=$D $*" | tee -a "$RUN/hh.log"; }
PS() { powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(win "$HI/runs/daemon.ps1")" -D "$D" -Run "$(win "$RUN")" -Bin "$(win "$BIN")" -Action "$1"; }
daemon_start() { PS stop >/dev/null; [ -e "$CTL" ] || ctl mode=off; PS start | tr -d '\r' | tee -a "$RUN/hh.log"; }
daemon_stop() { PS stop | tr -d '\r' | tee -a "$RUN/hh.log"; }
vm_count() { powershell.exe -NoProfile -Command "(Get-Process vmwp -ErrorAction SilentlyContinue | Measure-Object).Count" | tr -d '\r'; }
rid() { TC recipe list > "$RUN/j/.recipes.json" 2>/dev/null; PY "$(win "$S/hhj.py")" id "$(win "$RUN/j/.recipes.json")" "$1"; }
pi_id() { rid pi; }
nat_id() { rid pi-native; }
img_dir() { local d="$COLL/$(pi_id)"; mkd "$d"; echo "$d"; }
# F-3: HCS refuses an extensionless VHDX (ERROR_FILE_CORRUPT); `.vhdx` is the RULED HCS name (operator, 2026-10-20).
img_path() { echo "$(img_dir)/harness_image.vhdx"; }
# The product keys the managed harness folder by recipe NAME (verifier D1); the image dir keeps the FC/AVF
# bench's recipe-id key (the splice takes the path from the ctl, so this is a bench choice).
nat_dir() { echo "$COLL/pi-native/harness"; }
fsize() { [ -e "$1" ] && stat -c %s "$1" || echo absent; }
img_retire() { local f; f=$(img_path); [ -e "$f" ] && mv "$f" "$HI/img-archive/$(basename "$RUN")-$1.vhdx" && echo "IMGRETIRE label=$1 size=$(fsize "$HI/img-archive/$(basename "$RUN")-$1.vhdx")" | tee -a "$RUN/hh.log"; return 0; }
nat_retire() { local f; f=$(nat_dir); [ -d "$f" ] && mv "$f" "$HI/img-archive/$(basename "$RUN")-$1.native" && echo "NATRETIRE label=$1" | tee -a "$RUN/hh.log"; return 0; }
imgsz() { local f; f=$(img_path); echo "IMGSZ label=$1 size=$(fsize "$f") attrs=$(powershell.exe -NoProfile -Command "(Get-Item '$(win "$f")').Attributes" 2>/dev/null | tr -d '\r')" | tee -a "$RUN/hh.log"; }
# arm_cfg ARM [extra ctl keys]: img = the splice (LUN 1 rw, the R/O-access lock handle vmwp admits, the per-VM ACE).
arm_cfg() { local a=$1; shift; case $a in
  img) ctl mode=on "image=$(win "$(img_path)")" dev=/dev/sdb lazy=1 lock=on lockopen=r ace=vm "$@";;
  *) ctl mode=off;; esac; }
arm_fs() { case $1 in img) echo ext4;; nvm) echo tmpfs;; native) echo 9p;; esac; }
arm_recipe() { case $1 in native) nat_id;; *) pi_id;; esac; }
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
extract() { PY "$(win "$S/hhj.py")" hh "$1" "$(win "$2")" | tr -d '\r' | tee -a "$RUN/hh.log"; }
# vlaunch LABEL RECIPE WORKSPACE("" = none) WALL_MS STEPTEXT...
vlaunch() {
  local label=$1 recipe=$2 ws=$3 wall=$4; shift 4
  local args=(recipe launch "$recipe" --exec-wall-ms "$wall"); [ -n "$ws" ] && args+=(--workspace "$(win "$ws")")
  local s; for s in "$@"; do args+=(--exec "$s"); done
  local t0 t1 rc; t0=$(nowns)
  TC "${args[@]}" > "$RUN/j/$label.json" 2> "$RUN/j/$label.err"; rc=$?; t1=$(nowns)
  local su; su=$(PY "$(win "$S/hhj.py")" launch "$(win "$RUN/j/$label.json")" | tr -d '\r')
  echo "LAUNCH label=$label d=$D rc=$rc host_ms=$(( (t1 - t0) / 1000000 )) setup_ms=${su% *} setup_rc=${su#* } vms=$(vm_count) err=$(head -c 300 "$RUN/j/$label.err" | tr '\r\n' '  ')" | tee -a "$RUN/hh.log"
  extract "$label" "$RUN/j/$label.json"
}
# alaunch ARM LABEL WALL STEPS...: the arm's recipe + workspace (Native requires one; the VM arms run without).
alaunch() { local arm=$1 label=$2 wall=$3; shift 3; local ws=""
  [ "$arm" = native ] && { ws="$RUN/ws/$label"; mkd "$ws"; }
  vlaunch "$label" "$(arm_recipe "$arm")" "$ws" "$wall" "$@"; }
# ensure_native: register the container-tier (HCS `Native`) pi copy once.
ensure_native() { [ -n "$(nat_id)" ] || TC recipe register --name pi-native --harness pi --tier container | tr -d '\r' | tee -a "$RUN/hh.log"; echo "NATIVE_RECIPE id=$(nat_id)" | tee -a "$RUN/hh.log"; }
