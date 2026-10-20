#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# X1-img (FC): two daemons (D1 ~/hi/s1, D2 ~/hi/s2) sharing one collection (~/hi/h); lock refusal, kill/reconcile, lock-off sabotage, release paths, PATCH, swap.
export RUN="$HOME/fleet/harness-image/runs/r1"
S="$HOME/fleet/harness-image"
d() { D=$1; source "$S/runner.sh"; }   # switch daemon context
note() { echo "$*" | tee -a "$RUN/hh.log"; }
lockprobe() { flock -n -x "$1" true 2>/dev/null && echo free || echo held; }
d 1; daemon_start; d 2; daemon_start
d 1; P=$(img_path); OTHER="$RUN/x1-other"; Q="$RUN/x1-throwaway"
hold() { vlaunch "$1" "" 300000 "$(mkstep imgu /harness ext4 x1)
hh w=x1_hold_start; sleep $2; hh w=x1_hold_end"; }
try() { vlaunch "$1" "" 120000 "$(mkstep imgu /harness ext4 x1)
echo \"HH arm=imgu rep=x1 w=x1_try_ran src=\$(findmnt -no SOURCE -M /harness)\""; }

# X1.1 two daemons, one image
note "X1.1 $(date -Is)"; d 1; img_retire x1-pre; arm_cfg imgu; d 2; ctl mode=on "image=$P" cache=Unsafe attach=fd nocow=1 lazy=1
d 1; hold X1.1-D1 40 & lp=$!; sleep 15
d 2; try X1.1-D2; note "X1.1 d2_warn=$(grep -c 'in use by another sandbox' "$RUN/proxd.2.log") lock=$(lockprobe "$P")"; wait $lp
# X1.4a release after destroy: D2 now succeeds
d 2; try X1.4a-D2-after-destroy
# X1.2 D1 SIGKILLed with its VMM alive
note "X1.2 $(date -Is)"; d 1; hold X1.2-D1 90 & lp=$!; sleep 15
kill -9 "$(proxd_pid)"; sleep 3; note "X1.2 d1_killed vmms_d1=$(my_vmms | wc -l) lock=$(lockprobe "$P")"
d 2; try X1.2-D2-while-orphan; wait $lp
d 1; daemon_start; sleep 3; note "X1.2 d1_restarted vmms_d1=$(my_vmms | wc -l) lock=$(lockprobe "$P")"
d 2; try X1.2-D2-after-reconcile
# X1.4b release after a create failure past the lock (the drive PUT fails)
note "X1.4b $(date -Is)"; d 1; arm_cfg imgu cache=Bogus; try X1.4b-D1-bogus; note "X1.4b lock=$(lockprobe "$P") vmms=$(my_vmms | wc -l)"
grep -h "firecracker configure" "$RUN/proxd.1.log" | tail -1 | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-240 | tee -a "$RUN/hh.log"
arm_cfg imgu; try X1.4b-D1-after
# X1.3 lock-disabled sabotage on a THROWAWAY image
note "X1.3 $(date -Is)"; d 1; ctl mode=on "image=$Q" cache=Unsafe attach=fd nocow=1 lazy=1 lock=off; d 2; ctl mode=on "image=$Q" cache=Unsafe attach=fd nocow=1 lazy=1 lock=off
d 1; hold X1.3-D1 45 & lp=$!; sleep 15
d 2; try X1.3-D2; wait $lp
note "X1.3 d2_err=$(head -c 200 "$RUN/j/X1.3-D2.err" | tr '\n' ' ')"
# X1.6 PATCH /drives/harness to another file while a VM runs; then the unlinked api.sock
note "X1.6 $(date -Is)"; head -c 1048576 /dev/zero > "$OTHER.tmp"; printf 'PATCHED-OTHER-FILE' | dd of="$OTHER.tmp" conv=notrunc status=none; chmod 600 "$OTHER.tmp"; mv "$OTHER.tmp" "$OTHER"
d 1; arm_cfg imgu
vlaunch X1.6-patch "" 300000 "$(mkstep imgu /harness ext4 x1)
echo \"HH arm=imgu rep=x1 w=x1_patch_before size=\$(blockdev --getsize64 /dev/vdb) head=\$(dd if=/dev/vdb iflag=direct bs=4096 count=1 status=none | head -c 18 | tr -c 'A-Za-z-' .)\"
sleep 25
echo \"HH arm=imgu rep=x1 w=x1_patch_after size=\$(blockdev --getsize64 /dev/vdb) head=\$(dd if=/dev/vdb iflag=direct bs=4096 count=1 status=none | head -c 18 | tr -c 'A-Za-z-' .)\"" &
lp=$!; sleep 15
A=$(find "$STATE" -name api.sock -newer "$RUN/ctl.1" 2>/dev/null | head -1)
note "X1.6 api=$A patch=$(curl -s -o /dev/null -w '%{http_code}' --unix-socket "$A" -X PATCH http://localhost/drives/harness -H 'Content-Type: application/json' -d "{\"drive_id\":\"harness\",\"path_on_host\":\"$OTHER\"}") body=$(curl -s --unix-socket "$A" -X PATCH http://localhost/drives/harness -H 'Content-Type: application/json' -d "{\"drive_id\":\"harness\",\"path_on_host\":\"$OTHER\"}" | head -c 200)"
wait $lp
vlaunch X1.6-unlink "" 300000 "$(mkstep imgu /harness ext4 x1)
sleep 20; echo \"HH arm=imgu rep=x1 w=x1_unlink_exec_ok\"" &
lp=$!; sleep 15
A=$(find "$STATE" -name api.sock -newer "$RUN/j/X1.6-patch.json" 2>/dev/null | head -1)
unlink "$A"; note "X1.6 unlinked=$A patch_after_unlink=$(curl -s -o /dev/null -w '%{http_code}' --unix-socket "$A" -X PATCH http://localhost/drives/harness -d '{}' 2>&1; echo " rc=$?")"
wait $lp
# X1.7 swap: symlink, hard link, rename between lock and attach
note "X1.7 $(date -Is)"; d 1; img_retire x17-pre; arm_cfg imgu
vlaunch X1.7-seed "" 180000 "$(mkstep imgu /harness ext4 x1)
echo ORIG-INODE > /harness/swap.txt; sync"
mv "$P" "$RUN/img-archive/x17-orig.img"
ln -s "$OTHER" "$P"; try X1.7a-symlink; note "X1.7a err=$(head -c 200 "$RUN/j/X1.7a-symlink.err" | tr '\n' ' ')"; mv "$P" "$RUN/img-archive/x17-symlink"
ln "$OTHER" "$P"; try X1.7b-hardlink; note "X1.7b err=$(head -c 200 "$RUN/j/X1.7b-hardlink.err" | tr '\n' ' ')"; mv "$P" "$RUN/img-archive/x17-hardlink"
for at in fd path; do
  cp --sparse=always "$RUN/img-archive/x17-orig.img" "$P"; chmod 600 "$P"
  arm_cfg imgu attach=$at pause_ms=8000
  vlaunch X1.7c-$at "" 180000 "$(mkstep imgu /harness ext4 x1)
echo \"HH arm=imgu rep=x1 w=x1_swap_read attach=$at val=\$(cat /harness/swap.txt 2>&1 | head -c 40 | tr ' ' _)\"" &
  lp=$!; sleep 3
  mv "$P" "$RUN/img-archive/x17c-$at-locked.img"; truncate -s 8G "$P.new"; chmod 600 "$P.new"; mv "$P.new" "$P"
  note "X1.7c-$at swapped at +3s"; wait $lp
  note "X1.7c-$at err=$(head -c 240 "$RUN/j/X1.7c-$at.err" | tr '\n' ' ')"
  mv "$P" "$RUN/img-archive/x17c-$at-planted.img"
done
arm_cfg imgu
d 2; daemon_stop
echo "X1_DONE $(date -Is)" | tee -a "$RUN/hh.log"
