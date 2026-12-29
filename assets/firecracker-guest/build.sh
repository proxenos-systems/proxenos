#!/usr/bin/env bash
# Build the Proxenos Firecracker micro-VM guest IMAGE (vmlinux + rootdisk.ext4,
# packed as proxenos-firecracker-guest.tar.zst) for the Linux micro-VM backend
# (byzantion/8.2, ADR 0023).
#
# Like the Windows guest (and unlike the macOS guest), this never runs at cargo
# time: the kernel compile does not belong in a `cargo build`. CI's
# guest-image-firecracker job runs it on a hosted runner, and the Linux proxd
# bundle producers embed that archive through the
# PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE env hatch. The self-hosted `linux`
# lane runs it too, and boots the two files of its own build. By hand it runs on
# a Linux box with podman (Odin). It honors the OUT_DIR / WORKSPACE_DIR env
# contract; both default for a standalone run.
#
# Inputs (env, optional):
#   OUT_DIR        -- where to drop the artifact       (default: $SCRIPT_DIR/out)
#   WORKSPACE_DIR  -- workspace root holding Cargo.toml (default: $SCRIPT_DIR/../..)
#   KERNEL_VERSION -- linux-X.Y.Z (default: build-kernel.sh's own)
#
# Output:
#   $OUT_DIR/proxenos-firecracker-guest.tar.zst -- vmlinux + rootdisk.ext4 at
#                            the archive root, the two files the daemon unpacks
#                            via firecracker_guest_image.rs (the .hash-sentinel
#                            net) and the backend PUTs to /boot-source +
#                            /drives/rootfs. Point
#                            PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE at it to
#                            embed it in proxd.
#   $OUT_DIR/proxenos-firecracker-guest-packages.jsonl -- its Debian packages
#   $OUT_DIR/proxenos-firecracker-guest-LICENSES.txt   -- its licence texts
#
# Pipeline:
#   1. Cross-compile proxenos-agent-entrypoint -> x86_64-unknown-linux-musl
#      (static; the deterministic flags are explained at step 1 below).
#   2. podman/docker build the `rootfs` + `builder` Containerfile stages, and
#      record the rootfs's packages and licence texts
#      (tools/licences/guest-licences.sh).
#   3. Export the `rootfs` stage's filesystem as a tar.
#   4. In the `builder` stage (has e2fsprogs), extract that tar, scrub volatile
#      artifacts, and pack it into a reproducible READ-ONLY ext4 via
#      `mkfs.ext4 -d` (the macOS-guest rootdisk recipe).
#   5. Build the pinned kernel (build-kernel.sh; cached if vmlinux present).
#   6. Pack vmlinux + rootdisk.ext4 into proxenos-firecracker-guest.tar.zst and
#      record the archive SHA-256 (the doc-baseline pin; the runtime net is the
#      firecracker_guest_image.rs .hash sentinel).
#
# Reproducibility (best-effort): trixie-slim pinned by digest; deterministic
# entrypoint (-Ccodegen-units=1 + --remap-path-prefix, linked with rust-lld);
# scrub of apt/ldconfig artifacts and /etc/hosts; mkfs.ext4 fixed superblock time
# (SOURCE_DATE_EPOCH) + -U clear + fixed hash_seed + no_copy_xattrs +
# 16MB-rounded disk size.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
WORKSPACE_DIR="${WORKSPACE_DIR:-$(cd "$SCRIPT_DIR/../.." && pwd)}"
mkdir -p "$OUT_DIR"
KERNEL_VERSION="$(bash "$SCRIPT_DIR/build-kernel.sh" --print-version)"

SOURCE_DATE_EPOCH=1
export SOURCE_DATE_EPOCH

log() { echo "build-firecracker-guest: $*" >&2; }

# The release mode (PROXENOS_GUEST_RELEASE=1); an ordinary build is unchanged.
# shellcheck source=assets/guest-release.sh
. "$SCRIPT_DIR/../guest-release.sh"
guest_release_check

# ---- 1. Cross-compile the entrypoint (x86_64-musl, static, deterministic) ----
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
log "[1/6] compiling proxenos-agent-entrypoint (x86_64-musl, release)"
# Deterministic entrypoint build; the Windows and macOS guests' build.sh do the
# same and point here for the reasons. Without this, two builds of the same
# sources produce byte-different binaries, which alone makes the image
# non-reproducible. Four things are required:
#
#   1. -Ccodegen-units=1 -- removes parallel-codegen ordering nondeterminism.
#   2. --remap-path-prefix -- scrubs absolute build paths, so the binary does
#      not depend on where it was built: the workspace, the cargo home, the
#      rustc sysroot and the target dir. Each prefix is remapped in BOTH its
#      literal and realpath form: on distros where /home is a symlink to
#      /var/home (Fedora Atomic), cargo and rustc disagree on which form they
#      embed, so a single-form remap misses half the paths.
#   3. env -u of an outer cargo's rustc-invocation vars. When a build.sh runs
#      as a cargo build script (the macOS guest's does), the OUTER command
#      leaks environment that changes the inner build: CARGO_ENCODED_RUSTFLAGS
#      takes precedence over RUSTFLAGS (silently dropping every flag above),
#      and RUSTC_WORKSPACE_WRAPPER / RUSTC_WRAPPER (set by `cargo clippy`,
#      sccache, etc.) swap rustc for a wrapper that emits a byte-different
#      binary. Clearing all three makes the entrypoint identical under
#      `cargo build`, `cargo test` and `cargo clippy`.
#   4. linker=rust-lld -- it ships with the pinned toolchain. The target's
#      default is the host's cc, and two hosts' linkers lay the same code
#      out differently. Set here because cargo looks for .cargo/config.toml
#      from the current directory, so the entrypoint crate's is not read.
if [[ -n "$GUEST_RELEASE" ]]; then
    trap guest_release_cleanup EXIT  # until `cleanup` below, which calls it too
    guest_release_compile x86_64-unknown-linux-musl entrypoint-build/x86_64-unknown-linux-musl/release
else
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
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
        RUSTFLAGS="$ENTRYPOINT_RUSTFLAGS" cargo build \
        --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
        -p proxenos-agent-entrypoint \
        --target x86_64-unknown-linux-musl \
        --release \
        --target-dir "$ENTRYPOINT_TARGET_DIR" \
        --quiet
fi

ENTRYPOINT_BIN="$ENTRYPOINT_TARGET_DIR/x86_64-unknown-linux-musl/release/proxenos-agent-entrypoint"
if [[ ! -f "$ENTRYPOINT_BIN" ]]; then
    log "entrypoint binary missing at $ENTRYPOINT_BIN"
    exit 1
fi
log "  entrypoint: $(du -h "$ENTRYPOINT_BIN" | cut -f1)"

# ---- 2. Build the rootfs + builder Containerfile stages ----
if [[ -n "$GUEST_RELEASE" ]]; then
    :  # guest_release_check chose it
elif command -v podman >/dev/null 2>&1; then
    ENGINE=podman
elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
else
    log "neither podman nor docker in PATH (on Fedora: sudo dnf install podman)"
    exit 1
fi
log "[2/6] building rootfs + builder images ($ENGINE, linux/amd64)"
BUILD_CONTEXT="$OUT_DIR/build-context"
rm -rf "$BUILD_CONTEXT"
mkdir -p "$BUILD_CONTEXT"
cp "$ENTRYPOINT_BIN" "$BUILD_CONTEXT/proxenos-agent-entrypoint"
cp "$SCRIPT_DIR/Containerfile" "$BUILD_CONTEXT/Containerfile"
cp "$SCRIPT_DIR/../guest-trust-check.sh" "$BUILD_CONTEXT/guest-trust-check.sh"
cp "$SCRIPT_DIR/../guest-apt-snapshot.sh" "$BUILD_CONTEXT/guest-apt-snapshot.sh"

ROOTFS_TAG="proxenos-firecracker-guest-rootfs-$$"
BUILDER_TAG="proxenos-firecracker-guest-builder-$$"
cleanup() {
    "$ENGINE" rm -f "${ROOTFS_TAG}-tmp" >/dev/null 2>&1 || true
    "$ENGINE" rmi -f "$ROOTFS_TAG" "$BUILDER_TAG" >/dev/null 2>&1 || true
    guest_release_cleanup
    rm -rf "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR" "$OUT_DIR/rootfs-raw.tar"
}
trap cleanup EXIT

"$ENGINE" build --platform linux/amd64 --target rootfs ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$ROOTFS_TAG" --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2
"$ENGINE" build --platform linux/amd64 --target builder ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$BUILDER_TAG" --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2

# Its packages and licence texts, beside the archive.
PLATFORM=linux/amd64 KERNEL_VERSION="$KERNEL_VERSION" bash "$WORKSPACE_DIR/tools/licences/guest-licences.sh" \
    "$ENGINE" "$BUILD_CONTEXT/Containerfile" "$ROOTFS_TAG" \
    "$OUT_DIR/proxenos-firecracker-guest" bun linux musl node

# ---- 3. Export the rootfs stage (root-owned) ----
log "[3/6] exporting rootfs"
if [[ -n "$GUEST_RELEASE" ]]; then
    # The stage as it was built: `export` adds files of the engine's own.
    "$ENGINE" build --platform linux/amd64 --target rootfs "${GUEST_BUILD_ARGS[@]}" \
        --output "type=tar,dest=$OUT_DIR/rootfs-raw.tar" \
        --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2
else
    "$ENGINE" create --platform linux/amd64 --name "${ROOTFS_TAG}-tmp" "$ROOTFS_TAG" >/dev/null
    "$ENGINE" export "${ROOTFS_TAG}-tmp" -o "$OUT_DIR/rootfs-raw.tar"
    "$ENGINE" rm "${ROOTFS_TAG}-tmp" >/dev/null
fi

# ---- 4. Build rootdisk.ext4 via mkfs.ext4 -d in the builder (has e2fsprogs) ----
log "[4/6] packing read-only ext4 rootdisk (mkfs.ext4 -d)"
# `:z` relabels the bind mount for SELinux (Fedora/Bazzite rootless podman).
"$ENGINE" run --rm -i --platform linux/amd64 \
    -e SOURCE_DATE_EPOCH \
    -e "DEBIAN_SNAPSHOT=$DEBIAN_SNAPSHOT" \
    -v "$OUT_DIR:/out:z" \
    "$BUILDER_TAG" \
    bash -c '
        set -euo pipefail
        rm -rf /stage && mkdir -p /stage
        tar -C /stage -xf /out/rootfs-raw.tar
        # The script on stdin.
        cat > /tmp/guest-apt-snapshot.sh
        sh /tmp/guest-apt-snapshot.sh finish /stage sbin/proxenos-init
        # Scrub volatile artifacts (apt/ldconfig) so the rootdisk is stable, and
        # the empty /etc/hosts some container engines add on export.
        find /stage/var/log -type f -delete 2>/dev/null || true
        rm -f /stage/var/cache/ldconfig/aux-cache /stage/etc/hosts
        # Reproducible disk size: du --apparent-size (file bytes, not block
        # allocation) + 64MB headroom, rounded up to a 16MB boundary so residual
        # KB jitter cannot shift the image size. Empty ext4 space compresses to
        # ~nothing under zstd, so the rounding is effectively free.
        ROOTFS_KB=$(du -sk --apparent-size /stage | cut -f1)
        DISK_KB=$(( ((ROOTFS_KB + 65536 + 16383) / 16384) * 16384 ))
        echo "  rootfs=${ROOTFS_KB}KB disk=${DISK_KB}KB" >&2
        rm -f /out/rootdisk.ext4
        truncate -s "${DISK_KB}K" /out/rootdisk.ext4
        # SOURCE_DATE_EPOCH fixes the superblock mkfs/check time; -U clear + a
        # FIXED NON-ZERO hash_seed make the image byte-stable (an all-zero
        # hash_seed is treated as unset -> random). The image is mounted
        # READ-ONLY by the backend (is_read_only=true) + enforced EROFS in-guest.
        # no_copy_xattrs: on an SELinux host (Fedora/Bazzite podman) every file
        # in /stage carries the container label with per-run random MCS
        # categories, and -d would copy it into every inode, so two builds
        # differed (future/0183). tar -xf restores no xattrs, so the label is
        # the only xattr there is to copy; the guest uses none.
        /usr/sbin/mkfs.ext4 \
            -F -q \
            -L proxenos-rootfs \
            -U clear \
            -E hash_seed=c0ffeec0-ffee-c0ff-eec0-ffeec0ffeec0,no_copy_xattrs \
            -d /stage \
            /out/rootdisk.ext4
    ' < "$SCRIPT_DIR/../guest-apt-snapshot.sh" >&2
rm -f "$OUT_DIR/rootfs-raw.tar"

# ---- 5. Build the pinned kernel (cached if already present) ----
if [[ -f "$OUT_DIR/vmlinux" ]]; then
    log "[5/6] vmlinux present, skipping kernel build (rm it to force a rebuild)"
else
    log "[5/6] building kernel via build-kernel.sh"
    OUT_DIR="$OUT_DIR" KERNEL_VERSION="$KERNEL_VERSION" \
        bash "$SCRIPT_DIR/build-kernel.sh"
fi

# ---- 6. Pack vmlinux + rootdisk.ext4 into the embedded tar.zst ----
log "[6/6] packing proxenos-firecracker-guest.tar.zst (vmlinux + rootdisk.ext4)"
ARTIFACT="$OUT_DIR/proxenos-firecracker-guest.tar.zst"
# Deterministic tar (sorted, mtime 0, root-owned) over the two reproducible
# inputs, then zstd. The two files sit at the archive root under the exact names
# firecracker_guest_image.rs::guest_image_paths expects.
if [[ -n "$GUEST_RELEASE" ]]; then
    guest_tools 'tar -C /out --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
        -cf - vmlinux rootdisk.ext4 | zstd -19 -T4 -q -f -o /out/proxenos-firecracker-guest.tar.zst'
else
    tar -C "$OUT_DIR" \
        --sort=name --mtime="@0" --owner=0 --group=0 --numeric-owner \
        -cf - vmlinux rootdisk.ext4 \
        | zstd -19 -q -o "$ARTIFACT" -f
fi

SIZE=$(($(wc -c < "$ARTIFACT")))
if command -v sha256sum >/dev/null 2>&1; then
    SHA=$(sha256sum "$ARTIFACT" | cut -d' ' -f1)
else
    SHA=$(shasum -a 256 "$ARTIFACT" | cut -d' ' -f1)
fi
log "ok -> $ARTIFACT ($SIZE bytes)"
log "  sha256 = $SHA"
echo "$SHA  proxenos-firecracker-guest.tar.zst ($SIZE bytes)"
