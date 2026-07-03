#!/bin/bash
# peer-box-setup.sh — PEER BOX provisioning + the relay-forcing UDP firewall
# (byzantion/1.1, M1.1 Stage B).
#
#   peer-box-setup.sh setup        # once, as root: deps + ssh-only firewall
#   peer-box-setup.sh block-udp    # the forcing rule: drop ALL UDP except DNS
#   peer-box-setup.sh unblock-udp  # remove the forcing rule
#   peer-box-setup.sh status       # show the current UDP posture
#
# The peer runs a prebuilt `proxd-mesh-probe` (cross-built elsewhere, scp'd in
# — see the README "Stage B"); the box carries no build toolchain.
#
# With the block ON, direct QUIC between peers is physically impossible
# (QUIC = UDP) and the TCP-only relay is the sole path — this is the
# DISCHARGING direct-path-block mechanism (`--force udp-firewall`), unlike the
# Stage-A path-selector which only pins app data. DNS (:53) stays open so the
# box still resolves names; conntrack lets the replies back in.
set -euo pipefail

CHAIN=M11_UDP_BLOCK

setup() {
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    # iptables: the UDP block below (Debian 13 defaults to nftables; the
    # iptables package provides the iptables-nft shim these rules use).
    # tcpdump: optional peer-vantage corroboration. No compiler/protoc/swap —
    # the box only runs a prebuilt binary.
    apt-get install -y iptables ufw tcpdump ca-certificates
    ufw --force reset
    ufw default deny incoming
    ufw default allow outgoing
    ufw allow 22/tcp
    ufw --force enable
    echo "peer box provisioned (ssh-only inbound; UDP block is a separate step)"
}

# BOTH stacks, always: the Hetzner boxes are dual-stack, and an IPv4-only
# block leaves the direct QUIC path wide open over IPv6 — found live in the
# Stage-B H3c run (a same-box load reported 279 MB/s at 1% relay CPU; the
# v6-escaped "direct" path gave itself away by arithmetic). The forcing
# argument is only airtight when v4 AND v6 UDP are dropped.
FW="iptables ip6tables"

block_udp() {
    unblock_udp || true
    for fw in $FW; do
        "$fw" -N "$CHAIN"
        "$fw" -A "$CHAIN" -p udp --dport 53 -j ACCEPT
        "$fw" -A "$CHAIN" -p udp --sport 53 -j ACCEPT
        "$fw" -A "$CHAIN" -p udp -j DROP
        "$fw" -I OUTPUT 1 -p udp -j "$CHAIN"
        "$fw" -I INPUT 1 -p udp -j "$CHAIN"
    done
    echo "UDP blocked v4+v6 (except DNS): direct QUIC is impossible; the relay (TCP 443) is the only path"
}

unblock_udp() {
    for fw in $FW; do
        "$fw" -D OUTPUT -p udp -j "$CHAIN" 2>/dev/null || true
        "$fw" -D INPUT -p udp -j "$CHAIN" 2>/dev/null || true
        "$fw" -F "$CHAIN" 2>/dev/null || true
        "$fw" -X "$CHAIN" 2>/dev/null || true
    done
    echo "UDP block removed (v4+v6)"
}

status() {
    for fw in $FW; do
        if "$fw" -L "$CHAIN" -n &>/dev/null; then
            echo "UDP block ($fw): ON"
            "$fw" -L "$CHAIN" -n -v
        else
            echo "UDP block ($fw): off"
        fi
    done
}

case "${1:-}" in
setup) setup ;;
block-udp) block_udp ;;
unblock-udp) unblock_udp ;;
status) status ;;
*)
    echo "usage: $0 setup|block-udp|unblock-udp|status" >&2
    exit 2
    ;;
esac
