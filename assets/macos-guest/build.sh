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
#      rootfs + kernel + entrypoint) and `builder` (rootfs +
#      e2fsprogs, for mkfs.ext4).
#   3. Create a Docker volume. Run `rootfs` once to seed it
#      with the trimmed rootfs at `/work/rootfs` plus the
#      kernel + initrd at `/work/stage/{vmlinuz,initrd.img}`.
#   4. Run `builder` against the volume to truncate +
#      mkfs.ext4 -d the rootdisk.raw at `/work/stage/`.
#   5. Run `builder` to tar `/work/stage/*` to stdout; the
#      host pipes that into `zstd --ultra -22` and writes the
#      final artifact directly.
#
# ## Reproducibility
#
#   - Trixie-slim pinned by sha256 digest in Containerfile.
#   - The entrypoint binary is reproducible given identical
#     sources (rust release builds with crt-static).
#   - SOURCE_DATE_EPOCH=1 fixes mtimes in the deterministic
#     re-tar.
#   - mkfs.ext4 -U clear + fixed hash_seed zeros the otherwise-
#     random filesystem UUID + directory hash seed.
#   - zstd runs `-T0` (multi-threaded) on the host. zstd's
#     multi-threaded output is deterministic given the same
#     thread count, but thread count varies with the host CPU.
#     Two M-class Macs with the same chip family produce
#     byte-identical output; cross-chip-family differences
#     surface as a runtime re-unpack on first daemon start
#     after a host swap (handled by `macos_guest_image::
#     unpack_if_needed`'s sha256 sentinel check). v1 accepts
#     that trade in exchange for ~3x faster compression on Mac
#     dev machines.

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

# Wall-clock seconds since arg-1's epoch.
elapsed() { echo "$(( $(date +%s) - $1 ))"; }

T_OVERALL=$(date +%s)

# ---- Engine detection ----
if command -v docker >/dev/null 2>&1; then
    ENGINE=docker
elif command -v podman >/dev/null 2>&1; then
    ENGINE=podman
else
    log "neither docker nor podman in PATH"
    log "  on macOS: install Docker Desktop, or `brew install colima docker && colima start`"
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
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
RUSTFLAGS="-C target-feature=+crt-static" \
cargo build \
    --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
    -p proxenos-agent-entrypoint \
    --target aarch64-unknown-linux-musl \
    --release \
    --target-dir "$ENTRYPOINT_TARGET_DIR" \
    --quiet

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

"$ENGINE" build \
    --platform linux/arm64 \
    --target rootfs \
    --tag "$ROOTFS_TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

"$ENGINE" build \
    --platform linux/arm64 \
    --target builder \
    --tag "$BUILDER_TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2
log "  done ($(elapsed "$T_STEP")s)"

# ---- 3. Seed the build volume with rootfs + kernel + initrd ----
#
# Runs entirely inside the Linux VM: container reads from its
# own layered fs (rootfs image), writes to the named volume.
# Zero host-boundary crossings for the ~196MB of data.
T_STEP=$(date +%s)
log "[3/7] staging rootfs + kernel + initrd into Docker volume"
"$ENGINE" volume create "$VOLUME" >/dev/null
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -v "$VOLUME:/work" \
    "$ROOTFS_TAG" \
    bash -c '
        set -euo pipefail
        mkdir -p /work/rootfs /work/stage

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
            --exclude=./work \
            . | tar -C /work/rootfs -xf -

        # Kernel + initrd ship as separate files alongside the
        # rootdisk (AVF`LinuxBootLoader` takes them by path).
        KERNEL=$(ls /boot/vmlinuz-* | grep -v rescue | head -1)
        INITRD=$(ls /boot/initrd.img-* | grep -v rescue | head -1)
        cp "$KERNEL" /work/stage/vmlinuz
        cp "$INITRD" /work/stage/initrd.img
    ' >&2

# Sizes — read via a one-shot container so we don't need the
# host to walk the volume.
SIZES=$("$ENGINE" run --rm --platform linux/arm64 -v "$VOLUME:/work" "$BUILDER_TAG" \
    bash -c '
        echo "vmlinuz=$(du -h /work/stage/vmlinuz | cut -f1)"
        echo "initrd=$(du -h /work/stage/initrd.img | cut -f1)"
        echo "rootfs_kb=$(du -sk /work/rootfs | cut -f1)"
    ')
eval "$SIZES"
log "  vmlinuz=$vmlinuz initrd=$initrd rootfs=${rootfs_kb}KB ($(elapsed "$T_STEP")s)"

# ---- 4. Build rootdisk.raw via mkfs.ext4 -d (inside builder) ----
T_STEP=$(date +%s)
DISK_KB=$(( rootfs_kb + 65536 ))   # 64MB headroom for ext4 metadata
log "[4/7] mkfs.ext4 -d (rootfs ${rootfs_kb}KB + 64MB = ${DISK_KB}KB)"
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -v "$VOLUME:/work" \
    "$BUILDER_TAG" \
    bash -c "
        set -euo pipefail
        truncate -s '${DISK_KB}K' /work/stage/rootdisk.raw
        /usr/sbin/mkfs.ext4 \
            -F -q \
            -L proxenos-rootfs \
            -U clear \
            -E hash_seed=00000000-0000-0000-0000-000000000000 \
            -d /work/rootfs \
            /work/stage/rootdisk.raw
    " >&2
log "  done ($(elapsed "$T_STEP")s)"

# ---- 5. tar (in container, in volume) ----
T_STEP=$(date +%s)
log "[5/7] tar (in container, → volume)"
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -v "$VOLUME:/work" \
    "$BUILDER_TAG" \
    bash -c "
        set -euo pipefail
        cd /work/stage
        tar --sort=name \
            --mtime='@$SOURCE_DATE_EPOCH' \
            --owner=0 --group=0 --numeric-owner \
            --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
            -cf /work/macos-guest.tar vmlinuz initrd.img rootdisk.raw
    " >&2
log "  done ($(elapsed "$T_STEP")s)"

# ---- 6. docker cp tar → host ----
#
# `docker cp` is bulk-transfer-optimized and tends to be faster
# than stdout streaming for large payloads on Docker Desktop.
T_STEP=$(date +%s)
log "[6/7] docker cp tar (~196MB) → host"
CP_CID=$("$ENGINE" create --platform linux/arm64 -v "$VOLUME:/work" "$BUILDER_TAG" /bin/true)
"$ENGINE" cp "$CP_CID:/work/macos-guest.tar" "$OUT_DIR/macos-guest.tar"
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
log "[7/7] zstd -19 --long=27 -T0 (host)"
zstd -19 --long=27 -T0 -q -f \
    "$OUT_DIR/macos-guest.tar" \
    -o "$ARTIFACT"
rm "$OUT_DIR/macos-guest.tar"
log "  done ($(elapsed "$T_STEP")s)"

# Clean up host-side intermediates the trap doesn't cover.
rm -rf "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR"

ARTIFACT_SIZE=$(stat -f %z "$ARTIFACT" 2>/dev/null || stat -c %s "$ARTIFACT")
log "ok ($ARTIFACT_SIZE bytes, total $(elapsed "$T_OVERALL")s)"
