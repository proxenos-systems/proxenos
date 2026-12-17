#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# panoptest's `discriminate-vitest` suite: the discriminate proof for a pin in
# the desktop app's frontend tests (`app/tests/`, vitest), which no cargo
# suite can select.
#
#   scripts/discriminate-vitest.sh <file> <filter>
#
# runs `bunx --no-install vitest run <file> -t <filter>` from app/ with the
# JSON reporter and judges the report. `--no-install`, and the check that
# app/node_modules/.bin/vitest exists, keep the run on the lockfile's vitest:
# without them bunx would fetch an unpinned vitest into a global cache. It
# prints `discriminate-vitest: selected N, failed M` and exits the way a
# test runner does: 0 when no selected test failed, 1 when one did.
#
# <file> is ONE test file under app/tests/, given from the tree root
# (`app/tests/relayModel.test.ts`). <filter> is ONE non-empty test-name
# pattern for vitest's `-t`: a regular expression matched against the full
# name, the describe and the test joined by a space. Selected = passed + failed: a test the filter
# leaves out reads `skipped` in the report, as does an `it.skip`, and
# neither counts.
#
# A file that declares a lifecycle hook (`beforeAll`, `beforeEach`,
# `afterAll`, `afterEach`) is refused before vitest runs. Vitest marks every
# test under a failing hook as failed, so a splice that broke setup would
# read MET without the pinned assertion running. The refusal reads only the
# test file's own text: a hook in a module the file imports, or in a setup
# file named by the runner's config, is not seen. The app's config
# (app/vite.config.ts) names none. Beyond this check, a proof's frozen
# failing names and lines remain the guard.
#
# The suite's parser is `declared`, with `expect = "fail"`, the
# discriminate-doc contract: when panoptest sets PANOPTEST_COUNTS_FILE, the
# script writes `{"run": N, "failed": M}` there; MET (caught) when tests ran
# and one failed, VIOLATED (the control) when none failed. Zero selected
# writes `{"run": 0, "failed": 0}` and exits 3 (`instrument_error
# (zero_selected)`). Every other instrument fault (no report or one that
# does not parse, a test file that failed before any test ran, a `todo` or
# `pending` test in the report, or a vitest exit status that disagrees with
# the counts) prints its `INSTRUMENT:` line and exits 3 without writing
# counts (`instrument_error (unparseable_output)`). A `todo` never runs and a
# `pending` one never finished; the report cannot tell whether the filter
# selected either, so any refuses. The report is read with `bun -e`: no
# python. Unix only.
#
# The table over this logic is scripts/discriminate-vitest-table.sh.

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

case "$1" in
  "") instrument "file is empty; a vitest proof names its test file" ;;
  -*) instrument "file '$1' starts with '-'; vitest reads it as an option" ;;
  *[[:space:]]*) instrument "file '$1' holds whitespace; vitest would read several files" ;;
  app/tests/*) ;;
  *) instrument "file '$1' is not under app/tests/" ;;
esac
case "$1" in
  *..*) instrument "file '$1' holds '..'" ;;
esac
case "$2" in
  "") instrument "filter is empty; it would select every test in the file" ;;
  -*) instrument "filter '$2' starts with '-'; vitest reads it as an option" ;;
esac
[ -n "${3+x}" ] && instrument "two arguments only (file, filter); got a third: '$3'"

root="$(cd "$(dirname "$0")/.." && pwd)" || instrument "cannot resolve the tree root"
[ -f "$root/$1" ] || instrument "no test file $1 under $root"
[ -d "$root/app/node_modules" ] || instrument "app/node_modules is absent: run 'cd app && bun install' once"
[ -e "$root/app/node_modules/.bin/vitest" ] || instrument "app/node_modules/.bin/vitest is absent: the install is partial; run 'cd app && bun install'"
if grep -Eq '(^|[^A-Za-z0-9_$.])(beforeAll|beforeEach|afterAll|afterEach)[[:space:]]*\(' "$root/$1"; then
  instrument "$1 declares a lifecycle hook: a failing hook marks every test failed, so a MET would not show the pinned assertion ran"
fi
# The report lives in a fresh temp dir, removed on exit, an instrument
# fault's included.
work="$(mktemp -d "${TMPDIR:-/tmp}/discriminate-vitest.XXXXXX")" || instrument "cannot make a temp work dir"
trap 'rm -rf "$work"' EXIT
report="$work/report.json"

rel="${1#app/}"
out="$(cd "$root/app" && bunx --no-install vitest run "$rel" -t "$2" --reporter=default --reporter=json --outputFile.json="$report" 2>&1)"
rc=$?
printf '%s\n' "$out"
[ -s "$report" ] || instrument "vitest wrote no JSON report (a collection or transform error?)"
counts="$(bun -e '
let r;
try { r = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")); }
catch (e) { console.log("PARSEFAIL " + String(e.message).split("\n")[0]); process.exit(0); }
let passed = 0, failed = 0, unrun = 0, failedNames = [];
for (const f of r.testResults ?? []) {
  if (f.status === "failed" && (f.assertionResults ?? []).length === 0) { console.log("SUITEFAIL " + (f.message || "").split("\n")[0]); process.exit(0); }
  for (const a of f.assertionResults ?? []) {
    if (a.status === "passed") passed++;
    else if (a.status === "failed") { failed++; failedNames.push(a.fullName); }
    else if (a.status === "todo" || a.status === "pending") unrun++;
  }
}
console.log(`COUNTS ${passed} ${failed} ${unrun}`);
for (const n of failedNames) console.log("FAILED " + n);
' "$report" 2>&1)" || instrument "bun could not read the report"
case "$counts" in
  PARSEFAIL*) instrument "the JSON report does not parse: ${counts#PARSEFAIL }" ;;
  SUITEFAIL*) instrument "the test file failed before any test ran: ${counts#SUITEFAIL }" ;;
  COUNTS*) ;;
  *) instrument "could not read the counts from the report: $counts" ;;
esac
set -- $(printf '%s\n' "$counts" | sed -n 's/^COUNTS //p') "$@"
passed=$1 failed=$2 unrun=$3
[ "$unrun" -eq 0 ] || instrument "$unrun todo or pending test(s) in the report: they never ran or never finished"
if [ $((passed + failed)) -eq 0 ]; then
  counts 0 0
  instrument "the filter selected zero tests"
fi
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "vitest exited $rc although no counted test failed"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "vitest exited 0 although $failed test(s) failed"; fi
printf '%s\n' "$counts" | sed -n 's/^FAILED /discriminate-vitest: failed: /p'
counts $((passed + failed)) "$failed"
echo "discriminate-vitest: selected $((passed + failed)), failed $failed"
[ "$failed" -eq 0 ]
