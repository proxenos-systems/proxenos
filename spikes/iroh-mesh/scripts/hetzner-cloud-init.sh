#!/bin/bash
# hetzner-cloud-init.sh — RELAY BOX provisioning (byzantion/1.1, M1.1).
#
# Paste as the "cloud-init user data" when creating the Hetzner instance (it
# accepts a plain shell script), or run once as root on a fresh Debian box.
# The box carries NO build toolchain: `relay-server` is cross-built elsewhere
# and the binary + config + membership snapshot arrive by scp afterwards (see
# the spike README "Stage B"). This keeps the standing-infra relay box lean.
#
# Posture:
#   - firewall: 22/tcp (ssh) + 80/tcp (ACME/probe) + 443/tcp (relay TLS) ONLY.
#     Port 7842 (QUIC addr discovery) stays CLOSED — the relay is TCP-only by
#     design (see relay-config.toml.tmpl).
#   - the relay runs as an unprivileged user with CAP_NET_BIND_SERVICE; it
#     cannot start without the root-pub + snapshot (never an open relay).
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update
# ufw: the host firewall below. tcpdump: optional relay-vantage zero-n0
# corroboration (the gate's pcap is captured Mac-side). ca-certificates: the
# ACME client validates Let's Encrypt's own chain. No compiler/protoc/swap —
# the box only runs a prebuilt binary.
apt-get install -y ufw tcpdump ca-certificates

# --- the relay user + directories -----------------------------------------
id proxenos &>/dev/null || useradd --create-home --shell /bin/bash proxenos
install -d -o proxenos -g proxenos /etc/proxenos-relay
install -d -o proxenos -g proxenos /var/lib/proxenos-relay
install -d -o proxenos -g proxenos /home/proxenos/bin

# --- firewall ---------------------------------------------------------------
ufw --force reset
ufw default deny incoming
ufw default allow outgoing
ufw allow 22/tcp
ufw allow 80/tcp
ufw allow 443/tcp
ufw --force enable

# --- systemd unit -----------------------------------------------------------
# Enabled now; starts (and stays up) once the deploy loop has delivered
# /home/proxenos/bin/relay-server + /etc/proxenos-relay/{relay-config.toml,
# root-pub.sec1,snapshot.bin}. SIGHUP = immediate snapshot re-read.
cat > /etc/systemd/system/proxenos-relay.service <<'EOF'
[Unit]
Description=Proxenos self-hosted iroh relay (access-controlled; byzantion/1.1)
After=network-online.target
Wants=network-online.target

[Service]
User=proxenos
Group=proxenos
ExecStart=/home/proxenos/bin/relay-server --config /etc/proxenos-relay/relay-config.toml
ExecReload=/bin/kill -HUP $MAINPID
Restart=on-failure
RestartSec=2
# 80/443 as an unprivileged user.
AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
NoNewPrivileges=yes
ProtectSystem=strict
ReadWritePaths=/var/lib/proxenos-relay
ProtectHome=read-only
PrivateTmp=yes

[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl enable proxenos-relay.service

echo "relay box provisioned; deliver relay-server + config + artifacts, then:"
echo "  systemctl start proxenos-relay"
