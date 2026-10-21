#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# AVF re-run after the /tmp instrument fix: W6 (n=5 per arm, un-synced), W6-sync (n=3), W8a + fsck-n (n=2), split format-sniff.
export RUN="$HOME/hi/avf/runs/r2"; mkdir -p "$RUN"; echo 2.1.303 > "$RUN/cc.pin"
source "$HOME/hi/avf/runner-avf.sh"
daemon_start
W=900000
note() { echo "$*" | tee -a "$RUN/hh.log"; }
fsckn_launch() { arm_cfg img token=off
  vlaunch "$1" "" 120000 "$(mkstep fsckn /harness virtiofs fsckn)
out=\$(e2fsck -fn /dev/vdb 2>&1); rc=\$?; echo \"HH arm=fsckn rep=$1 w=fsckn fsck_rc=\$rc result=\$([ \$rc -eq 0 ] && echo PASS || echo FAIL)\"; printf '%s\n' \"\$out\" | tail -4 | sed 's/^/HH_FSCKN /'"
  arm_cfg img; }
for r in 2 3 4 5 6; do for arm in img vfs; do
  case $arm in img) img_retire "w6-$arm-r$r-pre";; vfs) vfs_retire "w6-$arm-r$r-pre";; esac; arm_cfg $arm; fs=$(arm_fs $arm)
  vlaunch "A-$arm-r$r" "" $W "$(mkstep $arm /harness $fs $r w1.sh w2.sh)" "$(mkstep $arm /harness $fs $r w6a.sh manifest:w6_manA)
$TAIL"
  vlaunch "B-$arm-r$r" "" $W "$(mkstep $arm /harness $fs $r w6b.sh manifest:w6_manB)" "$(mkstep $arm /harness $fs $r w3.sh)"
done; done
for n in 1 2 3; do
  img_retire "w6sync-$n-pre"; arm_cfg img
  vlaunch A-w6sync-$n "" $W "$(mkstep img /harness ext4 w6s$n w1.sh w2.sh)" "$(mkstep img /harness ext4 w6s$n w6a.sh manifest:w6_manA)
$TAIL
t0=\$(now); sync; hh w=w6_sync ms=\$(ms \$t0 \$(now)) rc=0"
  vlaunch B-w6sync-$n "" $W "$(mkstep img /harness ext4 w6s$n w6b.sh manifest:w6_manB)" "$(mkstep img /harness ext4 w6s$n w3.sh)"
done
for n in 1 2; do
  img_retire "w8a-$n-pre"; arm_cfg img
  vlaunch W8a-$n "" $W "$(mkstep img /harness ext4 w8a-$n w1.sh)" "$(mkstep img /harness ext4 w8a-$n w8a.sh | sed 's/__K__/1/')"
  fsckn_launch W8a-$n-fsckn
  vlaunch W8a-$n-rec "" $W "$(mkstep img /harness ext4 w8a-$n w8r.sh)"
done
S="$HOME/hi/avf"
for what in asif koly; do
  note "SNIFF-$what $(date +%T)"; img_retire "sniff-$what-pre"; arm_cfg img
  vlaunch SNIFF-$what-0 "" 120000 "$(mkstep img /harness ext4 sniff)
echo hello > \$HOME/x"
  arm_cfg img token=off
  case $what in
    asif) plant='dd if=/workspace/asif-head.bin of=/dev/vdb bs=4096 count=1 conv=notrunc,fsync status=none';;
    koly) plant='sz=$(blockdev --getsize64 /dev/vdb); dd if=/workspace/udif-koly.bin of=/dev/vdb bs=512 seek=$((sz/512-1)) conv=notrunc,fsync status=none';;
  esac
  vlaunch SNIFF-$what-plant "$S/sniff" 120000 "$(mkstep sniff /harness virtiofs sniff)
$plant; sync; echo \"HH arm=sniff rep=$what w=sniff_planted\""
  vlaunch SNIFF-$what-read "$S/sniff" 120000 "$(mkstep sniff /harness virtiofs sniff)
sz=\$(blockdev --getsize64 /dev/vdb 2>&1)
echo \"HH arm=sniff rep=$what w=sniff_read size=\$sz head=\$(dd if=/dev/vdb bs=4096 count=1 iflag=direct status=none | sha256sum | cut -c1-16) tail=\$(dd if=/dev/vdb bs=512 skip=\$((sz/512-1)) iflag=direct status=none | sha256sum | cut -c1-16)\""
  note "SNIFF-$what err=$(head -c 400 "$RUN/j/SNIFF-$what-read.err" | tr '\n' ' ')"
  grep -h "avf start" "$RUN/proxd.1.log" | sed 's/\x1b\[[0-9;]*m//g' | tail -1 | cut -c1-500 | tee -a "$RUN/hh.log"
done
arm_cfg img
echo "AVF_R2_DONE $(date +%T)" | tee -a "$RUN/hh.log"
