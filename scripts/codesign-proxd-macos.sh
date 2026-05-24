#!/usr/bin/env bash
# Codesign the proxd binary with the
# com.apple.security.virtualization entitlement required for vsock
# bind on (CID=2, port=52000). Without this entitlement, the daemon's
# vsock listener fails with errno 19 (ENODEV) on macOS, and the AVF
# control channel is unavailable.
#
# Ad-hoc signing (-s -) is sufficient for AVF in dev; full Developer
# ID signing is a release-engineering follow-up. The macOS code-sign
# detection at daemon startup (CLAUDE.md release-engineering items)
# still emits its advisory unconditionally — that's a separate item.
#
# Usage:
#   scripts/codesign-proxd-macos.sh                 # signs target/release/proxd
#   scripts/codesign-proxd-macos.sh PATH            # signs PATH instead
#   PROFILE=debug scripts/codesign-proxd-macos.sh   # signs target/debug/proxd
#
# Idempotent: re-running on an already-signed binary replaces the
# signature (--force).

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "codesign-proxd-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENTITLEMENTS="${REPO_ROOT}/crates/proxenos-daemon/proxd.entitlements"

if [[ ! -f "${ENTITLEMENTS}" ]]; then
    echo "codesign-proxd-macos.sh: entitlements file missing at ${ENTITLEMENTS}" >&2
    exit 1
fi

PROFILE="${PROFILE:-release}"
BINARY="${1:-${REPO_ROOT}/target/${PROFILE}/proxd}"

if [[ ! -f "${BINARY}" ]]; then
    echo "codesign-proxd-macos.sh: binary not found at ${BINARY}" >&2
    echo "    build it first: cargo build --${PROFILE} -p proxenos-daemon" >&2
    exit 1
fi

codesign \
    --sign - \
    --entitlements "${ENTITLEMENTS}" \
    --force \
    --options runtime \
    "${BINARY}"

echo "codesign-proxd-macos.sh: signed ${BINARY}"
codesign -d --entitlements - "${BINARY}" 2>&1 | grep -F com.apple.security.virtualization >/dev/null \
    && echo "codesign-proxd-macos.sh: verified com.apple.security.virtualization entitlement present"
