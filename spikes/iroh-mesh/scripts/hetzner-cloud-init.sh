#!/bin/bash
# hetzner-cloud-init.sh — RELAY BOX provisioning (byzantion/1.1, M1.1).
#
# Paste as the "cloud-init user data" when creating the Hetzner instance (it
# accepts a plain shell script), or run once as root on a fresh Debian/Ubuntu
# box. It prepares the box; the relay binary, config, and membership
# artifacts arrive afterwards via the rsync deploy loop in the spike README.
#
# Posture:
#   - firewall: 22/tcp (ssh) + 80/tcp (ACME/probe) + 443/tcp (relay TLS) ONLY.
#     Port 7824 (QUIC addr discovery) stays CLOSED — the relay is TCP-only by
#     design (see relay-config.toml.tmpl).
#   - the relay runs as an unprivileged user with CAP_NET_BIND_SERVICE; it
#     cannot start without the root-pub + snapshot (never an open relay).
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update
# build-essential + protobuf-compiler: the spike builds on-box (proxenos-proto
# runs protoc at build time). tcpdump: the zero-n0 evidence capture.
apt-get install -y build-essential curl protobuf-compiler pkg-config \
    tcpdump jq ufw rsync

# --- the relay user + directories -----------------------------------------
id proxenos &>/dev/null || useradd --create-home --shell /bin/bash proxenos
install -d -o proxenos -g proxenos /etc/proxenos-relay
install -d -o proxenos -g proxenos /var/lib/proxenos-relay
install -d -o proxenos -g proxenos /home/proxenos/bin

# --- rust toolchain for the on-box build ----------------------------------
if ! sudo -u proxenos test -x /home/proxenos/.cargo/bin/cargo; then
    sudo -u proxenos sh -c \
        'curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal'
fi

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
