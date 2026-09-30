#!/usr/bin/env bash
# Codesign the proxd binary with the
# com.apple.security.virtualization entitlement required for vsock
# bind on (CID=2, port=52000). Without this entitlement, the daemon's
# vsock listener fails with errno 19 (ENODEV) on macOS, and the AVF
# control channel is unavailable.
#
# Ad-hoc signing (-s -) is the default and is sufficient for AVF in dev.
# To stop the macOS keychain re-prompting on every rebuild — an ad-hoc
# signature has no stable identity, so the credential keychain treats each
# build as a brand-new app and re-prompts — set PROXD_SIGN_ID to a stable
# code-signing identity (your "Developer ID Application: ..." or a
# self-signed "code signing" cert). Sign once with it, click "Always Allow"
# on the next keychain prompt, and later rebuilds re-signed with the same
# identity are recognized without prompting (the pinned --identifier below is
# what makes that hold across differently-named builds). Full Developer ID signing for
# release/notarization remains a separate release-engineering item.
#
# It also signs the runtime-approval helper, `proxenos-approval`, when one sits
# beside the daemon (gortyn/phase-6, P6-6) — or at HELPER_PATH when given: the
# same identity, `--identifier proxenos-approval`, the hardened runtime, and NO
# entitlements. proxd finds the helper beside its own resolved executable, so
# "beside" is exactly where every channel puts it. A daemon with no helper
# beside it (a test binary, a pre-helper build) signs alone.
#
# Usage:
#   scripts/codesign-proxd-macos.sh                 # signs target/release/proxd (+ its helper)
#   scripts/codesign-proxd-macos.sh PATH            # signs PATH instead (+ the helper beside it)
#   scripts/codesign-proxd-macos.sh PATH HELPER     # signs PATH and the helper at HELPER
#   PROFILE=debug scripts/codesign-proxd-macos.sh   # signs target/debug/proxd
#   PROXD_SIGN_ID="Developer ID Application: ..." \
#     scripts/codesign-proxd-macos.sh               # stable identity, no keychain re-prompts
#
# Idempotent: re-running on an already-signed binary replaces the
# signature (--force).

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "codesign-proxd-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# PROXD_ENTITLEMENTS lets a caller point at the file explicitly. That is what a
# seat installing from a prebuilt bundle needs (docs/future/0028): this script
# ships INSIDE a macOS bundle so the seat can sign — CI never holds a signing
# identity — and there the repo-relative default resolves to nothing.
ENTITLEMENTS="${PROXD_ENTITLEMENTS:-${REPO_ROOT}/crates/proxenos-daemon/proxd.entitlements}"

if [[ ! -f "${ENTITLEMENTS}" ]]; then
    echo "codesign-proxd-macos.sh: entitlements file missing at ${ENTITLEMENTS}" >&2
    exit 1
fi

PROFILE="${PROFILE:-release}"
BINARY="${1:-${REPO_ROOT}/target/${PROFILE}/proxd}"
# Signing identity: ad-hoc ('-') by default; set PROXD_SIGN_ID to a stable
# code-signing identity to stop the keychain re-prompting across rebuilds.
SIGN_ID="${PROXD_SIGN_ID:--}"

if [[ ! -f "${BINARY}" ]]; then
    echo "codesign-proxd-macos.sh: binary not found at ${BINARY}" >&2
    echo "    build it first: cargo build --${PROFILE} -p proxenos-daemon" >&2
    exit 1
fi

# --identifier is pinned, never derived. codesign otherwise takes the
# identifier from the FILENAME, and selfhost stamps each build as
# `proxd-<sha>` — so the designated requirement named a different app on
# every build, the keychain re-prompted for every update, and `selfhost
# update`'s health wait rolled the build back while the prompt sat open.
# `proxd` is the identifier the DMG's embedded daemon gets
# (scripts/build-app-dmg-macos.sh), so a seat-signed and a shipped proxd
# are one app to the keychain. (Irrelevant to an ad-hoc signature, whose
# requirement is its cdhash.)
PROXD_CODESIGN_IDENTIFIER="proxd"
codesign \
    --sign "${SIGN_ID}" \
    --identifier "${PROXD_CODESIGN_IDENTIFIER}" \
    --entitlements "${ENTITLEMENTS}" \
    --force \
    --options runtime \
    "${BINARY}"

echo "codesign-proxd-macos.sh: signed ${BINARY} (identity: ${SIGN_ID})"
# Explicit, not left to being the script's last command (which is how a
# missing entitlement used to fail the run before the helper step followed).
codesign -d --entitlements - "${BINARY}" 2>&1 | grep -F com.apple.security.virtualization >/dev/null \
    || { echo "codesign-proxd-macos.sh: ${BINARY} lacks com.apple.security.virtualization" >&2; exit 1; }
echo "codesign-proxd-macos.sh: verified com.apple.security.virtualization entitlement present"

# The approval helper. Its identifier is pinned for the reason proxd's is, and
# one more: the biometric domain-state hash the helper checks at every ask is
# salted by the code identifier, so a helper signed under another identifier
# would read every enrollment as a changed finger set (6.0, G2). No
# entitlements: the helper uses none.
HELPER="${2:-$(dirname "${BINARY}")/proxenos-approval}"
if [[ -n "${2:-}" && ! -f "${HELPER}" ]]; then
    echo "codesign-proxd-macos.sh: helper not found at ${HELPER}" >&2
    exit 1
fi
if [[ -f "${HELPER}" ]]; then
    codesign \
        --sign "${SIGN_ID}" \
        --identifier proxenos-approval \
        --force \
        --options runtime \
        "${HELPER}"
    # Beside this script in a checkout, and in a macOS bundle alike.
    "$(dirname "${BASH_SOURCE[0]}")/check-approval-helper-macos.sh" "${HELPER}" >/dev/null \
        || { echo "codesign-proxd-macos.sh: the signed helper fails its check: ${HELPER}" >&2; exit 1; }
    echo "codesign-proxd-macos.sh: signed ${HELPER} (identity: ${SIGN_ID})"
fi
