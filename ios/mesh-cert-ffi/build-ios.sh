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

# The iOS targets come first: rust-toolchain.toml doesn't list them, and a Mac
# building the app by hand gets them here, licence texts or not.
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

# LLM Root's third-party licence texts (owed release-readiness t13/59): the
# crates this staticlib links, for the app's Settings.bundle acknowledgments
# page (rr-licence-texts-3; wired on the beta branch, where Root's project
# lives). Every run first removes the XCFramework and texts an earlier run
# left, then generates the texts BEFORE building (rr-licence-texts-36). So a
# run that cannot produce them (no cargo-about or node, or a failed
# generation) refuses with nothing left in target/ for Xcode to link.
# PROXENOS_ALLOW_NO_LICENCES=1 opts out for a build that stays inside the PBC
# (CI's ios lane, the simulator tests, a ceremony build for the operator's
# phone): the texts are then generated if possible, and their absence or
# failure only warns. PROXENOS_REQUIRE_LICENCES=1 overrides the opt-out. An
# opt-out build's XCFramework has no texts beside it, and Xcode links whatever
# sits in target/. Nothing checks an archive for the texts file yet: the
# beta-branch Settings-page PR adds that check, and until it lands the first
# external TestFlight cut is checked by hand.
OUT=target/ProxenosMeshCertFFI.xcframework
LICENCES=target/THIRD-PARTY-LICENSES.txt
rm -rf "$OUT"
rm -f "$LICENCES"
ALLOW=0
if [ "${PROXENOS_ALLOW_NO_LICENCES:-}" = "1" ] && [ "${PROXENOS_REQUIRE_LICENCES:-}" != "1" ]; then ALLOW=1; fi
if command -v node >/dev/null 2>&1 && command -v "${CARGO_ABOUT:-cargo-about}" >/dev/null 2>&1; then
    mkdir -p target
    if node ../../tools/licences/licences.mjs generate --artifact root --out "$LICENCES"; then
        echo "built $LICENCES"
    elif [ "$ALLOW" = "1" ]; then
        rm -f "$LICENCES"
        echo "build-ios.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: generating the licence texts failed; this build must not leave the PBC (t13/59)" >&2
    else
        echo "build-ios.sh: generating LLM Root's licence texts failed; nothing was built (PROXENOS_ALLOW_NO_LICENCES=1 for a build that stays inside the PBC)" >&2
        exit 1
    fi
elif [ "$ALLOW" = "1" ]; then
    echo "build-ios.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: no third-party licence texts; this build must not leave the PBC (t13/59)" >&2
else
    echo "build-ios.sh: LLM Root ships its third-party licence texts: no cargo-about/node to generate $LICENCES, so nothing was built (cargo install --locked cargo-about --version 0.9.3 --features cli; PROXENOS_ALLOW_NO_LICENCES=1 for a build that stays inside the PBC)" >&2
    exit 1
fi

# --locked: scripts/check-lockfiles.sh keeps Cargo.lock current, so a build
# that would rewrite it is building something no gate has checked. Without
# it this script quietly restamped a stale lock (the 0.24.1 ceremony).
cargo build --locked --release --target aarch64-apple-ios
cargo build --locked --release --target aarch64-apple-ios-sim

xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -library target/aarch64-apple-ios-sim/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -output "$OUT"

echo "built $OUT"

