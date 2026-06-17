#!/usr/bin/env bash
# Pre-warm macOS's per-binary code-signing/assessment cache for the freshly-built
# nextest test binaries, with bounded concurrency so `syspolicyd` never thrashes.
# No-op on every non-macOS host. Idempotent and ~free once binaries are warm.
#
# Why this exists
# ---------------
# On macOS the FIRST exec of a newly-linked binary triggers a one-time
# `syspolicyd` security assessment (Gatekeeper/AMFI). For our debug test
# binaries — proxd and the daemon e2e harnesses are ~165 MB of statically-linked
# code — that assessment costs ~1 s, and the verdict is cached per code-hash
# (a warm re-exec is ~20 ms). A rebuild changes the code-hash, so the freshly
# built binaries are always cold.
#
# cargo-nextest enumerates tests by exec'ing every test binary at once
# (`<binary> --list`). With ~40 cold 165 MB binaries that is a thundering herd:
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
# Tunables: PROXENOS_WARM_JOBS (default 3) — concurrent warm execs.
set -uo pipefail
[[ "$(uname)" == "Darwin" ]] || exit 0
command -v cargo-nextest >/dev/null 2>&1 || exit 0

cd "$(dirname "$0")/.."
profile="${1:-default}"
jobs="${PROXENOS_WARM_JOBS:-3}"

# Build the test binaries (if needed) and list their paths — exec-free.
# Cargo's build progress flows to stderr (visible); only the JSON on stdout is
# captured, so a slow clean build looks like a build, not a hang.
paths="$(
  cargo nextest list --workspace --profile "$profile" \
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
printf '%s\n' "$paths" \
  | xargs -P "$jobs" -I {} sh -c '
      b="$1"; [ -x "$b" ] || exit 0
      "$b" --list >/dev/null 2>&1 &
      pid=$!
      ( sleep "${PROXENOS_WARM_TIMEOUT:-20}"; kill -9 "$pid" 2>/dev/null ) &
      wd=$!
      wait "$pid" 2>/dev/null
      kill -9 "$wd" 2>/dev/null
      wait "$wd" 2>/dev/null
      exit 0
    ' _ {}
