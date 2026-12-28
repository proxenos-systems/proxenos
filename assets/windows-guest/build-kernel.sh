#!/usr/bin/env bash
# Build the pinned Linux kernel (bzImage) for the Proxenos Windows HCS guest
# (v1.0/phase-12 M12.5a; byzantion/9.8 grew the shares + VHDX-rootdisk delta).
#
# The Windows guest needs the `hv_sock` transport built in -- distinct from the
# `CONFIG_VIRTIO_VSOCKETS` the macOS/Linux guests use. ADR 0013 (Stage B)
# proved, on `linux-6.6`, that a from-source defconfig + the delta below boots a
# custom guest under HCS and reaches the host. This builds that kernel's
# successor, so the embedded Windows guest is self-contained and WSL2-independent
# (the daemon ships its own kernel, not the host's WSL2 copy).
#
# Run MANUALLY on a Linux box with a container engine (typically Odin via
# podman) -- a Windows host cannot build a Linux kernel. `build.sh` invokes
# this if `$OUT_DIR/bzImage` is absent, then packs bzImage + rootdisk.vhdx into
# the embedded `proxenos-windows-guest.tar.zst`.
#
# Inputs (env, optional):
#   OUT_DIR         -- where to drop bzImage and      (default: $SCRIPT_DIR/out)
#                      bzImage.config
#   KERNEL_VERSION  -- linux-X.Y.Z to build           (default: 6.18.70, of an
#                      LTS series; the Firecracker guest's is the same)
#   KERNEL_TARBALL_SHA256 -- sha256 of linux-$KERNEL_VERSION.tar.xz. Pinned for
#                      the default version; REQUIRED when KERNEL_VERSION is
#                      overridden (the build refuses an unverified tarball).
#
# `--print-version` prints KERNEL_VERSION and builds nothing: build.sh asks it, so
# the default stands in this file alone.
#
# Downloaded inputs, pinned as in assets/firecracker-guest/build-kernel.sh:
#   - the build container: debian:trixie-slim by DIGEST, the same digest as
#     this directory's Containerfile (bump the two in lockstep).
#   - the kernel tarball: sha256-checked before extraction. That file's header
#     says where the pin comes from and how to verify it on a bump.
#   NOT pinned in an ordinary build: the apt toolchain, from the live trixie mirror
#   on build day. CI compares the bzImage with WINGUEST_BZIMAGE_SHA256 and warns when
#   it moved. A release build: as in that file.
#
# Output:
#   $OUT_DIR/bzImage  -- the x86_64 kernel HCS loads via
#                        LinuxKernelDirect.KernelFilePath. SHA-256 recorded to
#                        stdout (the doc baseline pin; the runtime net is the
#                        windows_guest_image .hash sentinel over the archive).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
KERNEL_VERSION="${KERNEL_VERSION:-6.18.70}"
if [[ "${1:-}" == "--print-version" ]]; then
    echo "$KERNEL_VERSION"
    exit 0
fi
mkdir -p "$OUT_DIR"

log() { echo "build-windows-kernel: $*" >&2; }

# The release mode (PROXENOS_GUEST_RELEASE=1). An ordinary build reads no other file
# of ours. A release build reads three, which lie in the folder above, or beside this
# script in the archive of the kernel's sources that a release publishes.
GUEST_RELEASE="" DEBIAN_SNAPSHOT="" APT_SNAPSHOT_SCRIPT=/dev/null
if [[ -n "${PROXENOS_GUEST_RELEASE:-}" ]]; then
    RELEASE_FILES="$SCRIPT_DIR/.."
    [[ ! -e "$SCRIPT_DIR/guest-release.sh" ]] || RELEASE_FILES="$SCRIPT_DIR"
    # shellcheck source=assets/guest-release.sh
    . "$RELEASE_FILES/guest-release.sh"
    guest_release_check
    APT_SNAPSHOT_SCRIPT="$RELEASE_FILES/guest-apt-snapshot.sh"
fi

# The kernel that this file builds with Debian's packages of assets/guest-snapshot,
# the same as CI's WINGUEST_BZIMAGE_SHA256 (docs/build/base-image.md).
KERNEL_SHA256=a314069d06c263c1e476eb22d1a7185802b4f32e2f4d02aadb9304750483bba0

# The build container, by digest (lockstep with ./Containerfile's Debian pin).
BUILD_IMAGE="debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979"

# linux-6.18.70.tar.xz per kernel.org's signed sha256sums.asc (see the header).
if [[ "$KERNEL_VERSION" == "6.18.70" ]]; then
    KERNEL_TARBALL_SHA256="${KERNEL_TARBALL_SHA256:-92226180b2aebb92a50e71842f84d94d032ac5bbca38adbb9fd975ddeba4c31c}"
fi
if [[ -z "${KERNEL_TARBALL_SHA256:-}" ]]; then
    log "no pinned sha256 for linux-$KERNEL_VERSION.tar.xz: set KERNEL_TARBALL_SHA256 (from kernel.org's signed sha256sums.asc)"
    exit 1
fi

if [[ -n "$GUEST_RELEASE" ]]; then
    :  # guest_release_check chose it
elif command -v podman >/dev/null 2>&1; then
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
"$ENGINE" run --rm -i --platform linux/amd64 \
    -v "$OUT_DIR:/out:z" \
    -e "KERNEL_VERSION=$KERNEL_VERSION" \
    -e "KERNEL_TARBALL_SHA256=$KERNEL_TARBALL_SHA256" \
    -e "DEBIAN_SNAPSHOT=$DEBIAN_SNAPSHOT" \
    "$BUILD_IMAGE" \
    bash -c '
        set -euo pipefail
        export DEBIAN_FRONTEND=noninteractive
        export KBUILD_BUILD_TIMESTAMP="@0"
        export KBUILD_BUILD_USER=proxenos
        export KBUILD_BUILD_HOST=proxenos-guest-build
        if [ -n "$DEBIAN_SNAPSHOT" ]; then
            # The script on stdin, which only a release build sends.
            cat > /tmp/guest-apt-snapshot.sh
            sh /tmp/guest-apt-snapshot.sh use
            sh /tmp/guest-apt-snapshot.sh update
        else
            apt-get update -qq
        fi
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
        echo "${KERNEL_TARBALL_SHA256}  linux.tar.xz" | sha256sum -c - >&2
        tar -xf linux.tar.xz
        cd "linux-$V"
        # x86_64 defconfig already carries HYPERVISOR_GUEST / PARAVIRT / VSOCKETS
        # / SERIAL_8250 / BLK_DEV_INITRD+RD_GZIP / DEVTMPFS(_MOUNT). The
        # load-bearing deltas are:
        #   - hv_sock (M12.5a): HYPERV + HYPERV_VSOCKETS (the AF_VSOCK transport
        #     every proxenos plane rides) + the 8250 console for COM0.
        #     HYPERV_VMBUS is the bus that hv_sock and the disk hang on: a part of
        #     HYPERV in linux-6.6, a symbol of its own in 6.18.
        #   - shares + rootdisk (byzantion/9.8): NET_9P + 9P_FS + NET_9P_FD so
        #     the guest can mount vp9fs Plan9 shares (the 9.7 host Binds;
        #     linux >= 5.17 split the trans=fd transport into its own
        #     NET_9P_FD symbol -- default NET_9P, but the symbol the mount
        #     branch depends on gets pinned, not its default), SCSI + BLK_DEV_SD +
        #     HYPERV_STORAGE (storvsc) + EXT4_FS so the 9.9 VHDX rootdisk can
        #     enumerate as /dev/sda and mount as the ext4 root -- ONE rebuild
        #     serves both arcs. Several of these are defconfig members already;
        #     HYPERV_STORAGE sits under the default-y SCSI_LOWLEVEL menu and is
        #     default HYPERV, so it may already resolve =y -- the assertion loop
        #     below is the ground truth either way.
        # Enable the full set defensively.
        make defconfig
        ./scripts/config \
            --enable CONFIG_HYPERV \
            --enable CONFIG_HYPERV_VMBUS \
            --enable CONFIG_HYPERVISOR_GUEST \
            --enable CONFIG_PARAVIRT \
            --enable CONFIG_VSOCKETS \
            --enable CONFIG_HYPERV_VSOCKETS \
            --enable CONFIG_SERIAL_8250 \
            --enable CONFIG_SERIAL_8250_CONSOLE \
            --enable CONFIG_BLK_DEV_INITRD \
            --enable CONFIG_RD_GZIP \
            --enable CONFIG_DEVTMPFS \
            --enable CONFIG_DEVTMPFS_MOUNT \
            --enable CONFIG_SCSI \
            --enable CONFIG_BLK_DEV_SD \
            --enable CONFIG_HYPERV_STORAGE \
            --enable CONFIG_EXT4_FS \
            --enable CONFIG_NET_9P \
            --enable CONFIG_NET_9P_FD \
            --enable CONFIG_9P_FS
        make olddefconfig
        # Fail loudly if a load-bearing option did not survive dependency
        # resolution (scripts/config --enable only writes the line; olddefconfig
        # proves it sticks). A kernel missing any of these silently breaks the
        # tier: no HYPERV_VMBUS or HYPERV_VSOCKETS => the guest cannot reach the
        # host (every control/egress/inference/9p plane rides hv_sock -- the whole
        # point);
        # no NET_9P/NET_9P_FD/9P_FS => a host Bind vp9fs Plan9 share
        # (byzantion/9.7) cannot mount (trans=fd IS NET_9P_FD on >= 5.17); no
        # SCSI/BLK_DEV_SD/HYPERV_STORAGE/EXT4_FS => the byzantion/9.9 VHDX
        # rootdisk cannot enumerate (/dev/sda via storvsc) or mount as the
        # ext4 root.
        for opt in CONFIG_HYPERV_VMBUS CONFIG_HYPERV_VSOCKETS \
                   CONFIG_SCSI CONFIG_BLK_DEV_SD CONFIG_HYPERV_STORAGE \
                   CONFIG_EXT4_FS CONFIG_NET_9P CONFIG_NET_9P_FD \
                   CONFIG_9P_FS; do
            if ! grep -q "^${opt}=y" .config; then
                echo "FATAL: ${opt} did not enable (dependency off, or dropped by olddefconfig)" >&2
                exit 1
            fi
        done
        log "compiling bzImage (-j$(nproc))"
        make -j"$(nproc)" bzImage >/dev/null
        cp arch/x86/boot/bzImage /out/bzImage
        # For the archive of its sources: the configuration it was built with.
        cp .config /out/bzImage.config
        log "done"
    ' < "$APT_SNAPSHOT_SCRIPT" >&2

SIZE=$(($(wc -c < "$OUT_DIR/bzImage")))
if command -v sha256sum >/dev/null 2>&1; then
    SHA=$(sha256sum "$OUT_DIR/bzImage" | cut -d' ' -f1)
else
    SHA=$(shasum -a 256 "$OUT_DIR/bzImage" | cut -d' ' -f1)
fi
[[ -z "$GUEST_RELEASE" ]] || guest_release_kernel "$SHA" "$KERNEL_SHA256"
log "[2/2] ok -> $OUT_DIR/bzImage ($SIZE bytes, linux-$KERNEL_VERSION)"
log "  sha256 = $SHA"
echo "$SHA  bzImage ($SIZE bytes, linux-$KERNEL_VERSION)"
