#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# AVF extras: W6-sync, loss window, lazy init, W8a, X1 (two daemons; VZ's own lock), N1 crash, format-sniff.
export RUN="$HOME/hi/avf/runs/r1"
S="$HOME/hi/avf"
d() { D=$1; source "$S/runner-avf.sh"; }
note() { echo "$*" | tee -a "$RUN/hh.log"; }
d 1; daemon_start
W=900000
fsckn_launch() { arm_cfg img token=off
  vlaunch "$1" "" 120000 "$(mkstep fsckn /harness virtiofs fsckn)
e2fsck -fn /dev/vdb > /tmp/f.out 2>&1; rc=\$?; echo \"HH arm=fsckn rep=$1 w=fsckn fsck_rc=\$rc result=\$([ \$rc -eq 0 ] && echo PASS || echo FAIL)\"; tail -4 /tmp/f.out | sed 's/^/HH_FSCKN /'"
  arm_cfg img; }
# ---- W6-sync (n=3) ----
for n in 1 2 3; do
  note "EXTRA w6sync $n $(date +%T)"; img_retire "w6sync-$n-pre"; arm_cfg img
  vlaunch A-w6sync-$n "" $W "$(mkstep img /harness ext4 w6s$n w1.sh)" "$(mkstep img /harness ext4 w6s$n w6a.sh manifest:w6_manA)
$TAIL
t0=\$(now); sync; hh w=w6_sync ms=\$(ms \$t0 \$(now)) rc=0"
  vlaunch B-w6sync-$n "" $W "$(mkstep img /harness ext4 w6s$n w6b.sh manifest:w6_manB)"
done
# ---- Loss window (n=3, VFS control n=1) ----
for n in 1 2 3; do
  note "EXTRA loss $n $(date +%T)"; img_retire "loss-$n-pre"; arm_cfg img
  vlaunch A-loss-$n "" $W "$(mkstep img /harness ext4 loss$n loss.sh)"
  vlaunch B-loss-$n "" $W "$(mkstep img /harness ext4 loss$n lossb.sh)"
done
vfs_retire loss-vfs-pre; arm_cfg vfs
vlaunch A-loss-vfs "" $W "$(mkstep vfs /harness virtiofs lossv loss.sh)"; vlaunch B-loss-vfs "" $W "$(mkstep vfs /harness virtiofs lossv lossb.sh)"
# ---- Lazy inode init: mkfs cost and host bytes, lazy=1 vs lazy=0 (n=2 each) ----
for lz in 1 0 1 0; do
  img_retire "lazy$lz-pre"; arm_cfg img lazy=$lz
  vlaunch S-lazy$lz "" 180000 "$(mkstep img /harness ext4 lz$lz)
sleep 60"
  imgsz "lazy$lz-after60s"
done
# ---- W8a: VM destroyed mid pi install (n=2) ----
for n in 1 2; do
  note "EXTRA w8a $n $(date +%T)"; img_retire "w8a-$n-pre"; arm_cfg img
  vlaunch W8a-$n "" $W "$(mkstep img /harness ext4 w8a-$n w1.sh)" "$(mkstep img /harness ext4 w8a-$n w2.sh)" "$(mkstep img /harness ext4 w8a-$n w8a.sh | sed 's/__K__/2/')"
  vlaunch W8a-$n-rec "" $W "$(mkstep img /harness ext4 w8a-$n w8r.sh)"
  fsckn_launch W8a-$n-fsckn
done
# ---- X1-AVF: two daemons, one image (proxd lock off; VZ's own) ----
note "X1A $(date +%T)"; d 1; img_retire x1a-pre; arm_cfg img; P=$(img_path)
d 2; daemon_start; ctl mode=on "image=$P" attach=path lazy=1 lock=off
d 1; vlaunch X1A-D1 "" 300000 "$(mkstep img /harness ext4 x1)
sleep 40" & lp=$!; sleep 20
note "X1A host_lock_while_D1_runs=$(lockprobe "$P") vms=$(my_vms)"
d 2; vlaunch X1A-D2-lockoff "" 120000 "$(mkstep img /harness ext4 x1)
echo HH_X1 D2_RAN"
ctl mode=on "image=$P" attach=path lazy=1 lock=on
vlaunch X1A-D2-lockon "" 120000 "$(mkstep img /harness ext4 x1)
echo HH_X1 D2_RAN"
wait $lp; note "X1A after_D1_destroy lock=$(lockprobe "$P")"
d 2; ctl mode=on "image=$P" attach=path lazy=1 lock=off
vlaunch X1A-D2-after "" 120000 "$(mkstep img /harness ext4 x1)
echo HH_X1 D2_RAN"
grep -h "storage device\|in use by another" "$RUN/proxd.2.log" | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-260 | tail -3 | tee -a "$RUN/hh.log"
daemon_stop
# ---- N1: proxd SIGKILLed mid-write; how long VZ keeps the VM + its lock; immediate relaunch ----
note "N1 $(date +%T)"; d 1; img_retire n1-pre; arm_cfg img
vlaunch N1 "" 300000 "$(mkstep img /harness ext4 n1)
i=0; while [ \$i -lt 600 ]; do echo \$i >> \$HOME/n1.log; sync \$HOME/n1.log 2>/dev/null || sync; i=\$((i+1)); sleep 0.1; done" & lp=$!
sleep 25; note "N1 before_kill vms=$(my_vms) lock=$(lockprobe "$P")"
kill -9 "$(proxd_pid)"; t0=$(nowns)
for i in $(seq 1 60); do v=$(my_vms); l=$(lockprobe "$(dirname "$P")/harness_image"); note "N1 t+$(( ($(nowns)-t0)/1000000 ))ms vms=$v lock=$l"; [ "$v" = 0 ] && [ "$l" = free ] && break; sleep 0.5; done
wait $lp
daemon_start
vlaunch N1-relaunch "" 120000 "$(mkstep img /harness ext4 n1)
hh w=n1_lines val=\$(wc -l < \$HOME/n1.log 2>/dev/null || echo absent)"
fsckn_launch N1-fsckn
# ---- Format-sniff: plant an ASIF header at 0 and a UDIF koly trailer at the end, unmounted; relaunch and read back ----
note "SNIFF $(date +%T) asif_sha=$(shasum -a 256 "$S/sniff/asif-head.bin" | cut -c1-16) koly_sha=$(shasum -a 256 "$S/sniff/udif-koly.bin" | cut -c1-16)"
img_retire sniff-pre; arm_cfg img
vlaunch SNIFF-0 "" 120000 "$(mkstep img /harness ext4 sniff)
echo hello > \$HOME/x"
arm_cfg img token=off
vlaunch SNIFF-plant "$S/sniff" 120000 "$(mkstep sniff /harness virtiofs sniff)
sz=\$(blockdev --getsize64 /dev/vdb); dd if=/workspace/asif-head.bin of=/dev/vdb bs=4096 count=1 conv=notrunc,fsync status=none; dd if=/workspace/udif-koly.bin of=/dev/vdb bs=512 seek=\$((sz/512-1)) conv=notrunc,fsync status=none; sync
echo \"HH arm=sniff rep=plant w=sniff_plant size=\$sz head=\$(dd if=/dev/vdb bs=4096 count=1 iflag=direct status=none | sha256sum | cut -c1-16) tail=\$(dd if=/dev/vdb bs=512 skip=\$((sz/512-1)) iflag=direct status=none | sha256sum | cut -c1-16)\""
vlaunch SNIFF-read "$S/sniff" 120000 "$(mkstep sniff /harness virtiofs sniff)
sz=\$(blockdev --getsize64 /dev/vdb 2>&1)
echo \"HH arm=sniff rep=read w=sniff_read size=\$sz head=\$(dd if=/dev/vdb bs=4096 count=1 iflag=direct status=none | sha256sum | cut -c1-16) tail=\$(dd if=/dev/vdb bs=512 skip=\$((sz/512-1)) iflag=direct status=none | sha256sum | cut -c1-16)\""
note "SNIFF host_file size=$(stat -f %z "$P") head4=$(head -c 4 "$P") alloc=$(img_alloc "$P")"
grep -h "storage device\|avf start" "$RUN/proxd.1.log" | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-260 | tail -2 | tee -a "$RUN/hh.log"
arm_cfg img
echo "AVF_EXTRA_DONE $(date +%T)" | tee -a "$RUN/hh.log"
