# shellcheck shell=bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The release mode of the guest images, sourced by the four build.sh. With
# PROXENOS_GUEST_RELEASE=1 the Debian packages come from the one date in
# assets/guest-snapshot, and the guest agent is compiled and the archive packed
# in assets/guest-tools' container, so the bytes do not depend on the host.
# Unset or empty: an ordinary build, and nothing here runs. Needs log(),
# SCRIPT_DIR, WORKSPACE_DIR and OUT_DIR. Sets GUEST_RELEASE, DEBIAN_SNAPSHOT,
# GUEST_BUILD_ARGS and, in release mode, ENGINE.

GUEST_RELEASE="${PROXENOS_GUEST_RELEASE:-}"
DEBIAN_SNAPSHOT=""
GUEST_BUILD_ARGS=()
GUEST_TOOLS_TAG=proxenos-guest-tools

guest_release_stop() { log "release mode: $*"; exit 1; }

guest_release_start() {
    case "$GUEST_RELEASE" in
        "") return 0 ;;
        1) ;;
        *) guest_release_stop "PROXENOS_GUEST_RELEASE is '$GUEST_RELEASE'; set it to 1, or unset it" ;;
    esac
    DEBIAN_SNAPSHOT="${GUEST_MEASURE_DATE:-$(cat "$SCRIPT_DIR/../guest-snapshot")}"
    [[ "$DEBIAN_SNAPSHOT" =~ ^20[0-9]{6}T[0-9]{6}Z$ ]] \
        || guest_release_stop "assets/guest-snapshot holds no date like 20261215T000000Z"
    if [[ -e "$OUT_DIR/vmlinux" || -e "$OUT_DIR/bzImage" ]]; then
        guest_release_stop "$OUT_DIR already holds a kernel; use an empty folder"
    fi
    # Docker only. podman 5.7.0 wrote three images without what their last step
    # makes, the Firecracker guest's init among it, and reported success.
    ENGINE=docker
    command -v docker >/dev/null 2>&1 || guest_release_stop "needs Docker, and there is no docker in PATH"
    if [[ "${GUEST_MEASURE_ENGINE:-docker}" != docker || "$(docker --version 2>&1)" == *[Pp]odman* ]]; then
        guest_release_stop "needs Docker; podman does not work here"
    fi
    GUEST_BUILD_ARGS=(--build-arg "DEBIAN_SNAPSHOT=$DEBIAN_SNAPSHOT")
    if [[ -n "${GUEST_MEASURE_NO_CACHE:-}" ]]; then GUEST_BUILD_ARGS+=(--no-cache); fi
    export ENGINE DEBIAN_SNAPSHOT  # for build-kernel.sh
    log "release mode: Debian packages as of $DEBIAN_SNAPSHOT, engine $ENGINE"
    local context="$OUT_DIR/guest-tools-context"
    rm -rf "$context"
    mkdir -p "$context"
    cp "$SCRIPT_DIR/../guest-tools/Containerfile" "$SCRIPT_DIR/../guest-apt-snapshot.sh" \
        "$WORKSPACE_DIR/rust-toolchain.toml" "$context/"
    "$ENGINE" build --platform linux/arm64 "${GUEST_BUILD_ARGS[@]}" \
        --tag "$GUEST_TOOLS_TAG" --file "$context/Containerfile" "$context" >&2
    rm -rf "$context"
}

# Run a bash script in the compiler container: the source read-only, OUT_DIR at
# /out, a fixed umask, and none of the host's environment. label=disable: SELinux
# would otherwise refuse the mounts, and relabelling would touch the checkout.
guest_tools() {
    "$ENGINE" run --rm --platform linux/arm64 --security-opt label=disable \
        -v "$WORKSPACE_DIR:/proxenos-src:ro" -v "$OUT_DIR:/out" \
        "$GUEST_TOOLS_TAG" bash -c "set -euo pipefail; umask 022; $1" guest-tools "${@:2}" >&2
}

# guest_release_compile TARGET FOLDER: the agent, into OUT_DIR/FOLDER.
guest_release_compile() {
    # Made here, so the host user can delete what the container writes in it.
    mkdir -p "$OUT_DIR/$2"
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
