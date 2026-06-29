#!/usr/bin/env bash
# Build the Proxenos Windows HCS guest INITRAMFS (initrd.img) for the
# native-Windows backend (v1.0/phase-12 M12.4).
#
# Unlike the macOS/Linux image builds, this is invoked MANUALLY (typically on the
# Odin Linux devbox via podman) and staged onto the Windows host (Mjolnir) — the
# `windows_guest_image.rs` embed module + build.rs wiring are M12.5. It still
# honors the OUT_DIR / WORKSPACE_DIR env contract so that wiring is mechanical;
# both default for a standalone run.
#
# Inputs (env, optional):
#   OUT_DIR        -- where to drop initrd.img      (default: $SCRIPT_DIR/out)
#   WORKSPACE_DIR  -- workspace root holding Cargo.toml (default: $SCRIPT_DIR/../..)
#
# Output:
#   $OUT_DIR/initrd.img   -- the gzip-cpio (newc) initramfs HCS loads via
#                            LinuxKernelDirect.InitRdPath. Stage it on Mjolnir
#                            (icacls RX for S-1-5-83-0) and point the live test's
#                            PROXENOS_WINDOWS_GUEST_INITRD at it. The kernel is
#                            reused from WSL2 on the host (this build ships none).
#
# Pipeline:
#   1. Cross-compile proxenos-agent-entrypoint -> x86_64-unknown-linux-musl
#      (static; deterministic flags mirror assets/base-image/build.sh).
#   2. podman/docker build the `rootfs` + `builder` Containerfile stages.
#   3. Export the `rootfs` stage's filesystem as a tar (root-owned, no cpio).
#   4. In the `builder` stage (has cpio), extract that tar, scrub volatile
#      artifacts, and pack it as a reproducible gzip-cpio (newc) initramfs.
#   5. Record the initrd.img SHA-256 (the doc-baseline pin; the .hash-sentinel
#      embed discipline is M12.5).
#
# Reproducibility (best-effort for M12.4): trixie-slim pinned by digest;
# deterministic entrypoint (-Ccodegen-units=1 + --remap-path-prefix); scrub of
# apt/ldconfig artifacts; `find | sort` + `cpio --reproducible` + `gzip -n`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
WORKSPACE_DIR="${WORKSPACE_DIR:-$(cd "$SCRIPT_DIR/../.." && pwd)}"
mkdir -p "$OUT_DIR"

SOURCE_DATE_EPOCH=1
export SOURCE_DATE_EPOCH

log() { echo "build-windows-guest: $*" >&2; }

# ---- 1. Cross-compile the entrypoint (x86_64-musl, static, deterministic) ----
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
log "[1/5] compiling proxenos-agent-entrypoint (x86_64-musl, release)"
# Deterministic build (see assets/base-image/build.sh for the full rationale):
# -Ccodegen-units=1 removes codegen-order nondeterminism; --remap-path-prefix
# (literal + realpath form) scrubs absolute build paths; env -u of the outer
# cargo's rustc-wrapper vars keeps the bytes identical under build/test/clippy.
# +crt-static is belt-and-suspenders (musl defaults to static linking).
ENTRYPOINT_RUSTFLAGS="-C target-feature=+crt-static -Ccodegen-units=1"
_add_remap() {
    ENTRYPOINT_RUSTFLAGS+=" --remap-path-prefix=$1=$2"
    local real
    real="$(realpath -m "$1" 2>/dev/null || echo "$1")"
    if [[ "$real" != "$1" ]]; then
        ENTRYPOINT_RUSTFLAGS+=" --remap-path-prefix=$real=$2"
    fi
}
_add_remap "$WORKSPACE_DIR" /proxenos-src
_add_remap "${CARGO_HOME:-$HOME/.cargo}" /cargo-home
_add_remap "$HOME/.cargo" /cargo-home
_add_remap "$(rustc --print sysroot)" /rustc-sysroot
_add_remap "$ENTRYPOINT_TARGET_DIR" /build
env -u CARGO_ENCODED_RUSTFLAGS -u RUSTC_WORKSPACE_WRAPPER -u RUSTC_WRAPPER \
    RUSTFLAGS="$ENTRYPOINT_RUSTFLAGS" cargo build \
    --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
    -p proxenos-agent-entrypoint \
    --target x86_64-unknown-linux-musl \
    --release \
    --target-dir "$ENTRYPOINT_TARGET_DIR" \
    --quiet

ENTRYPOINT_BIN="$ENTRYPOINT_TARGET_DIR/x86_64-unknown-linux-musl/release/proxenos-agent-entrypoint"
if [[ ! -f "$ENTRYPOINT_BIN" ]]; then
    log "entrypoint binary missing at $ENTRYPOINT_BIN"
    exit 1
fi
log "  entrypoint: $(du -h "$ENTRYPOINT_BIN" | cut -f1)"

# ---- 2. Build the rootfs + builder Containerfile stages ----
if command -v podman >/dev/null 2>&1; then
    ENGINE=podman
elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
else
    log "neither podman nor docker in PATH (on Fedora: sudo dnf install podman)"
    exit 1
fi
log "[2/5] building rootfs + builder images ($ENGINE, linux/amd64)"
BUILD_CONTEXT="$OUT_DIR/build-context"
rm -rf "$BUILD_CONTEXT"
mkdir -p "$BUILD_CONTEXT"
cp "$ENTRYPOINT_BIN" "$BUILD_CONTEXT/proxenos-agent-entrypoint"
cp "$SCRIPT_DIR/Containerfile" "$BUILD_CONTEXT/Containerfile"

ROOTFS_TAG="proxenos-windows-guest-rootfs-$$"
BUILDER_TAG="proxenos-windows-guest-builder-$$"
cleanup() {
    "$ENGINE" rm -f "${ROOTFS_TAG}-tmp" >/dev/null 2>&1 || true
    "$ENGINE" rmi -f "$ROOTFS_TAG" "$BUILDER_TAG" >/dev/null 2>&1 || true
    rm -rf "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR" "$OUT_DIR/rootfs-raw.tar"
}
trap cleanup EXIT

"$ENGINE" build --platform linux/amd64 --target rootfs \
    --tag "$ROOTFS_TAG" --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2
"$ENGINE" build --platform linux/amd64 --target builder \
    --tag "$BUILDER_TAG" --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2

# ---- 3. Export the rootfs stage (root-owned, no cpio) ----
log "[3/5] exporting rootfs"
"$ENGINE" create --platform linux/amd64 --name "${ROOTFS_TAG}-tmp" "$ROOTFS_TAG" >/dev/null
"$ENGINE" export "${ROOTFS_TAG}-tmp" -o "$OUT_DIR/rootfs-raw.tar"
"$ENGINE" rm "${ROOTFS_TAG}-tmp" >/dev/null

# ---- 4. Pack the initramfs in the builder (has cpio; cpio never ships) ----
log "[4/5] packing gzip-cpio (newc) initramfs"
# `:z` relabels the bind mount for SELinux (Fedora/Bazzite rootless podman denies
# the container read/write to a host volume otherwise — WSAEACCES's Linux cousin).
"$ENGINE" run --rm --platform linux/amd64 \
    -v "$OUT_DIR:/out:z" \
    "$BUILDER_TAG" \
    bash -c '
        set -euo pipefail
        rm -rf /stage && mkdir -p /stage
        tar -C /stage -xf /out/rootfs-raw.tar
        # Scrub volatile artifacts (apt/ldconfig) so the initramfs is stable.
        find /stage/var/log -type f -delete 2>/dev/null || true
        rm -f /stage/var/cache/ldconfig/aux-cache
        # newc cpio + gzip. sorted find + --reproducible (mtime 0, renumber
        # inodes) + gzip -n (no name/mtime header) => byte-stable given the
        # same (digest-pinned, deterministic-entrypoint) rootfs.
        cd /stage
        find . -mindepth 1 -print0 | LC_ALL=C sort -z \
            | cpio --null --create --format=newc --reproducible --quiet \
            | gzip -9 -n > /out/initrd.img
    ' >&2
rm -f "$OUT_DIR/rootfs-raw.tar"

# ---- 5. Record the SHA-256 baseline ----
SIZE=$(stat -c %s "$OUT_DIR/initrd.img")
if command -v sha256sum >/dev/null 2>&1; then
    SHA=$(sha256sum "$OUT_DIR/initrd.img" | cut -d' ' -f1)
else
    SHA=$(shasum -a 256 "$OUT_DIR/initrd.img" | cut -d' ' -f1)
fi
log "[5/5] ok -> $OUT_DIR/initrd.img ($SIZE bytes)"
log "  sha256 = $SHA"
echo "$SHA  initrd.img ($SIZE bytes)"
