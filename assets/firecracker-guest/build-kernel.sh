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
# Run MANUALLY on a Linux box with a container engine (typically Odin via
# podman) — the guest kernel is built out-of-band and supplied to `build.rs`
# via the PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE hatch (kernel builds do not
# run at cargo time). `build.sh` invokes this if `$OUT_DIR/vmlinux` is absent,
# then packs vmlinux + rootdisk.ext4 into proxenos-firecracker-guest.tar.zst.
#
# Inputs (env, optional):
#   OUT_DIR         -- where to drop vmlinux            (default: $SCRIPT_DIR/out)
#   KERNEL_VERSION  -- linux-X.Y.Z to build             (default: 6.6.87, the LTS
#                      series the ADR 0023 spike + the AVF/HCS guests validated)
#
# Output:
#   $OUT_DIR/vmlinux  -- the x86_64 ELF kernel Firecracker loads via the
#                        /boot-source `kernel_image_path`. SHA-256 to stdout
#                        (the doc baseline; the runtime net is the
#                        firecracker_guest_image .hash sentinel over the archive).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
KERNEL_VERSION="${KERNEL_VERSION:-6.6.87}"
mkdir -p "$OUT_DIR"

log() { echo "build-firecracker-kernel: $*" >&2; }

if command -v podman >/dev/null 2>&1; then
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
            curl ca-certificates kmod >/dev/null
        cd /tmp
        V="$KERNEL_VERSION"
        SERIES="v${V%%.*}.x"
        log() { echo "  kernel: $*" >&2; }
        log "fetching linux-$V.tar.xz ($SERIES)"
        curl -fsSL -o linux.tar.xz \
            "https://cdn.kernel.org/pub/linux/kernel/${SERIES}/linux-${V}.tar.xz"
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
        # CONFIG_LSM is intentionally NOT set: every linux-6.6 default variant leads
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
        log "done"
    ' >&2

SIZE=$(stat -c %s "$OUT_DIR/vmlinux")
if command -v sha256sum >/dev/null 2>&1; then
    SHA=$(sha256sum "$OUT_DIR/vmlinux" | cut -d' ' -f1)
else
    SHA=$(shasum -a 256 "$OUT_DIR/vmlinux" | cut -d' ' -f1)
fi
log "[2/2] ok -> $OUT_DIR/vmlinux ($SIZE bytes, linux-$KERNEL_VERSION)"
log "  sha256 = $SHA"
echo "$SHA  vmlinux ($SIZE bytes, linux-$KERNEL_VERSION)"
