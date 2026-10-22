#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T7d measurement driver on odin (scratch tree only; run under fleet-lock).
set -u
M="$HOME/fleet/t7d-measure"
cd "$HOME/fleet/t7d-scratch"
source "$HOME/.fleet-toolchain-env"
echo "== host: $(uname -r) uid=$(id -u) $(grep -E '^(NAME|VERSION)=' /etc/os-release | tr '\n' ' ')"
echo "== arm (b): read-only remount of a bind inside an unprivileged user+mount ns"
stamp=$(date +%s)
h="$M/home-$stamp/src"; t="/tmp/t7d-measure-$stamp/src"
mkdir -p "$h" "$t"; echo hi > "$h/f"; echo hi > "$t/f"
for src in "$h" "$t"; do
  unshare --user --map-root-user --mount python3 -I "$M/remount_probe.py" "$src" 2>&1
done
echo "== arm (a): metadata write across two rootless sandboxes (live youki)"
cat "$M/t7d_metadata_arm.rs" >> crates/proxenos-sandbox/tests/integration/native_linux.rs
export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
export PROXENOS_REQUIRE_LANDLOCK=1
cargo nextest run -p proxenos-sandbox -E 'test(t7d_measure_metadata_write_crosses_sandboxes)' \
  --success-output immediate --failure-output immediate 2>&1 | grep -E "T7D-MEASURE|^(exit|stdout|stderr):|mode=|_rc=|uid=|B sees|PASS|FAIL|panicked|error\[" 
echo "== done"
