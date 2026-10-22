#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T9 bisect: build.sh step [1/6]'s exact entrypoint build, verbose. Args: WORKSPACE_DIR OUT_DIR
set -euo pipefail
WORKSPACE_DIR="$1"; OUT_DIR="$2"
mkdir "$OUT_DIR"
cd "$WORKSPACE_DIR"
ENTRYPOINT_TARGET_DIR="$OUT_DIR/entrypoint-build"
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
echo "RUSTFLAGS=$ENTRYPOINT_RUSTFLAGS" > "$OUT_DIR/rustflags.txt"
env | sort > "$OUT_DIR/env.txt"
rustc -vV > "$OUT_DIR/rustc-vV.txt"
start=$(date +%s)
env -u CARGO_ENCODED_RUSTFLAGS -u RUSTC_WORKSPACE_WRAPPER -u RUSTC_WRAPPER \
    RUSTFLAGS="$ENTRYPOINT_RUSTFLAGS" cargo build \
    --manifest-path "$WORKSPACE_DIR/Cargo.toml" \
    -p proxenos-agent-entrypoint \
    --target x86_64-unknown-linux-musl \
    --release \
    --target-dir "$ENTRYPOINT_TARGET_DIR" \
    -v > "$OUT_DIR/cargo-v.log" 2>&1
echo "duration_s=$(( $(date +%s) - start ))" >> "$OUT_DIR/rustflags.txt"
sha256sum "$ENTRYPOINT_TARGET_DIR/x86_64-unknown-linux-musl/release/proxenos-agent-entrypoint"
