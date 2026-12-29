#!/usr/bin/env bash
# Build the Proxenos Windows HCS guest IMAGE (bzImage + rootdisk.vhdx, packed as
# proxenos-windows-guest.tar.zst) for the native-Windows backend
# (v1.0/phase-12 first booted a control-only initramfs M12.4, the fat Node 24 +
# Bun flagship userland M12.6; byzantion/9.9-9.10 replaces the fat initramfs with
# a demand-paged VHDX rootdisk — see the Containerfile + docs/future/0037).
#
# The guest now boots initrd-less from a read-only ext4-in-VHDX rootdisk (HCS
# attaches it over SCSI -> /dev/sda; the kernel mounts it `root=/dev/sda ro` and
# execs /sbin/proxenos-init directly). This replaces the RAM-resident initramfs
# (whole userland resident, uncompressed, per UVM) with a disk demand-paged over
# storvsc + a shared host page cache — the byzantion/9.8 finding that the fat
# initramfs forces a 2 GiB memory floor motivated the change.
#
# The hosted `guest-image-windows` CI producer invokes this on Linux and passes
# the artifact to the hosted Windows bundle producer. Manual Linux builds remain
# supported (typically podman on a devbox); either path supplies the result to
# `build.rs` via the `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE` env hatch because a
# Windows host cannot build a Linux kernel + ext4 rootdisk. It honors the OUT_DIR
# / WORKSPACE_DIR env contract; both default for a standalone run.
#
# Inputs (env, optional):
#   OUT_DIR        -- where to drop the artifact     (default: $SCRIPT_DIR/out)
#   WORKSPACE_DIR  -- workspace root holding Cargo.toml (default: $SCRIPT_DIR/../..)
#   KERNEL_VERSION -- linux-X.Y.Z (default: build-kernel.sh's own)
#
# Output:
#   $OUT_DIR/proxenos-windows-guest.tar.zst -- bzImage + rootdisk.vhdx at the
#                            archive root, the two files HCS loads via
#                            LinuxKernelDirect.KernelFilePath +
#                            Devices.Scsi (the read-only VHDX rootdisk).
#                            Point PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE at it
#                            in the hosted bundle producer or a supported manual
#                            build; the daemon unpacks it via
#                            windows_guest_image.rs (the .hash-sentinel net).
#   $OUT_DIR/proxenos-windows-guest-packages.jsonl -- its Debian packages
#   $OUT_DIR/proxenos-windows-guest-LICENSES.txt   -- its licence texts
#
# Pipeline:
#   1. Cross-compile proxenos-agent-entrypoint -> x86_64-unknown-linux-musl
#      (static; deterministic flags mirror assets/firecracker-guest/build.sh).
#   2. podman/docker build the `rootfs` + `builder` Containerfile stages, and
#      record the rootfs's packages and licence texts
#      (tools/licences/guest-licences.sh).
#   3. Export the `rootfs` stage's filesystem as a tar (root-owned).
#   4. In the `builder` stage (has e2fsprogs + qemu-img), extract that tar, scrub
#      volatile artifacts, normalize mtimes, pack it as a reproducible read-only
#      ext4 (mkfs.ext4 -d), and convert to a dynamic VHDX (qemu-img).
#   5. Build the pinned kernel (build-kernel.sh; cached if bzImage present).
#   6. Pack bzImage + rootdisk.vhdx into proxenos-windows-guest.tar.zst and
#      record the archive SHA-256 (the doc-baseline pin; the runtime net is the
#      windows_guest_image.rs .hash sentinel).
#
# Reproducibility (mirrors the macos-guest / firecracker-guest rootdisk recipe):
# trixie-slim pinned by digest; deterministic entrypoint (-Ccodegen-units=1 +
# --remap-path-prefix, linked with rust-lld); scrub of apt/ldconfig artifacts
# and /etc/hosts; SOURCE_DATE_EPOCH mtime normalization; mkfs.ext4 fixed
# superblock time + -U clear + fixed hash_seed +
# no_copy_xattrs + 16MB-rounded size => the raw ext4 is BYTE-STABLE on one host
# with a warm layer cache (measured on Odin, release-readiness/T9; across hosts
# unclaimed, owed/release-readiness/t9/03). ACCEPTED (byzantion/9.9
# ledger 8): the .vhdx is NOT byte-reproducible (qemu-img stamps header GUIDs);
# the raw ext4 is the reproducibility anchor, the .hash sentinel is the runtime
# integrity net, the doc SHA pin is per-capture.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/out}"
WORKSPACE_DIR="${WORKSPACE_DIR:-$(cd "$SCRIPT_DIR/../.." && pwd)}"
mkdir -p "$OUT_DIR"
KERNEL_VERSION="$(bash "$SCRIPT_DIR/build-kernel.sh" --print-version)"

SOURCE_DATE_EPOCH=1
export SOURCE_DATE_EPOCH

log() { echo "build-windows-guest: $*" >&2; }

# The release mode (PROXENOS_GUEST_RELEASE=1); an ordinary build is unchanged.
# shellcheck source=assets/guest-release.sh
. "$SCRIPT_DIR/../guest-release.sh"
guest_release_check

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

# ---- 1. Cross-compile the entrypoint (x86_64-musl, static, deterministic) ----
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
log "[1/6] compiling proxenos-agent-entrypoint (x86_64-musl, release)"
# Deterministic build (see assets/firecracker-guest/build.sh for the full rationale):
# -Ccodegen-units=1 removes codegen-order nondeterminism; --remap-path-prefix
# (literal + realpath form) scrubs absolute build paths; env -u of the outer
# cargo's rustc-wrapper vars keeps the bytes identical under build/test/clippy;
# rust-lld (from the pinned toolchain) keeps the host's cc out of the layout.
# +crt-static is belt-and-suspenders (musl defaults to static linking).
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

ROOTFS_TAG="proxenos-windows-guest-rootfs-$$"
BUILDER_TAG="proxenos-windows-guest-builder-$$"
cleanup() {
    "$ENGINE" rm -f "${ROOTFS_TAG}-tmp" >/dev/null 2>&1 || true
    "$ENGINE" rmi -f "$ROOTFS_TAG" "$BUILDER_TAG" >/dev/null 2>&1 || true
    guest_release_cleanup
    rm -rf "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR" \
        "$OUT_DIR/rootfs-raw.tar"
    # A release build keeps the raw disk: a rebuild is compared by it.
    [[ -n "$GUEST_RELEASE" ]] || rm -f "$OUT_DIR/rootdisk.raw"
}
trap cleanup EXIT

"$ENGINE" build --platform linux/amd64 --target rootfs ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$ROOTFS_TAG" --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2
"$ENGINE" build --platform linux/amd64 --target builder ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$BUILDER_TAG" --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2

# Its packages and licence texts, beside the archive.
PLATFORM=linux/amd64 KERNEL_VERSION="$KERNEL_VERSION" bash "$WORKSPACE_DIR/tools/licences/guest-licences.sh" \
    "$ENGINE" "$BUILD_CONTEXT/Containerfile" "$ROOTFS_TAG" \
    "$OUT_DIR/proxenos-windows-guest" bun linux musl node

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

# ---- 4. Build rootdisk.ext4 -> rootdisk.vhdx in the builder ----
log "[4/6] packing read-only ext4 rootdisk (mkfs.ext4 -d) + qemu-img -> dynamic VHDX"
# `:z` relabels the bind mount for SELinux (Fedora/Bazzite rootless podman denies
# the container read/write to a host volume otherwise -- WSAEACCES's Linux cousin).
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
        sh /tmp/guest-apt-snapshot.sh finish /stage sbin/proxenos-init init
        # Scrub volatile artifacts (apt/ldconfig) so the ext4 is stable, and
        # the empty /etc/hosts some container engines add on export.
        find /stage/var/log -type f -delete 2>/dev/null || true
        rm -f /stage/var/cache/ldconfig/aux-cache /stage/etc/hosts
        # Normalize every mtime to SOURCE_DATE_EPOCH: mkfs.ext4 -d copies source
        # mtimes straight into the ext4 inodes, so the image would otherwise embed
        # wall-clock times (assets/macos-guest/build.sh step 3). -h covers symlinks.
        find /stage -depth -exec touch -h -d "@${SOURCE_DATE_EPOCH}" {} +
        # Reproducible disk size: du --apparent-size (file bytes, not block
        # allocation) + 64MB headroom, rounded up to a 16MB boundary so residual
        # KB jitter cannot shift the image size. Empty ext4 space compresses to
        # ~nothing (and a dynamic VHDX only stores allocated blocks), so the
        # headroom is effectively free.
        ROOTFS_KB=$(du -sk --apparent-size /stage | cut -f1)
        DISK_KB=$(( ((ROOTFS_KB + 65536 + 16383) / 16384) * 16384 ))
        echo "  rootfs=${ROOTFS_KB}KB disk=${DISK_KB}KB" >&2
        rm -f /out/rootdisk.raw /out/rootdisk.vhdx
        truncate -s "${DISK_KB}K" /out/rootdisk.raw
        # SOURCE_DATE_EPOCH fixes the superblock mkfs/check time; -U clear + a
        # FIXED NON-ZERO hash_seed make the raw ext4 byte-stable (an all-zero
        # hash_seed is treated as unset -> random). The disk is attached READ-ONLY
        # by the HCS backend (Scsi Attachment ReadOnly:true) and booted
        # `root=/dev/sda ro`. no_copy_xattrs: on an SELinux host the container
        # label (per-run random MCS categories) sits on every file in /stage and
        # -d would copy it into every inode (the firecracker-guest twin,
        # future/0183); tar -xf restores no xattrs, so nothing else is dropped.
        /usr/sbin/mkfs.ext4 \
            -F -q \
            -L proxenos-rootfs \
            -U clear \
            -E hash_seed=c0ffeec0-ffee-c0ff-eec0-ffeec0ffeec0,no_copy_xattrs \
            -d /stage \
            /out/rootdisk.raw
        # Convert the byte-stable raw ext4 to a dynamic (thin) VHDX. qemu-img lives
        # in THIS builder stage (never assumed on the host). ACCEPTED (ledger 8):
        # the .vhdx is NOT byte-reproducible -- qemu-img stamps header GUIDs -- so
        # the raw ext4 stays the reproducibility anchor and the archive .hash
        # sentinel is the runtime integrity net; the doc SHA pin is per-capture.
        qemu-img convert -f raw -O vhdx -o subformat=dynamic \
            /out/rootdisk.raw /out/rootdisk.vhdx
    ' < "$SCRIPT_DIR/../guest-apt-snapshot.sh" >&2
rm -f "$OUT_DIR/rootfs-raw.tar"

# ---- 5. Build the pinned kernel (cached if already present) ----
if [[ -f "$OUT_DIR/bzImage" ]]; then
    log "[5/6] bzImage present, skipping kernel build (rm it to force a rebuild)"
else
    log "[5/6] building kernel via build-kernel.sh"
    OUT_DIR="$OUT_DIR" KERNEL_VERSION="$KERNEL_VERSION" \
        bash "$SCRIPT_DIR/build-kernel.sh"
fi

# ---- 6. Pack bzImage + rootdisk.vhdx into the embedded tar.zst ----
log "[6/6] packing proxenos-windows-guest.tar.zst (bzImage + rootdisk.vhdx)"
ARTIFACT="$OUT_DIR/proxenos-windows-guest.tar.zst"
# Deterministic tar (sorted, mtime 0, root-owned) over the two inputs, then zstd.
# The two files sit at the archive root under the exact names
# windows_guest_image.rs::guest_image_paths expects (bzImage + rootdisk.vhdx).
if [[ -n "$GUEST_RELEASE" ]]; then
    guest_tools 'tar -C /out --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
        -cf - bzImage rootdisk.vhdx | zstd -19 -T4 -q -f -o /out/proxenos-windows-guest.tar.zst'
else
    tar -C "$OUT_DIR" \
        --sort=name --mtime="@0" --owner=0 --group=0 --numeric-owner \
        -cf - bzImage rootdisk.vhdx \
        | zstd -19 -q -o "$ARTIFACT" -f
fi

# The doc-pin trio: the raw ext4 is the byte-stable reproducibility anchor
# (rebuild-verifiable; not shipped), the .vhdx is per-capture (GUIDs vary), and
# the archive SHA is the runtime .hash net.
RAW_SHA=$(sha256 "$OUT_DIR/rootdisk.raw")
VHDX_SHA=$(sha256 "$OUT_DIR/rootdisk.vhdx")
VHDX_SIZE=$(($(wc -c < "$OUT_DIR/rootdisk.vhdx")))
SIZE=$(($(wc -c < "$ARTIFACT")))
SHA=$(sha256 "$ARTIFACT")
log "ok -> $ARTIFACT ($SIZE bytes)"
log "  rootdisk.raw  sha256 = $RAW_SHA  (byte-stable ext4 anchor; not shipped)"
log "  rootdisk.vhdx sha256 = $VHDX_SHA  ($VHDX_SIZE bytes; per-capture -- GUIDs vary)"
log "  archive       sha256 = $SHA"
echo "$SHA  proxenos-windows-guest.tar.zst ($SIZE bytes)"
