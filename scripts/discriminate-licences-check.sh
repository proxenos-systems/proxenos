#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The `discriminate` twin for the licence tool's real-graph check
# (`node tools/licences/licences.mjs check` over every artifact): panoptest
# suite `discriminate-licences-check`, in discriminate-doc's form
# (rr-licence-texts-15). It exits 0 (MET: the splice was caught) only when the
# check exits 1 having reported findings ("finding(s) across"), and exits 1
# (VIOLATED) when the check passes ("licences: OK"), the unspliced control.
# A missing prerequisite (the pinned cargo-about on PATH or in $CARGO_ABOUT;
# bun for this run's own CRITIC=1 Vite build of the npm list), a crash, or
# an exit status that matches neither prints an `INSTRUMENT:` line and
# SIGKILLs itself, which panoptest records as instrument_error, never a pass.
set -uo pipefail

instrument() {
  echo "INSTRUMENT: $1"
  kill -KILL $$
  exit 3
}

cd "$(dirname "${BASH_SOURCE[0]}")/.." || instrument "cannot reach the repository root"
command -v node >/dev/null 2>&1 || instrument "node is not on PATH"
bin="${CARGO_ABOUT:-cargo-about}"
version="$("$bin" --version 2>/dev/null)" || instrument "cargo-about not found ($bin): cargo install --locked cargo-about --version 0.9.3 --features cli"
[ "$version" = "cargo-about 0.9.3" ] || instrument "cargo-about is '$version', not the pinned 0.9.3"
# The npm list comes from this run's own Vite build, with the Critic pane on
# as in CI's licence-texts job, never from an earlier build's leftover file.
command -v bun >/dev/null 2>&1 || instrument "bun is not on PATH (the app's Vite build writes the npm list)"
js=target/licences/app-js-packages.json
rm -f "$js"
( cd app && VITE_PROXENOS_CRITIC=1 bunx vite build >/dev/null 2>&1 ) || instrument "the app's Vite build failed"
[ -s "$js" ] || instrument "$js was not written by the Vite build"

err="$(PROXENOS_LICENCES_OFFLINE="${PROXENOS_LICENCES_OFFLINE:-0}" node tools/licences/licences.mjs check --js-packages "$js" 2>&1 >/dev/null)"
rc=$?
printf '%s\n' "$err" | grep -v ' WARN ' | grep -E '^licences: ' || true
if [ "$rc" -eq 1 ] && printf '%s\n' "$err" | grep -qE '^licences: [0-9]+ finding\(s\) across '; then
  echo "discriminate-licences-check: caught ($(printf '%s\n' "$err" | sed -nE 's/^licences: ([0-9]+) finding.*/\1/p') finding(s))"
  exit 0
fi
if [ "$rc" -eq 0 ] && printf '%s\n' "$err" | grep -qE '^licences: OK '; then
  echo "discriminate-licences-check: no finding"
  exit 1
fi
printf '%s\n' "$err" | tail -20
instrument "licences.mjs check exited $rc without its findings line or its OK line (a crash?)"
