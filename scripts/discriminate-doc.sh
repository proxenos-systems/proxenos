#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# panoptest's `discriminate-doc` suite: the discriminate proof for a DOCTEST
# pin (a `compile_fail` guard), which nextest cannot run.
#
#   scripts/discriminate-doc.sh <package> <filter>
#
# runs `cargo test --doc -p <package> -- <filter>`, sums libtest's
# `test result:` lines, prints `discriminate-doc: selected N, failed M` and
# exits the way a test runner does: 0 when no selected doctest failed, 1
# when one did.
#
# <filter> is ONE non-empty, whitespace-free token, matched as a substring of
# the doctest name `<path> - <item> (line N)`; the ` - compile fail` that
# libtest prints after a name is display only, not part of it.
#
# The suite's parser is `declared`, with `expect = "fail"`. When panoptest
# sets PANOPTEST_COUNTS_FILE, the script writes `{"run": N, "failed": M}`
# there and panoptest judges it: MET (the splice was caught) when doctests
# ran and one failed, VIOLATED (the control) when none failed. Zero selected
# writes `{"run": 0, "failed": 0}` and exits 3, which panoptest reads as
# `instrument_error (zero_selected)`. Every other instrument fault (no
# `test result:` line because the doctest build broke, a result line whose
# counts do not parse, a selected doctest libtest ignored, or a cargo exit
# status that disagrees with the counts) prints its `INSTRUMENT:` line and
# exits 3 WITHOUT writing counts: panoptest reads the missing file as
# `instrument_error (unparseable_output)`, and the line in the run's
# stdout.log tells one fault from another. A selected doctest marked
# `ignore` never ran, so it must not count toward a control (owed t9/44, as
# discriminate-ios refuses a skip).
# Unix only (a shell script): run doctest proofs on the Mac or a Linux box.
#
# The table over this logic is scripts/discriminate-doc-table.sh.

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

# The doctest runner splits a filter on whitespace and selects a doctest that
# matches ANY word (`line 232` selects every doctest with `line` in its name),
# and an empty filter selects every doctest, as does one that libtest takes for
# an option (`--include-ignored`, `-q`): each way the counts can include
# doctests the splice never targeted, and the counts line looks normal. A
# doctest name begins with its path, so no real filter starts with `-`.
# The package is one cargo package name: empty, whitespace or a leading `-`
# would reach cargo as no package, several, or an option, and be blamed on a
# broken doctest build.
case "$1" in
  "") instrument "package is empty; a doctest proof names its crate" ;;
  *[[:space:]]*) instrument "package '$1' holds whitespace; a doctest proof names one crate" ;;
  -*) instrument "package '$1' starts with '-'; cargo reads it as an option" ;;
esac
case "$2" in
  "") instrument "filter is empty; a doctest proof names its target" ;;
  -*) instrument "filter '$2' starts with '-'; libtest reads it as an option, not a filter" ;;
  *[[:space:]]*) instrument "filter '$2' holds whitespace; the doctest runner splits it into words and selects any match" ;;
esac

out="$(cargo test --doc -p "$1" -- "$2" 2>&1)"
rc=$?
printf '%s\n' "$out"
lines="$(printf '%s\n' "$out" | grep -E '^test result:')"
if [ -z "$lines" ]; then instrument "no libtest result line (the doctest build failed?)"; fi
# Edition 2024 rustdoc runs merged doctests and standalone ones (compile_fail
# among them) as two libtest passes, each with its own result line: a crate
# holding both kinds prints two, so every line counts, not the last.
passed=0 failed=0 ignored=0
while IFS= read -r line; do
  p="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) passed.*/\1/p')"
  f="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) failed.*/\1/p')"
  i="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) ignored.*/\1/p')"
  case "$p:$f:$i" in
    :* | *::* | *:) instrument "could not read the counts from: $line" ;;
  esac
  passed=$((passed + p)) failed=$((failed + f)) ignored=$((ignored + i))
done <<EOF
$lines
EOF
if [ "$ignored" -gt 0 ]; then instrument "filter '$2' selected $ignored ignored doctest(s): a doctest that never ran proves nothing"; fi
if [ $((passed + failed)) -eq 0 ]; then
  counts 0 0
  instrument "filter '$2' selected zero doctests"
fi
# cargo exits nonzero exactly when a doctest failed (101) or the run broke; a
# disagreement with the counts means some pass did not report, so neither
# side is trusted.
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "cargo exited $rc although no counted doctest failed (a pass that did not report?)"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "cargo exited 0 although $failed doctest(s) failed"; fi
counts $((passed + failed)) "$failed"
echo "discriminate-doc: selected $((passed + failed)), failed $failed"
[ "$failed" -eq 0 ]
