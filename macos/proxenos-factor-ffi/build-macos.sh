#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the factor FFI staticlib for this Mac's architecture: the helper it
# links (scripts/build-approval-helper-macos.sh) runs beside a proxd built for
# the same host, so there is one slice and no XCFramework.
#
# Output (build artifact — never committed; `target` is gitignored):
#   target/release/libproxenos_factor_ffi.a
set -eu
cd "$(dirname "$0")"

# --locked: scripts/check-lockfiles.sh keeps Cargo.lock current, so a build
# that would rewrite it is building something no gate has checked. The target
# dir is this workspace's own, whatever CARGO_TARGET_DIR the caller exports
# for the main workspace, so the link line has one path.
cargo build --locked --release --target-dir target

echo "built $(pwd)/target/release/libproxenos_factor_ffi.a"
