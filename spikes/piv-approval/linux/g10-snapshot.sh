#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# ONE G10 reading on odin-dev: what logind reports for the uid, what the user
# manager carries, what proxd (the `proxenos-dogfood` user service) and this
# process inherited, which sockets under /run/user/<uid> connect, and the
# candidate check's verdict (g10-check.sh). Read-only.
set -u
here=$(cd "$(dirname "$0")" && pwd)
uid=$(id -u)
rt=/run/user/$uid
names='^(DISPLAY|WAYLAND_DISPLAY|XDG_RUNTIME_DIR|DBUS_SESSION_BUS_ADDRESS)='
connects() {
    python3 -I -c 'import socket,sys
s=socket.socket(socket.AF_UNIX); s.settimeout(1)
try:
    s.connect(sys.argv[1]); print("connects")
except Exception as e:
    print("refuses:", type(e).__name__)' "$1" 2>/dev/null
}
echo "=== reading $(date -u +%FT%TZ) (uptime $(cut -d' ' -f1 /proc/uptime)s) by pid $$"
echo "--- loginctl list-sessions"
loginctl list-sessions --no-legend 2>&1
for id in $(loginctl list-sessions --no-legend 2>/dev/null | awk -v u="$uid" '$2==u {print $1}'); do
    p=$(loginctl show-session "$id" -p Id -p Type -p Remote -p State -p LockedHint -p Leader -p Seat -p Class -p Service -p Display -p VTNr 2>&1 | tr '\n' ' ')
    leader=$(printf '%s' "$p" | sed -n 's/.*Leader=\([0-9]*\).*/\1/p')
    owner=$(stat -c %U "/proc/$leader" 2>/dev/null || echo unreadable)
    comm=$(cat "/proc/$leader/comm" 2>/dev/null || echo unreadable)
    # grep -c exits 1 on a zero count; readability is the next line's test.
    lw=$({ tr '\0' '\n' <"/proc/$leader/environ"; } 2>/dev/null | grep -cE '^WAYLAND_DISPLAY=') || :
    [ -r "/proc/$leader/environ" ] || lw=unreadable
    echo "session $p leader_owner=$owner leader_comm=$comm leader_env_wayland_display=$lw"
done
echo "--- systemctl --user show-environment"
systemctl --user show-environment 2>&1 | grep -E "$names" || echo "(none of the four)"
echo "--- proxd (proxenos-dogfood) inherited"
pid=$(systemctl --user show -p MainPID --value proxenos-dogfood.service 2>/dev/null)
if [ -n "$pid" ] && [ "$pid" != 0 ]; then
    echo "pid $pid started $(ps -o lstart= -p "$pid" 2>/dev/null)"
    tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | grep -E "$names" || echo "(none of the four)"
else
    echo "(not running)"
fi
echo "--- this reader inherited"
env | grep -E "$names" || echo "(none of the four)"
echo "--- $rt"
for s in "$rt"/wayland-* "$rt"/bus /tmp/.X11-unix/X*; do
    [ -e "$s" ] || continue
    case "$s" in *.lock) echo "$s (lock)"; continue ;; esac
    echo "$s $(connects "$s")"
done
echo "--- candidate check: $("$here/g10-check.sh")"
