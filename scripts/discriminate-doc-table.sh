#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-doc.sh's OWN logic: for each libtest
# outcome, the exit code, the last line and the counts file the script writes
# into PANOPTEST_COUNTS_FILE, which is what panoptest's `declared` parser
# judges (`expect = "fail"`). An instrument fault (no `test result:` line, the
# doctest build broke; counts that do not parse; a selected doctest libtest
# ignored; a cargo exit status that disagrees with the counts; a package or
# filter that is empty, holds whitespace or starts with `-`, refused before
# cargo runs, so the fake records no call) exits 3 with NO counts file,
# which panoptest reads as `instrument_error (unparseable_output)`. Zero
# doctests selected writes `{"run": 0, "failed": 0}` and exits 3
# (`zero_selected`). A caught splice writes its counts and exits 1 (MET under
# `expect = "fail"`), a control writes them and exits 0 (VIOLATED), each with
# its summary line, and the counts sum over every `test result:` line
# (edition 2024 prints one per libtest pass). Without PANOPTEST_COUNTS_FILE
# the script writes no file. Unix only, like the script it pins.
#
# No toolchain is touched: a fake `cargo` on PATH prints FAKE_OUT and exits
# FAKE_EXIT, and records its arguments so each row checks the call the script
# makes. One line per row, PASS/FAIL; exit 1 if any row failed. Registered as
# panoptest's `discriminate-doc-table` suite.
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
# (a row refused before cargo runs passes an empty fake output: never read)
#     [<filter> <want cargo args, empty when cargo must not run> [<package>]
#      [<counts file path, "unset" to run without PANOPTEST_COUNTS_FILE>]]
row() {
  local name="$1" want_exit="$4" want_last="$5" want_counts="$6"
  local filter="${7-some_filter}" want_args="${8-test --doc -p some-crate -- some_filter}"
  local package="${9-some-crate}" mode="${10-set}" out rc last args got_counts
  rows=$((rows + 1))
  : >"$FAKE_ARGS"
  rm -f "$COUNTS"
  if [ "$mode" = unset ]; then
    out="$(unset PANOPTEST_COUNTS_FILE; FAKE_OUT="$2" FAKE_EXIT="$3" scripts/discriminate-doc.sh "$package" "$filter")"
  else
    out="$(PANOPTEST_COUNTS_FILE="$COUNTS" FAKE_OUT="$2" FAKE_EXIT="$3" scripts/discriminate-doc.sh "$package" "$filter")"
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

row "an empty package: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: package is empty; a doctest proof names its crate" "" some_filter "" ""
row "a package holding whitespace: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: package 'a b' holds whitespace; a doctest proof names one crate" "" some_filter "" "a b"
row "a package starting with '-': exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: package '-q' starts with '-'; cargo reads it as an option" "" some_filter "" "-q"
row "an empty filter: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: filter is empty; a doctest proof names its target" "" "" ""
row "a filter holding whitespace: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: filter 'line 232' holds whitespace; the doctest runner splits it into words and selects any match" "" "line 232" ""
row "a filter libtest takes for an option: exit 3, no counts, before cargo runs" \
  '' 0 \
  3 "INSTRUMENT: filter '--include-ignored' starts with '-'; libtest reads it as an option, not a filter" "" "--include-ignored" ""
row "cargo failed but the counts show no failure: exit 3, no counts" \
  $'running 1 test\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s' 101 \
  3 "INSTRUMENT: cargo exited 101 although no counted doctest failed (a pass that did not report?)" ""
row "cargo succeeded but the counts show a failure: exit 3, no counts" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s' 0 \
  3 "INSTRUMENT: cargo exited 0 although 1 doctest(s) failed" ""
row "a selected doctest libtest ignored: exit 3, no counts (owed t9/44)" \
  $'running 2 tests\n\ntest result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s' 0 \
  3 "INSTRUMENT: filter 'some_filter' selected 1 ignored doctest(s): a doctest that never ran proves nothing" ""
row "an ignored doctest in the second libtest pass: exit 3, no counts" \
  $'running 1 test\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\nrunning 1 test\n\ntest result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.06s' 101 \
  3 "INSTRUMENT: filter 'some_filter' selected 1 ignored doctest(s): a doctest that never ran proves nothing" ""
row "zero doctests selected: exit 3 with counts {0,0} (zero_selected)" \
  $'running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s' 0 \
  3 "INSTRUMENT: filter 'some_filter' selected zero doctests" '{"run": 0, "failed": 0}'
row "no test result line (the build broke): exit 3, no counts" \
  $'error[E0425]: cannot find value `x` in this scope\nerror: could not compile `some-crate` (lib) due to 1 previous error' 101 \
  3 "INSTRUMENT: no libtest result line (the doctest build failed?)" ""
row "a result line whose counts do not parse: exit 3, no counts" \
  $'running 2 tests\n\ntest result: ok. two passed; none failed' 0 \
  3 "INSTRUMENT: could not read the counts from: test result: ok. two passed; none failed" ""
row "a result line with no ignored count: exit 3, no counts" \
  $'running 2 tests\n\ntest result: ok. 2 passed; 0 failed; finished in 0.36s' 0 \
  3 "INSTRUMENT: could not read the counts from: test result: ok. 2 passed; 0 failed; finished in 0.36s" ""
row "the control: selected 2, failed 0 exits 0 with its counts (VIOLATED)" \
  $'running 2 tests\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.36s' 0 \
  0 "discriminate-doc: selected 2, failed 0" '{"run": 2, "failed": 0}'
row "two libtest passes (merged fails, compile_fail passes): the sum, exits 1 (MET)" \
  $'running 1 test\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\nrunning 1 test\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s' 101 \
  1 "discriminate-doc: selected 2, failed 1" '{"run": 2, "failed": 1}'
row "a caught splice: selected 2, failed 1 exits 1 with its counts (MET)" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s' 101 \
  1 "discriminate-doc: selected 2, failed 1" '{"run": 2, "failed": 1}'
row "a caught splice without PANOPTEST_COUNTS_FILE: exits 1, writes no file" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s' 101 \
  1 "discriminate-doc: selected 2, failed 1" "" some_filter "test --doc -p some-crate -- some_filter" some-crate unset

if [ "$fails" -gt 0 ]; then
  echo "discriminate-doc-table: $fails row(s) failed"
  exit 1
fi
echo "discriminate-doc-table: $rows rows passed"
