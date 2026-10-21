#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# HCS feasibility (unelevated): F-4 M5 + the auto-grant probe, F-5 X1-HCS, F-6 loss window + W6-sync, W8a recovery.
export RUN=C:/Users/Public/proxenos-hi/runs/feas
source C:/Users/Public/proxenos-hi/runs/m/runner-hcs.sh
echo 2.1.303 > "$RUN/cc.pin"; CC=2.1.303
note() { echo "$*" | tee -a "$RUN/hh.log"; }
withd() { local D=$1; local CTL=$RUN/ctl.$1; shift; "$@"; }
W=900000
note "FEAS start $(date -Is) whoami=$(whoami) admin=$(net session >/dev/null 2>&1 && echo yes || echo no)"
withd 1 daemon_start; withd 2 daemon_start
HOLD() { mkstep img /harness ext4 "$1" ; echo "hh w=held_start; sleep ${2:-45}; hh w=held_end"; }
aclvm() { icacls "$(win "$(img_path)")" 2>&1 | tr -d '\r' | grep -c 'NT VIRTUAL MACHINE' ; }

# ---- F-4: M5 (SYSTEM-only file, rw, through the LocalSystem helper) + the auto-grant probe
M5=C:/Users/Public/proxenos-hi/img/m5
note "F4 sysonly_user_read=$(cat "$M5/sysonly.vhdx" >/dev/null 2>&1 && echo READABLE || echo denied)"
withd 1 ctl mode=on "image=$(win "$M5/sysonly.vhdx")" dev=/dev/sdb create=never open=off lock=off ace=none format=new
note "F4 M5 $(date +%T)"; withd 1 vlaunch F4-m5 "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 m5 w5.sh)"
withd 1 ctl mode=on "image=$(win "$M5/user-noace.vhdx")" dev=/dev/sdb create=never lock=on lockopen=r ace=none format=new
note "F4 autogrant $(date +%T)"; withd 1 vlaunch F4-noace "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 noace w5.sh)"
note "F4 noace_acl_after=$(icacls "$(win "$M5/user-noace.vhdx")" | tr -d '\r' | grep -c 'NT VIRTUAL MACHINE')"
withd 1 ctl mode=on "image=$(win "$M5/user-group.vhdx")" dev=/dev/sdb create=never lock=on lockopen=r ace=group format=new
note "F4 groupace $(date +%T)"; withd 1 vlaunch F4-group "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 group w5.sh)"

# ---- F-5: X1-HCS on ONE image, two daemons
img_retire x1-pre; withd 1 arm_cfg img; withd 1 vlaunch X1-mk "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 x1 w5.sh)"
note "X1 acl_vm_aces_after_destroy=$(aclvm)"
# X1.1 our lock: D1 holds (lock=on), D2 (lock=on) must be refused typed
withd 1 arm_cfg img; withd 2 arm_cfg img
( withd 1 vlaunch X1.1-hold "$(pi_id)" "" 120000 "$(HOLD x1.1 50)" ) & h=$!; sleep 30
note "X1.1 acl_vm_aces_while_held=$(aclvm)"
withd 2 vlaunch X1.1-second "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 x1.1b w5.sh)"
# X1.7 swap while held: rename the image's name away (our handle denies FILE_SHARE_DELETE)
f=$(img_path); mv "$f" "$f.moved" 2>"$RUN/x17.err"; rc=$?; note "X1.7 rename_while_held_lock_on rc=$rc err=$(head -c 200 "$RUN/x17.err" | tr '\r\n' '  ')"; [ $rc -eq 0 ] && mv "$f.moved" "$f"
wait $h
# X1.2 vmwp alone: both lock=off; D1 holds, D2 attaches the same file
withd 1 arm_cfg img lock=off; withd 2 arm_cfg img lock=off
( withd 1 vlaunch X1.2-hold "$(pi_id)" "" 120000 "$(HOLD x1.2 50)" ) & h=$!; sleep 30
withd 2 vlaunch X1.2-second "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 x1.2b w5.sh)"
f=$(img_path); mv "$f" "$f.moved" 2>"$RUN/x17b.err"; rc=$?; note "X1.7 rename_while_held_lock_off rc=$rc err=$(head -c 200 "$RUN/x17b.err" | tr '\r\n' '  ')"; [ $rc -eq 0 ] && mv "$f.moved" "$f"
wait $h
# X1.3 proxd killed with its UVM alive (lock=on): D2 next, then D1 restarted (reconcile), then D2 again
withd 1 arm_cfg img; withd 2 arm_cfg img
( withd 1 vlaunch X1.3-hold "$(pi_id)" "" 120000 "$(HOLD x1.3 60)" ) & h=$!; sleep 30
withd 1 daemon_stop; note "X1.3 d1_killed vmwp=$(vm_count)"
withd 2 vlaunch X1.3-second "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 x1.3b w5.sh)"
wait $h; withd 1 daemon_start; grep -a 'reconcile complete' "$RUN/proxd.1.log" | tail -1 | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-300 | tee -a "$RUN/hh.log"
withd 2 vlaunch X1.3-after-reconcile "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 x1.3c w5.sh)"
note "X1 acl_vm_aces_end=$(aclvm)"

# ---- F-6: loss window (img n=2, native n=1) and W6 with a sync (img n=3)
ensure_native
for spec in img:1 img:2 native:1; do arm=${spec%:*}; n=${spec#*:}; fs=$(arm_fs $arm)
  case $arm in img) img_retire "loss-$n-pre";; native) nat_retire "loss-$n-pre";; esac; withd 1 arm_cfg $arm
  withd 1 alaunch $arm A-loss-$arm-$n $W "$(mkstep $arm /harness $fs loss$n loss.sh)"
  withd 1 alaunch $arm B-loss-$arm-$n $W "$(mkstep $arm /harness $fs loss$n lossb.sh)"
done
for n in 1 2 3; do
  img_retire "w6sync-$n-pre"; withd 1 arm_cfg img
  withd 1 vlaunch A-w6sync-$n "$(pi_id)" "" $W "$(mkstep img /harness ext4 w6s$n w1.sh w2.sh)" "$(mkstep img /harness ext4 w6s$n w6a.sh manifest:w6_manA)
$TAIL
t0=\$(now); sync; hh w=w6_sync ms=\$(ms \$t0 \$(now)) rc=0"
  withd 1 vlaunch B-w6sync-$n "$(pi_id)" "" $W "$(mkstep img /harness ext4 w6s$n w6b.sh manifest:w6_manB)" "$(mkstep img /harness ext4 w6s$n w3.sh)"
done

# ---- W8a: destroy mid pi install (n=2), an unmounted fsck-n launch, then recovery
fsckn_launch() { withd 1 arm_cfg img token=off
  withd 1 vlaunch "$1" "$(pi_id)" "" 120000 "$(mkstep fsckn /harness tmpfs fsckn)
out=\$(e2fsck -fn /dev/sdb 2>&1); rc=\$?; echo \"HH arm=fsckn rep=$1 w=fsckn fsck_rc=\$rc result=\$([ \$rc -eq 0 ] && echo PASS || echo FAIL)\"; printf '%s\n' \"\$out\" | tail -4 | sed 's/^/HH_FSCKN /'"
  withd 1 arm_cfg img; }
for n in 1 2; do
  img_retire "w8a-$n-pre"; withd 1 arm_cfg img
  withd 1 vlaunch W8a-$n "$(pi_id)" "" $W "$(mkstep img /harness ext4 w8a-$n w1.sh)" "$(mkstep img /harness ext4 w8a-$n w8a.sh | sed 's/__K__/1/')"
  fsckn_launch W8a-$n-fsckn
  withd 1 vlaunch W8a-$n-rec "$(pi_id)" "" $W "$(mkstep img /harness ext4 w8a-$n w8r.sh)"
done
withd 2 daemon_stop
note "FEAS_DONE $(date -Is)"
