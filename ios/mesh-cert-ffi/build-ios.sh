#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the mesh-cert-ffi staticlib for iOS (device + Apple Silicon
# simulator) and package both as an XCFramework with the C header + module
# map embedded, so Xcode picks the right slice automatically and Swift can
# `import ProxenosMeshCertFFI` without a bridging header.
#
# Output (build artifact — never committed; `target` is gitignored):
#   target/ProxenosMeshCertFFI.xcframework
set -eu
cd "$(dirname "$0")"

rustup target add aarch64-apple-ios aarch64-apple-ios-sim >/dev/null 2>&1 || true
cargo build --release --target aarch64-apple-ios
cargo build --release --target aarch64-apple-ios-sim

OUT=target/ProxenosMeshCertFFI.xcframework
rm -rf "$OUT"
xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -library target/aarch64-apple-ios-sim/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -output "$OUT"

echo "built $OUT"
