# shellcheck shell=bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The release mode of the guest images, sourced by the macOS, Firecracker and
# Windows guests' build.sh and, in the release mode only, by both build-kernel.sh. With
# PROXENOS_GUEST_RELEASE=1 the Debian packages come from the one date in
# assets/guest-snapshot, and the guest agent is compiled and the archive packed in
# assets/guest-tools' container, so the bytes do not depend on the host. Unset or
# empty: an ordinary build. Any other value stops the build.
#
# Needs log() and OUT_DIR; compiling and packing also need WORKSPACE_DIR, and
# compiling SCRIPT_DIR. guest_release_check sets GUEST_RELEASE, DEBIAN_SNAPSHOT,
# GUEST_BUILD_ARGS and, in release mode, ENGINE.
#
# GUEST_RELEASE_NO_CACHE=1 (scripts/rebuild-guest-image.sh --no-cache) takes no
# layer that an earlier build left.

guest_release_stop() { log "release mode: $*"; exit 1; }

guest_release_check() {
    GUEST_RELEASE="${PROXENOS_GUEST_RELEASE:-}"
    DEBIAN_SNAPSHOT=""
    GUEST_BUILD_ARGS=()
    case "$GUEST_RELEASE" in
        "") return 0 ;;
        1) ;;
        *) guest_release_stop "PROXENOS_GUEST_RELEASE is '$GUEST_RELEASE'; set it to 1, or unset it" ;;
    esac
    # Beside this file, also in the archive of the kernel's sources.
    DEBIAN_SNAPSHOT="$(cat "$(dirname "${BASH_SOURCE[0]}")/guest-snapshot")" || guest_release_stop "no assets/guest-snapshot"
    # Midnight only: guest-apt-snapshot.sh compares days.
    [[ "$DEBIAN_SNAPSHOT" =~ ^20[0-9]{6}T000000Z$ ]] \
        || guest_release_stop "assets/guest-snapshot holds no date like 20261226T000000Z"
    # A kernel that lies there was built by somebody, somewhere.
    if [[ -e "$OUT_DIR/vmlinux" || -e "$OUT_DIR/bzImage" ]]; then
        guest_release_stop "$OUT_DIR already holds a kernel; use an empty folder"
    fi
    # Docker only: podman 5.7.0 wrote three images without what their last step
    # makes, the Firecracker guest's init among it, and reported success.
    command -v docker >/dev/null 2>&1 || guest_release_stop "needs Docker, and there is no docker in PATH"
    # Both the client and the server: Docker's own client can talk to podman's socket.
    if [[ "$(docker --version 2>&1; docker version 2>&1)" == *[Pp]odman* ]]; then
        guest_release_stop "needs Docker, and this docker is podman"
    fi
    # For a day that is still to come snapshot.debian.org serves its newest packages,
    # which change until then. Without a `date` the comparison stops the build too.
    if [[ "${DEBIAN_SNAPSHOT%%T*}" > "$(date -u +%Y%m%d)" ]]; then
        guest_release_stop "the day in assets/guest-snapshot, $DEBIAN_SNAPSHOT, is still to come"
    fi
    ENGINE=docker
    GUEST_BUILD_ARGS=(--build-arg "DEBIAN_SNAPSHOT=$DEBIAN_SNAPSHOT")
    if [[ -n "${GUEST_RELEASE_NO_CACHE:-}" ]]; then GUEST_BUILD_ARGS+=(--no-cache); fi
    log "release mode: Debian packages as of $DEBIAN_SNAPSHOT, engine $ENGINE"
}

GUEST_TOOLS_TAG="proxenos-guest-tools-$$"

# Run a bash script in the compiler container: the source read-only, OUT_DIR at
# /out, a fixed umask, and none of the host's environment. label=disable: SELinux
# would otherwise refuse the mounts, and relabelling would touch the checkout.
guest_tools() {
    "$ENGINE" run --rm --platform linux/arm64 --security-opt label=disable \
        -v "$WORKSPACE_DIR:/proxenos-src:ro" -v "$OUT_DIR:/out" \
        "$GUEST_TOOLS_TAG" bash -c "set -euo pipefail; umask 022; $1" guest-tools "${@:2}" >&2
}

# guest_release_compile TARGET FOLDER: build the compiler container, and with it
# the agent, into OUT_DIR/FOLDER.
guest_release_compile() {
    local context="$OUT_DIR/guest-tools-context"
    rm -rf "$context"
    # FOLDER is made here, so the host user can delete what the container writes.
    mkdir -p "$context" "$OUT_DIR/$2"
    cp "$SCRIPT_DIR/../guest-tools/Containerfile" "$SCRIPT_DIR/../guest-apt-snapshot.sh" \
        "$WORKSPACE_DIR/rust-toolchain.toml" "$context/"
    "$ENGINE" build --platform linux/arm64 "${GUEST_BUILD_ARGS[@]}" \
        --tag "$GUEST_TOOLS_TAG" --file "$context/Containerfile" "$context" >&2
    rm -rf "$context"
    # shellcheck disable=SC2016 # the container's shell expands these
    guest_tools '
        export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
        export RUSTFLAGS="-C target-feature=+crt-static -Ccodegen-units=1"
        cargo build --locked --quiet --release --target "$1" --target-dir /build \
            --manifest-path /proxenos-src/Cargo.toml -p proxenos-agent-entrypoint
        cp "/build/$1/release/proxenos-agent-entrypoint" "/out/$2/"
    ' "$1" "$2"
}

# For the build.sh cleanup traps: what guest_release_compile makes, also when it fails.
# The layers stay in Docker's build cache.
guest_release_cleanup() {
    [[ -n "$GUEST_RELEASE" ]] || return 0
    "$ENGINE" rmi -f "$GUEST_TOOLS_TAG" >/dev/null 2>&1 || true
    rm -rf "$OUT_DIR/guest-tools-context" "$OUT_DIR/entrypoint-build"
}

# guest_release_kernel SHA256 EXPECTED: a kernel that is not the one written in the
# tree stops a release build. An ordinary build only gets CI's warning, because its
# compiler comes from Debian's live mirror.
guest_release_kernel() {
    [[ -n "$GUEST_RELEASE" && "$1" != "$2" ]] || return 0
    guest_release_stop "the kernel's sha256 is $1, and build-kernel.sh expects $2"
}
