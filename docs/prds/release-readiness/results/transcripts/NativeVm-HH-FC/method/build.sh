#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# nativevm-hh prep: the FC guest from this tree, then a RELEASE proxd + test-client
# embedding it. Own scratch only (~/fleet/nativevm-hh). Run under fleet-lock.
set -euo pipefail
S="$HOME/fleet/nativevm-hh"
source "$HOME/.fleet-toolchain-env"
cd "$S/src"
echo "== guest build start $(date -Is)"
OUT_DIR="$S/guest-out" bash assets/firecracker-guest/build.sh
ls -la "$S/guest-out"
echo "== release build start $(date -Is)"
export PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE="$S/guest-out/proxenos-firecracker-guest.tar.zst"
export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
CARGO_TARGET_DIR="$S/target" cargo build --release -p proxenos-daemon --bin proxd -p proxenos-test-client
ls -la "$S/target/release/proxd" "$S/target/release/proxenos-test-client"
echo "== done $(date -Is)"
