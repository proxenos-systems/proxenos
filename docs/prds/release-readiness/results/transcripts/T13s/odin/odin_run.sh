#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# rr-owed-verify, odin side: t11/07's control and splice A in the staged tree (no .git), one
# splice at a time. The patch is applied to the unspliced head and the file's sha256 must equal
# the one recorded on mac-dev before the run, and the base's after the reverse; a trap reverses
# it on every exit. Run inside odin's tools/fleet/fleet-lock.sh.
# Usage: odin_run.sh <toolchain env file or ''>
set -euo pipefail
[[ -n "${1:-}" && -f "$1" ]] && . "$1"
T=crates/proxenos-sandbox/src/backend/native_linux.rs
P=.owed-verify/t11-07-A.patch
BASE=0ea02536bb1db83044b7cb74578f5a56759d420342b0baf2a2e5d8a71f405cd0
SPLICED=61b09b0cb91726c8431e98126d460a4deaf2b8fb9cd67b02eb239f58286a071a
F='test(=backend::native_linux::tests::an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor)'
sha() { sha256sum "$1" | cut -c1-64; }
run() { panoptest run discriminate-package --root "$PWD" --param package=proxenos-sandbox \
          --param features= --param "filter=$F" --json; }
applied=0
undo() { [[ "$applied" == 1 ]] && git apply -R "$P"; applied=0; }
trap undo EXIT
panoptest --version
[[ "$(sha "$T")" == "$BASE" ]] || { echo "STOP: base sha differs" >&2; exit 3; }
echo "== ctl-sandbox"; run > .owed-verify/ctl-sandbox.json || true
git apply "$P"; applied=1
[[ "$(sha "$T")" == "$SPLICED" ]] || { echo "STOP: spliced sha differs" >&2; exit 3; }
echo "== t11-07-A.rollback"; run > .owed-verify/t11-07-A.json || true
undo
[[ "$(sha "$T")" == "$BASE" ]] || { echo "STOP: not back at base" >&2; exit 3; }
echo "== done; base restored"
