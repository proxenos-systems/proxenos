#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build `proxenos-approval`, the runtime-approval factor's helper
# (gortyn/phase-6, P6-6), with the Command Line Tools' swiftc — no Xcode
# project (6.0, G8) — and sign it AD-HOC with the pinned identifier, so the
# binary is well-formed before any seat re-signs it with its own identity.
#
# Usage:
#   scripts/build-approval-helper-macos.sh            # -> ${CARGO_TARGET_DIR:-target}/${PROFILE:-release}/proxenos-approval
#   scripts/build-approval-helper-macos.sh OUT_PATH   # -> OUT_PATH (its file name must be proxenos-approval)
#
# The file is named exactly `proxenos-approval` wherever it lands: macOS
# shows the helper's FILE name on the Touch ID sheet ("proxenos-approval is
# trying to ..."), so a stamp never goes into the name (6.0, G1). proxd finds
# it beside its own resolved executable, so a dev build's helper sits beside
# target/<profile>/proxd.
#
# The identifier is pinned for a second reason: the biometric domain-state hash
# the helper compares at every ask is salted by the code identifier, so every
# channel must sign `--identifier proxenos-approval` or an enrollment made
# under one channel reads as a changed finger set under another (6.0, G2).

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "build-approval-helper-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="${PROFILE:-release}"
OUT="${1:-${CARGO_TARGET_DIR:-${REPO_ROOT}/target}/${PROFILE}/proxenos-approval}"

[[ "$(basename "$OUT")" == proxenos-approval ]] \
    || { echo "build-approval-helper-macos.sh: the output must be named proxenos-approval (got $(basename "$OUT"))" >&2; exit 1; }
command -v swiftc >/dev/null 2>&1 \
    || { echo "build-approval-helper-macos.sh: swiftc not found — install the Command Line Tools (xcode-select --install)" >&2; exit 1; }

# The host's architecture: the helper runs beside a proxd built for the same
# host. macOS 14 is the app's floor (tauri.conf.json minimumSystemVersion).
TARGET="$(uname -m)-apple-macos14.0"
mkdir -p "$(dirname "$OUT")"
# Built to a temp name and renamed: a running proxd may have this path's
# helper mid-ask, and rename leaves its inode alone.
TMP="$(dirname "$OUT")/.proxenos-approval.build.$$"
trap 'rm -f "$TMP"' EXIT
# The YubiKey mode's attestation decode and low-S rule are Rust, linked in as
# a staticlib (gortyn/phase-7, decision 18): the shim's own workspace, built
# --locked BEFORE swiftc so a stale lock fails here instead of being rewritten
# (scripts/check-lockfiles.sh). Every channel that runs this script — the PR
# lane, the branch bundles, the DMG, selfhost — builds it the same way, and
# nothing new ships: the library is inside the one Mach-O. Its raw card reads
# (7.2b) link the system's PCSC.framework, which a staticlib cannot name for
# itself (pcsc-sys's link directive reaches cargo builds only), so the link
# line names it; it needs no entitlement (7.0, G4).
FFI="${REPO_ROOT}/macos/proxenos-factor-ffi"
"${FFI}/build-macos.sh"
# The triple build-macos.sh built for, asked IN the shim's directory as it
# asks: the caller's directory (selfhost runs this from the operator's) could
# resolve another rustup toolchain, or none.
FFI_HOST="$(cd "$FFI" && rustc -vV | sed -n 's/^host: //p')"
[[ -n "$FFI_HOST" ]] \
    || { echo "build-approval-helper-macos.sh: rustc -vV in ${FFI} named no host triple" >&2; exit 1; }
FFI_LIB="${FFI}/target/${FFI_HOST}/release"
# Swift 6 language mode and the macOS 15 SDK (`LAContext.domainState`,
# behind `#available` for a 14 host): a Swift 6 toolchain, Xcode or the
# Command Line Tools 16+. GitHub's hosted macos-14 image defaults to an older
# one (`invalid value '6' in '-swift-version 6'`), so every hosted job that
# runs this script runs macos-15. FactorFFI.swift is the ONE file that calls
# the shim (its module map is under include/); every other file declares no C
# binding, and all but main.swift are also built alone into the helper's test
# executable (scripts/test-approval-helper-macos.sh).
swiftc -O -swift-version 6 -target "$TARGET" \
    -I "${FFI}/include" \
    "${REPO_ROOT}/macos/proxenos-approval/main.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/Kind.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/ClassifyToken.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/ParentWatch.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/Banner.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/Session.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/FactorFile.swift" \
    "${REPO_ROOT}/macos/proxenos-approval/FactorFFI.swift" \
    -L "${FFI_LIB}" -lproxenos_factor_ffi -framework PCSC \
    -o "$TMP"
codesign --force --sign - --identifier proxenos-approval --options runtime "$TMP"
mv -f "$TMP" "$OUT"
trap - EXIT

"${REPO_ROOT}/scripts/check-approval-helper-macos.sh" "$OUT"
echo "build-approval-helper-macos.sh: built ${OUT} (${TARGET}, ad-hoc)"
