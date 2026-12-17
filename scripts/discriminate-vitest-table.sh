#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-vitest.sh's OWN logic: for each vitest
# outcome, the exit code, the last line and the counts file the script writes
# into PANOPTEST_COUNTS_FILE, which is what panoptest's `declared` parser
# judges (`expect = "fail"`). An instrument fault (no JSON report, or one
# that does not parse; a test file that failed before any test ran; a `todo`
# or `pending` test in the report; a vitest exit status that disagrees with
# the counts) exits 3 with NO counts file, which panoptest reads as
# `instrument_error (unparseable_output)`; zero tests selected writes
# `{"run": 0, "failed": 0}` and exits 3 (`zero_selected`). A caught splice
# writes its counts and exits 1 (MET under `expect = "fail"`), a control
# writes them and exits 0 (VIOLATED), each with its summary line. A file or
# filter the script refuses (empty, a leading `-`, whitespace in the file, a
# file outside app/tests/ or holding `..`, a file that does not exist, a
# third argument, a missing app/node_modules or `.bin/vitest`, a test file
# that declares a lifecycle hook) exits 3 with no counts before vitest runs
# (the fake records no call). The report's temp dir is gone after a verdict
# and after an instrument fault alike. Without PANOPTEST_COUNTS_FILE the
# script writes no file. Unix only, like the script it pins.
#
# No test is run, and nothing in the checkout is touched: the script runs from
# a scratch tree holding only itself, the test file it is pointed at (empty),
# and an app/node_modules holding only an empty `.bin/vitest`, so the table
# needs no installed frontend. A
# fake `bunx` on PATH writes FAKE_REPORT to the path the script names in
# `--outputFile.json=`, prints FAKE_OUT, exits FAKE_EXIT, and records its
# arguments ONE PER LINE (that path shown as REPORT), so each row pins the
# call the script makes, `-t`'s filter as one argument included. The script
# reads the report with the real `bun`.
# One line per row, PASS/FAIL; exit 1 if any row failed. Registered as
# panoptest's `discriminate-vitest-table` suite.
set -uo pipefail
cd "$(dirname "$0")/.."

# This table's own suite is generic, so a missing bun must not exit: every
# row would FAIL and read VIOLATED, a verdict on a script it never ran. It
# SIGKILLs, which panoptest records as `instrument_error (tool_error)`.
if ! command -v bun >/dev/null; then
  echo "INSTRUMENT: bun not on PATH (the script reads its report with it)"
  kill -KILL $$
  exit 3
fi

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/tree/scripts" "$T/tree/app/tests" "$T/tree/app/node_modules/.bin"
cp scripts/discriminate-vitest.sh "$T/tree/scripts/"
: >"$T/tree/app/tests/relayModel.test.ts"
: >"$T/tree/app/node_modules/.bin/vitest"
cd "$T/tree"
cat >"$T/bin/bunx" <<'EOF'
#!/usr/bin/env bash
report=""
args=()
for a in "$@"; do
  case "$a" in
    --outputFile.json=*) report="${a#--outputFile.json=}"; args+=("--outputFile.json=REPORT"); printf '%s\n' "$report" >"$FAKE_REPORT_PATH" ;;
    *) args+=("$a") ;;
  esac
done
printf '%s\n' "${args[@]}" >"$FAKE_ARGS"
if [ -n "$FAKE_REPORT" ] && [ -n "$report" ]; then printf '%s\n' "$FAKE_REPORT" >"$report"; fi
printf '%s\n' "$FAKE_OUT"
exit "$FAKE_EXIT"
EOF
chmod +x "$T/bin/bunx"
export PATH="$T/bin:$PATH" FAKE_ARGS="$T/args" FAKE_REPORT_PATH="$T/report-path"
COUNTS="$T/counts.json"

FILE=app/tests/relayModel.test.ts
CALL=$'--no-install\nvitest\nrun\ntests/relayModel.test.ts\n-t\nsome filter\n--reporter=default\n--reporter=json\n--outputFile.json=REPORT'
# One assertion result, as vitest's JSON reporter writes it.
a() { printf '{"status":"%s","fullName":"%s"}' "$1" "$2"; }
report() { printf '{"testResults":[{"status":"%s","message":"%s","assertionResults":[%s]}]}' "$1" "${3-}" "$2"; }

fails=0 rows=0
# row <name> <fake report> <fake exit> <want exit> <want last script line>
#     <want counts file, empty when none may exist>
#     [<want bunx args, empty when bunx must not run> [<script args>...]]
# ROW_UNSET=1 runs the script without PANOPTEST_COUNTS_FILE.
row() {
  local name="$1" fake_report="$2" fake_exit="$3" want_exit="$4" want_last="$5"
  local want_counts="$6" want_args="${7-$CALL}" out rc last args got_counts
  shift 7 2>/dev/null || shift $#
  [ $# -gt 0 ] || set -- "$FILE" "some filter"
  rows=$((rows + 1))
  : >"$FAKE_ARGS"
  : >"$FAKE_REPORT_PATH"
  rm -f "$COUNTS"
  if [ -n "${ROW_UNSET:-}" ]; then
    out="$(unset PANOPTEST_COUNTS_FILE; FAKE_REPORT="$fake_report" FAKE_OUT="fake vitest output" FAKE_EXIT="$fake_exit" scripts/discriminate-vitest.sh "$@")"
  else
    out="$(PANOPTEST_COUNTS_FILE="$COUNTS" FAKE_REPORT="$fake_report" FAKE_OUT="fake vitest output" FAKE_EXIT="$fake_exit" scripts/discriminate-vitest.sh "$@")"
  fi
  rc=$?
  last="$(printf '%s\n' "$out" | tail -1)"
  args="$(cat "$FAKE_ARGS")"
  if [ -e "$COUNTS" ]; then got_counts="$(cat "$COUNTS")"; else got_counts=""; fi
  if [ "$rc" = "$want_exit" ] && [ "$last" = "$want_last" ] \
    && [ "$args" = "$want_args" ] && [ "$got_counts" = "$want_counts" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name: exit $rc (want $want_exit), last line '$last' (want '$want_last'), bunx args '$args', counts '$got_counts' (want '$want_counts')"
    fails=$((fails + 1))
  fi
}

# The last row's report temp dir is gone (its exit trap ran).
temp_dir_removed() {
  local dir
  rows=$((rows + 1))
  dir="$(dirname "$(cat "$FAKE_REPORT_PATH")")"
  if [ -n "$dir" ] && [ "$dir" != "." ] && [ ! -e "$dir" ]; then
    echo "PASS $1"
  else
    echo "FAIL $1: '$dir' still exists"
    fails=$((fails + 1))
  fi
}

row "an empty file: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: file is empty; a vitest proof names its test file" "" "" "" "some filter"
row "a file starting with '-': exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: file '--run' starts with '-'; vitest reads it as an option" "" "" --run "some filter"
row "a file holding whitespace: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: file 'app/tests/a b.ts' holds whitespace; vitest would read several files" "" "" "app/tests/a b.ts" "some filter"
row "a file outside app/tests/: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: file 'app/src/lib/relayModel.ts' is not under app/tests/" "" "" app/src/lib/relayModel.ts "some filter"
row "a file holding '..': exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: file 'app/tests/../src/x.test.ts' holds '..'" "" "" app/tests/../src/x.test.ts "some filter"
row "a file that does not exist: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: no test file app/tests/nope.test.ts under $PWD" "" "" app/tests/nope.test.ts "some filter"
row "an empty filter: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: filter is empty; it would select every test in the file" "" "" "$FILE" ""
row "a filter starting with '-': exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: filter '--watch' starts with '-'; vitest reads it as an option" "" "" "$FILE" --watch
row "a third argument: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: two arguments only (file, filter); got a third: 'extra'" "" "" "$FILE" "some filter" extra
row "no JSON report (a collection error): exit 3, no counts" '' 1 \
  3 "INSTRUMENT: vitest wrote no JSON report (a collection or transform error?)" ""
row "a report that does not parse: exit 3, no counts" 'not json' 1 \
  3 "INSTRUMENT: the JSON report does not parse: $(bun -e 'try { JSON.parse("not json\n") } catch (e) { console.log(String(e.message).split("\n")[0]) }')" ""
row "the file failed before any test ran: exit 3, no counts" "$(report failed '' 'Cannot find module x')" 1 \
  3 "INSTRUMENT: the test file failed before any test ran: Cannot find module x" ""
temp_dir_removed "the report's temp dir is removed after an instrument fault"
row "a todo test in the report: exit 3, no counts" "$(report passed "$(a passed x),$(a todo y)")" 0 \
  3 "INSTRUMENT: 1 todo or pending test(s) in the report: they never ran or never finished" ""
row "a pending test in the report (never finished): exit 3, no counts" "$(report passed "$(a passed x),$(a pending y)")" 0 \
  3 "INSTRUMENT: 1 todo or pending test(s) in the report: they never ran or never finished" ""
row "zero tests selected: exit 3 with counts {0,0} (zero_selected)" "$(report passed "$(a skipped x),$(a skipped y)")" 1 \
  3 "INSTRUMENT: the filter selected zero tests" '{"run": 0, "failed": 0}'
row "vitest failed but the counts show no failure: exit 3, no counts" "$(report passed "$(a passed x)")" 1 \
  3 "INSTRUMENT: vitest exited 1 although no counted test failed" ""
row "vitest succeeded but the counts show a failure: exit 3, no counts" "$(report failed "$(a passed x),$(a failed y)")" 0 \
  3 "INSTRUMENT: vitest exited 0 although 1 test(s) failed" ""
row "the control: selected 2, failed 0 exits 0 with its counts (VIOLATED)" "$(report passed "$(a passed x),$(a passed y),$(a skipped z)")" 0 \
  0 "discriminate-vitest: selected 2, failed 0" '{"run": 2, "failed": 0}'
temp_dir_removed "the report's temp dir is removed after a verdict"
row "a caught splice: selected 2, failed 1 exits 1 with its counts (MET)" "$(report failed "$(a passed x),$(a failed 'g > y')")" 1 \
  1 "discriminate-vitest: selected 2, failed 1" '{"run": 2, "failed": 1}'
ROW_UNSET=1 row "a caught splice without PANOPTEST_COUNTS_FILE: exits 1, writes no file" "$(report failed "$(a passed x),$(a failed 'g > y')")" 1 \
  1 "discriminate-vitest: selected 2, failed 1" ""

# The refusals that need a different scratch tree.
printf 'describe("x", () => {\n  beforeEach(() => {});\n});\n' >"$T/tree/app/tests/relayModel.test.ts"
row "a test file declaring a lifecycle hook: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: app/tests/relayModel.test.ts declares a lifecycle hook: a failing hook marks every test failed, so a MET would not show the pinned assertion ran" "" ""
: >"$T/tree/app/tests/relayModel.test.ts"
rm "$T/tree/app/node_modules/.bin/vitest"
row "a partial install (no .bin/vitest): exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: app/node_modules/.bin/vitest is absent: the install is partial; run 'cd app && bun install'" "" ""
rm -r "$T/tree/app/node_modules"
row "a missing app/node_modules: exit 3, no counts, before vitest runs" '' 0 \
  3 "INSTRUMENT: app/node_modules is absent: run 'cd app && bun install' once" "" ""
mkdir -p "$T/tree/app/node_modules/.bin" && : >"$T/tree/app/node_modules/.bin/vitest"

if [ "$fails" -gt 0 ]; then
  echo "discriminate-vitest-table: $fails row(s) failed"
  exit 1
fi
echo "discriminate-vitest-table: $rows rows passed"
