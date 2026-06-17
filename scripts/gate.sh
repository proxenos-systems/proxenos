#!/usr/bin/env bash
# Proxenos acceptance gate — a token-efficient wrapper around the four checks
# every commit must leave green (CLAUDE.md). One PASS/FAIL line per gate; full
# output is shown ONLY for a failing gate, so a green run is a handful of lines.
#
# The test gate uses cargo-nextest when present (honoring the serial-sandboxes
# group in .config/nextest.toml) and ALWAYS runs `cargo test --doc` — nextest
# does not run doctests, and the workspace's executable doctests are normative
# compile_fail structural guards. Falls back to `cargo test --workspace`
# (doctests included) when nextest is not installed.
set -uo pipefail
cd "$(dirname "$0")/.."

failed=0
run() {
  local name="$1"; shift
  local log; log="$(mktemp)"
  if "$@" >"$log" 2>&1; then
    printf 'PASS  %s\n' "$name"
  else
    printf 'FAIL  %s\n' "$name"
    echo "----- $name output -----"; cat "$log"; echo "----- end $name -----"
    failed=1
  fi
  rm -f "$log"
}

run "fmt"    cargo fmt --all -- --check
run "clippy" cargo clippy --workspace --all-targets -- -D warnings
if command -v cargo-nextest >/dev/null 2>&1; then
  # macOS only: pre-warm the freshly-built test binaries at bounded concurrency
  # so the kernel's first-exec security assessment doesn't thrash syspolicyd
  # under nextest's concurrent `--list` enumeration (a multi-minute wedge
  # otherwise). No-op on every other host. See the script header for the why.
  scripts/warm-macos-test-binaries.sh default || true
  run "test (nextest)" cargo nextest run --workspace
  run "doctests"       cargo test --doc --workspace
else
  echo "NOTE  cargo-nextest not found; using cargo test --workspace (doctests included)"
  run "test"           cargo test --workspace
fi
run "doc" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace

if [ "$failed" -ne 0 ]; then echo "GATE: FAILED"; exit 1; fi
echo "GATE: PASSED"
