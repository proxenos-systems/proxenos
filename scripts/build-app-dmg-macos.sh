#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the Proxenos control-plane app into a macOS DMG (v1.0/8.6).
#
# Bundles the daemon (`proxd`) inside the .app as a Tauri externalBin
# sidecar (Contents/MacOS/proxd) and signs the bundle INSIDE-OUT, which
# is the milestone's known papercut: `codesign --deep` does NOT propagate
# a nested binary's entitlements, so `proxd` — which needs
# `com.apple.security.virtualization` for AVF — must be signed on its own
# first, then the app re-sealed over it.
#
# The runtime-approval helper (`proxenos-approval`, gortyn/phase-6) rides
# beside proxd at Contents/MacOS/proxenos-approval — proxd finds it beside its
# own resolved executable — and is signed in the same inside-out pass with
# `--identifier proxenos-approval` and NO entitlements.
#
# Signing identity is `SIGN_IDENTITY` (default `-`, ad-hoc). The ad-hoc
# build proves the bundle structure + helper plumbing locally; a real
# Developer ID identity + notarization is the founder-in-the-loop step
# (recommendation A / the release CI). The launchd helper that registers
# this `proxd` is wired in milestone 8.6 commit 2b.
#
# Usage:
#   scripts/build-app-dmg-macos.sh                       # ad-hoc DMG
#   SIGN_IDENTITY="Developer ID Application: … (TEAMID)" \
#     scripts/build-app-dmg-macos.sh                     # real-signed app
#
# Output: target/dmg/Proxenos.dmg (override dir with OUT_DIR=…).

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "build-app-dmg-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# PROXENOS_PREBUILT_APP_DIST: a frontend built elsewhere (release.yml's
# app-frontend job, owed release-readiness t13/78). It needs licence texts made
# from that same build, because this host's package list describes another one.
if [[ -n "${PROXENOS_PREBUILT_APP_DIST:-}" ]] \
    && [[ ! -s "${PROXENOS_PREBUILT_APP_DIST}/index.html" || -z "${PROXENOS_THIRD_PARTY_LICENCES:-}" ]]; then
    echo "build-app-dmg-macos.sh: PROXENOS_PREBUILT_APP_DIST=${PROXENOS_PREBUILT_APP_DIST} needs an index.html there and PROXENOS_THIRD_PARTY_LICENCES set" >&2
    exit 1
fi
# The other way round: licence texts made elsewhere describe a frontend built
# elsewhere, not the one tauri would build here.
if [[ -n "${PROXENOS_THIRD_PARTY_LICENCES:-}" && -z "${PROXENOS_PREBUILT_APP_DIST:-}" ]]; then
    echo "build-app-dmg-macos.sh: PROXENOS_THIRD_PARTY_LICENCES is set and PROXENOS_PREBUILT_APP_DIST is not: those licence texts are not for a frontend built here" >&2
    exit 1
fi

# 0. The app is built with the bun CI pins and the lockfile as committed
#    (owed release-readiness t13/99), checked before any build starts.
#    Every line here and in step 3 that reaches bun is pinned, line for line,
#    by scripts/ci-gate-table.py's local_build_rows(): change both together.
BUN_PIN="$(tr -d '[:space:]' < "${REPO_ROOT}/.bun-version")"
BUN_HAVE="$(bun --version 2>/dev/null || true)"
if [[ "${BUN_HAVE}" != "${BUN_PIN}" ]]; then
    echo "build-app-dmg-macos.sh: bun on PATH is ${BUN_HAVE:-missing}; .bun-version pins ${BUN_PIN}: install bun ${BUN_PIN} first on PATH" >&2
    exit 1
fi
# A version says nothing about the bytes: every step below runs a fresh copy
# checked against .bun-version.sha256 (owed release-readiness t9/36).
CHECKED_DIR="$(mktemp -d)"
trap 'rm -rf "${CHECKED_DIR}"' EXIT
"${REPO_ROOT}/scripts/install-bun.sh" "${CHECKED_DIR}"
export PATH="${CHECKED_DIR}:${PATH}"
echo "==> installing the app's packages (bun ${BUN_HAVE}, frozen lockfile)"
( cd "${REPO_ROOT}/app" && bun install --frozen-lockfile ) || {
    echo "build-app-dmg-macos.sh: bun install --frozen-lockfile failed; bun's reason is above: if it says the lockfile would change, update app/bun.lock in a reviewed change; otherwise fix what it names, then build" >&2
    exit 1
}

SIGN_IDENTITY="${SIGN_IDENTITY:--}"
OUT_DIR="${OUT_DIR:-${REPO_ROOT}/target/dmg}"
ENTITLEMENTS="${REPO_ROOT}/crates/proxenos-daemon/proxd.entitlements"
TRIPLE="$(rustc -vV | sed -n 's/host: //p')"

NOTARIZE="${NOTARIZE:-0}"
mkdir -p "${OUT_DIR}"

echo "build-app-dmg-macos.sh: identity=${SIGN_IDENTITY} triple=${TRIPLE} notarize=${NOTARIZE}"

# Notarization (NOTARIZE=1) needs a real Developer ID identity + App Store
# Connect credentials — either a stored notarytool keychain profile
# (NOTARY_PROFILE, preferred: no secret on the command line, the
# founder/local path) or the APPLE_ID/APPLE_PASSWORD/APPLE_TEAM_ID triple
# (the release-CI path, fed from secrets). The ad-hoc default path
# (NOTARIZE unset) is untouched by the notarize_* helpers (they no-op).
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
NOTARY_AUTH=()
if [[ "${NOTARIZE}" == "1" ]]; then
    if [[ "${SIGN_IDENTITY}" == "-" ]]; then
        echo "build-app-dmg-macos.sh: NOTARIZE=1 needs a real Developer ID SIGN_IDENTITY (not ad-hoc)" >&2
        exit 1
    fi
    if [[ -n "${NOTARY_PROFILE}" ]]; then
        NOTARY_AUTH=(--keychain-profile "${NOTARY_PROFILE}")
    else
        : "${APPLE_ID:?NOTARIZE=1 requires NOTARY_PROFILE or APPLE_ID}"
        : "${APPLE_PASSWORD:?NOTARIZE=1 requires NOTARY_PROFILE or APPLE_PASSWORD (app-specific)}"
        : "${APPLE_TEAM_ID:?NOTARIZE=1 requires NOTARY_PROFILE or APPLE_TEAM_ID}"
        NOTARY_AUTH=(--apple-id "${APPLE_ID}" --password "${APPLE_PASSWORD}" --team-id "${APPLE_TEAM_ID}")
    fi
fi

# Notarize + staple the .app (submitted as a zip) / the .dmg. Both no-op
# unless NOTARIZE=1. Stapling makes Gatekeeper accept the artifact
# offline on a clean machine (acceptance #7).
notarize_app() {
    [[ "${NOTARIZE}" == "1" ]] || return 0
    echo "==> notarizing the app"
    local zip="${OUT_DIR}/Proxenos.app.zip"
    /usr/bin/ditto -c -k --keepParent "${APP}" "${zip}"
    xcrun notarytool submit "${zip}" "${NOTARY_AUTH[@]}" --wait
    xcrun stapler staple "${APP}"
    rm -f "${zip}"
}
notarize_dmg() {
    [[ "${NOTARIZE}" == "1" ]] || return 0
    echo "==> notarizing the DMG"
    xcrun notarytool submit "${DMG}" "${NOTARY_AUTH[@]}" --wait
    xcrun stapler staple "${DMG}"
}

# 1. Build proxd (release). On this host build.rs embeds the real macOS
#    guest image; for a true release DMG ensure the image is current
#    (see assets/macos-guest/build.sh — a devbox concern).
echo "==> building proxd (release)"
cargo build --release -p proxenos-daemon
echo "==> building proxenos-approval (swiftc)"
"${REPO_ROOT}/scripts/build-approval-helper-macos.sh"

# 2. Stage proxd as the Tauri externalBin sidecar (triple-suffixed).
echo "==> staging proxd sidecar"
mkdir -p "${REPO_ROOT}/app/src-tauri/binaries"
cp "${REPO_ROOT}/target/release/proxd" \
   "${REPO_ROOT}/app/src-tauri/binaries/proxd-${TRIPLE}"

# 3. Build the .app (unsigned — Tauri has no signingIdentity configured;
#    we sign manually below). `tauri build` runs beforeBuildCommand
#    (bun run build → vite) itself, unless PROXENOS_PREBUILT_APP_DIST
#    names a built frontend. externalBin is injected HERE via
#    --config rather than the committed tauri.conf.json: tauri-build
#    validates externalBin existence at *compile* time, so keeping it out
#    of the committed config lets `cargo build`/CI compile proxenos-app
#    without the (gitignored, build-only) sidecar present.
#    UPDATER_ENDPOINT, if set, overrides the committed GitHub Releases
#    updater endpoint at build time — for building a test artifact that
#    checks a LOCAL manifest (the acceptance-#7 dry-run). Unset = the
#    committed production endpoint.
echo "==> building the .app bundle"
TAURI_CFG='{"bundle":{"externalBin":["binaries/proxd"]}'
if [[ -n "${UPDATER_ENDPOINT:-}" ]]; then
    echo "    updater endpoint override: ${UPDATER_ENDPOINT}"
    # dangerousInsecureTransportProtocol allows a non-https (local) endpoint
    # — release builds otherwise hard-error on http. Test-only: the
    # committed config has neither the override nor this flag.
    TAURI_CFG="${TAURI_CFG},\"plugins\":{\"updater\":{\"endpoints\":[\"${UPDATER_ENDPOINT}\"],\"dangerousInsecureTransportProtocol\":true}}"
fi
if [[ -n "${PROXENOS_PREBUILT_APP_DIST:-}" ]]; then
    echo "    frontend: ${PROXENOS_PREBUILT_APP_DIST} (tauri builds none)"
    # app/dist itself is used as it is: the copy below would delete it first.
    if [[ ! "${PROXENOS_PREBUILT_APP_DIST}" -ef "${REPO_ROOT}/app/dist" ]]; then
        rm -rf "${REPO_ROOT}/app/dist"
        cp -R "${PROXENOS_PREBUILT_APP_DIST}" "${REPO_ROOT}/app/dist"
    fi
    # tauri-cli skips an empty hook.
    TAURI_CFG="${TAURI_CFG},\"build\":{\"beforeBuildCommand\":\"\"}"
fi
TAURI_CFG="${TAURI_CFG}}"
# `--features desktop`: v1.0/10.2 moved the Tauri runtime half from a
# `cfg(target_os = "macos")` gate onto the `desktop` cargo feature (so the
# Linux build compiles the same half). macOS must now request it explicitly —
# without it the app compiles to the types-only stub.
# The packages were installed in step 0, from the frozen lockfile.
( cd "${REPO_ROOT}/app" && bun tauri build --features desktop --bundles app --config "${TAURI_CFG}" )

APP="$(find "${REPO_ROOT}/target" -type d -name 'Proxenos.app' -path '*bundle/macos*' 2>/dev/null | head -1)"
if [[ -z "${APP}" || ! -d "${APP}" ]]; then
    echo "build-app-dmg-macos.sh: could not locate Proxenos.app under target/" >&2
    exit 1
fi
echo "==> bundled app: ${APP}"

# 3b. The approval helper, beside proxd. Copied in after `tauri build` (the
#     bundle is re-sealed below, so the seal covers it) rather than declared
#     as a second externalBin: Tauri would triple-suffix its source name, and
#     the helper's FILE name is what the Touch ID sheet shows the operator.
cp "${REPO_ROOT}/target/release/proxenos-approval" "${APP}/Contents/MacOS/proxenos-approval"

# 3c. Third-party licence texts (owed release-readiness t13/59) and NOTICE in
#     Contents/Resources, before signing so the seal covers them: the crates in
#     proxd, the app core and proxenos-approval's FFI, plus the npm packages
#     this build's Vite bundle carries (app/vite.config.ts lists them).
#     PROXENOS_THIRD_PARTY_LICENCES names a file made elsewhere (release.yml's
#     producer job); otherwise it is generated here. A notarized DMG
#     (NOTARIZE=1) is the one testers get, so it refuses without them by
#     construction, as does PROXENOS_REQUIRE_LICENCES=1 (rr-licence-texts-11);
#     a local ad-hoc build only warns.
cp "${REPO_ROOT}/NOTICE" "${APP}/Contents/Resources/NOTICE"
LICENCES_OUT="${APP}/Contents/Resources/THIRD-PARTY-LICENSES.txt"
if [[ -n "${PROXENOS_THIRD_PARTY_LICENCES:-}" ]]; then
    [[ -s "${PROXENOS_THIRD_PARTY_LICENCES}" ]] || {
        echo "build-app-dmg-macos.sh: PROXENOS_THIRD_PARTY_LICENCES=${PROXENOS_THIRD_PARTY_LICENCES}: missing or empty" >&2
        exit 1
    }
    cp "${PROXENOS_THIRD_PARTY_LICENCES}" "${LICENCES_OUT}"
elif command -v node >/dev/null 2>&1 && command -v "${CARGO_ABOUT:-cargo-about}" >/dev/null 2>&1; then
    node "${REPO_ROOT}/tools/licences/licences.mjs" generate --artifact dmg \
        --js-packages "${REPO_ROOT}/target/licences/app-js-packages.json" --out "${LICENCES_OUT}"
elif [[ "${NOTARIZE}" == "1" || "${PROXENOS_REQUIRE_LICENCES:-}" == "1" ]]; then
    echo "build-app-dmg-macos.sh: a notarized DMG ships its third-party licence texts: no PROXENOS_THIRD_PARTY_LICENCES and no cargo-about/node to generate them (cargo install --locked cargo-about --version 0.9.3 --features cli)" >&2
    exit 1
else
    echo "build-app-dmg-macos.sh: WARNING: no third-party licence texts; this DMG must not leave the PBC (t13/59)" >&2
fi

# 3d. The macOS guest image's licence texts and package list (owed
#     release-readiness t13/72), from beside the archive that
#     PROXENOS_PREBUILT_MACOS_GUEST_IMAGE names. A guest that build.rs builds
#     leaves them in a cargo directory with no fixed name, so a DMG that testers
#     get needs the prebuilt one.
if [[ -n "${PROXENOS_PREBUILT_MACOS_GUEST_IMAGE:-}" ]]; then
    "${REPO_ROOT}/tools/licences/stage-guest-licences.sh" "${APP}/Contents/Resources" \
        "${PROXENOS_PREBUILT_MACOS_GUEST_IMAGE}"
elif [[ "${NOTARIZE}" == "1" || "${PROXENOS_REQUIRE_LICENCES:-}" == "1" ]]; then
    echo "build-app-dmg-macos.sh: a notarized DMG ships its guest image's licence texts: build the guest first (OUT_DIR=<dir> WORKSPACE_DIR=<repo> assets/macos-guest/build.sh) and set PROXENOS_PREBUILT_MACOS_GUEST_IMAGE to its archive" >&2
    exit 1
else
    echo "build-app-dmg-macos.sh: WARNING: no guest image's licence texts; this DMG must not leave the PBC (t13/72)" >&2
fi

# 4. Inside-out signing: nested proxd (with its entitlements) FIRST, then
#    re-seal the app wrapper over it (no --deep — that would re-sign proxd
#    WITHOUT the entitlements, the exact bug we are avoiding).
echo "==> signing proxd (virtualization entitlement)"
# --identifier proxd: what the path gives it anyway, pinned so it stays in
# lockstep with scripts/codesign-proxd-macos.sh (one app to the keychain).
codesign --force --options runtime --entitlements "${ENTITLEMENTS}" \
         --identifier proxd -s "${SIGN_IDENTITY}" "${APP}/Contents/MacOS/proxd"
echo "==> signing proxenos-approval (no entitlements)"
codesign --force --options runtime --identifier proxenos-approval \
         -s "${SIGN_IDENTITY}" "${APP}/Contents/MacOS/proxenos-approval"
"${REPO_ROOT}/scripts/check-approval-helper-macos.sh" "${APP}/Contents/MacOS/proxenos-approval"
echo "==> re-sealing the app bundle"
codesign --force --options runtime -s "${SIGN_IDENTITY}" "${APP}"
echo "==> verifying the bundle seal"
codesign --verify --deep --strict --verbose=2 "${APP}"
codesign -d --entitlements - "${APP}/Contents/MacOS/proxd" 2>&1 \
    | grep -F com.apple.security.virtualization >/dev/null \
    && echo "    proxd carries com.apple.security.virtualization"

# 4b. Notarize + staple the app BEFORE wrapping it in the DMG, so the
#     ticket travels inside the image (no-op unless NOTARIZE=1).
notarize_app

# 5. DMG via hdiutil: a staging dir holding the app + an /Applications
#    symlink (the conventional drag-to-install layout).
echo "==> building DMG"
STAGING="$(mktemp -d)"
trap 'rm -rf "${STAGING}" "${CHECKED_DIR}"' EXIT
cp -R "${APP}" "${STAGING}/"
ln -s /Applications "${STAGING}/Applications"
mkdir -p "${OUT_DIR}"
DMG="${OUT_DIR}/Proxenos.dmg"
rm -f "${DMG}"
hdiutil create -volname Proxenos -srcfolder "${STAGING}" -ov -format UDZO "${DMG}"
codesign --force -s "${SIGN_IDENTITY}" "${DMG}"

# 6. Notarize + staple the DMG itself (no-op unless NOTARIZE=1).
notarize_dmg

echo "build-app-dmg-macos.sh: done -> ${DMG}"
