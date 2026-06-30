#!/usr/bin/env bash
# Build the pinned Linux kernel (bzImage) for the Proxenos Windows HCS guest
# (v1.0/phase-12 M12.5a).
#
# The Windows guest needs the `hv_sock` transport built in -- distinct from the
# `CONFIG_VIRTIO_VSOCKETS` the macOS/Linux guests use. ADR 0013 (Stage B)
# proved a from-source `linux-6.6` defconfig + the delta below boots a custom
# guest under HCS and reaches the host (bzImage sha256 45a099d6...). This
# reproduces that kernel so the embedded Windows guest is self-contained and
# WSL2-independent (the daemon ships its own kernel, not the host's WSL2 copy).
#
# Run MANUALLY on a Linux box with a container engine (typically Odin via
# podman) -- a Windows host cannot build a Linux kernel. `build.sh` invokes
# this if `$OUT_DIR/bzImage` is absent, then packs bzImage + initrd.img into
# the embedded `proxenos-windows-guest.tar.zst`.
#
# Inputs (env, optional):
#   OUT_DIR         -- where to drop bzImage          (default: $SCRIPT_DIR/out)
#   KERNEL_VERSION  -- linux-X.Y.Z to build           (default: 6.6.87, the LTS
#                      series ADR 0013 Stage B validated; WSL2 ref was 6.6.87)
#
# Output:
#   $OUT_DIR/bzImage  -- the x86_64 kernel HCS loads via
#                        LinuxKernelDirect.KernelFilePath. SHA-256 recorded to
#                        stdout (the doc baseline pin; the runtime net is the
#                        windows_guest_image .hash sentinel over the archive).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
KERNEL_VERSION="${KERNEL_VERSION:-6.6.87}"
mkdir -p "$OUT_DIR"

log() { echo "build-windows-kernel: $*" >&2; }

if command -v podman >/dev/null 2>&1; then
    ENGINE=podman
elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
else
    log "neither podman nor docker in PATH (on Fedora/Bazzite: it's preinstalled)"
    exit 1
fi

log "[1/2] building linux-$KERNEL_VERSION bzImage (hv_sock delta) in $ENGINE"
# Deterministic-ish kernel build: pinned version, fixed build user/host/timestamp
# (KBUILD_BUILD_*). The `:z` relabel lets rootless podman write the host volume
# (the SELinux denial that bites on Fedora/Bazzite otherwise).
"$ENGINE" run --rm --platform linux/amd64 \
    -v "$OUT_DIR:/out:z" \
    -e "KERNEL_VERSION=$KERNEL_VERSION" \
    debian:trixie-slim \
    bash -c '
        set -euo pipefail
        export DEBIAN_FRONTEND=noninteractive
        export KBUILD_BUILD_TIMESTAMP="@0"
        export KBUILD_BUILD_USER=proxenos
        export KBUILD_BUILD_HOST=proxenos-guest-build
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends \
            build-essential flex bison bc libelf-dev libssl-dev \
            cpio xz-utils curl ca-certificates kmod >/dev/null
        cd /tmp
        V="$KERNEL_VERSION"
        SERIES="v${V%%.*}.x"
        log() { echo "  kernel: $*" >&2; }
        log "fetching linux-$V.tar.xz ($SERIES)"
        curl -fsSL -o linux.tar.xz \
            "https://cdn.kernel.org/pub/linux/kernel/${SERIES}/linux-${V}.tar.xz"
        tar -xf linux.tar.xz
        cd "linux-$V"
        # x86_64 defconfig already carries HYPERVISOR_GUEST / PARAVIRT / VSOCKETS
        # / SERIAL_8250 / BLK_DEV_INITRD+RD_GZIP / DEVTMPFS(_MOUNT); the load-bearing
        # delta (vs the AVF/Linux guests) is HYPERV + HYPERV_VSOCKETS (the hv_sock
        # transport) + the 8250 console for COM0. Enable the full set defensively.
        make defconfig
        ./scripts/config \
            --enable CONFIG_HYPERV \
            --enable CONFIG_HYPERVISOR_GUEST \
            --enable CONFIG_PARAVIRT \
            --enable CONFIG_VSOCKETS \
            --enable CONFIG_HYPERV_VSOCKETS \
            --enable CONFIG_SERIAL_8250 \
            --enable CONFIG_SERIAL_8250_CONSOLE \
            --enable CONFIG_BLK_DEV_INITRD \
            --enable CONFIG_RD_GZIP \
            --enable CONFIG_DEVTMPFS \
            --enable CONFIG_DEVTMPFS_MOUNT
        make olddefconfig
        # Fail loudly if the load-bearing option did not stick (a kernel without
        # HYPERV_VSOCKETS cannot reach the host -- the whole point).
        if ! grep -q "^CONFIG_HYPERV_VSOCKETS=y" .config; then
            echo "FATAL: CONFIG_HYPERV_VSOCKETS did not enable" >&2
            exit 1
        fi
        log "compiling bzImage (-j$(nproc))"
        make -j"$(nproc)" bzImage >/dev/null
        cp arch/x86/boot/bzImage /out/bzImage
        log "done"
    ' >&2

SIZE=$(stat -c %s "$OUT_DIR/bzImage")
if command -v sha256sum >/dev/null 2>&1; then
    SHA=$(sha256sum "$OUT_DIR/bzImage" | cut -d' ' -f1)
else
    SHA=$(shasum -a 256 "$OUT_DIR/bzImage" | cut -d' ' -f1)
fi
log "[2/2] ok -> $OUT_DIR/bzImage ($SIZE bytes, linux-$KERNEL_VERSION)"
log "  sha256 = $SHA"
echo "$SHA  bzImage ($SIZE bytes, linux-$KERNEL_VERSION)"
