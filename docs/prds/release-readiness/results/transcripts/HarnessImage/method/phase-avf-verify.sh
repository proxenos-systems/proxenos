#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# AVF instrument verification: each arm's mount, the token-off sabotage, a re-used image.
export RUN="$HOME/hi/avf/runs/verify"; mkdir -p "$RUN"; echo 2.1.303 > "$RUN/cc.pin"
source "$HOME/hi/avf/runner-avf.sh"
daemon_start
TC recipe list | jq -c '.[] | {name, id, kind: .kind_requested}' | head -5
show='findmnt -M /harness -no SOURCE,FSTYPE,OPTIONS | sed "s/^/HH_V findmnt /"; tr " " "\n" < /proc/cmdline | grep -E "^proxenos\.(disk|tmpfs|mount)" | sed "s/^/HH_V token /"; echo "HH_V e2fs=$(dpkg-query -W -f "\${Version}/\${Installed-Size}KiB" e2fsprogs 2>&1) blk=$(ls /sys/block | tr "\n" " ") nproc=$(nproc) mem=$(grep MemTotal /proc/meminfo | tr -s " " _)"'
img_retire verify-pre
arm_cfg img
vlaunch V1-img "" 180000 "$(mkstep img /harness ext4 v)
$show"
vlaunch V2-img-old "" 180000 "$(mkstep img /harness ext4 v)
$show"
arm_cfg img token=off
vlaunch V3-tokenoff "" 120000 "$(mkstep img /harness ext4 v)
echo HH_V SHOULD_NOT_PRINT"
vlaunch V3b-tokenoff-fsckn "" 120000 "$(mkstep fsckn /harness virtiofs v)
$show
e2fsck -fn /dev/vdb > /tmp/f.out 2>&1; echo \"HH_V fsckn rc=\$?\"; tail -3 /tmp/f.out | sed 's/^/HH_V fsck /'"
arm_cfg vfs
vlaunch V4-vfs "" 180000 "$(mkstep vfs /harness virtiofs v)
$show"
echo "VFS dir: $(vfs_dir)"
echo "VMS_LEFT $(my_vms)" | tee -a "$RUN/hh.log"
grep -h "splice_image" "$RUN/proxd.1.log" | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-260 | tail -8
