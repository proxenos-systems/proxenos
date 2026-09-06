#!/usr/bin/env bash
# The cargo-fuzz lane for the ssh-agent protocol core (gortyn/3.1, P3-8):
# crates/proxenos-ssh-agent-broker/fuzz — three libFuzzer targets (framing,
# tbs, session_bind), a committed seed corpus, an author-side instrument like
# the panoptest mutation sweeps (never in gate.sh). CI: ci.yml's `fuzz` job
# replays the seeds behind the lane's own path filter; fuzz-explore.yml runs
# the explores weekly and on dispatch — both through this script.
#
#   scripts/fuzz.sh preflight              the toolchain, cargo-fuzz, the lock
#   scripts/fuzz.sh replay <target>        every committed seed once (-runs=0)
#   scripts/fuzz.sh explore <target> <s>   libFuzzer for <s> seconds
#
# This file is the ONE home of the pinned nightly date (NIGHTLY=): cargo-fuzz
# needs -Zsanitizer, and a floating `nightly` would make two boxes fuzz on two
# compilers. Bump it here and regenerate the fuzz package's Cargo.lock in the
# same commit.
#
# Exit codes: 0 the run passed · 2 usage · 3 INSTRUMENT (the instrument could
# not measure — the nightly or cargo-fuzz missing, the lock missing or stale,
# an empty corpus, libFuzzer not reporting the seed count) · anything else
# is libFuzzer's own (a crash or timeout, its artifact path in the output).
# 3 rather than 4 deliberately: 4 is panoptest's own instrument_error code
# and a child exiting 4 would read like it to a human, while panoptest 0.4.2's
# generic parser records ANY nonzero exit as an ordinary Violated
# (docs/future/0108) — the INSTRUMENT: line and the failing member's name in
# the gate record are what tell an instrument fault from a real crash.
set -uo pipefail
cd "$(dirname "$0")/.."

NIGHTLY=nightly-2026-09-01
FUZZ_DIR=crates/proxenos-ssh-agent-broker/fuzz
TARGETS="framing tbs session_bind"

usage() {
  echo "usage: fuzz.sh preflight | replay <target> | explore <target> <seconds>   (targets: $TARGETS)" >&2
  exit 2
}

instrument() {
  # One line, one prefix: what could not be measured, and the fix.
  echo "INSTRUMENT: $1 — $2"
  exit 3
}

check_target() {
  case " $TARGETS " in
    *" $1 "*) ;;
    *) usage ;;
  esac
}

preflight() {
  rustup run "$NIGHTLY" rustc -V >/dev/null 2>&1 \
    || instrument "$NIGHTLY is not installed" "rustup toolchain install $NIGHTLY --profile minimal"
  cargo fuzz --version >/dev/null 2>&1 \
    || instrument "cargo-fuzz is not installed" "cargo install cargo-fuzz --locked"
  [ -f "$FUZZ_DIR/Cargo.lock" ] \
    || instrument "$FUZZ_DIR/Cargo.lock is missing" "cargo +$NIGHTLY generate-lockfile --manifest-path $FUZZ_DIR/Cargo.toml (commit it)"
  cargo "+$NIGHTLY" metadata --manifest-path "$FUZZ_DIR/Cargo.toml" --locked --format-version 1 >/dev/null 2>&1 \
    || instrument "$FUZZ_DIR/Cargo.lock is stale (cargo metadata --locked refused it)" "regenerate it under $NIGHTLY and commit it"
  echo "preflight: $NIGHTLY, $(cargo fuzz --version), $FUZZ_DIR/Cargo.lock locked"
}

replay() {
  local target="$1"
  preflight
  local dir="$FUZZ_DIR/corpus/$target"
  local n
  n=$(find "$dir" -type f 2>/dev/null | wc -l | tr -d ' ')
  [ "$n" -gt 0 ] || instrument "empty corpus $dir" "the seed corpus is committed; restore it (git checkout -- $dir)"
  local log
  log="$(mktemp)"
  # -runs=0: each seed once, then exit. -timeout=30: libFuzzer's default
  # per-unit timeout is 1200 s, which would hit the suite cap first and read
  # as panoptest's instrument_error(timeout) with no artifact written.
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FUZZ_DIR" "$target" -- -runs=0 -timeout=30 2>&1 | tee "$log"
  local status=${PIPESTATUS[0]}
  if grep -q 'A corpus is not provided' "$log"; then
    rm -f "$log"
    instrument "libFuzzer ran $target without the corpus" "pass the corpus dir (cargo-fuzz defaults to $dir)"
  fi
  if ! grep -qE "^INFO: seed corpus: files: $n " "$log"; then
    rm -f "$log"
    instrument "libFuzzer did not report 'seed corpus: files: $n' for $target" "the seeds were not all read; check $dir and the output above"
  fi
  rm -f "$log"
  [ "$status" -eq 0 ] && echo "replay: $target — $n seed(s) replayed clean"
  exit "$status"
}

explore() {
  local target="$1" seconds="$2"
  preflight
  # -timeout=60: a hang becomes a timeout artifact rather than the suite cap.
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FUZZ_DIR" "$target" -- -max_total_time="$seconds" -timeout=60
}

cmd="${1:-}"
case "$cmd" in
  preflight) [ $# -eq 1 ] || usage; preflight ;;
  replay)    [ $# -eq 2 ] || usage; check_target "$2"; replay "$2" ;;
  explore)   [ $# -eq 3 ] || usage; check_target "$2"; case "$3" in ''|*[!0-9]*) usage ;; esac; explore "$2" "$3" ;;
  *) usage ;;
esac
