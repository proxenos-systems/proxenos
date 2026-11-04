#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-doc.sh's OWN logic: how the process
# ends for each libtest outcome, which is all panoptest's generic parser sees.
# An instrument fault (zero doctests selected; no `test result:` line, the
# doctest build broke) must end by SIGKILL (status 137), which panoptest
# records as `instrument_error`; before the fix both rows exited 3 and read
# VIOLATED, the same verdict as a real control. A caught splice exits 0
# (MET), a control exits 1 (VIOLATED), each with its counts line.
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

fails=0
# row <name> <fake output> <fake exit> <want status> <want last line>
row() {
  local name="$1" want_status="$4" want_last="$5" out status last args
  : >"$FAKE_ARGS"
  out="$(FAKE_OUT="$2" FAKE_EXIT="$3" scripts/discriminate-doc.sh some-crate some_filter)"
  status=$?
  last="$(printf '%s\n' "$out" | tail -1)"
  args="$(cat "$FAKE_ARGS")"
  if [ "$status" = "$want_status" ] && [ "$last" = "$want_last" ] \
    && [ "$args" = "test --doc -p some-crate -- some_filter" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name: status $status (want $want_status), last line '$last' (want '$want_last'), cargo args '$args'"
    fails=$((fails + 1))
  fi
}

row "zero doctests selected: SIGKILL after the INSTRUMENT line" \
  $'running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s' 0 \
  137 "INSTRUMENT: filter 'some_filter' selected zero doctests"
row "no test result line (the build broke): SIGKILL after the INSTRUMENT line" \
  $'error[E0425]: cannot find value `x` in this scope\nerror: could not compile `some-crate` (lib) due to 1 previous error' 101 \
  137 "INSTRUMENT: no libtest result line (the doctest build failed?)"
row "the control: selected 2, failed 0 exits 1 (VIOLATED)" \
  $'running 2 tests\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.36s' 0 \
  1 "discriminate-doc: selected 2, failed 0"
row "a caught splice: selected 2, failed 1 exits 0 (MET)" \
  $'running 2 tests\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s' 101 \
  0 "discriminate-doc: selected 2, failed 1"

if [ "$fails" -gt 0 ]; then
  echo "discriminate-doc-table: $fails row(s) failed"
  exit 1
fi
echo "discriminate-doc-table: 4 rows passed"
