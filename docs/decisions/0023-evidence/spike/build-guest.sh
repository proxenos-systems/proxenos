#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the ADR-0023 spike guest: a linux-6.6 ELF vmlinux carrying the
# Firecracker virtio delta -- VIRTIO_MMIO (+ cmdline devices) + VIRTIO_BLK +
# VIRTIO_VSOCKETS, the virtio twin of assets/windows-guest/build-kernel.sh's
# hv_sock delta (same pinned kernel series, same deterministic-ish KBUILD env,
# same defconfig-plus-delta method) -- plus a 32 MiB read-only ext4 rootdisk
# whose /init is the static spike PID-1 (guest-init.c).
#
# Firecracker's x86_64 boot-source takes the uncompressed ELF `vmlinux`, not a
# bzImage -- the one output-format difference from the Windows-guest script.
#
# Run on a Linux box with a container engine (Odin via podman).
#
# Inputs (env, optional):
#   OUT_DIR         -- artifact dir                    (default: $SCRIPT_DIR/out)
#   KERNEL_VERSION  -- linux-X.Y.Z to build            (default: 6.6.87, the LTS
#                      pin ADR 0013 Stage B validated for the HCS guest)
#
# Outputs: $OUT_DIR/vmlinux, $OUT_DIR/rootdisk.ext4 (SHA-256s to stdout).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
KERNEL_VERSION="${KERNEL_VERSION:-6.6.87}"
mkdir -p "$OUT_DIR"

log() { echo "build-spike-guest: $*" >&2; }

if command -v podman >/dev/null 2>&1; then
    ENGINE=podman
elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
else
    log "neither podman nor docker in PATH"
    exit 1
fi

log "[1/2] building linux-$KERNEL_VERSION vmlinux (virtio delta) + rootdisk in $ENGINE"
"$ENGINE" run --rm --platform linux/amd64 \
    -v "$OUT_DIR:/out:z" \
    -v "$SCRIPT_DIR:/spike:z" \
    -e "KERNEL_VERSION=$KERNEL_VERSION" \
    docker.io/library/debian:trixie-slim \
    bash -c '
        set -euo pipefail
        export DEBIAN_FRONTEND=noninteractive
        export KBUILD_BUILD_TIMESTAMP="@0"
        export KBUILD_BUILD_USER=proxenos
        export KBUILD_BUILD_HOST=proxenos-guest-build
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends \
            build-essential flex bison bc libelf-dev libssl-dev \
            curl ca-certificates e2fsprogs kmod >/dev/null
        cd /tmp
        V="$KERNEL_VERSION"
        SERIES="v${V%%.*}.x"
        log() { echo "  kernel: $*" >&2; }
        log "fetching linux-$V.tar.xz ($SERIES)"
        curl -fsSL -o linux.tar.xz \
            "https://cdn.kernel.org/pub/linux/kernel/${SERIES}/linux-${V}.tar.xz"
        tar -xf linux.tar.xz
        cd "linux-$V"
        # x86_64 defconfig already carries VIRTIO_PCI/VIRTIO_BLK/VSOCKETS-adjacent
        # bits, SERIAL_8250, DEVTMPFS(_MOUNT), EXT4, TMPFS; the load-bearing delta
        # for Firecracker is VIRTIO_MMIO (+ cmdline devices -- Firecracker exposes
        # its virtio devices over MMIO, announced via kernel cmdline) and
        # VIRTIO_VSOCKETS (the vsock transport). Enable the full set defensively.
        make defconfig
        ./scripts/config \
            --enable CONFIG_KVM_GUEST \
            --enable CONFIG_PARAVIRT \
            --enable CONFIG_VIRTIO_MMIO \
            --enable CONFIG_VIRTIO_MMIO_CMDLINE_DEVICES \
            --enable CONFIG_VIRTIO_BLK \
            --enable CONFIG_VSOCKETS \
            --enable CONFIG_VIRTIO_VSOCKETS \
            --enable CONFIG_EXT4_FS \
            --enable CONFIG_SERIAL_8250 \
            --enable CONFIG_SERIAL_8250_CONSOLE \
            --enable CONFIG_DEVTMPFS \
            --enable CONFIG_DEVTMPFS_MOUNT \
            --enable CONFIG_TMPFS
        make olddefconfig
        # Fail loudly if a load-bearing option did not stick (a kernel without
        # virtio-mmio or virtio-vsock cannot see its disk or reach the host).
        for opt in CONFIG_VIRTIO_MMIO CONFIG_VIRTIO_BLK CONFIG_VIRTIO_VSOCKETS; do
            if ! grep -q "^${opt}=y" .config; then
                echo "FATAL: ${opt} did not enable" >&2
                exit 1
            fi
        done
        log "compiling vmlinux (-j$(nproc))"
        make -j"$(nproc)" vmlinux >/dev/null
        cp vmlinux /out/vmlinux
        log "building static spike init + rootdisk"
        gcc -static -O2 -o /tmp/init /spike/guest-init.c
        mkdir -p /tmp/root/dev /tmp/root/proc /tmp/root/tmp
        cp /tmp/init /tmp/root/init
        rm -f /out/rootdisk.ext4
        truncate -s 32M /out/rootdisk.ext4
        mkfs.ext4 -q -F -d /tmp/root /out/rootdisk.ext4
        log "done"
    ' >&2

log "[2/2] artifacts:"
for f in vmlinux rootdisk.ext4; do
    SIZE=$(stat -c %s "$OUT_DIR/$f" 2>/dev/null || stat -f %z "$OUT_DIR/$f")
    SHA=$(sha256sum "$OUT_DIR/$f" 2>/dev/null | cut -d' ' -f1 \
        || shasum -a 256 "$OUT_DIR/$f" | cut -d' ' -f1)
    echo "$SHA  $f ($SIZE bytes, linux-$KERNEL_VERSION)"
done
