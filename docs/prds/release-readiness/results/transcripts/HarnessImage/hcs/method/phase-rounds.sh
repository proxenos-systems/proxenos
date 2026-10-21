#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# HCS rounds: per arm A (W1-W6, un-synced end), B (persisted: W6 check, W3, W3s, W4, W3p), C (relaunch: W3s-skip);
# arm order rotated; a fresh image / native folder per round. Arms: img (NativeVm + the splice), nvm (NativeVm,
# tmpfs: today's), native (Native, vp9fs managed folder + a host workspace: today's).
export RUN=C:/Users/Public/proxenos-hi/runs/${RUNNAME:-r1}
source C:/Users/Public/proxenos-hi/runs/m/runner-hcs.sh
echo 2.1.303 > "$RUN/cc.pin"; CC=2.1.303
echo "ROUNDS start $(date -Is) whoami=$(whoami) admin=$(net session >/dev/null 2>&1 && echo yes || echo no) deadline=2026-10-20T11:30-07:00" | tee -a "$RUN/hh.log"
daemon_start; ensure_native
W=900000
arm_round() { # arm r
  local arm=$1 r=$2 root=/harness fs; fs=$(arm_fs $arm)
  case $arm in img) img_retire "$arm-r$r-pre";; native) nat_retire "$arm-r$r-pre";; esac
  arm_cfg $arm
  local s1 s2 s3 s4 s5 b1 b2 b3 b4 b5 c1
  s1=$(mkstep $arm $root $fs $r w1.sh w2.sh); s2=$(mkstep $arm $root $fs $r w3.sh); s3=$(mkstep $arm $root $fs $r w4.sh)
  s4=$(mkstep $arm $root $fs $r w5.sh); s5="$(mkstep $arm $root $fs $r w6a.sh manifest:w6_manA)
$TAIL"
  b1=$(mkstep $arm $root $fs $r w6b.sh manifest:w6_manB)
  if [ $arm = nvm ]; then b2=$(mkstep $arm $root $fs $r w3s.sh); b3=$(mkstep $arm $root $fs $r w3.sh)
  else b2=$(mkstep $arm $root $fs $r w3.sh); b3=$(mkstep $arm $root $fs $r w3s.sh); fi
  b4=$(mkstep $arm $root $fs $r w4.sh); b5=$(mkstep $arm $root $fs $r w3p.sh)
  c1=$(mkstep $arm $root $fs $r w3sskip.sh)
  alaunch $arm "A-$arm-r$r" $W "$s1" "$s2" "$s3" "$s4" "$s5"
  [ $arm = img ] && imgsz "A-$arm-r$r"
  alaunch $arm "B-$arm-r$r" $W "$b1" "$b2" "$b3" "$b4" "$b5"
  [ $arm = img ] && imgsz "B-$arm-r$r"
  alaunch $arm "C-$arm-r$r" $W "$c1"
  [ $arm = img ] && imgsz "C-$arm-r$r"
  echo "VMS_LEFT $(vm_count)" | tee -a "$RUN/hh.log"
}
orders=("img nvm native" "nvm native img" "native img nvm" "img native nvm" "nvm img native" "native nvm img")
# The kickoff's end is 12:00 PDT: no round starts after 11:00 (a round is well under an hour).
for r in ${ROUNDS:-1 2 3 4 5 6}; do
  if [ "$(date +%H%M)" -ge 1100 ] && [ "$(date +%H%M)" -lt 2300 ]; then echo "DEADLINE_STOP before round $r $(date -Is)" | tee -a "$RUN/hh.log"; break; fi
  echo "ROUND $r order=${orders[$((r-1))]} $(date -Is)" | tee -a "$RUN/hh.log"
  for arm in ${orders[$((r-1))]}; do arm_round $arm $r; done
done
daemon_stop
echo "ROUNDS_DONE $(date -Is)" | tee -a "$RUN/hh.log"
