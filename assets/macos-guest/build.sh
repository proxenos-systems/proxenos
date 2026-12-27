#!/usr/bin/env bash
# Reproducibly build proxenos-macos-guest.tar.zst (kernel + initrd
# + rootdisk) for the macOS AVF backend.
#
# Invoked by crates/proxenos-sandbox/build.rs at compile time on
# macOS hosts.
#
# Inputs (env vars set by build.rs):
#   OUT_DIR        -- where to drop the artifact (cargo build dir)
#   WORKSPACE_DIR  -- workspace root
#
# Outputs:
#   $OUT_DIR/proxenos-macos-guest.tar.zst   -- the embedded archive
#   $OUT_DIR/proxenos-macos-guest-packages.jsonl -- its Debian packages
#   $OUT_DIR/proxenos-macos-guest-LICENSES.txt   -- its licence texts
#
# ## Pipeline
#
# Bulk I/O (rootfs extraction, mkfs.ext4 reads/writes) happens
# inside a Docker named volume to avoid the Docker Desktop
# host↔Linux-VM virtiofs boundary, which is ~10x slower than
# native disk on macOS. The bare tar gets piped from the
# container's stdout to the host's `zstd`, so the heavy
# compression work runs on full host CPU (Docker Desktop's VM
# typically has 4 of N cores allocated — for level-22 zstd that
# matters more than parallelism). Only the final ~64MB cross
# the boundary.
#
#   1. Cross-compile proxenos-agent-entrypoint to
#      aarch64-unknown-linux-musl (rust-lld; no external
#      cross-toolchain).
#   2. Build both Containerfile stages: `rootfs` (production
#      rootfs + kernel + entrypoint + e2fsprogs) and `builder`
#      (rootfs as the tool image, for mkfs.ext4). Record the
#      rootfs's packages and licence texts
#      (tools/licences/guest-licences.sh).
#   3. Create a Docker volume. Run `rootfs` once to seed it
#      with the trimmed rootfs at `/proxenos-build/rootfs` plus the
#      kernel + initrd at `/proxenos-build/stage/{vmlinuz,initrd.img}`.
#   4. Run `builder` against the volume to truncate +
#      mkfs.ext4 -d the rootdisk.raw at `/proxenos-build/stage/`.
#   5. Run `builder` to tar `/proxenos-build/stage/*` to stdout; the
#      host pipes that into `zstd --ultra -22` and writes the
#      final artifact directly.
#
# ## Reproducibility
#
#   - Trixie-slim pinned by sha256 digest in Containerfile.
#   - The entrypoint is built with -Ccodegen-units=1 +
#     --remap-path-prefix under `env -u CARGO_ENCODED_RUSTFLAGS ...`
#     so its bytes don't depend on codegen scheduling, build paths,
#     or whether build.sh ran under cargo build/test/clippy (mirrors
#     assets/base-image/build.sh).
#   - The Containerfile's apt install runs with SOURCE_DATE_EPOCH=1,
#     so the initrd it generates does not carry the build's inode
#     numbers.
#   - Non-deterministic runtime artifacts (apt/dpkg/ldconfig logs +
#     caches, /etc/machine-id) are scrubbed and every rootfs mtime is
#     normalized to SOURCE_DATE_EPOCH before mkfs, so the ext4 inodes
#     are stable.
#   - mkfs.ext4 -U clear zeros the otherwise-random filesystem UUID;
#     a fixed NON-ZERO hash_seed pins the directory hash seed (an
#     all-zero seed is treated as unset -> random); SOURCE_DATE_EPOCH
#     (passed into the build container) fixes the superblock
#     mkfs/check time.
#   - SOURCE_DATE_EPOCH=1 also fixes mtimes in the deterministic
#     re-tar of {vmlinuz, initrd.img, rootdisk.raw}.
#   - zstd runs `-T0` (multi-threaded) on the host. zstd's
#     multi-threaded output is deterministic given the same
#     thread count, but thread count varies with the host CPU.
#     Measured: two cold (`--no-cache`) builds on ONE Mac, within one
#     apt mirror state, are byte-identical. Two different Macs are
#     unmeasured; a difference would surface as a runtime re-unpack
#     on first daemon start after a host swap (handled by
#     `macos_guest_image::unpack_if_needed`'s sha256 sentinel
#     check). v1 accepts that trade in exchange for ~3x faster
#     compression on Mac dev machines.

set -euo pipefail

if [[ -z "${OUT_DIR:-}" ]]; then
    echo "build-macos-guest: OUT_DIR not set" >&2
    exit 2
fi
if [[ -z "${WORKSPACE_DIR:-}" ]]; then
    echo "build-macos-guest: WORKSPACE_DIR not set" >&2
    exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOURCE_DATE_EPOCH=1
export SOURCE_DATE_EPOCH

ARTIFACT="$OUT_DIR/proxenos-macos-guest.tar.zst"

log() { echo "build-macos-guest: $*" >&2; }

# The release mode (PROXENOS_GUEST_RELEASE=1); an ordinary build is unchanged.
# shellcheck source=assets/guest-release.sh
. "$SCRIPT_DIR/../guest-release.sh"
guest_release_check

# Wall-clock seconds since arg-1's epoch.
elapsed() { echo "$(( $(date +%s) - $1 ))"; }

T_OVERALL=$(date +%s)

# ---- Engine detection ----
if [[ -n "$GUEST_RELEASE" ]]; then
    :  # guest_release_check chose it
elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
elif command -v podman >/dev/null 2>&1; then
    ENGINE=podman
else
    log "neither docker nor podman in PATH"
    log "  on macOS: install Docker Desktop, or \`brew install colima docker && colima start\`"
    exit 1
fi
log "container engine = $ENGINE"

# ---- Per-build resources (cleaned up on exit) ----
ROOTFS_TAG="proxenos-macos-guest-rootfs-$$"
BUILDER_TAG="proxenos-macos-guest-builder-$$"
VOLUME="proxenos-macos-guest-build-$$"

cleanup() {
    "$ENGINE" volume rm -f "$VOLUME" >/dev/null 2>&1 || true
    "$ENGINE" rmi -f "$ROOTFS_TAG" "$BUILDER_TAG" >/dev/null 2>&1 || true
    guest_release_cleanup
}
trap cleanup EXIT

# ---- 1. Cross-compile entrypoint to aarch64-musl ----
#
# `.cargo/config.toml` discovery is keyed off CWD, not the
# manifest dir, so the entrypoint crate's config (which sets
# linker=rust-lld) isn't found from here. Set the linker
# explicitly via env var instead.
T_STEP=$(date +%s)
log "[1/7] compiling proxenos-agent-entrypoint (aarch64-musl, release)"
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
mkdir -p "$ENTRYPOINT_TARGET_DIR"
# Deterministic entrypoint build (mirrors assets/base-image/build.sh).
# Without this the musl binary varies build-to-build (parallel codegen,
# leaked absolute build paths, a fresh GNU build-id), which alone makes
# the embedded guest image non-reproducible. Three requirements:
#   1. -Ccodegen-units=1        -- removes parallel-codegen ordering.
#   2. --remap-path-prefix (x2) -- scrub absolute build paths (workspace,
#      cargo home, rustc sysroot, per-OUT_DIR target dir), each in literal
#      AND resolved form: on macOS OUT_DIR is under /var/folders ->
#      /private/var (a symlink), so a single-form remap misses half.
#   3. env -u of the outer cargo's rustc-invocation vars -- when build.sh
#      runs as a cargo build script the OUTER command leaks env that
#      changes the inner build: CARGO_ENCODED_RUSTFLAGS overrides RUSTFLAGS
#      (silently dropping every flag above), and RUSTC_WORKSPACE_WRAPPER /
#      RUSTC_WRAPPER (cargo clippy, sccache) swap rustc for a wrapper that
#      emits a different binary. Clearing them makes the entrypoint
#      identical whether built under cargo build/test/clippy.
# Uses `cd && pwd -P` for the resolved form rather than GNU `realpath -m`
# (absent on macOS); all remap targets are existing directories.
_realpath() { (cd "$1" 2>/dev/null && pwd -P) || echo "$1"; }
if [[ -n "$GUEST_RELEASE" ]]; then
    guest_release_compile aarch64-unknown-linux-musl entrypoint-build/aarch64-unknown-linux-musl/release
else
    ENTRYPOINT_RUSTFLAGS="-C target-feature=+crt-static -Ccodegen-units=1"
    _add_remap() {  # remap $1 -> $2 in both literal and resolved form
        ENTRYPOINT_RUSTFLAGS+=" --remap-path-prefix=$1=$2"
        local real; real="$(_realpath "$1")"
        if [[ "$real" != "$1" ]]; then
            ENTRYPOINT_RUSTFLAGS+=" --remap-path-prefix=$real=$2"
        fi
    }
    _add_remap "$WORKSPACE_DIR" /proxenos-src
    _add_remap "${CARGO_HOME:-$HOME/.cargo}" /cargo-home
    _add_remap "$HOME/.cargo" /cargo-home
    _add_remap "$(rustc --print sysroot)" /rustc-sysroot
    _add_remap "$ENTRYPOINT_TARGET_DIR" /build  # listed last so it wins
    env -u CARGO_ENCODED_RUSTFLAGS -u RUSTC_WORKSPACE_WRAPPER -u RUSTC_WRAPPER \
        CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
        RUSTFLAGS="$ENTRYPOINT_RUSTFLAGS" \
        cargo build \
        --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
        -p proxenos-agent-entrypoint \
        --target aarch64-unknown-linux-musl \
        --release \
        --target-dir "$ENTRYPOINT_TARGET_DIR" \
        --quiet
fi

ENTRYPOINT_BIN="$ENTRYPOINT_TARGET_DIR/aarch64-unknown-linux-musl/release/proxenos-agent-entrypoint"
if [[ ! -f "$ENTRYPOINT_BIN" ]]; then
    log "entrypoint binary missing at $ENTRYPOINT_BIN"
    exit 1
fi
log "  entrypoint: $(du -h "$ENTRYPOINT_BIN" | cut -f1) ($(elapsed "$T_STEP")s)"

# ---- 2. Build both Containerfile stages ----
T_STEP=$(date +%s)
log "[2/7] building rootfs + builder images (linux/arm64)"
BUILD_CONTEXT="$OUT_DIR/build-context"
rm -rf "$BUILD_CONTEXT"
mkdir -p "$BUILD_CONTEXT"
cp "$ENTRYPOINT_BIN" "$BUILD_CONTEXT/proxenos-agent-entrypoint"
cp "$SCRIPT_DIR/Containerfile" "$BUILD_CONTEXT/Containerfile"
cp "$SCRIPT_DIR/../guest-trust-check.sh" "$BUILD_CONTEXT/guest-trust-check.sh"
cp "$SCRIPT_DIR/../guest-apt-snapshot.sh" "$BUILD_CONTEXT/guest-apt-snapshot.sh"

"$ENGINE" build \
    --platform linux/arm64 \
    --target rootfs ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$ROOTFS_TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

"$ENGINE" build \
    --platform linux/arm64 \
    --target builder ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$BUILDER_TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

# Its packages and licence texts, beside the archive. The kernel is one of its
# Debian packages here.
PLATFORM=linux/arm64 bash "$WORKSPACE_DIR/tools/licences/guest-licences.sh" \
    "$ENGINE" "$BUILD_CONTEXT/Containerfile" "$ROOTFS_TAG" \
    "$OUT_DIR/proxenos-macos-guest" bun musl node
log "  done ($(elapsed "$T_STEP")s)"

# ---- 3. Seed the build volume with rootfs + kernel + initrd ----
#
# Runs entirely inside the Linux VM: container reads from its
# own layered fs (rootfs image), writes to the named volume.
# Zero host-boundary crossings for the ~196MB of data.
T_STEP=$(date +%s)
log "[3/7] staging rootfs + kernel + initrd into Docker volume"
"$ENGINE" volume create "$VOLUME" >/dev/null
# The build volume mounts at /proxenos-build — namespaced so it can NEVER
# collide with a guest mountpoint baked into the image. (It originally
# mounted at /work; when v1.0/phase-4 baked /work into the guest as the
# seeded recipe's Work mountpoint, the volume shadowed it and the staging
# tar's exclude silently DROPPED it from the rootfs — the guest then
# kernel-panicked at boot mounting the Work share. Keep this path out of
# the guest filesystem namespace.)
"$ENGINE" run --rm -i \
    --platform linux/arm64 \
    -e SOURCE_DATE_EPOCH \
    -e "DEBIAN_SNAPSHOT=$DEBIAN_SNAPSHOT" \
    -v "$VOLUME:/proxenos-build" \
    "$ROOTFS_TAG" \
    bash -c '
        set -euo pipefail
        mkdir -p /proxenos-build/rootfs /proxenos-build/stage

        # Trim volatile dirs + apt caches as we copy. tar -> tar
        # is fast inside one fs and lets us use one combined
        # exclude list. (cp would walk twice.)
        cd /
        tar -cf - \
            --exclude=./boot \
            --exclude=./proc/* \
            --exclude=./sys/* \
            --exclude=./dev/* \
            --exclude=./run/* \
            --exclude=./tmp/* \
            --exclude=./var/cache/apt/* \
            --exclude=./var/lib/apt/lists/* \
            --exclude=./proxenos-build \
            . | tar -C /proxenos-build/rootfs -xf -

        # The script on stdin; /tmp stays out of the copy above.
        cat > /tmp/guest-apt-snapshot.sh
        sh /tmp/guest-apt-snapshot.sh finish /proxenos-build/rootfs sbin/proxenos-init

        # Reproducibility (mirrors assets/base-image/build.sh):
        #   (B) scrub/normalize non-deterministic artifacts the
        #       Containerfile cleanup misses.
        #
        #   Docker bind-mounts a runtime /etc/hostname (the random 12-hex
        #   container ID), /etc/hosts and /etc/resolv.conf into the
        #   running container; because we tar from INSIDE it (for speed),
        #   those get baked into the image and vary every build. Replace
        #   them with deterministic placeholders -- the guest sets its
        #   real hostname/network at boot via the entrypoint + kernel
        #   cmdline, so these are only sane defaults. (The Linux base
        #   image sidesteps this by exporting a *created*, never-run
        #   container; we trade that for build speed inside the volume.)
        printf "proxenos-guest\n" > /proxenos-build/rootfs/etc/hostname
        printf "127.0.0.1\tlocalhost\n::1\tlocalhost ip6-localhost ip6-loopback\n" \
            > /proxenos-build/rootfs/etc/hosts
        : > /proxenos-build/rootfs/etc/resolv.conf
        rm -f /proxenos-build/rootfs/.dockerenv
        #
        #   apt/dpkg logs carry install timestamps (the /var/log/*.log
        #   glob does not recurse into var/log/apt/); ldconfig aux-cache
        #   encodes mtimes + scan order. Files only; the dirs stay so the
        #   tools recreate logs at runtime.
        find /proxenos-build/rootfs/var/log -type f -delete 2>/dev/null || true
        rm -f /proxenos-build/rootfs/var/cache/ldconfig/aux-cache
        #   The systemd package writes a random /etc/machine-id when it is
        #   installed. In this image only systemd reads it, and nothing starts
        #   systemd. Removed, not emptied: a program that looks for it then
        #   finds no file, as in the Firecracker guest, not an empty ID.
        rm -f /proxenos-build/rootfs/etc/machine-id
        #   (C) normalize every rootfs mtime to SOURCE_DATE_EPOCH. Unlike
        #       the base image (which re-tars with --mtime), here
        #       mkfs.ext4 -d copies source mtimes straight into the ext4
        #       inodes, so the disk image would otherwise embed wall-clock
        #       times. -h also covers symlinks.
        find /proxenos-build/rootfs -depth -exec touch -h -d "@${SOURCE_DATE_EPOCH}" {} +

        # Kernel + initrd ship as separate files alongside the
        # rootdisk (AVF`LinuxBootLoader` takes them by path).
        KERNEL=$(ls /boot/vmlinuz-* | grep -v rescue | head -1)
        INITRD=$(ls /boot/initrd.img-* | grep -v rescue | head -1)
        cp "$KERNEL" /proxenos-build/stage/vmlinuz
        cp "$INITRD" /proxenos-build/stage/initrd.img
    ' < "$SCRIPT_DIR/../guest-apt-snapshot.sh" >&2

# Sizes — read via a one-shot container so we don't need the
# host to walk the volume.
SIZES=$("$ENGINE" run --rm --platform linux/arm64 -v "$VOLUME:/proxenos-build" "$BUILDER_TAG" \
    bash -c '
        echo "vmlinuz=$(du -h /proxenos-build/stage/vmlinuz | cut -f1)"
        echo "initrd=$(du -h /proxenos-build/stage/initrd.img | cut -f1)"
        echo "rootfs_kb=$(du -sk --apparent-size /proxenos-build/rootfs | cut -f1)"
    ')
eval "$SIZES"
log "  vmlinuz=$vmlinuz initrd=$initrd rootfs=${rootfs_kb}KB ($(elapsed "$T_STEP")s)"

# ---- 4. Build rootdisk.raw via mkfs.ext4 -d (inside builder) ----
T_STEP=$(date +%s)
# Reproducible disk size. Plain `du -sk` (block usage) is NOT
# deterministic -- the volume filesystem can pack the same files into a
# slightly different block count run-to-run, shifting rootfs_kb by a few
# KB and therefore the whole rootdisk.raw size (mkfs.ext4 -d output
# depends on the target size). Two levers make it stable: the SIZES step
# uses `du --apparent-size` (sum of file bytes, not allocated blocks),
# and we round the +64MB-headroom total up to a 16MB boundary so any
# residual KB-level jitter can't change it. Empty ext4 space compresses
# to ~nothing under zstd, so the rounding is effectively free.
DISK_KB=$(( ((rootfs_kb + 65536 + 16383) / 16384) * 16384 ))
log "[4/7] mkfs.ext4 -d (rootfs ${rootfs_kb}KB + 64MB = ${DISK_KB}KB)"
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -e SOURCE_DATE_EPOCH \
    -v "$VOLUME:/proxenos-build" \
    "$BUILDER_TAG" \
    bash -c "
        set -euo pipefail
        truncate -s '${DISK_KB}K' /proxenos-build/stage/rootdisk.raw
        # SOURCE_DATE_EPOCH (passed via -e) makes e2fsprogs write a fixed
        # superblock mkfs/check time instead of wall-clock; combined with
        # -U clear + fixed hash_seed and the normalized rootfs mtimes
        # above, rootdisk.raw is byte-stable for a given staged rootfs.
        # hash_seed must be a FIXED NON-ZERO UUID: mke2fs treats an
        # all-zero hash_seed as 'unset' and falls back to a random seed
        # (verified by byte-diffing two builds -- it was the sole
        # remaining source of rootdisk.raw non-reproducibility after the
        # timestamp fixes; s_hash_seed varied in the primary + every
        # backup superblock). Any fixed non-zero value works.
        # no_copy_xattrs: on an SELinux host mkfs.ext4 -d would copy the label
        # of every file into its inode, and the bytes would depend on the host.
        /usr/sbin/mkfs.ext4 \
            -F -q \
            -L proxenos-rootfs \
            -U clear \
            -E hash_seed=c0ffeec0-ffee-c0ff-eec0-ffeec0ffeec0,no_copy_xattrs \
            -d /proxenos-build/rootfs \
            /proxenos-build/stage/rootdisk.raw
    " >&2
log "  done ($(elapsed "$T_STEP")s)"

# ---- 5. tar (in container, in volume) ----
T_STEP=$(date +%s)
log "[5/7] tar (in container, → volume)"
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -v "$VOLUME:/proxenos-build" \
    "$BUILDER_TAG" \
    bash -c "
        set -euo pipefail
        cd /proxenos-build/stage
        tar --sort=name \
            --mtime='@$SOURCE_DATE_EPOCH' \
            --owner=0 --group=0 --numeric-owner \
            --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
            -cf /proxenos-build/macos-guest.tar vmlinuz initrd.img rootdisk.raw
    " >&2
log "  done ($(elapsed "$T_STEP")s)"

# ---- 6. docker cp tar → host ----
#
# `docker cp` is bulk-transfer-optimized and tends to be faster
# than stdout streaming for large payloads on Docker Desktop.
T_STEP=$(date +%s)
log "[6/7] docker cp tar (~196MB) → host"
CP_CID=$("$ENGINE" create --platform linux/arm64 -v "$VOLUME:/proxenos-build" "$BUILDER_TAG" /bin/true)
"$ENGINE" cp "$CP_CID:/proxenos-build/macos-guest.tar" "$OUT_DIR/macos-guest.tar"
"$ENGINE" rm "$CP_CID" >/dev/null
log "  done ($(elapsed "$T_STEP")s)"

# ---- 7. zstd on host (multi-threaded, level 19) ----
#
# Level choice: zstd's level 20-22 ("ultra") modes are inherently
# single-threaded — measured locally as a no-op for -T0 at level
# 22. Level 19 with -T0 parallelizes to ~3 cores on Apple Silicon
# and runs ~3x faster, while producing an artifact only ~1MB
# larger (well under PRD line 858's ~80MB budget). The Linux
# base-image build can afford `-22` because its build host is
# typically a Linux box with a dedicated build worker; the macOS
# build runs on dev machines as part of every workspace cargo
# build, so iteration speed matters more here.
T_STEP=$(date +%s)
if [[ -n "$GUEST_RELEASE" ]]; then
    # A fixed thread count: it changes the bytes.
    log "[7/7] zstd -19 --long=27 -T4 (compiler container)"
    guest_tools 'zstd -19 --long=27 -T4 -q -f /out/macos-guest.tar -o /out/proxenos-macos-guest.tar.zst'
else
    log "[7/7] zstd -19 --long=27 -T0 (host)"
    zstd -19 --long=27 -T0 -q -f \
        "$OUT_DIR/macos-guest.tar" \
        -o "$ARTIFACT"
fi
rm "$OUT_DIR/macos-guest.tar"
log "  done ($(elapsed "$T_STEP")s)"

# Clean up host-side intermediates the trap doesn't cover.
rm -rf "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR"

ARTIFACT_SIZE=$(stat -f %z "$ARTIFACT" 2>/dev/null || stat -c %s "$ARTIFACT")
log "ok ($ARTIFACT_SIZE bytes, total $(elapsed "$T_OVERALL")s)"
