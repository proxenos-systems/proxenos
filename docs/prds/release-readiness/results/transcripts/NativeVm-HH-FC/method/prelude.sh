# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# nativevm-hh stage prelude (substituted per arm by the runner).
set -u
ARM=__ARM__; R=__ROOT__; EXPECT=__FS__; REP=__REP__; CC=__CC__; PI=__PI__
export HOME="$R/home" TMPDIR="$R/home" npm_config_prefix="$R/home/.npm-global"
export PATH="$R/home/.npm-global/bin:$PATH"
export npm_config_update_notifier=false npm_config_fund=false npm_config_audit=false
mkdir -p "$HOME"
fs=$(findmnt -no FSTYPE -T "$R" 2>/dev/null | head -1)
case "$fs" in $EXPECT) ;; *) echo "HH_WRONG_FS arm=$ARM fs=$fs want=$EXPECT"; exit 97;; esac
echo "HH_FS arm=$ARM rep=$REP $(findmnt -no FSTYPE,OPTIONS -T "$R" | head -1)"
now() { date +%s%N; }
ms() { echo $(( ($2 - $1) / 1000000 )); }
hh() { echo "HH arm=$ARM rep=$REP $*"; }
export DISABLE_AUTOUPDATER=1
hh w=df $(df -k "$R" | awk 'NR==2{print "used_kib="$3" avail_kib="$4}')
# chk TOOL: the harness binary must resolve under this arm's HOME (never the /harness copy).
chk() { p=$(readlink -f "$(command -v "$1" 2>/dev/null)" 2>/dev/null); case "$p" in "$R/home/"*) hh w=resolve tool=$1 ok=1;; *) hh w=resolve tool=$1 ok=0 path=$p; return 1;; esac; }
