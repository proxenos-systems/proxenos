#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The `discriminate` twin for the licence tool's table tests
# (tools/licences/licences.test.mjs, plain node:test, which nextest cannot
# run): panoptest suite `discriminate-licences`, in discriminate-doc's form
# (rr-licence-texts-15). It exits 0 (MET: the splice was caught) only when the
# name filter selected at least one test and at least one FAILED, and exits 1
# (VIOLATED) on `selected N, failed 0`, the unspliced control. Anything else
# (an empty or option-like filter, zero tests selected, counts that do not
# parse, a node exit status that disagrees with them) prints an `INSTRUMENT:`
# line and SIGKILLs itself, which panoptest records as instrument_error.
#
# node counts the test FILE as a test even when the filter selects none of
# its tests (measured: a filter matching nothing prints `# tests 1`), so the
# selected count is the TAP result lines minus the file's own.
set -uo pipefail

instrument() {
  echo "INSTRUMENT: $1"
  kill -KILL $$
  # Reached only if the self-kill failed: an exit code reads VIOLATED, never MET.
  exit 3
}

case "${1-}" in
  "") instrument "filter is empty; a proof names the test it targets" ;;
  -*) instrument "filter '$1' starts with '-'; node reads it as an option" ;;
esac
command -v node >/dev/null 2>&1 || instrument "node is not on PATH"

cd "$(dirname "${BASH_SOURCE[0]}")/.." || instrument "cannot reach the repository root"
file=tools/licences/licences.test.mjs
out="$(node --test --test-reporter=tap --test-name-pattern="$1" "$file" 2>&1)"
rc=$?
printf '%s\n' "$out"
results="$(printf '%s\n' "$out" | grep -E '^(not )?ok [0-9]+ - ' | grep -vF -- "- $file" || true)"
selected="$(printf '%s' "$results" | grep -c . || true)"
failed="$(printf '%s' "$results" | grep -c '^not ok' || true)"
case "$selected:$failed" in
  *[!0-9:]* | :* | *:) instrument "could not read the counts" ;;
esac
if [ "$selected" -eq 0 ]; then instrument "filter '$1' selected zero tests"; fi
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "node exited $rc although no selected test failed"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "node exited 0 although $failed test(s) failed"; fi
echo "discriminate-licences: selected $selected, failed $failed"
[ "$failed" -gt 0 ]
