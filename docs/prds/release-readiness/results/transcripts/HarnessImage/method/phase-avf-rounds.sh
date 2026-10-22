#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# AVF rounds: per arm A (W1-W6, un-synced end), B (persisted), C (relaunch: W3s-skip only); arm order alternated. Fresh image / folder per round.
export RUN="$HOME/hi/avf/runs/r1"; mkdir -p "$RUN"; echo 2.1.303 > "$RUN/cc.pin"
source "$HOME/hi/avf/runner-avf.sh"
daemon_start
W=900000
arm_round() { # arm r
  local arm=$1 r=$2 root=/harness fs; fs=$(arm_fs $arm)
  case $arm in img) img_retire "$arm-r$r-pre";; vfs) vfs_retire "$arm-r$r-pre";; esac
  arm_cfg $arm
  local s1 s2 s3 s4 s5 b1 b2 b3 b4 b5 c1
  s1=$(mkstep $arm $root $fs $r w1.sh w2.sh); s2=$(mkstep $arm $root $fs $r w3.sh); s3=$(mkstep $arm $root $fs $r w4.sh)
  s4=$(mkstep $arm $root $fs $r w5.sh); s5="$(mkstep $arm $root $fs $r w6a.sh manifest:w6_manA)
$TAIL"
  b1=$(mkstep $arm $root $fs $r w6b.sh manifest:w6_manB)
  b2=$(mkstep $arm $root $fs $r w3.sh); b3=$(mkstep $arm $root $fs $r w3s.sh)
  b4=$(mkstep $arm $root $fs $r w4.sh); b5=$(mkstep $arm $root $fs $r w3p.sh)
  c1=$(mkstep $arm $root $fs $r w3sskip.sh)
  vlaunch "A-$arm-r$r" "" $W "$s1" "$s2" "$s3" "$s4" "$s5"
  [ $arm = img ] && imgsz "A-$arm-r$r"
  vlaunch "B-$arm-r$r" "" $W "$b1" "$b2" "$b3" "$b4" "$b5"
  [ $arm = img ] && imgsz "B-$arm-r$r"
  vlaunch "C-$arm-r$r" "" $W "$c1"
  [ $arm = img ] && imgsz "C-$arm-r$r"
  echo "VMS_LEFT $(my_vms) live_proxd=$(pgrep -f 'proxd' | grep -v "$(proxd_pid)" | wc -l | tr -d ' ')" | tee -a "$RUN/hh.log"
}
orders=("img vfs" "vfs img" "img vfs" "vfs img" "img vfs" "vfs img")
for r in ${ROUNDS:-1 2 3 4 5 6}; do
  echo "ROUND $r order=${orders[$((r-1))]} $(date +%FT%T)" | tee -a "$RUN/hh.log"
  for arm in ${orders[$((r-1))]}; do arm_round $arm $r; done
done
echo "ROUNDS_DONE $(date +%FT%T)" | tee -a "$RUN/hh.log"
