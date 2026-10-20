# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# fsck-n: a read-only e2fsck of the image's device at the end of a launch (remount ro when possible).
cd /; sync
dev=$(findmnt -no SOURCE -T "$R")
if mount -o remount,ro "$R" 2>/dev/null; then how=ro; else how=live; fi
e2fsck -fn "$dev" > /dev/.hh-fsckn.out 2>&1; rc=$?
[ $how = ro ] && mount -o remount,rw "$R"
hh w=fsckn how=$how dev=$dev result=$([ $rc -eq 0 ] && echo PASS || echo FAIL) fsck_rc=$rc
tail -3 /dev/.hh-fsckn.out | sed "s/^/HH_FSCKN arm=$ARM rep=$REP /"
