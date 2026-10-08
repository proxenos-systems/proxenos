#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Step-level change filter for a ci.yml lane: writes run=true|false to
# $GITHUB_OUTPUT, and the lane's later steps are gated on it.
#
# Step-level, not a job-level `if:`: ci-gate fails any SKIPPED lane on a pull
# request or a queue entry, so a filtered lane must still run and succeed,
# with its work skipped inside. It skips only when it can PROVE no listed path
# changed; anything it cannot resolve runs.
#
# The base it diffs against, per event:
#   pull_request  the checkout is refs/pull/N/merge (parents: the base tip,
#                 the PR head), so HEAD^1..HEAD is exactly the PR's changes
#                 against its base. Needs `fetch-depth: 2`.
#   push          BEFORE (github.event.before)..HEAD, the whole push.
#   merge_group   BASE_SHA (github.event.merge_group.base_sha)..HEAD, the
#                 entry's cumulative changes; not necessarily HEAD^1 (a
#                 preceding entry, or an older main) nor in a depth-2 checkout.
#
# The event and SHAs arrive as environment variables bound in the step's
# `env:`, never `${{ }}` spliced into shell text.
#
# Usage: EVENT=… BEFORE=… BASE_SHA=… scripts/ci-change-filter.sh <pathspec>...
# Pinned by scripts/ci-change-filter-table.py.
set -euo pipefail

[ "$#" -gt 0 ] || { echo "usage: $0 <pathspec>..." >&2; exit 2; }

decide() { echo "run=$1 — $2"; echo "run=$1" >>"$GITHUB_OUTPUT"; exit 0; }
case "${EVENT:-}" in
    pull_request)
        [ "$(git rev-list --parents -n1 HEAD | wc -w)" -eq 3 ] || decide true "HEAD is not the 2-parent merge checkout"
        base="$(git rev-parse HEAD^1)" || decide true "merge parent is not resolvable" ;;
    push)
        base="${BEFORE:-}"
        case "$base" in '' | 0000000000000000000000000000000000000000) decide true "no before-sha (a new ref)" ;; esac
        git fetch -q --no-tags --depth=1 origin "$base" || decide true "before-sha $base is not fetchable" ;;
    merge_group)
        base="${BASE_SHA:-}"
        [ -n "$base" ] || decide true "no merge_group base_sha"
        git rev-parse -q --verify "$base^{commit}" >/dev/null ||
            git fetch -q --no-tags --depth=1 origin "$base" || decide true "merge_group base $base is not fetchable" ;;
    *) decide true "event ${EVENT:-<unset>}" ;;
esac
# Ask git about pathspecs: parsing name-only output loses quoted filenames,
# and an early grep exit can SIGPIPE its producer.
if git diff --quiet "$base" HEAD -- "$@"; then
    decide false "no listed path changed"
else
    status=$?
    [ "$status" -eq 1 ] && decide true "a listed path changed"
    decide true "git diff failed with status $status"
fi
