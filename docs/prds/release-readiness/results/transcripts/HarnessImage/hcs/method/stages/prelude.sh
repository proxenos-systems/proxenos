# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# harness-image stage prelude, HCS edition (substituted per arm by the runner); the FC method's, plus HH_DISK.
set -u
ARM=__ARM__; R=__ROOT__; EXPECT=__FS__; REP=__REP__; CC=__CC__; PI=__PI__
export HOME="$R/home" TMPDIR="$R/home" npm_config_prefix="$R/home/.npm-global"
export PATH="$R/home/.npm-global/bin:$PATH"
export npm_config_update_notifier=false npm_config_fund=false npm_config_audit=false
# -M: R itself must be a mountpoint (the rootfs is ext4 too); an image arm must be the second block device.
fs=$(findmnt -no FSTYPE -M "$R" 2>/dev/null | head -1); src=$(findmnt -no SOURCE -M "$R" 2>/dev/null | head -1)
case "$fs" in $EXPECT) ;; *) echo "HH_WRONG_FS arm=$ARM fs=$fs src=$src want=$EXPECT"; exit 97;; esac
case "$EXPECT:$src" in ext4:/dev/vdb|ext4:/dev/sdb|tmpfs:*|9p:*|virtiofs:*|btrfs:*|apfs:*) ;; *) echo "HH_WRONG_FS arm=$ARM fs=$fs src=$src want=$EXPECT"; exit 97;; esac
mkdir -p "$HOME"
echo "HH_FS arm=$ARM rep=$REP $(findmnt -no SOURCE,FSTYPE,OPTIONS -T "$R" | head -1)"
# HCS edition: the image is SCSI LUN 1 = /dev/sdb; /run is read-only rootfs there, so the
# splice's disk report falls back to /dev/.proxenos-disk.txt.
[ -r /sys/block/sdb/queue/write_cache ] && echo "HH_BLK arm=$ARM rep=$REP write_cache=$(tr ' ' _ < /sys/block/sdb/queue/write_cache) discard_max=$(cat /sys/block/sdb/queue/discard_max_bytes)"
for f in /run/proxenos/proxenos-disk.txt /dev/.proxenos-disk.txt; do [ -r "$f" ] && echo "HH_DISK arm=$ARM rep=$REP $(cat "$f")" && break; done
now() { date +%s%N; }
ms() { echo $(( ($2 - $1) / 1000000 )); }
hh() { echo "HH arm=$ARM rep=$REP $*"; }
export DISABLE_AUTOUPDATER=1
hh w=df $(df -k "$R" | awk 'NR==2{print "used_kib="$3" avail_kib="$4}')
# chk TOOL: the harness binary must resolve under this arm's HOME (never the recipe's /harness/.npm-global copy).
chk() { p=$(readlink -f "$(command -v "$1" 2>/dev/null)" 2>/dev/null); case "$p" in "$R/home/"*) hh w=resolve tool=$1 ok=1;; *) hh w=resolve tool=$1 ok=0 path=$p; return 1;; esac; }
