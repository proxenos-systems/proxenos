#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Decision 6's CANDIDATE live-session check, as the spike reads it (G10
# chooses among its steps; the fail-closed fallback is fixed). Prints ONE
# verdict line plus the four names it would hand a prompt:
#
#   READY step=<1|2> DISPLAY=… WAYLAND_DISPLAY=… XDG_RUNTIME_DIR=… DBUS_SESSION_BUS_ADDRESS=…
#   session_locked <why> | pin_required <why>
#
# The one-session rule: among the uid's seat-bound graphical sessions
# (Type=x11|wayland, Remote=no, a Seat) whose State is not `closing`, there
# must be EXACTLY ONE and it must be `active`. Then (1) the user manager's
# imported environment, if its socket connects; else (2) the X11 session's
# Display, or exactly one connecting wayland-* socket under /run/user/<uid>.
set -u
uid=$(id -u)
rt=/run/user/$uid
connects() {
    python3 -I -c 'import socket,sys
s=socket.socket(socket.AF_UNIX); s.settimeout(1)
try:
    s.connect(sys.argv[1]); print("yes")
except Exception as e:
    print("no")' "$1" 2>/dev/null
}
graphical="" n=0 active=""
for id in $(loginctl list-sessions --no-legend 2>/dev/null | awk -v u="$uid" '$2==u {print $1}'); do
    props=$(loginctl show-session "$id" -p Type -p Remote -p State -p Seat -p LockedHint -p Display 2>/dev/null)
    get() { printf '%s\n' "$props" | sed -n "s/^$1=//p"; }
    t=$(get Type) r=$(get Remote) st=$(get State) seat=$(get Seat)
    case "$t" in x11 | wayland) ;; *) continue ;; esac
    [ "$r" = no ] && [ -n "$seat" ] && [ "$st" != closing ] || continue
    n=$((n + 1))
    graphical="$graphical $id:$st"
    [ "$st" = active ] && active=$id
done
if [ "$n" -ne 1 ] || [ -z "$active" ]; then
    echo "pin_required one-session rule: $n seat-bound graphical session(s) [${graphical# }], active=${active:-none}"
    exit 0
fi
props=$(loginctl show-session "$active" -p Type -p LockedHint -p Display)
locked=$(printf '%s\n' "$props" | sed -n 's/^LockedHint=//p')
stype=$(printf '%s\n' "$props" | sed -n 's/^Type=//p')
sdisplay=$(printf '%s\n' "$props" | sed -n 's/^Display=//p')
if [ "$locked" = yes ]; then
    echo "session_locked session $active LockedHint=yes"
    exit 0
fi
# Step 1: the user manager's imported names.
env1=$(systemctl --user show-environment 2>/dev/null)
e() { printf '%s\n' "$env1" | sed -n "s/^$1=//p"; }
D=$(e DISPLAY) W=$(e WAYLAND_DISPLAY) X=$(e XDG_RUNTIME_DIR) B=$(e DBUS_SESSION_BUS_ADDRESS)
[ -n "$X" ] || X=$rt
sock=""
if [ -n "$W" ]; then
    case "$W" in /*) sock=$W ;; *) sock=$X/$W ;; esac
elif [ -n "$D" ]; then
    # ":N.S" -> N (strip the screen BEFORE building the path: the path's own
    # ".X11-unix" holds a dot).
    dn=${D#*:}; sock=/tmp/.X11-unix/X${dn%%.*}
fi
if [ -n "$sock" ] && [ "$(connects "$sock")" = yes ]; then
    echo "READY step=1 DISPLAY=$D WAYLAND_DISPLAY=$W XDG_RUNTIME_DIR=$X DBUS_SESSION_BUS_ADDRESS=$B (session $active $stype)"
    exit 0
fi
# Step 2: the session's own Display (X11), or exactly one live wayland-*.
if [ "$stype" = x11 ] && [ -n "$sdisplay" ]; then
    sn=${sdisplay#*:}; s2=/tmp/.X11-unix/X${sn%%.*}
    if [ "$(connects "$s2")" = yes ]; then
        echo "READY step=2 DISPLAY=$sdisplay WAYLAND_DISPLAY= XDG_RUNTIME_DIR=$rt DBUS_SESSION_BUS_ADDRESS=unix:path=$rt/bus (session $active x11)"
        exit 0
    fi
fi
# The wayland-* scan is the WAYLAND session's step 2 only: an x11 session
# whose own Display does not connect is pin_required, never a live socket
# that belongs to something else (a nested compositor has no logind session).
if [ "$stype" != wayland ]; then
    echo "pin_required x11 session $active: its Display '${sdisplay:-none}' does not connect (step 1 named '${sock:-nothing}')"
    exit 0
fi
live=""
for s in "$rt"/wayland-*; do
    case "$s" in *.lock) continue ;; esac
    [ -S "$s" ] && [ "$(connects "$s")" = yes ] && live="$live ${s##*/}"
done
set -- $live
if [ $# -eq 1 ]; then
    echo "READY step=2 DISPLAY= WAYLAND_DISPLAY=$1 XDG_RUNTIME_DIR=$rt DBUS_SESSION_BUS_ADDRESS=unix:path=$rt/bus (session $active wayland; step 1 named '${sock:-nothing}')"
elif [ $# -gt 1 ]; then
    echo "pin_required two or more live wayland sockets at step 2:$live"
else
    echo "pin_required no live display socket (step 1 named '${sock:-nothing}')"
fi
