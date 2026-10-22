#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T7d evidence collection on odin, on EXACTLY the record's rev: the caller
# streams `git archive <rev>` into ~/fleet/t7d-export-<rev> (pristine, a fresh dir) and copies the two
# probes (remount_probe.py, t7d_metadata_arm.rs) into ~/fleet/t7d-measure; every leg
# below runs in ~/fleet/t7d-scratch re-synced from that export (its target/
# cache kept). Rootless only; no host setting is changed. Run under
# tools/fleet/fleet-lock.sh. Prints one `== LEG` header per leg.
set -u
REV="$1"
X="$HOME/fleet/t7d-export-$REV"; S="$HOME/fleet/t7d-scratch"; M="$HOME/fleet/t7d-measure"
sync() { rsync -a --delete --exclude target/ "$X/" "$S/"; }
cd "$S" 2>/dev/null || mkdir -p "$S"
source "$HOME/.fleet-toolchain-env"
export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
echo "== HOST $(uname -r) uid=$(id -u) rev=$REV $(grep -E '^(NAME|VERSION)=' /etc/os-release | tr '\n' ' ')"
sync; cd "$S"
echo "== LEG doctor"
cargo build -q -p proxenos-doctor && ./target/debug/proxenos-doctor sandbox; echo "doctor_exit=$?"
./target/debug/proxenos-doctor sandbox --mode root; echo "doctor_root_exit=$?"
echo "== LEG require-gated suites"
PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1 \
  cargo nextest run -p proxenos-sandbox -p proxenos-daemon -p proxenos-doctor \
  --success-output immediate --no-fail-fast > "$M/final-require.log" 2>&1
echo "nextest_exit=$?"
grep -E "Summary" "$M/final-require.log"
echo "DEFERRED lines: $(grep -c 'DEFERRED' "$M/final-require.log")"
grep -oE 'DEFERRED\[[^]]*\]' "$M/final-require.log" | sort | uniq -c
grep -E "^\s+FAIL \[" "$M/final-require.log" | sort -u
F='test(host_posture) | test(a_degraded_host_refuses_create_typed_before_allocating) | test(a_capable_or_caveated_host_is_not_refused_by_the_posture) | test(spec_refusals_precede_the_posture_refusal) | test(a_libcontainer_failure_under_the_apparmor_restriction_reads_likely_cause)'
splice_run() { cargo nextest run -p proxenos-sandbox --lib -E "$F" --no-fail-fast 2>&1 | grep -E "^\s+(PASS|FAIL) |Summary"; echo "VERDICT arm=$1 nextest_exit=${PIPESTATUS[0]}"; }
echo "== LEG splices"
sync; splice_run baseline
sed -i 's|            return Err(SandboxError::TierUnavailable(reason));|            let _ = reason;|' crates/proxenos-sandbox/src/backend/native_linux.rs
echo "hits=$(grep -c 'let _ = reason;' crates/proxenos-sandbox/src/backend/native_linux.rs)"; splice_run refusal-removed
sync; sed -i 's|                    refusals.push(Refusal::NoLandlock);|                    // spliced|' crates/proxenos-sandbox/src/backend/host_posture.rs
echo "hits=$(grep -c '// spliced' crates/proxenos-sandbox/src/backend/host_posture.rs)"; splice_run nolandlock-row-removed
sync
echo "== LEG measurement (b): RO remount of a bind in an unprivileged user+mount ns"
stamp=$(date +%s); h="$M/home-$stamp/src"; t="/tmp/t7d-measure-$stamp/src"
mkdir -p "$h" "$t"; echo hi > "$h/f"; echo hi > "$t/f"
for src in "$h" "$t"; do unshare --user --map-root-user --mount python3 -I "$M/remount_probe.py" "$src" 2>&1; done
echo "== LEG measurement (a): metadata write across two rootless sandboxes"
cat "$M/t7d_metadata_arm.rs" >> crates/proxenos-sandbox/tests/integration/native_linux.rs
PROXENOS_REQUIRE_LANDLOCK=1 cargo nextest run -p proxenos-sandbox -E 'test(t7d_measure_metadata_write_crosses_sandboxes)' \
  --success-output immediate --failure-output immediate 2>&1 | grep -E "T7D-MEASURE|mode=|_rc=|uid=|B sees|PASS|FAIL|panicked|error\["
sync
echo "== DONE rev=$REV"
