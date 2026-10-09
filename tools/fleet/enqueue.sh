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
# on main, MERGEABLE and CLEAN (every check green) and not already in
# the queue; then it enqueues THAT read's full head. `--head` is REQUIRED: it
# is the SHA the operator approved, and an enqueue nobody pinned is the hazard
# this exists to remove, so there is no opt-out. It is the FULL 40-digit SHA,
# never a prefix: someone who can push to the branch can grind a commit to
# match a prefix (12 digits is about 2^48 tries). A current head that is not
# exactly it is refused, so the approval and the enqueue name the same
# commit. GitHub refuses the enqueue itself if the head moved between the
# read and the call. Any merge state but CLEAN is refused — UNSTABLE (a check
# that is not required failed or is still running) included, by choice — each
# with what it means.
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
# in a row end the watch with 2. The watch gives up after
# ENQUEUE_WATCH_MAX_SECS (default 10800, 3 h: a queue run is ~15 min and its
# check timeout 120 min) with its own exit code, naming the PR's last-seen
# queue state, so a stuck queue cannot hold a session forever. The last wait is
# cut short to the deadline, so the watch ends at it, not up to an interval
# past it.
# tools/fleet/test-enqueue.sh is the table.
#
# Exit: 0 enqueued (with --watch: merged); 1 refused by this script, the
# enqueue call failed, or, with --watch, the PR closed or left the queue
# unmerged; 2 usage or a `gh` read that failed; 3 the watch deadline passed
# with the PR still OPEN (it may still merge).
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
[[ "$want" =~ ^[0-9a-f]{40}$ ]] || { echo "--head must be the full 40-hex-digit SHA you approved: $want" >&2; exit 2; }
interval="${ENQUEUE_POLL_SECS:-60}"
[[ "$interval" =~ ^[1-9][0-9]*$ ]] \
  || { echo "ENQUEUE_POLL_SECS must be a positive integer of seconds: $interval" >&2; exit 2; }
max_watch="${ENQUEUE_WATCH_MAX_SECS:-10800}"
[[ "$max_watch" =~ ^[1-9][0-9]*$ ]] \
  || { echo "ENQUEUE_WATCH_MAX_SECS must be a positive integer of seconds: $max_watch" >&2; exit 2; }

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

# ONE read, so every check below and the enqueue name the same head. The
# fields are joined with the unit separator (0x1F), not tabs: tab is IFS
# whitespace, so `read` would collapse an empty (null) field and shift every
# field after it into the wrong name. The title is last, so a separator or a
# stray character in it stays in the title.
if ! row="$(gh pr view "$pr" --json id,state,isDraft,baseRefName,mergeable,mergeStateStatus,headRefOid,title \
  --jq '[.id, .state, .isDraft, .baseRefName, .mergeable, .mergeStateStatus, .headRefOid, .title]
    | map(if . == null then "" else tostring end) | join("\u001f")' 2>"$err")"; then
  echo "cannot read #${pr}: $(head -n 1 "$err")" >&2
  exit 2
fi
IFS=$'\037' read -r node_id state is_draft base mergeable merge_state head title <<<"$row"

printf '#%s  %s\n' "$pr" "$title"
printf 'head %s\n' "$head"
[[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "the head GitHub returned is not a full SHA: ${head:-<empty>}" >&2; exit 2; }
[[ "$head" == "$want" ]] && echo "     = the approved --head"

[[ "$state" == OPEN ]] || refuse "#${pr} is ${state:-<null>}, not OPEN"
[[ "$is_draft" == false ]] || refuse "#${pr} is a draft; a draft cannot be enqueued"
[[ "$base" == main ]] || refuse "#${pr} is based on ${base:-<null>}; the merge queue is main's"
case "$mergeable" in
  MERGEABLE) ;;
  UNKNOWN) refuse "#${pr} is UNKNOWN, not MERGEABLE: GitHub is still computing it; re-run in a moment" ;;
  *) refuse "#${pr} is ${mergeable:-<null>}, not MERGEABLE" ;;
esac
ms="#${pr}'s merge state is ${merge_state:-<null>}, not CLEAN"
case "$merge_state" in
  CLEAN) ;;
  UNSTABLE) refuse "${ms}: a check that is not required failed or is still running; only an all-green PR is enqueued here" ;;
  BLOCKED) refuse "${ms}: a required check (ci-gate) has not passed, or a rule is not satisfied" ;;
  BEHIND) refuse "${ms}: the head is behind main and a rule requires it up to date; take main" ;;
  DIRTY) refuse "${ms}: it conflicts with main; take main and resolve the conflict" ;;
  UNKNOWN) refuse "${ms}: GitHub is still computing it; re-run in a moment" ;;
  HAS_HOOKS) refuse "${ms}: mergeable and green, but pre-receive hooks apply; this script takes only CLEAN" ;;
  DRAFT) refuse "${ms}: it is a draft" ;;
  *) refuse "${ms}: a state this script does not know" ;;
esac
[[ "$head" == "$want" ]] \
  || refuse "#${pr}'s head is ${head}, not the approved ${want}; re-review the new head and pass it"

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
seen="${got} (the enqueue's answer; not read since)"
started="$(date +%s)"
# One interval, unless the deadline has passed: checked before every wait,
# a failed sweep's included. A wait that would cross the deadline stops at it.
pause() {
  local elapsed=$(( $(date +%s) - started ))
  if [[ "$elapsed" -ge "$max_watch" ]]; then
    echo "gave up after ${elapsed}s (ENQUEUE_WATCH_MAX_SECS=${max_watch}) — #${pr}'s last-seen queue state:" \
      "${seen}; it may still merge: check it with \`gh pr view ${pr} --json state\`" \
      "(re-running this script refuses a PR that is still queued)" >&2
    exit 3
  fi
  local nap="$interval"
  [[ $(( max_watch - elapsed )) -lt "$nap" ]] && nap=$(( max_watch - elapsed ))
  sleep "$nap"
}
while :; do
  # The queue first: a merge between the two reads then shows as MERGED.
  reason=""
  if ! entries="$(queue_entries)"; then
    reason="queue read: $(head -n 1 "$err")"
  elif ! pr_state="$(gh pr view "$pr" --json state --jq .state 2>"$err")"; then
    reason="PR state read: $(head -n 1 "$err")"
  elif [[ -z "$pr_state" ]]; then
    reason="the PR state read returned nothing"
  fi
  if [[ -n "$reason" ]]; then
    failures=$((failures + 1))
    echo "… a read failed (${failures}/3): ${reason}"
    if [[ "$failures" -ge 3 ]]; then
      echo "cannot read #${pr} or main's merge queue; no verdict is possible without them" >&2
      exit 2
    fi
    pause
    continue
  fi
  failures=0
  # Context only, never part of the verdict, so a failed read is just "none".
  # Queue refs are gh-readonly-queue/main/pr-<N>-<base sha>; newest first.
  # 100 is one API page, filtered here: the queue builds at most 3 entries at a
  # time, ~15 min a run (the S3 drill), so the newest 100 reach back hours.
  run="$(gh run list --event merge_group --limit 100 --json databaseId,headBranch,status,conclusion \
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
  if mine="$(grep "^#${pr}:" <<<"$entries")"; then
    absent=0
    seen="$mine"
  else
    seen="OPEN, not in the queue"
    absent=$((absent + 1))
    if [[ "$absent" -ge 2 ]]; then
      echo "#${pr} left the queue without merging (ejected?) after $(( $(date +%s) - started ))s;" \
        "its branch is still needed — the PR's timeline says why it was removed" >&2
      exit 1
    fi
    echo "… #${pr} is OPEN and not in the queue; re-reading once before calling it"
  fi
  pause
done
