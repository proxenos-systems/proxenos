#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Smoke: daemon up on scratch; versions; each arm sees its fs; disk report; the token-off sabotage.
export RUN="$HOME/fleet/harness-image/runs/smoke"; mkdir -p "$RUN"
source "$HOME/fleet/harness-image/runner.sh"
daemon_start
TC recipe list | jq -c '.[] | {name, id, kind: .kind_requested}' | head
echo "pi id: $(pi_id) image: $(img_path)"
CC=probe
probe='echo "HH_PROBE node=$(node --version) npm=$(npm --version) cc_latest=$(npm view @anthropic-ai/claude-code version 2>&1 | tail -1) uid=$(id -u) nproc=$(nproc) mem=$(grep MemTotal /proc/meminfo | tr -s " ") e2fs=$(dpkg-query -W -f "\${Version}/\${Installed-Size}KiB" e2fsprogs 2>&1) blk=$(ls /sys/block | tr "\n" " ") vdb_ro=$(cat /sys/block/vdb/ro 2>&1)"; findmnt | grep -E "harness|workspace" | sed "s/^/HH_MNT /"'
img_retire smoke-pre
ctl mode=on "image=$(img_path)" cache=Unsafe attach=fd nocow=1 lazy=1
vlaunch smoke_img "" 180000 "$(mkstep img /harness ext4 0)
$probe
echo hello > \$HOME/smoke.txt"
imgsz smoke_img_after
vlaunch smoke_img2 "" 180000 "$(mkstep img /harness ext4 0)
cat \$HOME/smoke.txt | sed 's/^/HH_PERSIST /'"
ctl mode=on "image=$(img_path)" cache=Unsafe attach=fd nocow=1 lazy=1 token=off
vlaunch smoke_tokenoff "" 120000 "$(mkstep img /harness ext4 0)
echo SHOULD_NOT_PRINT"
ctl mode=off
vlaunch smoke_tmpfs "" 180000 "$(mkstep tmpfs /harness tmpfs 0)
$probe"
echo "VMMS_LEFT $(my_vmms | wc -l)"
grep -i "splice_image\|warn\|error" "$RUN/proxd.1.log" | tail -20
