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
#   5. zstd for stable, small output. Level defaults to 12 (fast; what dev and
#      cold CI pay) and is raised to 22 for releases via
#      PROXENOS_BASE_IMAGE_ZSTD_LEVEL — see step 5 for the measurements.
#
# Reproducibility:
#   - The base image is pinned by sha256 in Containerfile.
#   - The entrypoint is built with -Ccodegen-units=1 + --remap-path-prefix
#     so its bytes don't depend on codegen scheduling or build paths, and
#     linked with the toolchain's rust-lld, not the host's cc.
#   - Non-deterministic runtime artifacts (apt/dpkg/ldconfig logs and
#     caches) are scrubbed from the rootfs before the re-tar.
#   - SOURCE_DATE_EPOCH=1 fixes timestamps in the re-tar step.
#   - --sort=name + --owner=0 + --group=0 + --numeric-owner + the
#     PAX header tweak strip every host-specific bit from tar headers.
#   - zstd is deterministic given identical input AND identical settings —
#     which is why the worker count is pinned (-T4, never -T0) and the level
#     is an explicit input rather than a host-dependent default.
#
# Two rebuilds on the SAME machine, within one apt mirror state and with a
# warm layer cache, produce byte-identical output (measured on Odin,
# release-readiness/T9; a cold-cache pair is unmeasured here). Two rebuilds
# on DIFFERENT machines would additionally need the same rustc, musl-target,
# tar and zstd versions, the same container engine, the same pinned Debian
# digest, the same PROXENOS_BASE_IMAGE_ZSTD_LEVEL and the same apt mirror
# state; that is not claimed today (owed/release-readiness/t9/03).
# Drift in the daemon's embedded hash means an input changed or the mirror
# moved.
#
# NOTE: nothing pins the artifact's HASH VALUE. `base_image.rs` computes the
# SHA-256 at runtime and uses it purely as a re-unpack sentinel, so changing
# the level changes the bytes, the sentinel fires once, and the guest tree is
# re-unpacked. Reproducibility here means "same inputs -> same bytes", not
# "these particular bytes forever".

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

log() { echo "build-base-image: $*" >&2; }

# The release mode (PROXENOS_GUEST_RELEASE=1); an ordinary build is unchanged.
# shellcheck source=assets/guest-release.sh
. "$SCRIPT_DIR/../guest-release.sh"
guest_release_start
if [[ -n "$GUEST_RELEASE" ]]; then GUEST_BUILD_ARGS+=(--platform linux/amd64); fi

# 1. Build the entrypoint statically. Use a separate target dir so
# we don't conflict with the parent cargo invocation that called us.
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
echo "build-base-image: compiling proxenos-agent-entrypoint (musl, release)" >&2
# Deterministic entrypoint build. Without this, two builds of the same
# sources produce byte-different binaries (same size, ~86% of bytes differ
# + a fresh GNU build-id), which alone makes the embedded image
# non-reproducible. Four things are required:
#
#   1. -Ccodegen-units=1 -- removes parallel-codegen ordering nondeterminism.
#   2. --remap-path-prefix -- scrub absolute build paths so the binary does
#      not depend on where it was built: the workspace, the cargo home, the
#      rustc sysroot, and the per-OUT_DIR target dir (which embeds the cargo
#      build-script fingerprint, so it differs between the two proxenos-
#      sandbox build configs produced by one `cargo build --workspace`).
#      Each prefix is remapped in BOTH its literal and realpath form: on
#      distros where /home is a symlink to /var/home (Fedora Atomic), cargo
#      and rustc disagree on which form they embed, so a single-form remap
#      misses half the paths.
#   3. env -u of the outer cargo's rustc-invocation vars. When build.sh runs
#      as a cargo build script, the OUTER command leaks environment that
#      changes the inner build: CARGO_ENCODED_RUSTFLAGS takes precedence over
#      RUSTFLAGS (silently dropping every flag above), and
#      RUSTC_WORKSPACE_WRAPPER / RUSTC_WRAPPER (set by `cargo clippy`,
#      sccache, etc.) swap rustc for a wrapper that emits a byte-different
#      binary. Clearing all three makes the entrypoint identical whether
#      build.sh was invoked under `cargo build`, `cargo test`, or
#      `cargo clippy`.
#   4. linker=rust-lld -- it ships with the pinned toolchain. The target's
#      default is the host's cc, and two hosts' linkers lay the same code
#      out differently. Set here because cargo looks for .cargo/config.toml
#      from the current directory, so the entrypoint crate's is not read.
#
# Verified: two builds to different target dirs yield an identical SHA-256,
# with no host path or fingerprint leaking into the binary. (Linked with
# rust-lld, it carries no GNU build-id.)
if [[ -n "$GUEST_RELEASE" ]]; then
guest_release_compile x86_64-unknown-linux-musl entrypoint-build/x86_64-unknown-linux-musl/release
else
ENTRYPOINT_RUSTFLAGS="-Ccodegen-units=1"
_add_remap() {  # remap $1 -> $2 in both literal and realpath form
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
_add_remap "$ENTRYPOINT_TARGET_DIR" /build  # under the workspace; listed last so it wins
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
    echo "build-base-image: entrypoint binary missing at $ENTRYPOINT_BIN" >&2
    exit 1
fi

# Stage the entrypoint into the build context for COPY to find.
BUILD_CONTEXT="$OUT_DIR/build-context"
rm -rf "$BUILD_CONTEXT"
mkdir -p "$BUILD_CONTEXT"
cp "$ENTRYPOINT_BIN" "$BUILD_CONTEXT/proxenos-agent-entrypoint"
cp "$SCRIPT_DIR/Containerfile" "$BUILD_CONTEXT/Containerfile"
cp "$SCRIPT_DIR/../guest-trust-check.sh" "$BUILD_CONTEXT/guest-trust-check.sh"
cp "$SCRIPT_DIR/../guest-apt-snapshot.sh" "$BUILD_CONTEXT/guest-apt-snapshot.sh"

# 2. Build the OCI image. Prefer podman (rootless on Fedora hosts);
# fall back to docker.
if [[ -n "$GUEST_RELEASE" ]]; then
    :  # guest_release_start chose it
elif command -v podman >/dev/null 2>&1; then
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

"$ENGINE" build ${GUEST_BUILD_ARGS[@]+"${GUEST_BUILD_ARGS[@]}"} \
    --tag "$TAG" \
    --file "$BUILD_CONTEXT/Containerfile" \
    "$BUILD_CONTEXT" >&2

# In a release build, steps 3 to 5 run in the compiler container, unpacking as an
# ordinary user would (no owners, umask 022), as the steps below do on the host.
if [[ -n "$GUEST_RELEASE" ]]; then
    "$ENGINE" build --platform linux/amd64 --build-arg "DEBIAN_SNAPSHOT=$DEBIAN_SNAPSHOT" \
        --output "type=tar,dest=$OUT_DIR/rootfs-raw.tar" \
        --file "$BUILD_CONTEXT/Containerfile" "$BUILD_CONTEXT" >&2
    guest_tools '
        mkdir /stage
        tar --no-same-owner --no-same-permissions -C /stage -xf /out/rootfs-raw.tar
        mv /stage/etc/apt/debian.sources.live /stage/etc/apt/sources.list.d/debian.sources
        # Rosetta, which runs x86_64 steps on a Mac, leaves this behind.
        rm -rf /stage/root/.cache/rosetta
        [ ! -d /stage/root/.cache ] || rmdir --ignore-fail-on-non-empty /stage/root/.cache
        # What the last steps of the image make: an engine can lose them.
        [ -x /stage/usr/local/bin/proxenos-agent-entrypoint ] && [ -d /stage/run/proxenos ] \
            || { echo "the exported rootfs lacks its last steps; not packing it" >&2; exit 1; }
        find /stage/var/log -type f -delete
        rm -f /stage/var/cache/ldconfig/aux-cache /stage/etc/hosts
        tar --sort=name --mtime=@1 --owner=0 --group=0 --numeric-owner \
            --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
            -C /stage -cf - . \
            | zstd --ultra -22 --long=27 -T4 -q -f -o /out/proxenos-base-image.tar.zst'
    rm -rf "$OUT_DIR/rootfs-raw.tar" "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR"
    log "ok ($(($(wc -c < "$OUT_DIR/proxenos-base-image.tar.zst"))) bytes)"
    exit 0
fi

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
# What the last steps of the image make: an engine can lose them.
if [[ ! -x "$ROOTFS_STAGE/usr/local/bin/proxenos-agent-entrypoint" || ! -d "$ROOTFS_STAGE/run/proxenos" ]]; then
    echo "build-base-image: the exported rootfs lacks its last steps; not packing it" >&2
    exit 1
fi

# Scrub non-deterministic runtime artifacts that survive the
# Containerfile cleanup. Each varies run-to-run by wall-clock time or
# host-specific ordering and would otherwise break byte-reproducibility:
#   /var/log/**           -- apt's history.log/term.log carry install
#                            timestamps; the Containerfile's
#                            `/var/log/*.log` glob does not recurse into
#                            the apt/ subdir, so they leak through. dpkg
#                            and alternatives logs are timestamped too.
#                            A base image ships empty logs; apt/dpkg
#                            recreate them on first use in the sandbox.
#   /var/cache/ldconfig/aux-cache -- ldconfig's cache encodes mtimes and
#                            scan order; regenerated on demand at runtime.
#   /etc/hosts            -- the pinned base has none; some container
#                            engines add an empty one on export.
echo "build-base-image: scrub non-deterministic artifacts" >&2
find "$ROOTFS_STAGE/var/log" -type f -delete 2>/dev/null || true
rm -f "$ROOTFS_STAGE/var/cache/ldconfig/aux-cache" "$ROOTFS_STAGE/etc/hosts"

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

# 5. Compress. The LEVEL is tunable; the window and thread count are not.
#
# Measured on the real 394 MiB rootfs (zstd 1.5.7, Ryzen 1700):
#
#   -12 --long=27 -T4        7s   108.0 MB   <- default (what dev + cold CI pay)
#   -12 --long=27           11s   108.0 MB
#   -12                     11s   115.0 MB
#   -19 --long=27          105s    95.7 MB
#   --ultra -22 --long=27  ~260s   94.5 MB   <- release (paid once per release)
#
# Two of those numbers decide the shape here. `--long=27` is FREE at level 12
# (identical time, 6.9 MB smaller), so it is fixed rather than tunable. And
# `--ultra -22` buys only 1.2% over `-19 --long=27` for ~2.5x the time, so it
# is not worth paying on every cold build — but it IS worth paying per release,
# because this artifact is embedded into `proxd` via `include_bytes!` and so
# lands in every DMG, AppImage, and signed updater download.
#
# `-T4` is a FIXED worker count, deliberately never `-T0`. zstd's multithreaded
# output depends on the number of workers, so `-T0` (auto = nproc) would make
# the artifact depend on the build machine's core count — breaking the
# cross-machine reproducibility this script aims for above, and silently
# shifting the moment a host's SMT setting changes. A pinned count keeps
# "same inputs -> same bytes" true.
ZSTD_LEVEL="${PROXENOS_BASE_IMAGE_ZSTD_LEVEL:-12}"
ZSTD_THREADS=4
zstd_args=("-${ZSTD_LEVEL}" --long=27 "-T${ZSTD_THREADS}" -q -f)
# zstd requires --ultra to accept levels above 19.
if [ "$ZSTD_LEVEL" -gt 19 ]; then
    zstd_args=(--ultra "${zstd_args[@]}")
fi
echo "build-base-image: zstd ${zstd_args[*]}" >&2
zstd "${zstd_args[@]}" \
     "$OUT_DIR/rootfs.tar" \
     -o "$OUT_DIR/proxenos-base-image.tar.zst"

# Cleanup intermediates. The artifact stays at the cargo-cached path.
rm -rf "$ROOTFS_STAGE" "$OUT_DIR/rootfs.tar" "$BUILD_CONTEXT" "$ENTRYPOINT_TARGET_DIR"

ARTIFACT_SIZE=$(stat -c %s "$OUT_DIR/proxenos-base-image.tar.zst")
echo "build-base-image: ok ($ARTIFACT_SIZE bytes)" >&2
