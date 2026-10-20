#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Instrument verification (run by/for the fresh verifier before any sample): each arm's mount, the sabotages, the unmounted fsck.
export RUN="$HOME/fleet/harness-image/runs/verify"; mkdir -p "$RUN"; echo 2.1.303 > "$RUN/cc.pin"
source "$HOME/fleet/harness-image/runner.sh"
daemon_start
show='findmnt -M /harness -no SOURCE,FSTYPE,OPTIONS | sed "s/^/HH_V findmnt /"; cat /proc/cmdline | tr " " "\n" | grep -E "^proxenos\.(disk|tmpfs|mount)" | sed "s/^/HH_V token /"'
img_retire verify-pre
arm_cfg imgu
vlaunch V1-imgu "" 180000 "$(mkstep imgu /harness ext4 v)
$show"
arm_cfg imgw
vlaunch V2-imgw-old "" 180000 "$(mkstep imgw /harness ext4 v)
$show"
arm_cfg imgu token=off
vlaunch V3-tokenoff "" 120000 "$(mkstep imgu /harness ext4 v)
echo HH_V SHOULD_NOT_PRINT"
vlaunch V3b-tokenoff-fsckn "" 120000 "$(mkstep fsckn /harness tmpfs v)
$show
e2fsck -fn /dev/vdb > /tmp/f.out 2>&1; echo \"HH_V fsckn rc=\$?\"; tail -3 /tmp/f.out | sed 's/^/HH_V fsck /'"
arm_cfg tmpfs
vlaunch V4-tmpfs "" 180000 "$(mkstep tmpfs /harness tmpfs v)
$show"
vlaunch V5-tmpfs-as-img "" 120000 "$(mkstep imgu /harness ext4 v)
echo HH_V SHOULD_NOT_PRINT"
echo "VMMS_LEFT $(my_vmms | wc -l)" | tee -a "$RUN/hh.log"
grep -h "splice_image\|drives/harness" "$RUN/proxd.1.log" | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-260 | tail -12
