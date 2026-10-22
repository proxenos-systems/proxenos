#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Extras (FC): 9P drift round, W6-sync, sizes/lazy, W7 + shrink, W8a/W8c, X1-img (two daemons).
export RUN="$HOME/fleet/harness-image/runs/r1"
source "$HOME/fleet/harness-image/runner.sh"
daemon_start
W=900000
note() { echo "$*" | tee -a "$RUN/hh.log"; }
lockprobe() { flock -n -x "$1" true 2>/dev/null && echo free || echo held; }
fsckn_launch() { # LABEL: an unmounted (token=off) launch that runs e2fsck -fn on the image
  arm_cfg imgu token=off
  vlaunch "$1" "" 120000 "$(mkstep fsckn /harness tmpfs fsckn)
e2fsck -fn /dev/vdb > /tmp/f.out 2>&1; rc=\$?; echo \"HH arm=fsckn rep=$1 w=fsckn fsck_rc=\$rc result=\$([ \$rc -eq 0 ] && echo PASS || echo FAIL)\"; tail -4 /tmp/f.out | sed 's/^/HH_FSCKN /'"
  arm_cfg imgu; }

# ---- 9P drift round (the FC half's share arm; one round, A/B/C) ----
note "EXTRA 9p $(date -Is)"; ctl mode=off
F="$RUN/f/share-drift"; mkdir -p "$F"
vlaunch A-share-d "$F" $W "$(mkstep share /workspace 9p d w1.sh w2.sh)" "$(mkstep share /workspace 9p d w3.sh)" "$(mkstep share /workspace 9p d w4.sh)" "$(mkstep share /workspace 9p d w5.sh)" "$(mkstep share /workspace 9p d w6a.sh manifest:w6_manA)
$TAIL"
vlaunch B-share-d "$F" $W "$(mkstep share /workspace 9p d w6b.sh manifest:w6_manB)" "$(mkstep share /workspace 9p d w3.sh)" "$(mkstep share /workspace 9p d w3s.sh)" "$(mkstep share /workspace 9p d w4.sh)"
vlaunch C-share-d "$F" $W "$(mkstep share /workspace 9p d w3sskip.sh)"

# ---- W6-sync (n=3): A ends with a timed sync; B checks ----
for n in 1 2 3; do
  note "EXTRA w6sync $n $(date -Is)"; img_retire "w6sync-$n-pre"; arm_cfg imgu
  vlaunch A-w6sync-$n "" $W "$(mkstep imgu /harness ext4 w6s$n w1.sh)" "$(mkstep imgu /harness ext4 w6s$n w6a.sh manifest:w6_manA)
$TAIL
t0=\$(now); sync; hh w=w6_sync ms=\$(ms \$t0 \$(now)) rc=0"
  host_cold_img
  vlaunch B-w6sync-$n "" $W "$(mkstep imgu /harness ext4 w6s$n w6b.sh manifest:w6_manB)"
done

# ---- Sizes: lazy inode-table init (lazy=1 vs lazy=0), host allocated bytes over a 90 s idle boot ----
for lz in 1 0; do
  note "EXTRA lazy=$lz $(date -Is)"; img_retire "lazy$lz-pre"; arm_cfg imgu lazy=$lz
  ( vlaunch S-lazy$lz "" 180000 "$(mkstep imgu /harness ext4 lz$lz)
sleep 90; hh w=lazy_df \$(df -k /harness | awk 'NR==2{print \"used_kib=\"\$3}')" ) &
  lp=$!; for t in 5 15 30 60 85; do sleep $(( t - ${prev:-0} )); prev=$t; imgsz "lazy$lz-t$t"; done; prev=0; wait $lp; imgsz "lazy$lz-after"
done
arm_cfg imgu lazy=1

# ---- W7: 8 relaunches on one image + growth; then delete in-guest and check for shrink ----
note "EXTRA w7 $(date -Is)"; img_retire w7-pre; arm_cfg imgu
vlaunch W7-1 "" $W "$(mkstep imgu /harness ext4 w7-1 w1.sh w6a.sh)"; imgsz W7-1
for i in 2 3 4 5 6 7 8; do
  vlaunch W7-$i "" $W "$(mkstep imgu /harness ext4 w7-$i w3s.sh)" "$(mkstep imgu /harness ext4 w7-$i w7.sh)
hh w=w7grow launch=$i kib=\$(du -sk \$HOME | cut -f1) files=\$(find \$HOME -type f | wc -l) telemetry=\$(find \$HOME/.claude/telemetry -type f 2>/dev/null | wc -l)"
  imgsz W7-$i
done
vlaunch W7-shrink "" $W "$(mkstep imgu /harness ext4 w7-shrink)
hh w=shrink_before kib=\$(du -sk /harness | cut -f1)
rm -rf \$HOME/.npm-global \$HOME/.npm /harness/.npm-global /harness/.npm; t0=\$(now); sync; hh w=shrink_sync ms=\$(ms \$t0 \$(now)) rc=0
hh w=shrink_after kib=\$(du -sk /harness | cut -f1)"
imgsz W7-shrink-after
fsckn_launch W7-fsckn

# ---- W8a: VM destroyed mid pi install (n=2), recovery + unmounted fsck ----
for n in 1 2; do
  note "EXTRA w8a $n $(date -Is)"; img_retire "w8a-$n-pre"; arm_cfg imgu
  vlaunch W8a-$n "" $W "$(mkstep imgu /harness ext4 w8a-$n w1.sh)" "$(mkstep imgu /harness ext4 w8a-$n w2.sh)" "$(mkstep imgu /harness ext4 w8a-$n w8a.sh | sed 's/__K__/2/')"
  imgsz W8a-$n
  vlaunch W8a-$n-rec "" $W "$(mkstep imgu /harness ext4 w8a-$n w8r.sh)"
  fsckn_launch W8a-$n-fsckn
done

# ---- W8c: proxd SIGKILLed mid-install (n=1): VMM survives, lock held, reconcile releases ----
note "EXTRA w8c $(date -Is)"; img_retire w8c-pre; arm_cfg imgu
vlaunch W8c "" $W "$(mkstep imgu /harness ext4 w8c w1.sh)" &
lp=$!; sleep 12
note "W8C before-kill vmms=$(my_vmms | wc -l) proxd=$(proxd_pid) lock=$(lockprobe "$(img_path)")"
kill -9 "$(proxd_pid)"; sleep 5
note "W8C after-kill vmms_alive=$(my_vmms | wc -l) lock=$(lockprobe "$(img_path)")"
wait $lp
daemon_start; sleep 5
note "W8C after-restart vmms_alive=$(my_vmms | wc -l) lock=$(lockprobe "$(img_path)")"
grep -h "orphaned_terminated" "$RUN/proxd.1.log" | tail -1 | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-200 | tee -a "$RUN/hh.log"
vlaunch W8c-rec "" $W "$(mkstep imgu /harness ext4 w8c w8r.sh)"
fsckn_launch W8c-fsckn
echo "EXTRA_DONE $(date -Is)" | tee -a "$RUN/hh.log"
