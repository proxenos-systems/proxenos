#!/usr/bin/env bash
# Reproducibly build proxenos-base-image.tar.zst.
#
# Invoked by crates/proxenos-sandbox/build.rs at compile time.
# Inputs (env vars):
#   OUT_DIR          -- where to drop the artifact (cargo build dir)
#   WORKSPACE_DIR    -- workspace root (the dir holding `Cargo.toml`)
#
# Outputs:
#   $OUT_DIR/proxenos-base-image.tar.zst
#
# Pipeline:
#   1. Build proxenos-agent-entrypoint statically against musl.
#   2. Build the OCI image via podman (or docker).
#   3. Export the rootfs as an uncompressed tar.
#   4. Re-tar deterministically (sorted, fixed mtime/owner, no atime).
#   5. zstd --ultra -22 --long=27 for stable, small output.
#
# Reproducibility:
#   - The base image is pinned by sha256 in Containerfile.
#   - SOURCE_DATE_EPOCH=1 fixes timestamps in the re-tar step.
#   - --sort=name + --owner=0 + --group=0 + --numeric-owner + the
#     PAX header tweak strip every host-specific bit from tar headers.
#   - zstd is deterministic given identical input.
#
# Two distinct rebuilds on different machines produce byte-identical
# output as long as: same musl entrypoint sources, same Containerfile
# digest pin, same script revision. Drift in the daemon's embedded
# hash means somebody edited one of those.

set -euo pipefail

if [[ -z "${OUT_DIR:-}" ]]; then
    echo "build-base-image: OUT_DIR not set" >&2
    exit 2
fi
if [[ -z "${WORKSPACE_DIR:-}" ]]; then
    echo "build-base-image: WORKSPACE_DIR not set" >&2
    exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOURCE_DATE_EPOCH=1
export SOURCE_DATE_EPOCH

# 1. Build the entrypoint statically. Use a separate target dir so
# we don't conflict with the parent cargo invocation that called us.
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
echo "build-base-image: compiling proxenos-agent-entrypoint (musl, release)" >&2
cargo build \
    --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
    -p proxenos-agent-entrypoint \
    --target x86_64-unknown-linux-musl \
    --release \
    --target-dir "$ENTRYPOINT_TARGET_DIR" \
    --quiet

ENTRYPOINT_BIN="$ENTRYPOINT_TARGET_DIR/x86_64-unknown-linux-musl/release/proxenos-agent-entrypoint"
if [[ ! -f "$ENTRYPOINT_BIN" ]]; then
    echo "build-base-image: entrypoint binary missing at $ENTRYPOINT_BIN" >&2
    exit 1
fi

# Stage the entrypoint into the build context for COPY to find.
BUILD_CONTEXT="$OUT_DIR/build-context"
rm -rf "$BUILD_CONTEXT"
mkdir -p "$BUILD_CONTEXT"
cp "$ENTRYPOINT_BIN" "$BUILD_CONTEXT/proxenos-agent-entrypoint"
cp "$SCRIPT_DIR/Containerfile" "$BUILD_CONTEXT/Containerfile"

# 2. Build the OCI image. Prefer podman (rootless on Fedora hosts);
# fall back to docker.
if command -v podman >/dev/null 2>&1; then
    ENGINE=podman
elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
else
    echo "build-base-image: neither podman nor docker found in PATH" >&2
    echo "  install one (e.g. 'sudo apt install podman' or 'sudo dnf install podman')" >&2
    exit 1
fi
echo "build-base-image: container engine = $ENGINE" >&2

# Tag is per-build (random suffix) so concurrent builds don't collide.
TAG="proxenos-base-image-build-$$"
trap '"$ENGINE" rmi -f "$TAG" >/dev/null 2>&1 || true; "$ENGINE" rm -f "${TAG}-tmp" >/dev/null 2>&1 || true' EXIT

"$ENGINE" build \
    --tag "$TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

# 3. Export the rootfs.
echo "build-base-image: exporting rootfs" >&2
"$ENGINE" create --name "${TAG}-tmp" "$TAG" >/dev/null
"$ENGINE" export "${TAG}-tmp" -o "$OUT_DIR/rootfs-raw.tar"
"$ENGINE" rm "${TAG}-tmp" >/dev/null

# 4. Unpack and re-tar deterministically.
ROOTFS_STAGE="$OUT_DIR/rootfs-stage"
rm -rf "$ROOTFS_STAGE"
mkdir -p "$ROOTFS_STAGE"
tar -xf "$OUT_DIR/rootfs-raw.tar" -C "$ROOTFS_STAGE"
rm -f "$OUT_DIR/rootfs-raw.tar"

echo "build-base-image: deterministic re-tar" >&2
# `tar` flags chosen for byte-stable output:
#   --sort=name           -- byte-stable directory ordering
#   --mtime=@SDE          -- fix mtime to SOURCE_DATE_EPOCH
#   --owner=0 --group=0
#     --numeric-owner     -- strip host uid metadata
#   --pax-option=...      -- delete atime/ctime from extended headers
#                            (these vary across rebuilds even when
#                            content is identical)
tar --sort=name \
    --mtime="@$SOURCE_DATE_EPOCH" \
    --owner=0 --group=0 --numeric-owner \
    --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
    -cf "$OUT_DIR/rootfs.tar" \
    -C "$ROOTFS_STAGE" .

# 5. Compress with zstd's max-compression long mode.
echo "build-base-image: zstd --ultra -22 --long=27" >&2
zstd --ultra -22 --long=27 -q -f \
     "$OUT_DIR/rootfs.tar" \
     -o "$OUT_DIR/proxenos-base-image.tar.zst"

# Cleanup intermediates. The artifact stays at the cargo-cached path.
rm -rf "$ROOTFS_STAGE" "$OUT_DIR/rootfs.tar" "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR"

ARTIFACT_SIZE=$(stat -c %s "$OUT_DIR/proxenos-base-image.tar.zst")
echo "build-base-image: ok ($ARTIFACT_SIZE bytes)" >&2
