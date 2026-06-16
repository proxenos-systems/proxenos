#!/usr/bin/env bash
# Proxenos acceptance gate — a token-efficient wrapper around the checks every
# commit must leave green (CLAUDE.md). One PASS/FAIL line per gate; full output
# is shown ONLY for a failing gate, so a green run is a handful of lines.
#
# Tiers:
#   scripts/gate.sh          full (default): fmt, clippy, nextest, doctests, doc
#   scripts/gate.sh fast     inner-loop:     fmt, clippy, nextest   (skips doctests + doc)
#
# `fast` is for quick iteration during a change; the FULL gate is what a commit
# must pass. The test gate uses cargo-nextest when present (honoring the
# serial-sandboxes group in .config/nextest.toml). The full tier ALSO runs
# `cargo test --doc` — nextest does not run doctests, and the workspace's
# executable doctests are normative compile_fail structural guards. Both tiers
# fall back to `cargo test --workspace` (doctests included) when nextest is not
# installed.
set -uo pipefail
cd "$(dirname "$0")/.."

tier="${1:-full}"
case "$tier" in
  full|fast) ;;
  *) echo "usage: gate.sh [full|fast]  (got: $tier)" >&2; exit 2 ;;
esac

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
  if [ "$tier" = full ]; then
    run "doctests"     cargo test --doc --workspace
  fi
else
  echo "NOTE  cargo-nextest not found; using cargo test --workspace (doctests included)"
  run "test"           cargo test --workspace
fi
if [ "$tier" = full ]; then
  run "doc" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
fi

if [ "$failed" -ne 0 ]; then echo "GATE: FAILED ($tier)"; exit 1; fi
echo "GATE: PASSED ($tier)"
