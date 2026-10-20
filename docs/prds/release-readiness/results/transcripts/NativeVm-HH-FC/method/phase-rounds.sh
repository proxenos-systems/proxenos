#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Rounds 1..5: W1-W6 per arm, arm order rotated per round.
export RUN="$HOME/fleet/nativevm-hh/runs/r1"
source "$HOME/fleet/nativevm-hh/runner.sh"
daemon_start
W=900000
A_STEPS="w1.sh w2.sh w3.sh w4.sh"
arm_round() { # arm r
  local arm=$1 r=$2 F ws root fs
  case $arm in share) F="$RUN/f/share-r$r"; mkdir -p "$F"; ws="$F"; root=/workspace; fs=9p;;
               tmpfs) ws=""; root=/workspace; fs=tmpfs;;
               native) mkdir -p "$RUN/native/r$r"; F=$(readlink -f "$RUN/native/r$r"); root="$F"; fs=btrfs;; esac
  local s1 s2 s3 s4 s5 s6
  s1=$(mkstep $arm $root $fs $r w1.sh w2.sh); s2=$(mkstep $arm $root $fs $r w3.sh); s3=$(mkstep $arm $root $fs $r w4.sh)
  s4=$(mkstep $arm $root $fs $r w5.sh); s5=$(mkstep $arm $root $fs $r w6a.sh manifest:w6_manA)
  local b1 b2 b3 b4 b5
  b1=$(mkstep $arm $root $fs $r manifest:w6_manB)
  if [ $arm = tmpfs ]; then b2=$(mkstep $arm $root $fs $r w3s.sh); b3=$(mkstep $arm $root $fs $r w3.sh)
  else b2=$(mkstep $arm $root $fs $r w3.sh); b3=$(mkstep $arm $root $fs $r w3s.sh); fi
  b4=$(mkstep $arm $root $fs $r w4.sh); b5=$(mkstep $arm $root $fs $r w3p.sh)
  if [ $arm = native ]; then
    nrun "A-native-r$r" "$F" "$s1" "$s2" "$s3" "$s4" "$s5"
    host_manifest "$F" "native-r$r-A"; host_cold "$F"
    nrun "B-native-r$r" "$F" "$b1" "$b2" "$b3" "$b4" "$b5"
  else
    vlaunch "A-$arm-r$r" "$ws" $W "$s1" "$s2" "$s3" "$s4" "$s5"
    [ $arm = share ] && { host_manifest "$F" "share-r$r-A"; host_cold "$F"; }
    vlaunch "B-$arm-r$r" "$ws" $W "$b1" "$b2" "$b3" "$b4" "$b5"
  fi
  echo "VMMS_LEFT $(my_vmms | wc -l)" | tee -a "$RUN/hh.log"
}
orders=("share tmpfs native" "tmpfs native share" "native share tmpfs" "share native tmpfs" "tmpfs share native" "native tmpfs share")
for r in ${ROUNDS:-2 3 4 5 6}; do
  echo "ROUND $r order=${orders[$((r-1))]} $(date -Is)" | tee -a "$RUN/hh.log"
  for arm in ${orders[$((r-1))]}; do arm_round $arm $r; done
done
echo "ROUNDS_DONE $(date -Is)" | tee -a "$RUN/hh.log"
