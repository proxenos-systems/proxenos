#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# FC follow-up: each archived W7/W8 image (a sparse copy) gets the product's boot preen (e2fsck -p: journal replay) and then a forced read-only check, unmounted.
export RUN="$HOME/fleet/harness-image/runs/r1"
source "$HOME/fleet/harness-image/runner.sh"
daemon_start
for src in w8a-1-pre w8a-2-pre w8c-pre loss-imgu-1-pre; do
  P=$(img_path); [ -e "$P" ] && mv "$P" "$RUN/img-archive/fsck2-displaced-$src.img"
  cp --sparse=always "$RUN/img-archive/$src.img" "$P"; chmod 600 "$P"
  arm_cfg imgu token=off
  vlaunch FSCK2-$src "" 120000 "$(mkstep fsckn /harness tmpfs fsck2)
out=\$(e2fsck -p /dev/vdb 2>&1); rc=\$?; echo \"HH arm=fsck2 rep=$src w=fsck2_preen fsck_rc=\$rc\"; printf '%s\n' \"\$out\" | tail -2 | sed 's/^/HH_FSCK2 /'
out=\$(e2fsck -fn /dev/vdb 2>&1); rc=\$?; echo \"HH arm=fsck2 rep=$src w=fsck2_check fsck_rc=\$rc result=\$([ \$rc -eq 0 ] && echo PASS || echo FAIL)\"; printf '%s\n' \"\$out\" | tail -3 | sed 's/^/HH_FSCK2 /'"
  mv "$P" "$RUN/img-archive/fsck2-$src.img"
done
arm_cfg imgu; daemon_stop
echo "FSCK2_DONE $(date -Is)" | tee -a "$RUN/hh.log"
