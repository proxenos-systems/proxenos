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
# crates this staticlib links, and the app's Settings page that shows them
# (Settings.bundle, rr-licence-texts-3). Every run first removes the
# XCFramework, the texts and the page an earlier run left, then generates the
# texts and the page BEFORE building (rr-licence-texts-36). So a run that
# cannot produce them (no cargo-about or node, or a failed generation) refuses
# with nothing left in target/ for Xcode to link.
# PROXENOS_ALLOW_NO_LICENCES=1 opts out for a build that stays inside the PBC
# (CI's ios lane, the simulator tests, a ceremony build for the operator's
# phone): the texts are then generated if possible, and their absence or
# failure only warns. PROXENOS_REQUIRE_LICENCES=1 overrides the opt-out. An
# opt-out build may have no texts and an empty page, and Xcode links whatever
# sits in target/; ios/tools/archive.sh refuses an archive without them.
OUT=target/ProxenosMeshCertFFI.xcframework
LICENCES=target/THIRD-PARTY-LICENSES.txt
# Generated into the app's folder, which Xcode copies whole; git ignores the
# three files. Root.plist, the row that opens the page, is committed.
PAGE=../ProxenosRoot/ProxenosRoot/Settings.bundle
remove_licences() {
    rm -f "$LICENCES" "$PAGE/THIRD-PARTY-LICENSES.txt" "$PAGE/NOTICE" "$PAGE/Licences.plist"
}
# The page: NOTICE, which the texts point to, then the texts, each as one
# group's footer. A command substitution drops a file's last newlines, so each
# text is read with an x after it, which is then cut.
write_page() {
    cp "$LICENCES" "$PAGE/THIRD-PARTY-LICENSES.txt" && cp ../../NOTICE "$PAGE/NOTICE" || return 1
    plutil -create xml1 "$PAGE/Licences.plist" \
        && plutil -insert PreferenceSpecifiers -array "$PAGE/Licences.plist" || return 1
    i=0
    for f in "$PAGE/NOTICE" "$PAGE/THIRD-PARTY-LICENSES.txt"; do
        text="$(cat "$f" && printf x)" || return 1
        plutil -insert "PreferenceSpecifiers.$i" -dictionary "$PAGE/Licences.plist" \
            && plutil -insert "PreferenceSpecifiers.$i.Type" -string PSGroupSpecifier "$PAGE/Licences.plist" \
            && plutil -insert "PreferenceSpecifiers.$i.FooterText" -string "${text%x}" "$PAGE/Licences.plist" \
            || return 1
        i=$((i + 1))
    done
}
rm -rf "$OUT"
remove_licences

# After the removals, so a failure here leaves nothing old for Xcode to link.
# rust-toolchain.toml doesn't list the iOS targets, and a Mac building the app
# by hand gets them here, licence texts or not.
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

ALLOW=0
if [ "${PROXENOS_ALLOW_NO_LICENCES:-}" = "1" ] && [ "${PROXENOS_REQUIRE_LICENCES:-}" != "1" ]; then ALLOW=1; fi
if command -v node >/dev/null 2>&1 && command -v "${CARGO_ABOUT:-cargo-about}" >/dev/null 2>&1; then
    mkdir -p target
    if node ../../tools/licences/licences.mjs generate --artifact root --out "$LICENCES" && write_page; then
        echo "built $LICENCES and the app's Settings page"
    elif [ "$ALLOW" = "1" ]; then
        remove_licences
        echo "build-ios.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: generating the licence texts or their page failed; this build must not leave the PBC (t13/59)" >&2
    else
        remove_licences
        echo "build-ios.sh: generating LLM Root's licence texts or their page failed; nothing was built (PROXENOS_ALLOW_NO_LICENCES=1 for a build that stays inside the PBC)" >&2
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
# --target-dir: the XCFramework is made from target/ below, so a
# CARGO_TARGET_DIR that names another dir would package an older build's
# library, beside texts generated from today's lock.
cargo build --locked --release --target-dir target --target aarch64-apple-ios
cargo build --locked --release --target-dir target --target aarch64-apple-ios-sim

xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -library target/aarch64-apple-ios-sim/release/libproxenos_mesh_cert_ffi.a \
    -headers include \
    -output "$OUT"

echo "built $OUT"

