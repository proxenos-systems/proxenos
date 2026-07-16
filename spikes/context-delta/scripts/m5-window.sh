#!/usr/bin/env bash
# m5-window.sh — context-delta spike M5 link-condition toggles (Odin).
# Run AS ROOT: sudo ~/workspace/m5-window.sh <a-on|b-on|off|status>
#
# Window A (a-on): cellular netem on eno1 (rate 2mbit, delay 70ms ±10ms)
#                  + the dual-stack all-UDP-except-DNS block (relay-forced —
#                  the recorded M1.1 lesson: v4 AND v6, else the direct path
#                  escapes over IPv6).
# Window B (b-on): UDP unblocked (direct path possible), netem KEPT — the
#                  direct-path comparison arm runs under identical shaping.
# off:             everything removed (teardown).
#
# tc runs from a one-shot alpine container in the host netns (NET_ADMIN) —
# no rpm-ostree layering; nothing persists (--rm). sch_netem is host-kernel.
# The exact netem line (recorded in every evidence header):
#   tc qdisc add dev eno1 root netem rate 2mbit delay 70ms 10ms

set -euo pipefail

IF=eno1
TC_IMG=docker.io/library/alpine:latest

tc_run() {
  podman run --rm --network=host --cap-add=NET_ADMIN "$TC_IMG" \
    sh -c "apk add -q iproute2 && tc $*"
}

udp_rule() { # $1 = -I|-D
  iptables  "$1" OUTPUT -p udp ! --dport 53 -j DROP
  iptables  "$1" INPUT  -p udp ! --sport 53 -j DROP
  ip6tables "$1" OUTPUT -p udp ! --dport 53 -j DROP
  ip6tables "$1" INPUT  -p udp ! --sport 53 -j DROP
  # Loopback exemption ABOVE the drops (-I stacks): loopback UDP traverses
  # OUTPUT and INPUT too, so without this the systemd-resolved stub at
  # 127.0.0.53 is unreachable (replies: sport 53 -> random dport die on the
  # OUTPUT rule) and iroh can't resolve the relay name. Loopback can't leak
  # to the direct path — eno1 UDP stays fully dropped.
  iptables  "$1" OUTPUT -o lo -j ACCEPT
  iptables  "$1" INPUT  -i lo -j ACCEPT
  ip6tables "$1" OUTPUT -o lo -j ACCEPT
  ip6tables "$1" INPUT  -i lo -j ACCEPT
}

case "${1:-}" in
  a-on)
    modprobe sch_netem
    tc_run "qdisc add dev $IF root netem rate 2mbit delay 70ms 10ms"
    udp_rule -I
    echo WINDOW_A_ON
    ;;
  b-on)
    udp_rule -D || true
    echo WINDOW_B_ON # netem kept; UDP open (direct path possible)
    ;;
  off)
    udp_rule -D 2>/dev/null || true
    tc_run "qdisc del dev $IF root" || true
    echo WINDOW_OFF
    ;;
  fix-lo)
    # Retro-fix for a window opened by the pre-fix a-on (adds only the
    # loopback exemption above the already-installed drops).
    iptables  -I OUTPUT -o lo -j ACCEPT
    iptables  -I INPUT  -i lo -j ACCEPT
    ip6tables -I OUTPUT -o lo -j ACCEPT
    ip6tables -I INPUT  -i lo -j ACCEPT
    echo LO_EXEMPTED
    ;;
  status)
    tc_run "qdisc show dev $IF"
    iptables -S | grep -c "udp" || true
    ip6tables -S | grep -c "udp" || true
    ;;
  *)
    echo "usage: sudo $0 a-on|b-on|off|status" >&2
    exit 2
    ;;
esac
