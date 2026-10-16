#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T7d discrimination splices, run on odin in ~/fleet/t7d-scratch (a copy the
# caller re-rsyncs before each run). Prints one VERDICT line per arm.
set -u
cd "$HOME/fleet/t7d-scratch"
source "$HOME/.fleet-toolchain-env"
F='test(host_posture) | test(a_degraded_host_refuses_create_typed_before_allocating) | test(a_capable_or_caveated_host_is_not_refused_by_the_posture) | test(spec_refusals_precede_the_posture_refusal)'
run() { cargo nextest run -p proxenos-sandbox --lib -E "$F" --success-output immediate --no-fail-fast 2>&1 | grep -E "PASS|FAIL|Summary|error\[" ; return "${PIPESTATUS[0]}"; }
arm="$1"
case "$arm" in
  baseline) ;;
  refusal-removed)
    sed -i 's|            return Err(SandboxError::TierUnavailable(reason));|            let _ = reason;|' crates/proxenos-sandbox/src/backend/native_linux.rs
    grep -c "let _ = reason;" crates/proxenos-sandbox/src/backend/native_linux.rs ;;
  nolandlock-row-removed)
    sed -i 's|                    refusals.push(Refusal::NoLandlock);|                    // spliced|' crates/proxenos-sandbox/src/backend/host_posture.rs
    grep -c "// spliced" crates/proxenos-sandbox/src/backend/host_posture.rs ;;
  *) echo "unknown arm"; exit 2 ;;
esac
run; rc=$?
echo "VERDICT arm=$arm nextest_exit=$rc"
