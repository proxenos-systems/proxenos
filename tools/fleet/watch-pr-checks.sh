#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Watch a PR's checks and report EVERY state change as it happens.
#
#   tools/fleet/watch-pr-checks.sh <pr> [--interval SEC] [--fail-fast]
#
# Why this exists: the obvious loop — "sleep until nothing is pending, then
# print the result" — hides an early failure behind the slowest lane. On this
# repo `windows` runs ~20 minutes, so a `linux` red at 5 minutes sits unseen
# for fifteen. That is fifteen minutes not spent fixing it, and on a session
# that collects evidence against a green head it is fifteen minutes of work
# built on a tree that is already known-bad.
#
# So this prints a line the moment ANY lane changes state, names a failure the
# moment it appears (with the job URL), and only then keeps waiting for the
# rest. `--fail-fast` returns as soon as the first lane fails, for when the
# right response to a red is to stop and fix rather than to collect the set.
#
# MERGEABILITY counts too, and it is the one that bites hardest: a PR that
# goes CONFLICTING reports NO checks at all, because a `pull_request` workflow
# runs against `refs/pull/N/merge` and GitHub cannot compute that ref for a
# conflicting PR. A watcher that only looks at checks then waits forever on a
# PR that will never report one — which is exactly what happened to #337 after
# a sub-PR merge, while its evidence run was being waited for.
#
# NEW COMMENTS count as state changes too. Several things that report on a PR
# here do it by commenting rather than by a check: the Claude review lane
# posts its findings as a comment, and a review that says "no issues found"
# and one that lists three defects are the same green check. Watching only
# checks means reading the verdict and missing the content.
#
# Exit: 0 all lanes passed (skipped/neutral count as passed), 1 at least one
# failed, 2 usage or a `gh` problem.
set -uo pipefail

pr="${1:-}"
[[ -z "$pr" ]] && { echo "usage: $0 <pr> [--interval SEC] [--fail-fast]" >&2; exit 2; }
shift
interval=20
fail_fast=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --interval) interval="${2:?--interval needs a value}"; shift 2 ;;
    --fail-fast) fail_fast=1; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

command -v gh >/dev/null || { echo "gh is not installed" >&2; exit 2; }

# bash 3.2 (what macOS ships) has no associative arrays, and this runs on
# both hosts — so remembered states are plain "name<TAB>state" lines.
seen=""
failed=0
started="$(date +%s)"

# Comments already present when the watch starts are the baseline: only ones
# that ARRIVE while watching are news. Recorded by id, because a comment can
# be edited and an edit is worth seeing too.
comments_seen="$(gh pr view "$pr" --json comments \
  --jq '.comments[] | (.id|tostring) + ":" + ((.body|length)|tostring)' 2>/dev/null || true)"
merge_seen=""
no_checks_sweeps=0

while :; do
  # `gh pr checks` exits nonzero when anything is pending or failing, which is
  # a status and not an error — capture it rather than letting `set -e` (or a
  # pipeline status) end the watch early.
  # Mergeability first: a conflicting PR never reports a check, so "no checks"
  # means nothing until this is known.
  merge_now="$(gh pr view "$pr" --json mergeable,mergeStateStatus \
    --jq '.mergeable + "/" + .mergeStateStatus' 2>/dev/null || true)"
  if [[ -n "$merge_now" && "$merge_now" != "$merge_seen" ]]; then
    case "$merge_now" in
      CONFLICTING*)
        printf '  %-22s %s  <- no checks can run until this is resolved\n' "MERGEABILITY" "$merge_now"
        failed=1
        ;;
      *) printf '  %-22s %s\n' "MERGEABILITY" "$merge_now" ;;
    esac
    merge_seen="$merge_now"
  fi
  if [[ "$failed" -eq 1 && "$fail_fast" -eq 1 ]]; then
    echo "FAILED after $(( $(date +%s) - started ))s (fail-fast)"
    exit 1
  fi

  rows="$(gh pr checks "$pr" 2>/dev/null)" || true
  if [[ -z "$rows" ]] || grep -q 'no checks reported' <<<"${rows:-}"; then
    no_checks_sweeps=$((no_checks_sweeps + 1))
    # Say so once, then again only if it persists — silence here reads as
    # "still running" when it may mean "nothing will ever run".
    if [[ "$no_checks_sweeps" -eq 1 || $(( no_checks_sweeps % 10 )) -eq 0 ]]; then
      echo "… no checks reported for #${pr} (${no_checks_sweeps} sweeps; merge state ${merge_now:-unknown})"
    fi
    sleep "$interval"
    continue
  fi
  no_checks_sweeps=0

  pending=0
  while IFS=$'\t' read -r name state elapsed url _rest; do
    [[ -z "${name:-}" ]] && continue
    case "$state" in
      pending|queued|in_progress) pending=$((pending + 1)) ;;
    esac
    # Report only CHANGES, so a long wait does not scroll.
    if ! printf '%s\n' "$seen" | grep -qxF "${name}	${state}"; then
      case "$state" in
        pass|skipping|neutral) printf '  %-22s %-10s %s\n' "$name" "$state" "${elapsed:-}" ;;
        fail|failure|cancelled|timed_out)
          printf '  %-22s %-10s %s  %s\n' "$name" "$state" "${elapsed:-}" "$url"
          failed=1
          ;;
        *) printf '  %-22s %-10s\n' "$name" "$state" ;;
      esac
      seen="$(printf '%s\n%s\t%s' "$seen" "$name" "$state")"
    fi
  done <<<"$rows"

  # Any comment that arrived (or changed length — an edit) since the last
  # sweep. `gh` gives no "since" filter, so the id:length pairs are diffed.
  comments_now="$(gh pr view "$pr" --json comments \
    --jq '.comments[] | (.id|tostring) + ":" + ((.body|length)|tostring)' 2>/dev/null || true)"
  if [[ "$comments_now" != "$comments_seen" ]]; then
    while IFS= read -r entry; do
      [[ -z "$entry" ]] && continue
      if ! printf '%s\n' "$comments_seen" | grep -qxF "$entry"; then
        id="${entry%%:*}"
        gh pr view "$pr" --json comments --jq \
          ".comments[] | select((.id|tostring) == \"${id}\") |
             \"  COMMENT from \" + .author.login + \" — \" +
             ((.body | split(\"\n\") | map(select(length > 0)) | .[0:2] | join(\" / \"))[0:220])" \
          2>/dev/null
      fi
    done <<<"$comments_now"
    comments_seen="$comments_now"
  fi

  if [[ "$failed" -eq 1 && "$fail_fast" -eq 1 ]]; then
    echo "FAILED after $(( $(date +%s) - started ))s (fail-fast; other lanes still running)"
    exit 1
  fi
  if [[ "$pending" -eq 0 ]]; then
    if [[ "$failed" -eq 1 ]]; then
      echo "FAILED after $(( $(date +%s) - started ))s"
      exit 1
    fi
    echo "all lanes green after $(( $(date +%s) - started ))s"
    exit 0
  fi
  sleep "$interval"
done
