#!/usr/bin/env bash
# Build the pinned Linux kernel (ELF vmlinux) for the Proxenos Firecracker
# micro-VM guest (byzantion/8.2, ADR 0023 decision 3/6).
#
# Two things distinguish this from assets/windows-guest/build-kernel.sh (the
# script this is adapted from — same pinned series, same deterministic KBUILD
# discipline, same `defconfig + scripts/config delta + olddefconfig` method):
#
#   1. Output format: Firecracker's x86_64 boot-source loads the UNCOMPRESSED
#      ELF `vmlinux` (`make vmlinux`), NOT a `bzImage`. This is the sole
#      output-format difference from the Windows/AVF guests.
#   2. Config delta: the virtio transport (VIRTIO_MMIO + cmdline devices +
#      VIRTIO_BLK + VIRTIO_VSOCKETS) instead of hv_sock — the delta the ADR
#      0023 spike validated (docs/decisions/0023-evidence/spike/build-guest.sh)
#      — PLUS the in-guest MAC-stack enables (SECCOMP-BPF + Landlock + cgroup
#      memcg). The Firecracker guest runs the FULL in-guest MAC stack (ADR 0023
#      decision 5), unlike the AVF/HCS guests, so its kernel must carry the
#      security options those guests never enabled. The Landlock enablement is
#      also the future/0007 ABI-ratchet carrier (kernel-config-only; the
#      ratchet code is 0007's own item).
#
# Run out-of-band on a Linux box with a container engine — CI's
# guest-image-firecracker job (a hosted runner) and its self-hosted `linux`
# lane, or by hand on Odin. Kernel builds do not run at cargo time; the archive
# reaches `build.rs` via the PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE hatch.
# `build.sh` invokes this if `$OUT_DIR/vmlinux` is absent, then packs vmlinux +
# rootdisk.ext4 into proxenos-firecracker-guest.tar.zst. CI caches the vmlinux
# keyed on this file (and build.sh): everything that decides the kernel's bytes is
# pinned HERE.
#
# Inputs (env, optional):
#   OUT_DIR         -- where to drop vmlinux and        (default: $SCRIPT_DIR/out)
#                      vmlinux.config
#   KERNEL_VERSION  -- linux-X.Y.Z to build             (default: 6.18.70, of an
#                      LTS series; the Windows guest's is the same)
#   KERNEL_TARBALL_SHA256 -- sha256 of linux-$KERNEL_VERSION.tar.xz. Pinned for
#                      the default version; REQUIRED when KERNEL_VERSION is
#                      overridden (the build refuses an unverified tarball).
#
# `--print-version` prints KERNEL_VERSION and builds nothing: build.sh asks it, so
# the default stands in this file alone.
#
# Downloaded inputs, each pinned:
#   - the build container: debian:trixie-slim by DIGEST, the same digest as
#     this directory's Containerfile (bump the two in lockstep).
#   - the kernel tarball: sha256-checked before extraction. The pin comes from
#     kernel.org's sha256sums.asc, whose signature verifies against the
#     "Kernel.org checksum autosigner" key (B886 8C80 BA62 A1FF FAF5 FDA9 632D
#     3A06 589D A6B1, fetched over kernel.org WKD) — re-verify that way on a bump.
#   NOT pinned in an ordinary build: the apt toolchain (gcc, binutils, flex, bison)
#   comes from the live trixie mirror on build day, as in every guest image here. A
#   toolchain update can move the vmlinux bytes; CI's doc-baseline sha check
#   (FCGUEST_VMLINUX_SHA256) is what notices. A release build takes the packages of
#   assets/guest-snapshot and stops on another kernel than KERNEL_SHA256.
#
# Output:
#   $OUT_DIR/vmlinux  -- the x86_64 ELF kernel Firecracker loads via the
#                        /boot-source `kernel_image_path`. SHA-256 to stdout
#                        (the doc baseline; the runtime net is the
#                        firecracker_guest_image .hash sentinel over the archive).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
KERNEL_VERSION="${KERNEL_VERSION:-6.18.70}"
if [[ "${1:-}" == "--print-version" ]]; then
    echo "$KERNEL_VERSION"
    exit 0
fi
mkdir -p "$OUT_DIR"

log() { echo "build-firecracker-kernel: $*" >&2; }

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
# the same as CI's FCGUEST_VMLINUX_SHA256 (docs/build/base-image.md).
KERNEL_SHA256=6a4285ad31ca4ef9c917471d413887c4791a59e2a46effa4992e2bc6c588391b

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

log "[1/2] building linux-$KERNEL_VERSION vmlinux (virtio + MAC delta) in $ENGINE"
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
            curl ca-certificates kmod >/dev/null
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
        # x86_64 defconfig already carries VIRTIO_PCI/BLK-adjacent bits, SERIAL_8250,
        # DEVTMPFS(_MOUNT), EXT4, TMPFS, SECCOMP(_FILTER), SECURITY, CGROUPS,
        # CGROUP_PIDS. The load-bearing deltas are:
        #   - virtio for Firecracker: VIRTIO_MMIO (+ cmdline devices — Firecracker
        #     exposes its virtio devices over MMIO, announced via kernel cmdline)
        #     + VIRTIO_BLK + VIRTIO_VSOCKETS (the vsock transport).
        #   - the in-guest MAC stack (ADR 0023 decision 5): SECURITY_LANDLOCK
        #     (absent from defconfig; auto-selects SECURITY_PATH) and MEMCG (the
        #     cgroup-v2 memory controller that exposes memory.events — config-only
        #     here, consumed by the byzantion/8.4 VM-OOM read). SECCOMP /
        #     SECCOMP_FILTER / SECURITY are already =y after defconfig (def_bool /
        #     a literal line); we --enable them for explicit, fail-loud intent.
        # CONFIG_LSM is intentionally NOT set: every linux-6.18 default variant leads
        # with "landlock" and the guest cmdline sets no lsm= override, so Landlock
        # initializes at boot. Enable the full set defensively.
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
            --enable CONFIG_TMPFS \
            --enable CONFIG_SECCOMP \
            --enable CONFIG_SECCOMP_FILTER \
            --enable CONFIG_SECURITY \
            --enable CONFIG_SECURITY_LANDLOCK \
            --enable CONFIG_MEMCG \
            --enable CONFIG_NET_9P \
            --enable CONFIG_NET_9P_FD \
            --enable CONFIG_9P_FS
        make olddefconfig
        # Fail loudly if a load-bearing option did not survive dependency
        # resolution (scripts/config --enable only writes the line; olddefconfig
        # proves it sticks). A kernel missing any of these silently breaks the
        # tier: no virtio => no disk/host; no SECCOMP_FILTER/LANDLOCK => the
        # in-guest MAC stack is a no-op (a security regression a naive boot test
        # would not catch); no MEMCG => the 8.4 VM-OOM read has no memory.events;
        # no NET_9P/NET_9P_FD/9P_FS => a writable host Bind (byzantion/9.4)
        # cannot mount. (NET_9P_FD added at byzantion/9.8: linux >= 5.17 split
        # the trans=fd transport out of 9pnet core into its own symbol --
        # default NET_9P, so the built vmlinux already carried it =y (the
        # recorded `strings vmlinux` 9pnet_fd finding); pin the symbol the
        # mount branch depends on, not its default.)
        for opt in CONFIG_VIRTIO_MMIO CONFIG_VIRTIO_BLK CONFIG_VIRTIO_VSOCKETS \
                   CONFIG_SECCOMP_FILTER CONFIG_SECURITY_LANDLOCK CONFIG_MEMCG \
                   CONFIG_NET_9P CONFIG_NET_9P_FD CONFIG_9P_FS; do
            if ! grep -q "^${opt}=y" .config; then
                echo "FATAL: ${opt} did not enable (dependency off, or dropped by olddefconfig)" >&2
                exit 1
            fi
        done
        log "compiling vmlinux (-j$(nproc))"
        make -j"$(nproc)" vmlinux >/dev/null
        cp vmlinux /out/vmlinux
        # For the archive of its sources: the configuration it was built with.
        cp .config /out/vmlinux.config
        log "done"
    ' < "$APT_SNAPSHOT_SCRIPT" >&2

SIZE=$(($(wc -c < "$OUT_DIR/vmlinux")))
if command -v sha256sum >/dev/null 2>&1; then
    SHA=$(sha256sum "$OUT_DIR/vmlinux" | cut -d' ' -f1)
else
    SHA=$(shasum -a 256 "$OUT_DIR/vmlinux" | cut -d' ' -f1)
fi
[[ -z "$GUEST_RELEASE" ]] || guest_release_kernel "$SHA" "$KERNEL_SHA256"
log "[2/2] ok -> $OUT_DIR/vmlinux ($SIZE bytes, linux-$KERNEL_VERSION)"
log "  sha256 = $SHA"
echo "$SHA  vmlinux ($SIZE bytes, linux-$KERNEL_VERSION)"
