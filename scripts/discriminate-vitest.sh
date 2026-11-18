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
# runs `bunx vitest run <file> -t <filter> --reporter=json` from app/ and
# judges the JSON report. Exit 0 (MET) only when at least one test was
# selected and at least one FAILED; `selected N, failed 0` exits 1
# (VIOLATED), the control.
#
# <file> is ONE test file under app/tests/, given from the tree root
# (`app/tests/relayModel.test.ts`). <filter> is ONE non-empty test-name
# pattern for vitest's `-t` (a regular expression matched against the full
# name, `describe > it`). Selected = passed + failed: a test the filter
# leaves out reads `skipped` in the report, as does an `it.skip`, and
# neither counts.
#
# The suite's parser is generic: panoptest sees only how this process ended,
# so an instrument fault (zero tests selected, no report or one that does not
# parse, a test file that failed before any test ran, a `todo` or `pending`
# test in the report, or a vitest exit status that disagrees with the counts)
# prints its `INSTRUMENT:` line and then SIGKILLs itself, which panoptest
# records as `instrument_error` (reason `tool_error`), the discriminate-doc
# convention. A `todo` never runs and a `pending` one never finished; the
# report cannot tell whether the filter selected either, so any refuses. The
# report is read with `bun -e`: no python. Unix only.
#
# The table over this logic is scripts/discriminate-vitest-table.sh.

instrument() {
  echo "INSTRUMENT: $1"
  kill -KILL $$
  # Reached only if the self-kill failed: never fall through to a verdict.
  exit 3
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
work="$root/target/discriminate-vitest/$(date -u +%Y%m%dT%H%M%SZ)-$$"
mkdir -p "$(dirname "$work")" && mkdir "$work" 2>/dev/null || instrument "cannot make a fresh work dir $work"
report="$work/report.json"

rel="${1#app/}"
out="$(cd "$root/app" && bunx vitest run "$rel" -t "$2" --reporter=default --reporter=json --outputFile.json="$report" 2>&1)"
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
if [ $((passed + failed)) -eq 0 ]; then instrument "the filter selected zero tests"; fi
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "vitest exited $rc although no counted test failed"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "vitest exited 0 although $failed test(s) failed"; fi
printf '%s\n' "$counts" | sed -n 's/^FAILED /discriminate-vitest: failed: /p'
echo "discriminate-vitest: selected $((passed + failed)), failed $failed"
[ "$failed" -gt 0 ]
