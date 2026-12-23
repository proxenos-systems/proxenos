#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Sign a built Proxenos.app INSIDE-OUT, wrap it in a DMG, and with NOTARIZE=1
# notarize and staple both. scripts/build-app-dmg-macos.sh builds the app and
# calls this at its end. release.yml runs the two as separate steps, so that no
# build script runs with the Apple credentials in its environment or the
# signing keychain open (owed release-readiness t9/161).
#
# It compiles nothing and needs only the .app and this checkout, so it also
# works on a machine that did not build the app.
#
# Usage:
#   scripts/sign-app-dmg-macos.sh <Proxenos.app>
#   scripts/sign-app-dmg-macos.sh --check    # only check the settings below
#
# Env:
#   SIGN_IDENTITY   the codesign identity (default `-`, ad-hoc)
#   NOTARIZE=1      notarize; needs a Developer ID identity, and NOTARY_PROFILE
#                   or APPLE_ID + APPLE_PASSWORD + APPLE_TEAM_ID
#   OUT_DIR         where Proxenos.dmg goes (default target/dmg)

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
NOTARIZE="${NOTARIZE:-0}"
OUT_DIR="${OUT_DIR:-${REPO_ROOT}/target/dmg}"
ENTITLEMENTS="${REPO_ROOT}/crates/proxenos-daemon/proxd.entitlements"

if [[ $# -ne 1 ]]; then
    echo "usage: sign-app-dmg-macos.sh <Proxenos.app> | --check" >&2
    exit 2
fi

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
        echo "sign-app-dmg-macos.sh: NOTARIZE=1 needs a real Developer ID SIGN_IDENTITY (not ad-hoc)" >&2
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

[[ "$1" != "--check" ]] || exit 0

APP="${1%/}"
if [[ ! -x "${APP}/Contents/MacOS/proxd" ]]; then
    echo "sign-app-dmg-macos.sh: no Proxenos.app with a proxd in it at ${APP}" >&2
    exit 1
fi
# A notarized DMG is the one testers get. The build script refuses to make one
# without its licence texts, but an app built with APP_ONLY=1 may only have been
# warned about, so the refusal is here too (owed release-readiness t13/59, t13/72).
if [[ "${NOTARIZE}" == "1" ]]; then
    for f in NOTICE THIRD-PARTY-LICENSES.txt GUEST-LICENSES.txt; do
        if [[ ! -s "${APP}/Contents/Resources/${f}" ]]; then
            echo "sign-app-dmg-macos.sh: a notarized DMG ships its licence texts: Contents/Resources/${f} is missing or empty in ${APP}" >&2
            exit 1
        fi
    done
fi
mkdir -p "${OUT_DIR}"
echo "sign-app-dmg-macos.sh: identity=${SIGN_IDENTITY} notarize=${NOTARIZE}"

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

# 1. Inside-out signing: nested proxd (with its entitlements) FIRST, then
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
if ! codesign -d --entitlements - "${APP}/Contents/MacOS/proxd" 2>&1 \
    | grep -F com.apple.security.virtualization >/dev/null; then
    echo "sign-app-dmg-macos.sh: proxd does not carry com.apple.security.virtualization: no sandbox could start from this app" >&2
    exit 1
fi
echo "    proxd carries com.apple.security.virtualization"

# 1b. Notarize + staple the app BEFORE wrapping it in the DMG, so the
#     ticket travels inside the image (no-op unless NOTARIZE=1).
notarize_app

# 2. DMG via hdiutil: a staging dir holding the app + an /Applications
#    symlink (the conventional drag-to-install layout).
echo "==> building DMG"
STAGING="$(mktemp -d)"
trap 'rm -rf "${STAGING}"' EXIT
cp -R "${APP}" "${STAGING}/"
ln -s /Applications "${STAGING}/Applications"
DMG="${OUT_DIR}/Proxenos.dmg"
rm -f "${DMG}"
hdiutil create -volname Proxenos -srcfolder "${STAGING}" -ov -format UDZO "${DMG}"
codesign --force -s "${SIGN_IDENTITY}" "${DMG}"

# 3. Notarize + staple the DMG itself (no-op unless NOTARIZE=1).
notarize_dmg

echo "sign-app-dmg-macos.sh: done -> ${DMG}"
