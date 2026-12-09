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
# runs `cargo test --locked -- <filter>` in ios/mesh-cert-ffi and judges the
# sum over libtest's `test result:` lines. Exit 0 (MET) only when at least
# one test was selected and at least one FAILED; `selected N, failed 0` exits
# 1 (VIOLATED), the control.
#
# <filter> is ONE non-empty, whitespace-free token, matched by libtest as a
# substring of the test path (`tests::relay_set_export_refuses_...`).
#
# The suite's parser is generic: panoptest sees only how this process ended,
# so an instrument fault (zero tests selected, no `test result:` line because
# the build broke, counts that do not parse, or a cargo exit status that
# disagrees with them) prints its `INSTRUMENT:` line and then SIGKILLs
# itself, which panoptest records as `instrument_error` (reason
# `tool_error`), the discriminate-doc convention. Unix only.
#
# The table over this logic is scripts/discriminate-shim-table.sh.

instrument() {
  echo "INSTRUMENT: $1"
  kill -KILL $$
  # Reached only if the self-kill failed: never fall through to a verdict.
  exit 3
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
passed=0 failed=0
while IFS= read -r line; do
  p="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) passed.*/\1/p')"
  f="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) failed.*/\1/p')"
  case "$p:$f" in
    :* | *:) instrument "could not read the counts from: $line" ;;
  esac
  passed=$((passed + p)) failed=$((failed + f))
done <<LINES
$lines
LINES
if [ $((passed + failed)) -eq 0 ]; then instrument "filter '$1' selected zero tests"; fi
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "cargo exited $rc although no counted test failed (a pass that did not report?)"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "cargo exited 0 although $failed test(s) failed"; fi
echo "discriminate-shim: selected $((passed + failed)), failed $failed"
[ "$failed" -gt 0 ]
