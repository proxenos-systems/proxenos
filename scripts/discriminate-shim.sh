#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# panoptest's `discriminate-shim` suite: the discriminate proof for a pin in
# the phone's C shim crate, `ios/mesh-cert-ffi`, which sits outside the cargo
# workspace, so no nextest suite can select its tests.
#
#   scripts/discriminate-shim.sh <filter>
#
# runs `cargo test --locked -- <filter>` in ios/mesh-cert-ffi, sums libtest's
# `test result:` lines, prints `discriminate-shim: selected N, failed M` and
# exits the way a test runner does: 0 when no selected test failed, 1 when
# one did.
#
# <filter> is ONE non-empty, whitespace-free token, matched by libtest as a
# substring of the test path (`tests::relay_set_export_refuses_...`).
#
# The suite's parser is `declared`, with `expect = "fail"`, the
# discriminate-doc contract: when panoptest sets PANOPTEST_COUNTS_FILE, the
# script writes `{"run": N, "failed": M}` there; MET (caught) when tests ran
# and one failed, VIOLATED (the control) when none failed. Zero selected
# writes `{"run": 0, "failed": 0}` and exits 3 (`instrument_error
# (zero_selected)`). Every other instrument fault (no `test result:` line
# because the build broke, counts that do not parse, a selected test libtest
# ignored, or a cargo exit status that disagrees with the counts) prints its
# `INSTRUMENT:` line and exits 3 without writing counts (`instrument_error
# (unparseable_output)`). A selected `#[ignore]` test never ran, so it must
# not count toward a control (owed t9/44). Unix only.
#
# The table over this logic is scripts/discriminate-shim-table.sh.

instrument() {
  echo "INSTRUMENT: $1"
  exit 3
}

# Only when panoptest asked for them: a direct call (the table) reads the
# exit code and the summary line.
counts() {
  [ -n "${PANOPTEST_COUNTS_FILE:-}" ] || return 0
  printf '{"run": %d, "failed": %d}\n' "$1" "$2" >"$PANOPTEST_COUNTS_FILE" \
    || instrument "could not write the counts to $PANOPTEST_COUNTS_FILE"
}

# libtest takes an argument starting with `-` as an option, and an empty
# filter selects every test; a filter with whitespace would reach libtest as
# several filters, each selecting its own matches.
case "$1" in
  "") instrument "filter is empty; a shim proof names its target" ;;
  -*) instrument "filter '$1' starts with '-'; libtest reads it as an option, not a filter" ;;
  *[[:space:]]*) instrument "filter '$1' holds whitespace; libtest would read several filters" ;;
esac
[ -n "${2+x}" ] && instrument "one argument only (a filter); got a second: '$2'"

root="$(cd "$(dirname "$0")/.." && pwd)" || instrument "cannot resolve the tree root"
cd "$root/ios/mesh-cert-ffi" 2>/dev/null || instrument "no ios/mesh-cert-ffi under $root"

out="$(cargo test --locked -- "$1" 2>&1)"
rc=$?
printf '%s\n' "$out"
lines="$(printf '%s\n' "$out" | grep -E '^test result:')"
if [ -z "$lines" ]; then instrument "no libtest result line (the shim build failed?)"; fi
# The shim's unit tests and its doctests each print a result line; every
# line counts, not the last.
passed=0 failed=0 ignored=0
while IFS= read -r line; do
  p="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) passed.*/\1/p')"
  f="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) failed.*/\1/p')"
  i="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) ignored.*/\1/p')"
  case "$p:$f:$i" in
    :* | *::* | *:) instrument "could not read the counts from: $line" ;;
  esac
  passed=$((passed + p)) failed=$((failed + f)) ignored=$((ignored + i))
done <<LINES
$lines
LINES
if [ "$ignored" -gt 0 ]; then instrument "filter '$1' selected $ignored ignored test(s): a test that never ran proves nothing"; fi
if [ $((passed + failed)) -eq 0 ]; then
  counts 0 0
  instrument "filter '$1' selected zero tests"
fi
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "cargo exited $rc although no counted test failed (a pass that did not report?)"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "cargo exited 0 although $failed test(s) failed"; fi
counts $((passed + failed)) "$failed"
echo "discriminate-shim: selected $((passed + failed)), failed $failed"
[ "$failed" -eq 0 ]
