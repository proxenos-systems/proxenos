#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the Proxenos control-plane app into a macOS DMG (v1.0/8.6).
#
# Bundles the daemon (`proxd`) inside the .app as a Tauri externalBin
# sidecar (Contents/MacOS/proxd). At its end scripts/sign-app-dmg-macos.sh signs
# the bundle INSIDE-OUT and makes the DMG. Inside-out is the milestone's known
# papercut: `codesign --deep` does NOT propagate a nested binary's
# entitlements, so `proxd` — which needs `com.apple.security.virtualization`
# for AVF — must be signed on its own first, then the app re-sealed over it.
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
#   APP_ONLY=1 scripts/build-app-dmg-macos.sh            # stop at the unsigned .app
#
# APP_ONLY=1 is release.yml's: it signs in another job, so that no build
# script here runs on a machine that holds a signing secret (owed
# release-readiness t9/161).
#
# Env (scripts/sign-app-dmg-macos.sh names the signing settings):
#   PROXENOS_RELEASE_TIME        the time of the commit it is built from, in seconds
#                                since 1970 (git log -1 --format=%ct). The app says
#                                when that is more than 90 days ago. Set it for every
#                                build that leaves this machine: without it, the app
#                                never says that it is old
#
# Output: target/dmg/Proxenos.dmg (override dir with OUT_DIR=…); with APP_ONLY=1,
# target/release/bundle/macos/Proxenos.app.

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "build-app-dmg-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# None of these has a use here. Refused, or every build script below would have
# them in its environment. The updater's file is signed after the DMG is made
# (docs/build/updater.md). The APPLE_* names are what tauri itself reads to sign and
# notarize on macOS (tauri-cli 2.13.1); sign-app-dmg-macos.sh signs over that.
for v in TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD \
         APPLE_SIGNING_IDENTITY APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD \
         APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH APPLE_PROVIDER_SHORT_NAME; do
    if [[ -n "${!v:-}" ]]; then
        echo "build-app-dmg-macos.sh: this script does not use ${v}: unset it. SIGN_IDENTITY names the identity to sign with; the updater's file is signed separately (docs/build/updater.md)" >&2
        exit 1
    fi
done

# With APP_ONLY=1 a signing setting is refused, not ignored: it would sit in the
# environment of every build script below. Otherwise the signing script checks its
# settings now, so that a missing one costs seconds, not a release compile.
if [[ "${APP_ONLY:-0}" == "1" ]]; then
    for v in SIGN_IDENTITY NOTARIZE NOTARY_PROFILE APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
        if [[ -n "${!v:-}" ]]; then
            echo "build-app-dmg-macos.sh: APP_ONLY=1 builds without signing (scripts/sign-app-dmg-macos.sh signs): unset ${v}" >&2
            exit 1
        fi
    done
else
    "${REPO_ROOT}/scripts/sign-app-dmg-macos.sh" --check
fi
# The one-command build may be given the Apple credentials. They stay in this shell
# and out of the environment of every build step below; step 4 exports them again.
# tauri's own names go too, for good: refused above unless empty, and tauri takes
# an empty one as set.
export -n APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID \
          APPLE_SIGNING_IDENTITY APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD \
          APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH APPLE_PROVIDER_SHORT_NAME

# PROXENOS_REQUIRE_RELEASE_TIME=1 (release.yml sets it): an app without its
# release's date could never say that it is old (owed release-readiness t13/61).
# Ten digits: seconds since 1970, from 2001 to 2286.
if [[ "${PROXENOS_REQUIRE_RELEASE_TIME:-}" == "1" && ! "${PROXENOS_RELEASE_TIME:-}" =~ ^[0-9]{10}$ ]]; then
    echo "build-app-dmg-macos.sh: PROXENOS_REQUIRE_RELEASE_TIME=1 needs PROXENOS_RELEASE_TIME, the release commit's time in seconds since 1970 (git log -1 --format=%ct); it is '${PROXENOS_RELEASE_TIME:-}'" >&2
    exit 1
fi
# An app built by hand is warned about, not refused; an ad-hoc one too, since
# sign-app-dmg-macos.sh can sign and notarize it later. The warning is printed
# again at the end, where it is seen.
RELEASE_TIME_WARNING=""
if [[ ! "${PROXENOS_RELEASE_TIME:-}" =~ ^[0-9]{10}$ ]]; then
    RELEASE_TIME_WARNING="build-app-dmg-macos.sh: WARNING: this app gets no release date and can never say that it is old: set PROXENOS_RELEASE_TIME to its commit's time (git log -1 --format=%ct); it is '${PROXENOS_RELEASE_TIME:-}'"
    echo "${RELEASE_TIME_WARNING}" >&2
fi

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

TRIPLE="$(rustc -vV | sed -n 's/host: //p')"
NOTARIZE="${NOTARIZE:-0}"
echo "build-app-dmg-macos.sh: triple=${TRIPLE}"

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
#    step 4 signs). `tauri build` runs beforeBuildCommand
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

# 4. Sign, notarize and make the DMG: a script of its own, so that release.yml can
#    run it in another job.
if [[ "${APP_ONLY:-0}" == "1" ]]; then
    echo "build-app-dmg-macos.sh: done, unsigned -> ${APP}"
    if [[ -n "${RELEASE_TIME_WARNING}" ]]; then echo "${RELEASE_TIME_WARNING}" >&2; fi
    exit 0
fi
export APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID
"${REPO_ROOT}/scripts/sign-app-dmg-macos.sh" "${APP}"
if [[ -n "${RELEASE_TIME_WARNING}" ]]; then echo "${RELEASE_TIME_WARNING}" >&2; fi
