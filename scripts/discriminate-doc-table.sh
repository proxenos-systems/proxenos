#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-doc.sh's OWN logic: how the process
# ends for each libtest outcome, which is all panoptest's generic parser sees.
# An instrument fault (zero doctests selected; no `test result:` line, the
# doctest build broke; counts that do not parse) must end by SIGKILL, which
# panoptest records as `instrument_error`; before the fix the instrument rows
# exited 3 and read VIOLATED, the same verdict as a real control. A caught
# splice exits 0 (MET), a control exits 1 (VIOLATED), each with its counts
# line, and the counts sum over every `test result:` line (edition 2024 prints
# one per libtest pass). A package or filter that is empty, holds whitespace
# or starts with `-` ends the same way before cargo runs
# (the fake records no call), and so does a cargo exit status that disagrees
# with the counts. Unix only, like the script it pins.
#
# A shell's `$?` reads 137 both for a SIGKILL death and for a plain `exit 137`,
# and panoptest reads the second as VIOLATED; so each row runs the script
# under python3's subprocess, which reports a signal death as a negative
# returncode, and asserts "killed by signal 9" or "exited N".
#
# No toolchain is touched: a fake `cargo` on PATH prints FAKE_OUT and exits
# FAKE_EXIT, and records its arguments so each row checks the call the script
# makes. One line per row, PASS/FAIL; exit 1 if any row failed. Registered as
# panoptest's `discriminate-doc-table` suite.
set -uo pipefail
cd "$(dirname "$0")/.."

# Without python3 every row would FAIL and the suite would read VIOLATED, a
# verdict on a script it never ran: end the way an instrument fault must.
# Checked before the tempdir, since a SIGKILL skips the EXIT trap.
if ! command -v python3 >/dev/null; then
  echo "INSTRUMENT: python3 not on PATH (each row reads the wait status through it)"
  kill -KILL $$
  exit 3 # reached only if the self-kill failed: an exit code, never MET
fi

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
cat >"$T/bin/cargo" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >"$FAKE_ARGS"
printf '%s\n' "$FAKE_OUT"
exit "$FAKE_EXIT"
EOF
chmod +x "$T/bin/cargo"
export PATH="$T/bin:$PATH" FAKE_ARGS="$T/args"

fails=0 rows=0
# The script's output, then one line: how it ended. $1 is the filter, $2 the
# package.
run_script() {
  python3 -I -c '
import subprocess, sys
r = subprocess.run(sys.argv[1:])
print(f"killed by signal {-r.returncode}" if r.returncode < 0 else f"exited {r.returncode}")
' scripts/discriminate-doc.sh "$2" "$1"
}

# row <name> <fake output> <fake exit> <want ending> <want last script line>
# (a row refused before cargo runs passes an empty fake output: never read)
#     [<filter> <want cargo args, empty when cargo must not run> [<package>]]
row() {
  local name="$1" want_status="$4" want_last="$5" out status last args
  local filter="${6-some_filter}" want_args="${7-test --doc -p some-crate -- some_filter}"
  local package="${8-some-crate}"
  rows=$((rows + 1))
  : >"$FAKE_ARGS"
  out="$(FAKE_OUT="$2" FAKE_EXIT="$3" run_script "$filter" "$package")"
  status="$(printf '%s\n' "$out" | tail -1)"
  last="$(printf '%s\n' "$out" | tail -2 | head -1)"
  args="$(cat "$FAKE_ARGS")"
  if [ "$status" = "$want_status" ] && [ "$last" = "$want_last" ] \
    && [ "$args" = "$want_args" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name: status $status (want $want_status), last line '$last' (want '$want_last'), cargo args '$args'"
    fails=$((fails + 1))
  fi
}

row "an empty package: SIGKILL before cargo runs" \
  '' 0 \
  "killed by signal 9" "INSTRUMENT: package is empty; a doctest proof names its crate" some_filter "" ""
row "a package holding whitespace: SIGKILL before cargo runs" \
  '' 0 \
  "killed by signal 9" "INSTRUMENT: package 'a b' holds whitespace; a doctest proof names one crate" some_filter "" "a b"
row "a package starting with '-': SIGKILL before cargo runs" \
  '' 0 \
  "killed by signal 9" "INSTRUMENT: package '-q' starts with '-'; cargo reads it as an option" some_filter "" "-q"
row "an empty filter: SIGKILL before cargo runs" \
  '' 0 \
  "killed by signal 9" "INSTRUMENT: filter is empty; a doctest proof names its target" "" ""
row "a filter holding whitespace: SIGKILL before cargo runs" \
  '' 0 \
  "killed by signal 9" "INSTRUMENT: filter 'line 232' holds whitespace; the doctest runner splits it into words and selects any match" "line 232" ""
row "a filter libtest takes for an option: SIGKILL before cargo runs" \
  '' 0 \
  "killed by signal 9" "INSTRUMENT: filter '--include-ignored' starts with '-'; libtest reads it as an option, not a filter" "--include-ignored" ""
row "cargo failed but the counts show no failure: SIGKILL" \
  $'running 1 test\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s' 101 \
  "killed by signal 9" "INSTRUMENT: cargo exited 101 although no counted doctest failed (a pass that did not report?)"
row "cargo succeeded but the counts show a failure: SIGKILL" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s' 0 \
  "killed by signal 9" "INSTRUMENT: cargo exited 0 although 1 doctest(s) failed"
row "zero doctests selected: SIGKILL after the INSTRUMENT line" \
  $'running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s' 0 \
  "killed by signal 9" "INSTRUMENT: filter 'some_filter' selected zero doctests"
row "no test result line (the build broke): SIGKILL after the INSTRUMENT line" \
  $'error[E0425]: cannot find value `x` in this scope\nerror: could not compile `some-crate` (lib) due to 1 previous error' 101 \
  "killed by signal 9" "INSTRUMENT: no libtest result line (the doctest build failed?)"
row "a result line whose counts do not parse: SIGKILL after the INSTRUMENT line" \
  $'running 2 tests\n\ntest result: ok. two passed; none failed' 0 \
  "killed by signal 9" "INSTRUMENT: could not read the counts from: test result: ok. two passed; none failed"
row "the control: selected 2, failed 0 exits 1 (VIOLATED)" \
  $'running 2 tests\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.36s' 0 \
  "exited 1" "discriminate-doc: selected 2, failed 0"
row "two libtest passes (merged fails, compile_fail passes): the sum, exits 0 (MET)" \
  $'running 1 test\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\nrunning 1 test\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s' 101 \
  "exited 0" "discriminate-doc: selected 2, failed 1"
row "a caught splice: selected 2, failed 1 exits 0 (MET)" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s' 101 \
  "exited 0" "discriminate-doc: selected 2, failed 1"

if [ "$fails" -gt 0 ]; then
  echo "discriminate-doc-table: $fails row(s) failed"
  exit 1
fi
echo "discriminate-doc-table: $rows rows passed"
