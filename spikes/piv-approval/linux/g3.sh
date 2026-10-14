#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G3 on odin-dev, run over SSH: can a `systemctl --user` service (proxd's
# environment) reach pcscd and the pinned card? Three readings of the same
# read-only `piv-spike info`:
#   (a) from this SSH session itself;
#   (b) from a transient unit of the user manager (`systemd-run --user`), the
#       environment proxd runs in;
#   (c) `token_busy`: scdaemon holding the card (`gpg --card-status` starts it
#       and it opens the reader), then (b) again; scdaemon killed after.
# The pcscd/polkit journal lines for the window are printed last. The dock
# must be OFF odin for (c): scdaemon takes the first reader it finds.
#
#   linux/g3.sh --serial 39070350 --bin <piv-spike> [--busy]
set -u
serial="" bin="" busy=0
while [ $# -gt 0 ]; do
    case "$1" in
    --serial) serial=$2; shift 2 ;;
    --bin) bin=$2; shift 2 ;;
    --busy) busy=1; shift ;;
    *) echo "g3.sh: unknown argument $1" >&2; exit 64 ;;
    esac
done
[ -n "$serial" ] || { echo "refusing to start: no --serial" >&2; exit 64; }
[ -x "$bin" ] || { echo "--bin <piv-spike>" >&2; exit 64; }
since=$(date '+%Y-%m-%d %H:%M:%S')
echo "== $(date -u +%FT%TZ) G3 on $(hostname), uid $(id -u), session ${XDG_SESSION_ID:-none}"
loginctl show-session "${XDG_SESSION_ID:-}" -p Type -p Remote -p State -p Class 2>/dev/null | tr '\n' ' '; echo
echo "== (a) from the SSH session"
# The exit status is the binary's, not head's (no pipefail in sh).
o=$("$bin" info --serial "$serial"); rc=$?; printf '%s\n' "$o" | head -12; echo "exit=$rc"
echo "== (b) from systemd-run --user (the user manager's environment)"
o=$(systemd-run --user --wait --pipe --collect --quiet "$bin" info --serial "$serial"); rc=$?
printf '%s\n' "$o" | head -12; echo "exit=$rc"
if [ "$busy" = 1 ]; then
    echo "== (c) scdaemon holding the card"
    gpg --card-status 2>&1 | head -6
    pgrep -a scdaemon || echo "(no scdaemon)"
    o=$(systemd-run --user --wait --pipe --collect --quiet "$bin" info --serial "$serial"); rc=$?
    printf '%s\n' "$o" | head -6; echo "exit=$rc"
    gpgconf --kill scdaemon
    echo "scdaemon killed"
fi
echo "== journal (pcscd, polkit) since $since"
journalctl --no-pager -q --since "$since" -t pcscd -t polkitd -t polkit 2>/dev/null | tail -30
