#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-vitest.sh's OWN logic: how the process
# ends for each vitest outcome, which is all panoptest's generic parser sees.
# An instrument fault (zero tests selected; no JSON report, or one that does
# not parse; a test file that failed before any test ran; a `todo` test among
# the selected; a vitest exit status that disagrees with the counts) must end
# by SIGKILL, which panoptest records as `instrument_error`, never by an exit
# code, which would read VIOLATED like a real control. A caught splice exits
# 0 (MET) and a control exits 1 (VIOLATED), each with its counts line. A file
# or filter the script refuses (empty, a leading `-`, whitespace in the file,
# a file outside app/tests/ or holding `..`, a file that does not exist, a
# third argument, a missing app/node_modules or `.bin/vitest`, a test file
# that declares a lifecycle hook) ends the same way before vitest runs (the
# fake records no call). The report's temp dir is gone after a run that
# reached a verdict. Unix only, like the script it pins.
#
# A shell's `$?` reads 137 both for a SIGKILL death and for a plain `exit 137`,
# and panoptest reads the second as VIOLATED; so each row runs the script
# under python3's subprocess, which reports a signal death as a negative
# returncode, and asserts "killed by signal 9" or "exited N".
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

# Without python3 every row would FAIL and the suite would read VIOLATED, a
# verdict on a script it never ran: end the way an instrument fault must.
if ! command -v python3 >/dev/null; then
  echo "INSTRUMENT: python3 not on PATH (each row reads the wait status through it)"
  kill -KILL $$
  exit 3 # reached only if the self-kill failed: an exit code, never MET
fi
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

FILE=app/tests/relayModel.test.ts
CALL=$'--no-install\nvitest\nrun\ntests/relayModel.test.ts\n-t\nsome filter\n--reporter=default\n--reporter=json\n--outputFile.json=REPORT'
# One assertion result, as vitest's JSON reporter writes it.
a() { printf '{"status":"%s","fullName":"%s"}' "$1" "$2"; }
report() { printf '{"testResults":[{"status":"%s","message":"%s","assertionResults":[%s]}]}' "$1" "${3-}" "$2"; }

fails=0 rows=0
run_script() {
  python3 -I -c '
import subprocess, sys
r = subprocess.run(sys.argv[1:])
print(f"killed by signal {-r.returncode}" if r.returncode < 0 else f"exited {r.returncode}")
' scripts/discriminate-vitest.sh "$@"
}

# row <name> <fake report> <fake exit> <want ending> <want last script line>
#     [<want bunx args, empty when bunx must not run> [<script args>...]]
row() {
  local name="$1" fake_report="$2" fake_exit="$3" want_status="$4" want_last="$5"
  local want_args="${6-$CALL}" out status last args
  shift 6 2>/dev/null || shift $#
  [ $# -gt 0 ] || set -- "$FILE" "some filter"
  rows=$((rows + 1))
  : >"$FAKE_ARGS"
  out="$(FAKE_REPORT="$fake_report" FAKE_OUT="fake vitest output" FAKE_EXIT="$fake_exit" run_script "$@")"
  status="$(printf '%s\n' "$out" | tail -1)"
  last="$(printf '%s\n' "$out" | tail -2 | head -1)"
  args="$(cat "$FAKE_ARGS")"
  if [ "$status" = "$want_status" ] && [ "$last" = "$want_last" ] \
    && [ "$args" = "$want_args" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name: status $status (want $want_status), last line '$last' (want '$want_last'), bunx args '$args'"
    fails=$((fails + 1))
  fi
}

row "an empty file: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: file is empty; a vitest proof names its test file" "" "" "some filter"
row "a file starting with '-': SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: file '--run' starts with '-'; vitest reads it as an option" "" --run "some filter"
row "a file holding whitespace: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: file 'app/tests/a b.ts' holds whitespace; vitest would read several files" "" "app/tests/a b.ts" "some filter"
row "a file outside app/tests/: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: file 'app/src/lib/relayModel.ts' is not under app/tests/" "" app/src/lib/relayModel.ts "some filter"
row "a file holding '..': SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: file 'app/tests/../src/x.test.ts' holds '..'" "" app/tests/../src/x.test.ts "some filter"
row "a file that does not exist: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: no test file app/tests/nope.test.ts under $PWD" "" app/tests/nope.test.ts "some filter"
row "an empty filter: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: filter is empty; it would select every test in the file" "" "$FILE" ""
row "a filter starting with '-': SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: filter '--watch' starts with '-'; vitest reads it as an option" "" "$FILE" --watch
row "a third argument: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: two arguments only (file, filter); got a third: 'extra'" "" "$FILE" "some filter" extra
row "no JSON report (a collection error): SIGKILL after the INSTRUMENT line" '' 1 \
  "killed by signal 9" "INSTRUMENT: vitest wrote no JSON report (a collection or transform error?)"
row "a report that does not parse: SIGKILL" 'not json' 1 \
  "killed by signal 9" "INSTRUMENT: the JSON report does not parse: $(bun -e 'try { JSON.parse("not json\n") } catch (e) { console.log(String(e.message).split("\n")[0]) }')"
row "the file failed before any test ran: SIGKILL" "$(report failed '' 'Cannot find module x')" 1 \
  "killed by signal 9" "INSTRUMENT: the test file failed before any test ran: Cannot find module x"
row "a todo test in the report: SIGKILL" "$(report passed "$(a passed x),$(a todo y)")" 0 \
  "killed by signal 9" "INSTRUMENT: 1 todo or pending test(s) in the report: they never ran or never finished"
row "a pending test in the report (never finished): SIGKILL" "$(report passed "$(a passed x),$(a pending y)")" 0 \
  "killed by signal 9" "INSTRUMENT: 1 todo or pending test(s) in the report: they never ran or never finished"
row "zero tests selected: SIGKILL" "$(report passed "$(a skipped x),$(a skipped y)")" 1 \
  "killed by signal 9" "INSTRUMENT: the filter selected zero tests"
row "vitest failed but the counts show no failure: SIGKILL" "$(report passed "$(a passed x)")" 1 \
  "killed by signal 9" "INSTRUMENT: vitest exited 1 although no counted test failed"
row "vitest succeeded but the counts show a failure: SIGKILL" "$(report failed "$(a passed x),$(a failed y)")" 0 \
  "killed by signal 9" "INSTRUMENT: vitest exited 0 although 1 test(s) failed"
row "the control: selected 2, failed 0 exits 1 (VIOLATED)" "$(report passed "$(a passed x),$(a passed y),$(a skipped z)")" 0 \
  "exited 1" "discriminate-vitest: selected 2, failed 0"
# The control reached a verdict, so its exit trap ran: the report's temp dir
# is gone.
rows=$((rows + 1))
dir="$(dirname "$(cat "$FAKE_REPORT_PATH")")"
if [ -n "$dir" ] && [ "$dir" != "." ] && [ ! -e "$dir" ]; then
  echo "PASS the report's temp dir is removed after a verdict"
else
  echo "FAIL the report's temp dir is removed after a verdict: '$dir' still exists"
  fails=$((fails + 1))
fi
row "a caught splice: selected 2, failed 1 exits 0 (MET)" "$(report failed "$(a passed x),$(a failed 'g > y')")" 1 \
  "exited 0" "discriminate-vitest: selected 2, failed 1"

# The refusals that need a different scratch tree.
printf 'describe("x", () => {\n  beforeEach(() => {});\n});\n' >"$T/tree/app/tests/relayModel.test.ts"
row "a test file declaring a lifecycle hook: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: app/tests/relayModel.test.ts declares a lifecycle hook: a failing hook marks every test failed, so a MET would not show the pinned assertion ran" ""
: >"$T/tree/app/tests/relayModel.test.ts"
rm "$T/tree/app/node_modules/.bin/vitest"
row "a partial install (no .bin/vitest): SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: app/node_modules/.bin/vitest is absent: the install is partial; run 'cd app && bun install'" ""
rm -r "$T/tree/app/node_modules"
row "a missing app/node_modules: SIGKILL before vitest runs" '' 0 \
  "killed by signal 9" "INSTRUMENT: app/node_modules is absent: run 'cd app && bun install' once" ""
mkdir -p "$T/tree/app/node_modules/.bin" && : >"$T/tree/app/node_modules/.bin/vitest"

if [ "$fails" -gt 0 ]; then
  echo "discriminate-vitest-table: $fails row(s) failed"
  exit 1
fi
echo "discriminate-vitest-table: $rows rows passed"
