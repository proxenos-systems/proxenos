#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Rounds: per arm A (W1-W6, un-synced end), B (persisted: W6 check, W3, W3s, W4, W3p), C (relaunch: W3s-skip only); arm order rotated.
export RUN="$HOME/fleet/harness-image/runs/r1"
source "$HOME/fleet/harness-image/runner.sh"
daemon_start
W=900000
arm_round() { # arm r
  local arm=$1 r=$2 root=/harness fs; fs=$(arm_fs $arm)
  case $arm in img*) img_retire "$arm-r$r-pre";; esac
  arm_cfg $arm
  local s1 s2 s3 s4 s5 b1 b2 b3 b4 b5 c1
  s1=$(mkstep $arm $root $fs $r w1.sh w2.sh); s2=$(mkstep $arm $root $fs $r w3.sh); s3=$(mkstep $arm $root $fs $r w4.sh)
  s4=$(mkstep $arm $root $fs $r w5.sh); s5="$(mkstep $arm $root $fs $r w6a.sh manifest:w6_manA)
$TAIL"
  b1=$(mkstep $arm $root $fs $r w6b.sh manifest:w6_manB)
  if [ $arm = tmpfs ]; then b2=$(mkstep $arm $root $fs $r w3s.sh); b3=$(mkstep $arm $root $fs $r w3.sh)
  else b2=$(mkstep $arm $root $fs $r w3.sh); b3=$(mkstep $arm $root $fs $r w3s.sh); fi
  b4=$(mkstep $arm $root $fs $r w4.sh); b5=$(mkstep $arm $root $fs $r w3p.sh)
  c1=$(mkstep $arm $root $fs $r w3sskip.sh)
  vlaunch "A-$arm-r$r" "" $W "$s1" "$s2" "$s3" "$s4" "$s5"
  case $arm in img*) imgsz "A-$arm-r$r"; host_cold_img;; esac
  vlaunch "B-$arm-r$r" "" $W "$b1" "$b2" "$b3" "$b4" "$b5"
  case $arm in img*) imgsz "B-$arm-r$r"; host_cold_img;; esac
  vlaunch "C-$arm-r$r" "" $W "$c1"
  case $arm in img*) imgsz "C-$arm-r$r";; esac
  echo "VMMS_LEFT $(my_vmms | wc -l)" | tee -a "$RUN/hh.log"
}
orders=("imgu imgw tmpfs" "imgw tmpfs imgu" "tmpfs imgu imgw" "imgu tmpfs imgw" "imgw imgu tmpfs" "tmpfs imgw imgu")
for r in ${ROUNDS:-1 2 3 4 5 6}; do
  echo "ROUND $r order=${orders[$((r-1))]} $(date -Is)" | tee -a "$RUN/hh.log"
  for arm in ${orders[$((r-1))]}; do arm_round $arm $r; done
done
echo "ROUNDS_DONE $(date -Is)" | tee -a "$RUN/hh.log"
