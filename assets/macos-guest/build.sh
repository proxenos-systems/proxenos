#!/usr/bin/env bash
# Reproducibly build solenoid-macos-guest.tar.zst (kernel + initrd
# + rootdisk) for the macOS AVF backend.
#
# Invoked by crates/solenoid-sandbox/build.rs at compile time on
# macOS hosts.
#
# Inputs (env vars set by build.rs):
#   OUT_DIR        -- where to drop the artifact (cargo build dir)
#   WORKSPACE_DIR  -- workspace root
#
# Outputs:
#   $OUT_DIR/solenoid-macos-guest.tar.zst   -- the embedded archive
#
# Pipeline:
#   1. Cross-compile solenoid-agent-entrypoint to
#      aarch64-unknown-linux-musl using rust-lld (per the crate's
#      .cargo/config.toml). No external cross-toolchain required.
#   2. Build the multi-stage Containerfile under linux/arm64:
#      `rootfs` target = production rootfs; `builder` target =
#      rootfs + e2fsprogs for the mkfs.ext4 step.
#   3. Export the `rootfs` target's filesystem.
#   4. Extract `/boot/vmlinuz-*` + `/boot/initrd.img-*` from the
#      exported rootfs.
#   5. Trim volatile dirs (/boot, /proc/*, /sys/*, /dev/*, /run/*,
#      /tmp/*, /var/cache/apt, /var/lib/apt/lists).
#   6. Run `mkfs.ext4 -F -d` inside the `builder` image with the
#      trimmed rootfs bind-mounted, producing rootdisk.raw.
#   7. Re-tar deterministically (sorted, fixed mtime/owner) and
#      zstd --ultra -22 --long=27 — byte-stable output across
#      rebuilds, mirroring the Linux base-image discipline.
#
# Reproducibility:
#   - Trixie-slim is pinned by sha256 digest in Containerfile.
#   - The entrypoint binary is reproducible given identical
#     sources (rust release builds with crt-static).
#   - SOURCE_DATE_EPOCH=1 fixes timestamps in the re-tar step.
#   - mkfs.ext4 sets UUIDs from -U; we pass `clear` to zero them.
#   - Two distinct rebuilds with the same source produce
#     byte-identical output.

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

ARTIFACT="$OUT_DIR/solenoid-macos-guest.tar.zst"

log() { echo "build-macos-guest: $*" >&2; }

# ---- Engine ----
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

# Per-build random tags so concurrent / interrupted builds don't
# collide on a shared host.
ROOTFS_TAG="solenoid-macos-guest-rootfs-$$"
BUILDER_TAG="solenoid-macos-guest-builder-$$"
CONTAINER_NAME="solenoid-macos-guest-export-$$"

cleanup() {
    "$ENGINE" rm -f "$CONTAINER_NAME" >/dev/null 2>&1 || true
    "$ENGINE" rmi -f "$ROOTFS_TAG" "$BUILDER_TAG" >/dev/null 2>&1 || true
}
trap cleanup EXIT

# ---- 1. Cross-compile entrypoint to aarch64-musl ----
#
# `.cargo/config.toml` discovery is keyed off CWD, not the
# manifest dir, so the entrypoint crate's config (which would
# set linker=rust-lld) isn't found from here. Set the linker
# explicitly via env var instead. CARGO_TARGET_<TARGET>_LINKER
# wins over CWD config — works regardless of where build.rs
# invokes us from. RUSTFLAGS likewise — for crt-static.
log "compiling solenoid-agent-entrypoint (aarch64-musl, release)"
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
RUSTFLAGS="-C target-feature=+crt-static" \
cargo build \
    --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
    -p solenoid-agent-entrypoint \
    --target aarch64-unknown-linux-musl \
    --release \
    --target-dir "$ENTRYPOINT_TARGET_DIR" \
    --quiet

ENTRYPOINT_BIN="$ENTRYPOINT_TARGET_DIR/aarch64-unknown-linux-musl/release/solenoid-agent-entrypoint"
if [[ ! -f "$ENTRYPOINT_BIN" ]]; then
    log "entrypoint binary missing at $ENTRYPOINT_BIN"
    exit 1
fi
log "  entrypoint: $(du -h "$ENTRYPOINT_BIN" | cut -f1)"

# ---- 2. Stage build context + build images ----
BUILD_CONTEXT="$OUT_DIR/build-context"
rm -rf "$BUILD_CONTEXT"
mkdir -p "$BUILD_CONTEXT"
cp "$ENTRYPOINT_BIN" "$BUILD_CONTEXT/solenoid-agent-entrypoint"
cp "$SCRIPT_DIR/Containerfile" "$BUILD_CONTEXT/Containerfile"

log "building rootfs image $ROOTFS_TAG (linux/arm64)..."
"$ENGINE" build \
    --platform linux/arm64 \
    --target rootfs \
    --tag "$ROOTFS_TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

log "building helper image $BUILDER_TAG (linux/arm64)..."
"$ENGINE" build \
    --platform linux/arm64 \
    --target builder \
    --tag "$BUILDER_TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

# ---- 3. Export rootfs ----
log "exporting rootfs"
"$ENGINE" create --platform linux/arm64 --name "$CONTAINER_NAME" "$ROOTFS_TAG" /sbin/solenoid-agent-entrypoint --daemon >/dev/null
ROOTFS_DIR="$OUT_DIR/rootfs-stage"
rm -rf "$ROOTFS_DIR"
mkdir -p "$ROOTFS_DIR"
"$ENGINE" export "$CONTAINER_NAME" | tar -C "$ROOTFS_DIR" -xf -
"$ENGINE" rm "$CONTAINER_NAME" >/dev/null
CONTAINER_NAME=""

# ---- 4. Extract kernel + initrd ----
KERNEL_GLOB=$(ls "$ROOTFS_DIR"/boot/vmlinuz-* 2>/dev/null | grep -v rescue | head -1 || true)
INITRD_GLOB=$(ls "$ROOTFS_DIR"/boot/initrd.img-* 2>/dev/null | grep -v rescue | head -1 || true)
if [[ -z "$KERNEL_GLOB" ]]; then
    log "no vmlinuz-* under /boot/ in the exported rootfs"
    log "  linux-image-cloud-arm64 should have installed it -- check apt output above"
    exit 1
fi
if [[ -z "$INITRD_GLOB" ]]; then
    log "no initrd.img-* under /boot/ in the exported rootfs"
    log "  initramfs-tools should have generated it -- check apt postinst output"
    exit 1
fi

OUT_STAGE="$OUT_DIR/macos-guest-stage"
rm -rf "$OUT_STAGE"
mkdir -p "$OUT_STAGE"
cp "$KERNEL_GLOB" "$OUT_STAGE/vmlinuz"
cp "$INITRD_GLOB" "$OUT_STAGE/initrd.img"
log "  vmlinuz:    $(du -h "$OUT_STAGE/vmlinuz" | cut -f1)"
log "  initrd.img: $(du -h "$OUT_STAGE/initrd.img" | cut -f1)"

# ---- 5. Trim rootfs ----
# Volatile dirs the kernel re-populates, and apt artifacts that
# don't need to ship. Keeps rootdisk small.
rm -rf "$ROOTFS_DIR"/boot
find "$ROOTFS_DIR"/proc -mindepth 1 -delete 2>/dev/null || true
find "$ROOTFS_DIR"/sys -mindepth 1 -delete 2>/dev/null || true
find "$ROOTFS_DIR"/dev -mindepth 1 -delete 2>/dev/null || true
find "$ROOTFS_DIR"/run -mindepth 1 -delete 2>/dev/null || true
find "$ROOTFS_DIR"/tmp -mindepth 1 -delete 2>/dev/null || true
rm -rf "$ROOTFS_DIR"/var/cache/apt/* \
       "$ROOTFS_DIR"/var/lib/apt/lists/* 2>/dev/null || true

# ---- 6. Build rootdisk.raw via mkfs.ext4 -d ----
ROOTFS_KB=$(du -sk "$ROOTFS_DIR" | cut -f1)
# 64 MiB headroom for ext4 metadata and a small margin.
DISK_KB=$(( ROOTFS_KB + 65536 ))
ROOTDISK="$OUT_STAGE/rootdisk.raw"
truncate -s "${DISK_KB}K" "$ROOTDISK"
log "building rootdisk.raw (rootfs ${ROOTFS_KB}KB + 64MB headroom = ${DISK_KB}KB)"

# `clear` is the special UUID that asks mkfs.ext4 to zero the
# filesystem UUID — load-bearing for reproducibility (mkfs.ext4
# otherwise generates a random UUID).
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -v "$ROOTFS_DIR:/rootfs:ro" \
    -v "$ROOTDISK:/rootdisk.raw" \
    "$BUILDER_TAG" \
    /usr/sbin/mkfs.ext4 \
        -F \
        -q \
        -L solenoid-rootfs \
        -U clear \
        -E hash_seed=00000000-0000-0000-0000-000000000000 \
        -d /rootfs \
        /rootdisk.raw >&2

log "  rootdisk.raw: $(du -h "$ROOTDISK" | cut -f1)"

# ---- 7. Package deterministically ----
#
# macOS's BSD `tar` lacks `--sort=name`, `--mtime=@<epoch>`,
# `--owner`, `--group`, `--numeric-owner`, and the `pax-option`
# header-tweak flags. Run tar inside the builder container
# (which has GNU tar) to get the same byte-stable output the
# Linux base-image build achieves. zstd stays on the host —
# Homebrew zstd is already verified by build.rs's `which`
# fallback (and faster than re-pulling layers).
log "tar (GNU, in builder) + zstd --ultra -22 --long=27 (host)"
"$ENGINE" run --rm \
    --platform linux/arm64 \
    -v "$OUT_STAGE:/stage:ro" \
    -v "$OUT_DIR:/out" \
    "$BUILDER_TAG" \
    tar --sort=name \
        --mtime="@$SOURCE_DATE_EPOCH" \
        --owner=0 --group=0 --numeric-owner \
        --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
        -cf /out/macos-guest.tar \
        -C /stage vmlinuz initrd.img rootdisk.raw

zstd --ultra -22 --long=27 -q -f \
    "$OUT_DIR/macos-guest.tar" \
    -o "$ARTIFACT"

# ---- 8. Cleanup intermediates ----
rm -rf "$ROOTFS_DIR" "$OUT_STAGE" "$BUILD_CONTEXT" \
       "$ENTRYPOINT_TARGET_DIR" \
       "$OUT_DIR/macos-guest.tar"

ARTIFACT_SIZE=$(stat -f %z "$ARTIFACT" 2>/dev/null || stat -c %s "$ARTIFACT")
log "ok ($ARTIFACT_SIZE bytes)"
