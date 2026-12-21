#!/usr/bin/env bash
# Pre-warm macOS's per-binary code-signing/assessment cache for the freshly-built
# nextest test binaries, with bounded concurrency so `syspolicyd` never thrashes.
# No-op on every non-macOS host. Idempotent and ~free once binaries are warm.
#
# Why this exists
# ---------------
# On macOS the FIRST exec of a newly-linked binary triggers a one-time
# `syspolicyd` security assessment (Gatekeeper/AMFI). For our debug test
# binaries — tens of MB each, up to ~172 MB for the AVF backend harness — that
# assessment costs ~0.1–1 s on a calm box (size-dependent) but balloons under
# concurrent build load, and the verdict is cached per code-hash (a warm re-exec
# is ~20 ms). A rebuild changes the code-hash, so the freshly built binaries are
# always cold.
#
# cargo-nextest enumerates tests by exec'ing every test binary at once
# (`<binary> --list`). With dozens of cold binaries that is a thundering herd:
# `syspolicyd` pegs 300%+ CPU, every exec stalls in dyld, and the list phase
# wedges for many minutes. Plain `cargo test` dodges it only because it execs
# binaries one at a time.
#
# This script pays the assessment up front at a bounded concurrency that keeps
# `syspolicyd` busy without the collapse, using the EXACT binaries nextest will
# run (same profile => same code-hash, so the warm-up is not wasted). The
# subsequent `nextest run` then finds every binary warm and runs at full speed.
# Enumeration uses `--list-type binaries-only`, which reports binary paths from
# the build WITHOUT exec'ing them (so the enumeration itself never thrashes).
#
# Usage: warm-macos-test-binaries.sh [nextest-profile]   (default profile: "default")
# Tunables: PROXENOS_WARM_JOBS (default 2) — concurrent warm execs;
#           PROXENOS_WARM_TIMEOUT (default 90) — per-binary watchdog seconds;
#           PROXENOS_WARM_TOTAL_BUDGET (default 360) — total wall-clock cap.
set -uo pipefail
[[ "$(uname)" == "Darwin" ]] || exit 0
command -v cargo-nextest >/dev/null 2>&1 || exit 0

cd "$(dirname "$0")/.."
profile="${1:-default}"
jobs="${PROXENOS_WARM_JOBS:-2}"

# Build the test binaries (if needed) and list their paths — exec-free.
# Cargo's build progress flows to stderr (visible); only the JSON on stdout is
# captured, so a slow clean build looks like a build, not a hang. The feature
# set is the gate's and the macos lane's (proxenos-prover's `smt`), so the
# binaries warmed here are the ones their nextest step runs.
paths="$(
  cargo nextest list --workspace --features proxenos-prover/smt --profile "$profile" \
    --list-type binaries-only --message-format json \
  | python3 -c 'import sys, json
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(0)
for v in d.get("rust-binaries", {}).values():
    p = v.get("binary-path")
    if p:
        print(p)'
)"
[[ -n "$paths" ]] || exit 0

count="$(printf '%s\n' "$paths" | grep -c .)"
printf 'warming %s macOS test binaries (jobs=%s) so nextest does not thrash syspolicyd…\n' \
  "$count" "$jobs"

# A bounded herd: `--list` exits immediately after enumerating, so this only
# pays the assessment, never runs any test. Each exec gets a watchdog timeout
# (macOS has no coreutils `timeout`) so a binary that hangs on `--list` — e.g. a
# live-VM harness that touches hardware at startup — cannot stall the warm-up; it
# is simply left cold (those self-skip fast under nextest anyway). Failures and
# already-warm binaries cost nothing.
#
# The watchdog default is 90 s, NOT the ~1 s a calm-box assessment takes: under
# the build load of a from-scratch gate a single cold assessment can run for tens
# of seconds, and a watchdog that fires mid-assessment leaves the binary cold for
# the subsequent `nextest run` to re-thrash on. The old 20 s default did exactly
# that at the v1.0/phase-11 close. Lower JOBS to 2 keeps syspolicyd contention
# down so each assessment finishes sooner. (docs/future/0024.)
#
# A TOTAL budget (default 360 s) bounds the whole pass. If `syspolicyd` is wedged,
# EVERY cold assessment times out at the per-binary watchdog, and at 2 jobs over
# ~75 binaries that would otherwise grind for ~an hour (90 s × 75 / 2). Once the
# deadline passes, each remaining `xargs` job no-ops, so the warm-up DRAINS rather
# than being killed mid-flight — nothing is orphaned (a mid-flight `kill` of the
# xargs leaves its `--list` grandchildren stuck), and nextest then proceeds. On a
# healthy box the whole pass finishes well under the budget (~1 s/assessment).
budget="${PROXENOS_WARM_TOTAL_BUDGET:-360}"
PROXENOS_WARM_DEADLINE="$(( $(date +%s) + budget ))"
export PROXENOS_WARM_DEADLINE
printf '%s\n' "$paths" \
  | xargs -P "$jobs" -I {} sh -c '
      [ "$(date +%s)" -ge "${PROXENOS_WARM_DEADLINE:-0}" ] && exit 0
      b="$1"; [ -x "$b" ] || exit 0
      "$b" --list >/dev/null 2>&1 &
      pid=$!
      ( sleep "${PROXENOS_WARM_TIMEOUT:-90}"; kill -9 "$pid" 2>/dev/null ) &
      wd=$!
      wait "$pid" 2>/dev/null
      kill -9 "$wd" 2>/dev/null
      wait "$wd" 2>/dev/null
      exit 0
    ' _ {}
