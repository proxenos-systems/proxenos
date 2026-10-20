#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T13 evidence collection on the Mac, on EXACTLY the record's rev: run from a
# checkout whose HEAD is <rev> with no tracked change. Prints one `== LEG`
# header per leg. The splices are the close text's (non-author verifiers, at
# the revs it names) and are not replayed here. proxenos-ssh is a binary-only
# crate: it has no doctests.
set -u
REV="$1"
[ "$(git rev-parse --short=8 HEAD)" = "$REV" ] || { echo "HEAD is not $REV"; exit 2; }
git diff --quiet HEAD || { echo "tracked changes present"; exit 2; }
echo "== HOST $(sw_vers -productName) $(sw_vers -productVersion) $(uname -m) uid=$(id -u) rev=$REV"
echo "== LEG openssh"
ssh -V 2>&1
echo "== LEG the crate, per-test output"
cargo nextest run -p proxenos-ssh --success-output immediate --no-fail-fast > "$2" 2>&1
echo "nextest_exit=$?"
grep -E "Summary" "$2"
echo "DEFERRED lines: $(grep -c 'DEFERRED' "$2")"
for t in moved_door_table moved_door_never_follows_a_symlink \
  a_stale_include_asks_for_force_only_when_its_door_moved \
  dial_warns_about_a_moved_door_and_proceeds; do
  grep -E "^\s+PASS \[.*\b$t$" "$2" || echo "MISSING $t"
done
