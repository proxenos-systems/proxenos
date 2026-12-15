#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-shim.sh's OWN logic: for each libtest
# outcome, the exit code, the last line and the counts file the script writes
# into PANOPTEST_COUNTS_FILE, which is what panoptest's `declared` parser
# judges (`expect = "fail"`). An instrument fault (no `test result:` line,
# the shim build broke; counts that do not parse; a selected test libtest
# ignored; a cargo exit status that disagrees with the counts; a filter that
# is empty, holds whitespace or starts with `-`, or a second argument,
# refused before cargo runs, so the fake records no call) exits 3 with NO
# counts file, which panoptest reads as `instrument_error
# (unparseable_output)`. Zero tests selected writes `{"run": 0, "failed": 0}`
# and exits 3 (`zero_selected`). A caught splice writes its counts and exits
# 1 (MET under `expect = "fail"`), a control writes them and exits 0
# (VIOLATED), each with its summary line, and the counts sum over every
# `test result:` line (the shim's unit tests and its doctests each print
# one). Without PANOPTEST_COUNTS_FILE the script writes no file. Unix only,
# like the script it pins.
#
# No toolchain is touched: a fake `cargo` on PATH prints FAKE_OUT and exits
# FAKE_EXIT, and records its arguments so each row checks the call the script
# makes. One line per row, PASS/FAIL; exit 1 if any row failed. Registered as
# panoptest's `discriminate-shim-table` suite.
set -uo pipefail
cd "$(dirname "$0")/.."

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
COUNTS="$T/counts.json"

fails=0 rows=0
# row <name> <fake output> <fake exit> <want exit> <want last script line>
#     <want counts file, empty when none may exist>
#     [<want cargo args, empty when cargo must not run> [<script args>...]]
# (a row refused before cargo runs passes an empty fake output: never read)
# ROW_UNSET=1 runs the script without PANOPTEST_COUNTS_FILE.
row() {
  local name="$1" fake_out="$2" fake_exit="$3" want_exit="$4" want_last="$5"
  local want_counts="$6" want_args="${7-test --locked -- some_filter}"
  local out rc last args got_counts
  shift 7 2>/dev/null || shift $#
  [ $# -gt 0 ] || set -- some_filter
  rows=$((rows + 1))
  : >"$FAKE_ARGS"
  rm -f "$COUNTS"
  if [ -n "${ROW_UNSET:-}" ]; then
    out="$(unset PANOPTEST_COUNTS_FILE; FAKE_OUT="$fake_out" FAKE_EXIT="$fake_exit" scripts/discriminate-shim.sh "$@")"
  else
    out="$(PANOPTEST_COUNTS_FILE="$COUNTS" FAKE_OUT="$fake_out" FAKE_EXIT="$fake_exit" scripts/discriminate-shim.sh "$@")"
  fi
  rc=$?
  last="$(printf '%s\n' "$out" | tail -1)"
  args="$(cat "$FAKE_ARGS")"
  if [ -e "$COUNTS" ]; then got_counts="$(cat "$COUNTS")"; else got_counts=""; fi
  if [ "$rc" = "$want_exit" ] && [ "$last" = "$want_last" ] \
    && [ "$args" = "$want_args" ] && [ "$got_counts" = "$want_counts" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name: exit $rc (want $want_exit), last line '$last' (want '$want_last'), cargo args '$args', counts '$got_counts' (want '$want_counts')"
    fails=$((fails + 1))
  fi
}

row "an empty filter: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: filter is empty; a shim proof names its target" "" "" ""
row "a filter holding whitespace: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: filter 'a b' holds whitespace; libtest would read several filters" "" "" "a b"
row "a filter libtest takes for an option: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: filter '--include-ignored' starts with '-'; libtest reads it as an option, not a filter" "" "" "--include-ignored"
row "a second argument: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: one argument only (a filter); got a second: 'extra'" "" "" some_filter extra
row "cargo failed but the counts show no failure: exit 3, no counts" \
  $'running 1 test\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s' 101 \
  3 "INSTRUMENT: cargo exited 101 although no counted test failed (a pass that did not report?)" ""
row "cargo succeeded but the counts show a failure: exit 3, no counts" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.40s' 0 \
  3 "INSTRUMENT: cargo exited 0 although 1 test(s) failed" ""
row "a selected #[ignore] test: exit 3, no counts (owed t9/44)" \
  $'running 2 tests\n\ntest result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 7 filtered out; finished in 0.01s\n\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s' 0 \
  3 "INSTRUMENT: filter 'some_filter' selected 1 ignored test(s): a test that never ran proves nothing" ""
row "zero tests selected: exit 3 with counts {0,0} (zero_selected)" \
  $'running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.00s\n\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s' 0 \
  3 "INSTRUMENT: filter 'some_filter' selected zero tests" '{"run": 0, "failed": 0}'
row "no test result line (the build broke): exit 3, no counts" \
  $'error[E0425]: cannot find value `x` in this scope\nerror: could not compile `proxenos-mesh-cert-ffi` (lib test) due to 1 previous error' 101 \
  3 "INSTRUMENT: no libtest result line (the shim build failed?)" ""
row "a result line whose counts do not parse: exit 3, no counts" \
  $'running 2 tests\n\ntest result: ok. two passed; none failed' 0 \
  3 "INSTRUMENT: could not read the counts from: test result: ok. two passed; none failed" ""
row "the control: selected 2, failed 0 exits 0 with its counts (VIOLATED)" \
  $'running 2 tests\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.01s\n\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s' 0 \
  0 "discriminate-shim: selected 2, failed 0" '{"run": 2, "failed": 0}'
row "a caught splice: unit tests fail, doctests pass, the sum exits 1 (MET)" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.40s\n\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s' 101 \
  1 "discriminate-shim: selected 2, failed 1" '{"run": 2, "failed": 1}'
ROW_UNSET=1 row "a caught splice without PANOPTEST_COUNTS_FILE: exits 1, writes no file" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.40s' 101 \
  1 "discriminate-shim: selected 2, failed 1" ""

if [ "$fails" -gt 0 ]; then
  echo "discriminate-shim-table: $fails row(s) failed"
  exit 1
fi
echo "discriminate-shim-table: $rows rows passed"
