#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Put a green PR into main's merge queue, pinned to the head that was approved.
#
#   tools/fleet/enqueue.sh <pr> --head SHA [--watch]
#
# Why this exists: `main` merges only through the merge queue (ruleset
# 24759463), and `gh pr merge` cannot put a PR there — gh 2.101.0 sends
# `enablePullRequestAutoMerge`, which GitHub refuses while auto-merge is off
# (cli/cli#13398). The call that works is GraphQL `enqueuePullRequest` with the
# PR's node id and its FULL head as `expectedHeadOid`. Typed by hand it is easy
# to get subtly wrong: `expectedHeadOid` is optional, and without it GitHub
# enqueues whatever the head is by then, which may not be the head anyone
# reviewed.
#
# So this reads the PR once and refuses unless it is OPEN, not a draft, based
# on main, MERGEABLE and CLEAN (the required checks green) and not already in
# the queue; then it enqueues THAT read's full head. `--head` is REQUIRED: it
# is the SHA the operator approved, and an enqueue nobody pinned is the hazard
# this exists to remove, so there is no opt-out. It may be a prefix, but of at
# least 12 hex digits — someone who can push to the branch could grind a
# commit to match 7 — and a current head that does not start with it is
# refused, so the approval and the enqueue name the same commit. GitHub
# refuses the enqueue itself if the head moved between the read and the call.
# The call returns at ENQUEUE, not at merge: keep the branch until the PR
# shows MERGED, because an ejected PR still needs it. A queued PR's branch
# cannot be pushed (GH006); to change one, dequeue it (`dequeuePullRequest`),
# push, and enqueue the new head after its review.
#
# `--watch` then polls every ENQUEUE_POLL_SECS seconds (default 60) and prints
# a line only when something changed: the PR's state, the queue's entries as
# `#N:position:state`, and the PR's newest merge_group run. The queue is read
# BEFORE the PR's state, so a merge landing between the two reads shows as
# MERGED, not as an OPEN PR gone from the queue. An OPEN PR missing from the
# queue is re-read once more before it is called ejected: neither a merge
# whose state lags its entry's removal nor a first read that does not show the
# new entry yet may end the watch with the wrong verdict. A read that fails is
# never an empty queue (that would look like an ejection); three failed sweeps
# in a row end the watch with 2. tools/fleet/test-enqueue.sh is the table.
#
# Exit: 0 enqueued (with --watch: merged), 1 refused by this script, the
# enqueue call failed, or, with --watch, closed or out of the queue unmerged,
# 2 usage or a `gh` read that failed.
set -uo pipefail

usage="usage: $0 <pr> --head SHA [--watch]"
pr="${1:-}"
[[ -z "$pr" ]] && { echo "$usage" >&2; exit 2; }
shift
want=""
watch=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    # Not ${2:?}: that exits 1, which here means "refused", not "usage".
    --head) [[ $# -ge 2 ]] || { echo "--head needs a value" >&2; exit 2; }; want="$2"; shift 2 ;;
    --watch) watch=1; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
# Canonical digits only: `01` would dodge the `^#1:` already-queued match.
[[ "$pr" =~ ^[1-9][0-9]*$ ]] || { echo "not a PR number: $pr" >&2; exit 2; }
[[ -n "$want" ]] || { echo "--head is required: the SHA you approved" >&2; echo "$usage" >&2; exit 2; }
# bash 3.2 (what macOS ships) has no ${var,,}.
want="$(tr '[:upper:]' '[:lower:]' <<<"$want")"
[[ "$want" =~ ^[0-9a-f]{12,40}$ ]] || { echo "--head must be 12 to 40 hex digits: $want" >&2; exit 2; }
interval="${ENQUEUE_POLL_SECS:-60}"
[[ "$interval" =~ ^[1-9][0-9]*$ ]] \
  || { echo "ENQUEUE_POLL_SECS must be a positive integer of seconds: $interval" >&2; exit 2; }

command -v gh >/dev/null || { echo "gh is not installed" >&2; exit 2; }

err="$(mktemp)"
trap 'rm -f "$err"' EXIT
refuse() { echo "REFUSED: $*" >&2; exit 1; }

# The queue's entries as "#N:position:state" lines. A failed read returns
# nonzero, never an empty list. A repository with no queue on main answers
# null, which the filter cannot iterate — also a failure, not "not queued".
queue_entries() {
  # shellcheck disable=SC2016 # $owner and $name are GraphQL variables, not the shell's
  gh api graphql -F owner='{owner}' -F name='{repo}' \
    -f query='query($owner:String!,$name:String!){repository(owner:$owner,name:$name){mergeQueue(branch:"main"){entries(first:100){nodes{position state pullRequest{number}}}}}}' \
    --jq '.data.repository.mergeQueue.entries.nodes[] | "#\(.pullRequest.number):\(.position):\(.state)"' 2>"$err"
}

# ONE read, so every check below and the enqueue name the same head. @tsv
# escapes a tab or newline in the title, and the title is read last, so it
# cannot shift the fields before it.
if ! row="$(gh pr view "$pr" --json id,state,isDraft,baseRefName,mergeable,mergeStateStatus,headRefOid,title \
  --jq '[.id, .state, (.isDraft|tostring), .baseRefName, .mergeable, .mergeStateStatus, .headRefOid, .title] | @tsv' 2>"$err")"; then
  echo "cannot read #${pr}: $(head -n 1 "$err")" >&2
  exit 2
fi
IFS=$'\t' read -r node_id state is_draft base mergeable merge_state head title <<<"$row"

printf '#%s  %s\n' "$pr" "$title"
printf 'head %s\n' "$head"
[[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "the head GitHub returned is not a full SHA: ${head:-<empty>}" >&2; exit 2; }
[[ "$head" == "$want"* ]] && echo "     pinned: starts with the approved --head ${want}"

[[ "$state" == OPEN ]] || refuse "#${pr} is ${state}, not OPEN"
[[ "$is_draft" == false ]] || refuse "#${pr} is a draft; a draft cannot be enqueued"
[[ "$base" == main ]] || refuse "#${pr} is based on ${base}; the merge queue is main's"
case "$mergeable" in
  MERGEABLE) ;;
  UNKNOWN) refuse "#${pr} is UNKNOWN, not MERGEABLE: GitHub is still computing it; re-run in a moment" ;;
  *) refuse "#${pr} is ${mergeable}, not MERGEABLE" ;;
esac
[[ "$merge_state" == CLEAN ]] \
  || refuse "#${pr}'s merge state is ${merge_state}, not CLEAN: a required check is not green yet, or a rule blocks it"
if [[ "$head" != "$want"* ]]; then
  refuse "#${pr}'s head is ${head}, not the approved ${want}; re-review the new head and pass it"
fi

if ! entries="$(queue_entries)"; then
  echo "cannot read main's merge queue: $(head -n 1 "$err")" >&2
  exit 2
fi
if mine="$(grep "^#${pr}:" <<<"$entries")"; then
  refuse "#${pr} is already in the merge queue (${mine}); dequeue it first to change anything"
fi

# shellcheck disable=SC2016 # $id and $oid are GraphQL variables, not the shell's
if ! got="$(gh api graphql \
  -f query='mutation($id:ID!,$oid:GitObjectID!){enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$oid}){mergeQueueEntry{position state}}}' \
  -f id="$node_id" -f oid="$head" \
  --jq '.data.enqueuePullRequest.mergeQueueEntry | "position \(.position), \(.state)"' 2>"$err")"; then
  # A refusal (a moved head) and a lost response look alike from here, and the
  # second may have enqueued it. Re-running is safe either way: a queued PR is
  # refused before this call.
  echo "the enqueue call failed: $(cat "$err")" >&2
  echo "re-run to retry (a PR that did get queued is then refused as already queued), or check the queue" >&2
  exit 1
fi
echo "ENQUEUED #${pr} at ${head}: ${got}"

if [[ "$watch" -eq 0 ]]; then
  echo "it merges later, if at all: keep the branch until #${pr} shows MERGED (--watch waits for that)"
  exit 0
fi

last=""
absent=0
failures=0
started="$(date +%s)"
while :; do
  # The queue first: a merge between the two reads then shows as MERGED.
  if entries="$(queue_entries)" \
    && pr_state="$(gh pr view "$pr" --json state --jq .state 2>"$err")" && [[ -n "$pr_state" ]]; then
    failures=0
  else
    failures=$((failures + 1))
    echo "… a read failed (${failures}/3): $(head -n 1 "$err")"
    if [[ "$failures" -ge 3 ]]; then
      echo "cannot read #${pr} or main's merge queue; no verdict is possible without them" >&2
      exit 2
    fi
    sleep "$interval"
    continue
  fi
  # Context only, never part of the verdict, so a failed read is just "none".
  # Queue refs are gh-readonly-queue/main/pr-<N>-<base sha>; newest first.
  run="$(gh run list --event merge_group --limit 20 --json databaseId,headBranch,status,conclusion \
    --jq "[.[] | select(.headBranch | startswith(\"gh-readonly-queue/main/pr-${pr}-\"))][0] // empty
      | \"\(.databaseId) \" + (if .conclusion == \"\" then .status else .conclusion end)" 2>/dev/null || true)"
  queue="$(tr '\n' ' ' <<<"$entries")"
  queue="${queue% }"
  now="state ${pr_state}  queue ${queue:-(empty)}  merge_group run ${run:-none}"
  if [[ "$now" != "$last" ]]; then
    printf '%s  %s\n' "$(date -u +%H:%M:%SZ)" "$now"
    last="$now"
  fi

  case "$pr_state" in
    MERGED) echo "MERGED #${pr} after $(( $(date +%s) - started ))s"; exit 0 ;;
    CLOSED) echo "#${pr} was CLOSED without merging" >&2; exit 1 ;;
  esac
  if grep -q "^#${pr}:" <<<"$entries"; then
    absent=0
  else
    absent=$((absent + 1))
    if [[ "$absent" -ge 2 ]]; then
      echo "#${pr} left the queue without merging (ejected?) after $(( $(date +%s) - started ))s;" \
        "its branch is still needed — the PR's timeline says why it was removed" >&2
      exit 1
    fi
    echo "… #${pr} is OPEN and not in the queue; re-reading once before calling it"
  fi
  sleep "$interval"
done
