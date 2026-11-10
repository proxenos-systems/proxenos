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

# LLM Root's third-party licence texts (owed release-readiness t13/59): the
# crates this staticlib links, for the app's Settings.bundle acknowledgments
# page (rr-licence-texts-3; wired on the beta branch, where Root's project
# lives). Without cargo-about and node to generate them the script refuses
# BEFORE building (rr-licence-texts-36), so no XCFramework is built that an
# archive could ship without its texts. PROXENOS_ALLOW_NO_LICENCES=1 opts out
# for a build that stays inside the PBC (CI's ios lane, the simulator tests);
# PROXENOS_REQUIRE_LICENCES=1 overrides it.
LICENCES=target/THIRD-PARTY-LICENSES.txt
# A file left by an earlier run describes an older graph: never let it stand in.
rm -f "$LICENCES"
if command -v node >/dev/null 2>&1 && command -v "${CARGO_ABOUT:-cargo-about}" >/dev/null 2>&1; then
    GENERATE_LICENCES=1
elif [ "${PROXENOS_ALLOW_NO_LICENCES:-}" = "1" ] && [ "${PROXENOS_REQUIRE_LICENCES:-}" != "1" ]; then
    GENERATE_LICENCES=0
    echo "build-ios.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: no third-party licence texts; this build must not leave the PBC (t13/59)" >&2
else
    echo "build-ios.sh: LLM Root ships its third-party licence texts: no cargo-about/node to generate $LICENCES (cargo install --locked cargo-about --version 0.9.3 --features cli; PROXENOS_ALLOW_NO_LICENCES=1 for a build that stays inside the PBC)" >&2
    exit 1
fi

rustup target add aarch64-apple-ios aarch64-apple-ios-sim
# --locked: scripts/check-lockfiles.sh keeps Cargo.lock current, so a build
# that would rewrite it is building something no gate has checked. Without
# it this script quietly restamped a stale lock (the 0.24.1 ceremony).
cargo build --locked --release --target aarch64-apple-ios
cargo build --locked --release --target aarch64-apple-ios-sim

OUT=target/ProxenosMeshCertFFI.xcframework
rm -rf "$OUT"
xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -library target/aarch64-apple-ios-sim/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -output "$OUT"

echo "built $OUT"

if [ "$GENERATE_LICENCES" = "1" ]; then
    node ../../tools/licences/licences.mjs generate --artifact root --out "$LICENCES"
    echo "built $LICENCES"
fi
