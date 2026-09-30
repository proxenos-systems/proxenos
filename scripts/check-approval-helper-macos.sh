#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The shipped-helper check (gortyn/phase-6, P6-6's pin): fails unless the file
# at PATH is the approval helper as every channel must ship it —
#
#   - named exactly `proxenos-approval` (the Touch ID sheet reads the FILE
#     name to the operator at the moment of decision, 6.0 G1);
#   - a regular, executable file;
#   - validly signed (`codesign --verify --strict`);
#   - with the code identifier `proxenos-approval` (the biometric domain-state
#     hash is salted by it, 6.0 G2);
#   - under the hardened runtime;
#   - with NO entitlements (6.0 G8: none is needed, unlike proxd's
#     virtualization entitlement — an entitlement here would be authority the
#     helper does not use).
#
# Run by the build script, codesign-proxd-macos.sh after it signs, selfhost's
# install, the DMG script, and the macOS CI lanes. It ships inside the macOS
# proxd bundle so a checkout-free seat can run it.
#
# Usage: scripts/check-approval-helper-macos.sh PATH

set -euo pipefail

die() { echo "check-approval-helper-macos.sh: $*" >&2; exit 1; }

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "check-approval-helper-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

HELPER="${1:?usage: check-approval-helper-macos.sh PATH}"

[[ "$(basename "$HELPER")" == proxenos-approval ]] \
    || die "the helper must be named proxenos-approval, not $(basename "$HELPER")"
[[ -f "$HELPER" && ! -L "$HELPER" ]] || die "not a regular file: $HELPER"
[[ -x "$HELPER" ]] || die "not executable: $HELPER"
codesign --verify --strict "$HELPER" 2>/dev/null || die "not validly signed: $HELPER"

info="$(codesign -d --verbose=2 "$HELPER" 2>&1)"
identifier="$(printf '%s\n' "$info" | sed -n 's/^Identifier=//p')"
[[ "$identifier" == proxenos-approval ]] \
    || die "signed with identifier '${identifier}', not proxenos-approval: $HELPER"
printf '%s\n' "$info" | grep -Eq '^CodeDirectory .*flags=.*\(.*runtime.*\)' \
    || die "not signed with the hardened runtime (--options runtime): $HELPER"

entitlements="$(codesign -d --entitlements - --xml "$HELPER" 2>/dev/null || true)"
if printf '%s' "$entitlements" | grep -q '<key>'; then
    die "carries entitlements; the helper needs none: $HELPER"
fi

echo "check-approval-helper-macos.sh: ok ${HELPER}"
