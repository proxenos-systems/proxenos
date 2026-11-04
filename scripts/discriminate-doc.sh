#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# panoptest's `discriminate-doc` suite: the discriminate proof for a DOCTEST
# pin (a `compile_fail` guard), which nextest cannot run.
#
#   scripts/discriminate-doc.sh <package> <filter>
#
# runs `cargo test --doc -p <package> -- <filter>` and judges libtest's last
# `test result:` line. Exit 0 (MET) only when at least one doctest was
# selected and at least one FAILED; `selected N, failed 0` exits 1 (VIOLATED).
#
# The suite's parser is generic: panoptest sees only how this process ended.
# An exit code, any exit code, reads MET or VIOLATED, so an instrument fault
# (zero doctests selected, or no `test result:` line because the doctest build
# broke) must not exit at all: it prints its `INSTRUMENT:` line and then
# SIGKILLs itself, and panoptest records a signal death as `instrument_error`
# (reason `tool_error`). KILL because no inherited disposition can catch or
# ignore it. The line is written before the kill, so it is in the run's
# stdout.log; it is what tells a zero-selected filter from a broken build.
# Unix only: on a Windows `sh` the self-kill may surface as an exit code.
#
# The table over this logic is scripts/discriminate-doc-table.sh.

instrument() {
  echo "INSTRUMENT: $1"
  kill -KILL $$
}

out="$(cargo test --doc -p "$1" -- "$2" 2>&1)"
printf '%s\n' "$out"
line="$(printf '%s\n' "$out" | grep -E '^test result:' | tail -1)"
if [ -z "$line" ]; then instrument "no libtest result line (the doctest build failed?)"; fi
passed="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) passed.*/\1/p')"
failed="$(printf '%s\n' "$line" | sed -nE 's/.* ([0-9]+) failed.*/\1/p')"
if [ $((passed + failed)) -eq 0 ]; then instrument "filter '$2' selected zero doctests"; fi
echo "discriminate-doc: selected $((passed + failed)), failed $failed"
[ "$failed" -gt 0 ]
