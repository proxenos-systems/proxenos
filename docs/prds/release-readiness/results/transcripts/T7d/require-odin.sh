#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T7d: the sandbox + daemon suites on odin WITH the REQUIRE gates set (remote-gate
# does not forward them). Counts DEFERRED from --success-output immediate.
set -u
cd "$HOME/fleet/t7d-scratch"
source "$HOME/.fleet-toolchain-env"
export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
export PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1
env | grep -E '^PROXENOS_REQUIRE' 
cargo nextest run -p proxenos-sandbox -p proxenos-daemon -p proxenos-doctor --success-output immediate --no-fail-fast > "$HOME/fleet/t7d-require.log" 2>&1
rc=$?
echo "nextest_exit=$rc"
grep -E "Summary" "$HOME/fleet/t7d-require.log"
echo "DEFERRED lines: $(grep -c 'DEFERRED' "$HOME/fleet/t7d-require.log")"
grep -oE 'DEFERRED\[[^]]*\]' "$HOME/fleet/t7d-require.log" | sort | uniq -c
grep -E "^\s+FAIL \[" "$HOME/fleet/t7d-require.log" | sort -u | head -20
