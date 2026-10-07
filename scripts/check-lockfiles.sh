#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# check-lockfiles.sh — every checked-in Cargo.lock is already what cargo would
# write. `cargo metadata --locked` against the manifest beside each lock fails
# on any lock cargo would have to rewrite.
#
# Why: a build without `--locked` rewrites a stale lock silently and passes.
# The workspace lock is rebuilt by every local build, so its drift shows up as
# a diff; the out-of-workspace locks (the fuzz package, the iOS FFI shim, ee/,
# the spikes) are built rarely or only in CI, so theirs did not. gortyn/6.1
# gave proxenos-grants two normal dependencies (p256, sha2) and neither the
# fuzz nor the mesh-cert-ffi lock recorded the edges until the 0.29.0 bump
# found them; spikes/context-delta had not resolved since the 0.27.2 iroh pin.
#
# Rules:
#   - Locks are discovered (`git ls-files`), so a new lock is covered by
#     construction; a lock that is NOT its own workspace's is skipped only by
#     name, below, with its reason.
#   - A lock must sit at its manifest's workspace root. A lock inside another
#     workspace's tree is never read by cargo (the root's is), so checking it
#     with `--locked` would pass on the wrong file: that is a FAIL.
#   - Network is allowed (cargo fetches only what its cache lacks), like the
#     gate's other cargo steps.

set -uo pipefail
cd "$(dirname "$0")/.." || exit 2

# A lock that is not its own workspace's, and why.
skip_reason() {
  case "$1" in
    third_party/*/Cargo.lock)
      echo "vendored upstream tree, built only through the root [patch.crates-io]; its lock is upstream's (check-third-party-drift.sh holds the tree)" ;;
    *) return 1 ;;
  esac
}

failed=0
checked=0
while IFS= read -r lock; do
  if why="$(skip_reason "$lock")"; then
    printf 'SKIP  %s — %s\n' "$lock" "$why"
    continue
  fi
  dir="$(dirname "$lock")"
  checked=$((checked + 1))
  if ! root="$(cargo locate-project --workspace --message-format plain \
        --manifest-path "$dir/Cargo.toml" 2>&1)"; then
    printf 'FAIL  %s — no workspace for its manifest:\n%s\n' "$lock" "$root"
    failed=1
    continue
  fi
  if [ "$(cd "$(dirname "$root")" && pwd -P)" != "$(cd "$dir" && pwd -P)" ]; then
    printf 'FAIL  %s — cargo reads %s/Cargo.lock for this manifest, never this file\n' \
      "$lock" "$(dirname "$root")"
    failed=1
    continue
  fi
  if out="$(cargo metadata --locked --format-version 1 \
        --manifest-path "$dir/Cargo.toml" 2>&1 >/dev/null)"; then
    printf 'OK    %s\n' "$lock"
  else
    printf 'FAIL  %s — cargo would rewrite it (re-resolve it in %s with "cargo metadata", or "cargo update -p <crate>" for a conflict, and commit the lock):\n%s\n' \
      "$lock" "$dir" "$(printf '%s\n' "$out" | head -8)"
    failed=1
  fi
done < <(git ls-files '*Cargo.lock')

if [ "$checked" -eq 0 ]; then
  echo "FAIL  git ls-files found no Cargo.lock to check"
  exit 1
fi
exit "$failed"
