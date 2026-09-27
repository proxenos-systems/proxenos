#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Watch a PR's checks and report EVERY state change as it happens.
#
#   tools/fleet/watch-pr-checks.sh <pr> [--interval SEC] [--fail-fast]
#
# Why this exists: the obvious loop — "sleep until nothing is pending, then
# print the result" — hides an early failure behind the slowest lane. Lane
# times here differ several-fold (and which lane is slowest moves with the
# runners), so a red at 5 minutes sits unseen until the slowest lane finishes.
# That is time not spent fixing it, and on a session that collects evidence
# against a green head it is work built on a tree that is already known-bad.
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
# There are THREE comment sources, and a finding can live in any of them: a
# top-level comment (issues/<n>/comments), an INLINE review comment on a line
# of the diff (pulls/<n>/comments), and a review's own body
# (pulls/<n>/reviews). The Claude review lane files a line-level finding as a
# review whose body is EMPTY plus one inline comment, so a watcher reading
# only top-level comments (`gh pr view --json comments`, this script's first
# version) sees nothing at all — which is how PR #395's finding went unseen.
#
# GREEN IS DECIDED BY THE RUNS, not by the lanes seen so far. A dependent
# job's check appears only once it is queued, so a sweep landing just after
# `preflight` passes sees nothing pending and one green lane. The verdict
# waits until every pull_request workflow run for the PR's head has
# completed — and at least one has been found — so a missing lane cannot pass.
# The verdict is the LAST sweep's, for ONE head: a lane cancelled and re-run
# green is green, and a push between reading the runs and reading the lanes
# is a re-read, never a mixed verdict. A bucket this script does not know
# counts as a failure, never a pass. Runs that cannot be read at all (an old
# gh, a token without Actions read) end the watch with 2 rather than waiting
# forever. tools/fleet/test-watch-pr-checks.sh is the table.
#
# Exit: 0 all lanes passed (skipped counts as passed), 1 at least one failed,
# was cancelled, or reported an unknown bucket, 2 usage or a `gh` problem.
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

# Every comment on the PR, from all three sources, as sorted "kind:id:length"
# lines. Comments already present when the watch starts are the baseline:
# only ones that ARRIVE while watching are news. Recorded by id and length,
# because a comment can be edited and an edit is worth seeing too. A review
# with an empty body carries no text of its own (its inline comments do), so
# only non-empty review bodies are listed.
comment_index() {
  {
    gh api --paginate "repos/{owner}/{repo}/issues/${pr}/comments" \
      --jq '.[] | "top:" + (.id|tostring) + ":" + ((.body // "")|length|tostring)'
    gh api --paginate "repos/{owner}/{repo}/pulls/${pr}/comments" \
      --jq '.[] | "inline:" + (.id|tostring) + ":" + ((.body // "")|length|tostring)'
    gh api --paginate "repos/{owner}/{repo}/pulls/${pr}/reviews" \
      --jq '.[] | select((.body // "") != "") | "review:" + (.id|tostring) + ":" + ((.body // "")|length|tostring)'
  } 2>/dev/null | sort
}

# One line naming who said what, and where for an inline comment.
show_comment() {
  local kind="$1" id="$2" first
  first='(.body // "" | split("\n") | map(select(length > 0)) | .[0:2] | join(" / "))[0:220]'
  case "$kind" in
    top) gh api "repos/{owner}/{repo}/issues/comments/${id}" \
      --jq "\"  COMMENT from \" + .user.login + \" — \" + ${first}" 2>/dev/null ;;
    inline) gh api "repos/{owner}/{repo}/pulls/comments/${id}" \
      --jq "\"  REVIEW COMMENT from \" + .user.login + \" on \" + .path + \":\" + ((.line // .original_line // 0)|tostring) + \" — \" + ${first}" 2>/dev/null ;;
    review) gh api "repos/{owner}/{repo}/pulls/${pr}/reviews/${id}" \
      --jq "\"  REVIEW (\" + .state + \") from \" + .user.login + \" — \" + ${first}" 2>/dev/null ;;
  esac
}

comments_seen="$(comment_index)"
merge_seen=""
no_checks_sweeps=0
run_list_failures=0
run_err="$(mktemp)"
trap 'rm -f "$run_err"' EXIT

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

  # The runs are read BEFORE the lanes: runs all completed at this point means
  # the lanes read next are final, so a green verdict never races a lane.
  head="$(gh pr view "$pr" --json headRefOid --jq .headRefOid 2>/dev/null || true)"
  runs_done=0
  if runs="$(gh run list --commit "${head:-unknown}" --event pull_request --limit 100 \
    --json status,name --jq '.[] | .status + "\t" + .name' 2>"$run_err")"; then
    run_list_failures=0
    if [[ -n "$head" && -n "$runs" ]] && ! grep -qv '^completed	' <<<"$runs"; then
      runs_done=1
    fi
  else
    run_list_failures=$((run_list_failures + 1))
    echo "… gh run list failed (${run_list_failures}/3): $(head -n 1 "$run_err")"
    if [[ "$run_list_failures" -ge 3 ]]; then
      echo "cannot read the workflow runs for #${pr}; no verdict is possible without them" >&2
      exit 2
    fi
  fi

  # `bucket` is gh's own classification (pass, fail, pending, skipping,
  # cancel); the non-JSON table's second column is a rendering, not a contract.
  rows="$(gh pr checks "$pr" --json name,bucket,state,link \
    --jq '.[] | [.name, .bucket, .state, .link] | @tsv' 2>/dev/null)" || true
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
  sweep_failed=0
  while IFS=$'\t' read -r name bucket state url _rest; do
    [[ -z "${name:-}" ]] && continue
    [[ "$bucket" == pending ]] && pending=$((pending + 1))
    case "$bucket" in
      pass|skipping|pending) ;;
      *) sweep_failed=1 ;;
    esac
    # Report only CHANGES, so a long wait does not scroll.
    if ! printf '%s\n' "$seen" | grep -qxF "${name}	${bucket}"; then
      case "$bucket" in
        pass|skipping) printf '  %-22s %-10s\n' "$name" "$bucket" ;;
        pending) printf '  %-22s %-10s %s\n' "$name" "$bucket" "${state:-}" ;;
        fail|cancel)
          printf '  %-22s %-10s %s  %s\n' "$name" "$bucket" "${state:-}" "$url"
          failed=1
          ;;
        *)
          printf '  %-22s %-10s %s  %s  <- unknown bucket, counted as a failure\n' "$name" "$bucket" "${state:-}" "$url"
          failed=1
          ;;
      esac
      seen="$(printf '%s\n%s\t%s' "$seen" "$name" "$bucket")"
    fi
  done <<<"$rows"

  # Any comment that arrived (or changed length — an edit) since the last
  # sweep, from any of the three sources. `gh` gives no "since" filter, so
  # the kind:id:length lines are diffed. An empty read (a transient `gh`
  # failure) is not "every comment was deleted": it is skipped, so the next
  # good read does not re-announce the whole baseline.
  comments_now="$(comment_index)"
  if [[ -n "$comments_now" && "$comments_now" != "$comments_seen" ]]; then
    while IFS= read -r entry; do
      [[ -z "$entry" ]] && continue
      if ! printf '%s\n' "$comments_seen" | grep -qxF "$entry"; then
        kind="${entry%%:*}"
        rest="${entry#*:}"
        show_comment "$kind" "${rest%%:*}"
      fi
    done <<<"$comments_now"
    comments_seen="$comments_now"
  fi

  if [[ "$failed" -eq 1 && "$fail_fast" -eq 1 ]]; then
    echo "FAILED after $(( $(date +%s) - started ))s (fail-fast; other lanes still running)"
    exit 1
  fi
  # The verdict is for ONE head. A push between the run read and the lane read
  # would pair one head's finished runs with another's first lanes.
  head_after="$(gh pr view "$pr" --json headRefOid --jq .headRefOid 2>/dev/null || true)"
  if [[ "$head_after" != "$head" ]]; then
    echo "… the head moved (${head:-unknown} → ${head_after:-unknown}); re-reading"
    sleep "$interval"
    continue
  fi
  if [[ "$pending" -eq 0 && "$runs_done" -eq 1 ]]; then
    if [[ "$sweep_failed" -eq 1 || "$merge_now" == CONFLICTING* ]]; then
      echo "FAILED after $(( $(date +%s) - started ))s"
      exit 1
    fi
    echo "all lanes green after $(( $(date +%s) - started ))s"
    exit 0
  fi
  sleep "$interval"
done
