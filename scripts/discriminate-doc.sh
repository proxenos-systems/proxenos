#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# panoptest's `discriminate-doc` suite: the discriminate proof for a DOCTEST
# pin (a `compile_fail` guard), which nextest cannot run.
#
#   scripts/discriminate-doc.sh <package> <filter>
#
# runs `cargo test --doc -p <package> -- <filter>` and judges the sum over
# libtest's `test result:` lines. Exit 0 (MET) only when at least one doctest
# was selected and at least one FAILED; `selected N, failed 0` exits 1
# (VIOLATED).
#
# <filter> is ONE non-empty, whitespace-free token, matched as a substring of
# the doctest name `<path> - <item> (line N)`; the ` - compile fail` that
# libtest prints after a name is display only, not part of it.
#
# The suite's parser is generic: panoptest sees only how this process ended.
# An exit code, any exit code, reads MET or VIOLATED, so an instrument fault
# (zero doctests selected, no `test result:` line because the doctest build
# broke, or a result line whose counts do not parse) must not exit at all: it
# prints its `INSTRUMENT:` line and then SIGKILLs itself, and panoptest
# records a signal death as `instrument_error` (reason `tool_error`). KILL
# because no inherited disposition can catch or ignore it. The line is
# written before the kill, so it is in the run's stdout.log; it is what tells
# a zero-selected filter from a broken build.
# Unix only (a shell script and a POSIX signal): run doctest proofs on the
# Mac or a Linux box.
#
# The table over this logic is scripts/discriminate-doc-table.sh.

instrument() {
  echo "INSTRUMENT: $1"
  kill -KILL $$
  # Reached only if the self-kill failed: never fall through to a verdict.
  # An exit code reads VIOLATED, never MET.
  exit 3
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
passed=0 failed=0
while IFS= read -r line; do
  p="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) passed.*/\1/p')"
  f="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) failed.*/\1/p')"
  case "$p:$f" in
    :* | *:) instrument "could not read the counts from: $line" ;;
  esac
  passed=$((passed + p)) failed=$((failed + f))
done <<EOF
$lines
EOF
if [ $((passed + failed)) -eq 0 ]; then instrument "filter '$2' selected zero doctests"; fi
# cargo exits nonzero exactly when a doctest failed (101) or the run broke; a
# disagreement with the counts means some pass did not report, so neither
# side is trusted.
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "cargo exited $rc although no counted doctest failed (a pass that did not report?)"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "cargo exited 0 although $failed doctest(s) failed"; fi
echo "discriminate-doc: selected $((passed + failed)), failed $failed"
[ "$failed" -gt 0 ]
