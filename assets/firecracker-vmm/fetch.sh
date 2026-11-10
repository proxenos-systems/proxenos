#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Fetch the pinned Firecracker VMM that Linux proxd bundles and the release
# AppImage carry next to `proxd` (ADR 0023 decision 7, as built 2026-10-01).
#
# Downloads the upstream x86_64 release tarball and refuses it unless its
# sha256 matches FC_TGZ_SHA256. It extracts ONLY the `firecracker` binary,
# never the jailer (ADR 0023 decision 6), and checks the binary's own sha256.
# It also checks that the tarball's LICENSE, NOTICE and THIRD-PARTY are
# byte-identical to the copies committed beside this script, which are the
# texts the bundle ships. A bump that changes them fails here until they are
# re-reviewed and re-committed.
#
# Usage:  assets/firecracker-vmm/fetch.sh <out-dir>
# Output: <out-dir>/firecracker          the VMM, mode 0755
#         <out-dir>/LICENSE, NOTICE, THIRD-PARTY
#         <out-dir>/component.env        the pins, for package-proxd-bundle.sh
#
# The pins. FC_VERSION must stay inside FIRECRACKER_PINNED_VERSION_LINE at or
# above FIRECRACKER_MIN_PATCH (the daemon's startup probe and proxenos-doctor
# both refuse any other release line and anything below the floor); tests in
# proxenos-daemon and proxenos-doctor read FC_VERSION from this file and fail
# when the probe would refuse it, and a proxenos-sandbox test
# (non_ascii_carry_is_measured_on_the_pinned_vmm) fails on ANY change to it.
# FC_TGZ_SHA256 is upstream's own published checksum (the release's
# `.sha256.txt` asset, which GitHub's server-side asset digest matches);
# FC_BIN_SHA256 is the binary's line in the tarball's own SHA256SUMS. To bump
# within the line: change the three values, re-verify both checksums the same
# way, re-copy the three texts from the new tarball, run the Firecracker live
# arm live_fc_carries_a_non_ascii_env_literal against the new VMM
# (PROXENOS_LIVE_FIRECRACKER_TESTS=1), and set NON_ASCII_MEASURED_VMM in
# crates/proxenos-sandbox/src/backend/cmdline.rs to the new FC_VERSION.

set -euo pipefail

FC_VERSION="v1.16.2"
FC_ARCH="x86_64"
FC_TGZ_SHA256="32e3cdcd4081f91fe2b024a266f57dcb3b4e5fec5033e0cb22467ad7f7820bda"
FC_BIN_SHA256="8227875ceda44177a4d501052dae4a2f9d7837362f5399f02cf0748e68418377"

OUT_DIR="${1:?usage: fetch.sh <out-dir>}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TGZ="firecracker-${FC_VERSION}-${FC_ARCH}.tgz"
URL="https://github.com/firecracker-microvm/firecracker/releases/download/${FC_VERSION}/${TGZ}"

log() { echo "fetch-firecracker: $*" >&2; }
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

mkdir -p "$OUT_DIR"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

log "downloading ${TGZ}"
curl -fsSL --retry 3 -o "$work/$TGZ" "$URL"
got="$(sha256 "$work/$TGZ")"
[[ "$got" == "$FC_TGZ_SHA256" ]] || { log "tarball sha256 ${got} != pinned ${FC_TGZ_SHA256}"; exit 1; }

rel="release-${FC_VERSION}-${FC_ARCH}"
tar -xzf "$work/$TGZ" -C "$work" \
    "$rel/firecracker-${FC_VERSION}-${FC_ARCH}" "$rel/LICENSE" "$rel/NOTICE" "$rel/THIRD-PARTY"
got="$(sha256 "$work/$rel/firecracker-${FC_VERSION}-${FC_ARCH}")"
[[ "$got" == "$FC_BIN_SHA256" ]] || { log "binary sha256 ${got} != pinned ${FC_BIN_SHA256}"; exit 1; }
for f in LICENSE NOTICE THIRD-PARTY; do
    cmp -s "$work/$rel/$f" "$SCRIPT_DIR/$f" \
        || { log "upstream $f differs from assets/firecracker-vmm/$f; re-review and re-commit it"; exit 1; }
done

install -m 0755 "$work/$rel/firecracker-${FC_VERSION}-${FC_ARCH}" "$OUT_DIR/firecracker"
for f in LICENSE NOTICE THIRD-PARTY; do
    install -m 0644 "$SCRIPT_DIR/$f" "$OUT_DIR/$f"
done
cat >"$OUT_DIR/component.env" <<EOF
FC_VERSION=${FC_VERSION}
FC_ARCH=${FC_ARCH}
FC_URL=${URL}
FC_TGZ_SHA256=${FC_TGZ_SHA256}
FC_BIN_SHA256=${FC_BIN_SHA256}
EOF
log "ok -> $OUT_DIR/firecracker (${FC_VERSION}, sha256 ${FC_BIN_SHA256})"
