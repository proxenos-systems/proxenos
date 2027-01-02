#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Put a green PR into main's merge queue, pinned to the head that was approved.
#
#   tools/fleet/enqueue.sh <pr> --head SHA [--watch | --resume]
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
# So this reads the PR once and refuses unless its head is exactly the
# approved one, its head is a branch of this repository (never a fork's), and
# it is OPEN, not a draft, based on main, MERGEABLE and CLEAN (every check
# green) and not already in the queue; then it enqueues THAT read's full
# head. With `--watch` or `--resume`, a PR whose head reads as
# the approved one and that is already in the queue is watched instead of
# refused (its branch cannot be pushed while it is queued, GH006), and its
# state is not checked — no OPEN, draft, base, mergeable or merge-state
# refusal; a PR that has already merged at the approved head ends the watch
# at once with 0. `--resume` is how a watch is picked back up after exit 3 or
# 4: it never enqueues, so a PR that left the queue unmerged in between (an
# ejection) is refused rather than enqueued again — another enqueue is a new
# one, allowed only by the rule in docs/build/agent-workflow.md. `--head` is
# REQUIRED: it is the SHA the
# operator approved, and an enqueue nobody pinned is the hazard this exists
# to remove, so there is no opt-out. It is the FULL 40-digit SHA,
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
# While that run has no conclusion, each sweep also reads its jobs: every job
# queued with no runner, on labels that are not all GitHub-hosted image names
# (`ubuntu-*`, `windows-*`, `macos-*`), for ENQUEUE_STALL_SECS (default 300)
# or longer gets ONE line per run and job naming the run, the job and the wait
# (each runner lever, LINUX_RUNNER, LINUX_APP_RUNNER, WINDOWS_RUNNER,
# MACOS_RUNNER and IOS_RUNNER, routes its jobs to runners nothing fails over
# by itself). The job's name is printed with every byte outside printable
# ASCII as a space (a merge_group run's job names come from the PR's own
# workflow); its labels never are. Report only: a failed jobs read is "none",
# and no exit status depends on it.
# tools/fleet/test-enqueue.sh is the table.
#
# Exit: 0 enqueued (with --watch or --resume: merged); 1 refused by this
# script (with --resume: also a PR neither queued nor merged), or, while
# watching, the PR closed or left the queue unmerged; 2 usage or a `gh` read
# that failed; 3 the watch deadline passed with the PR still OPEN (it may
# still merge); 4 the enqueue call failed, so whether the PR is queued is
# unknown — re-run with --resume, which watches it if it got queued and
# refuses if not.
set -uo pipefail

usage="usage: $0 <pr> --head SHA [--watch | --resume]"
pr="${1:-}"
[[ -z "$pr" ]] && { echo "$usage" >&2; exit 2; }
shift
want=""
watch=0
resume=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    # Not ${2:?}: that exits 1, which here means "refused", not "usage".
    --head) [[ $# -ge 2 ]] || { echo "--head needs a value" >&2; exit 2; }; want="$2"; shift 2 ;;
    --watch) watch=1; shift ;;
    --resume) watch=1; resume=1; shift ;;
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
stall="${ENQUEUE_STALL_SECS:-300}"
[[ "$stall" =~ ^[1-9][0-9]*$ ]] \
  || { echo "ENQUEUE_STALL_SECS must be a positive integer of seconds: $stall" >&2; exit 2; }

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
if ! row="$(gh pr view "$pr" --json id,state,isDraft,baseRefName,mergeable,mergeStateStatus,headRefOid,isCrossRepository,title \
  --jq '[.id, .state, .isDraft, .baseRefName, .mergeable, .mergeStateStatus, .headRefOid, .isCrossRepository, .title]
    | map(if . == null then "" else tostring end) | join("\u001f")' 2>"$err")"; then
  echo "cannot read #${pr}: $(head -n 1 "$err")" >&2
  exit 2
fi
IFS=$'\037' read -r node_id state is_draft base mergeable merge_state head cross title <<<"$row"

printf '#%s  %s\n' "$pr" "$title"
printf 'head %s\n' "$head"
[[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "the head GitHub returned is not a full SHA: ${head:-<empty>}" >&2; exit 2; }
[[ "$head" == "$want" ]] \
  || refuse "#${pr}'s head is ${head}, not the approved ${want}; re-review the new head and pass it"
echo "     = the approved --head"
# A watch picked back up (--resume, after exit 3 or 4) may find the merge
# already done.
if [[ "$watch" -eq 1 && "$state" == MERGED ]]; then
  echo "MERGED #${pr} at the approved head (before this run)"
  exit 0
fi
# A fork's pull request is never enqueued from here: the queue runs on owned
# hardware, and a group runs the ci.yml in its own tree, so a fork's code and
# workflow edits would run there. A null reads as unknown and is refused too.
# The merge button in the web UI does not pass through this check; ci.yml's
# preflight `route` step fails a queue run whose newest entry is a fork's.
[[ "$cross" == false ]] \
  || refuse "#${pr}'s head is not a branch of this repository (isCrossRepository ${cross:-<null>}); a fork's pull request is never enqueued here, and a queued one is not watched: re-push the reviewed change as a branch here, and if it is already in the queue (the web UI's merge button), dequeue it"

# The queue before the PR's own state: a queued PR is watched or refused on
# that alone, whatever its merge state reads while it is queued.
if ! entries="$(queue_entries)"; then
  echo "cannot read main's merge queue: $(head -n 1 "$err")" >&2
  exit 2
fi
if mine="$(grep "^#${pr}:" <<<"$entries")"; then
  [[ "$watch" -eq 1 ]] \
    || refuse "#${pr} is already in the merge queue (${mine}); dequeue it first to change anything, or pass --resume to watch it"
  echo "#${pr} is already in the merge queue at the approved head (${mine}); watching it"
  seen="${mine} (the queue read before the watch)"
else
  # Never an enqueue: an entry that left the queue goes back only after the
  # cause was read.
  [[ "$resume" -eq 0 ]] \
    || refuse "#${pr} is not in the merge queue and has not merged; enqueueing it again is a new enqueue: see docs/build/agent-workflow.md for when that is allowed (run without --resume)"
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
    BLOCKED) refuse "${ms}: a required check (ci-gate) has not passed, the maintainer's approval is missing or was cancelled by a push, or another rule is not satisfied" ;;
    BEHIND) refuse "${ms}: the head is behind main and a rule requires it up to date; take main" ;;
    DIRTY) refuse "${ms}: it conflicts with main; take main and resolve the conflict" ;;
    UNKNOWN) refuse "${ms}: GitHub is still computing it; re-run in a moment" ;;
    HAS_HOOKS) refuse "${ms}: mergeable and green, but pre-receive hooks apply; this script takes only CLEAN" ;;
    DRAFT) refuse "${ms}: it is a draft" ;;
    *) refuse "${ms}: a state this script does not know" ;;
  esac

  # shellcheck disable=SC2016 # $id and $oid are GraphQL variables, not the shell's
  if ! got="$(gh api graphql \
    -f query='mutation($id:ID!,$oid:GitObjectID!){enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$oid}){mergeQueueEntry{position state}}}' \
    -f id="$node_id" -f oid="$head" \
    --jq '.data.enqueuePullRequest.mergeQueueEntry | "position \(.position), \(.state)"' 2>"$err")"; then
    # A refusal (a moved head) and a lost response look alike from here, and
    # the second may have enqueued it, so this is not exit 1 ("nothing
    # happened"). Re-running with --resume settles it without enqueueing: a
    # queued PR is watched, and one that is not is refused.
    echo "the enqueue call failed: $(cat "$err")" >&2
    echo "whether #${pr} is queued is unknown: re-run with --resume (it watches #${pr} if it got queued, refuses if not)" >&2
    exit 4
  fi
  echo "ENQUEUED #${pr} at ${head}: ${got}"

  if [[ "$watch" -eq 0 ]]; then
    echo "it merges later, if at all: keep the branch until #${pr} shows MERGED (--watch waits for that)"
    exit 0
  fi
  seen="${got} (the enqueue's answer; not read since)"
fi

# Every job of run $1 that is queued with no runner, not on GitHub-hosted
# labels alone, and has waited ENQUEUE_STALL_SECS or longer, as one
# "name<US>seconds" line each. The labels decide; they are never printed
# (they are a repo variable's value). gh's jq does the date arithmetic. The
# name crosses jq as base64, so no byte in it can split a row or a field, and
# is decoded here with every byte outside printable ASCII made a space, so
# what reaches the terminal is plain text. A job is busy, not down, while a
# sibling in the same run is in progress on a runner and asked for every
# label it asks for: `macos` and `ios` share one runner and serialize, so one
# of them always waits for the other (rr-928-review1-triage-1). Four limits,
# read from this code and docs/build/ci-runners.md, not measured
# (rr-928-fix1-precheck-1): on a pool of several runners (the guest pool has
# four), members that are down are not named while one of them serves a
# sibling of the run; the line names a pool with no runner serving the run.
# Only siblings in the same run count, so a job waiting behind another run's
# job on a one-runner pool (two queue entries building) is named. The wait
# counts from the job's creation, so a sweep that reads the jobs after a
# sibling ends and before the waiting job gets its runner names it once, with
# its whole wait, on a runner that is up. A runner that dies mid-job keeps its
# job in progress, and so the jobs behind it held, until GitHub gives up on
# that runner (a timeout not measured here). (rr-928-delta1-triage-1)
self_hosted_stalls() {
  local rows name64 status runner labels waited busy="" sib rest l all held
  rows="$(gh api "repos/{owner}/{repo}/actions/runs/$1/jobs?per_page=100" \
    --jq '.jobs[] | [(.name | @base64), .status, (.runner_name // ""), (.labels | join(",")),
         (now - (.created_at | fromdateiso8601) | floor | tostring)] | join("\u001f")' 2>/dev/null)" || return 0
  while IFS=$'\037' read -r name64 status runner labels waited; do
    [[ "$status" == in_progress && -n "$runner" ]] && busy+="$labels"$'\n'
  done <<<"$rows"
  while IFS=$'\037' read -r name64 status runner labels waited; do
    [[ "$status" == queued && -z "$runner" && "$waited" =~ ^[0-9]+$ ]] || continue
    [[ "$labels" =~ ^(ubuntu|windows|macos)-[^,]*(,(ubuntu|windows|macos)-[^,]*)*$ ]] && continue
    [[ "$waited" -ge "$stall" ]] || continue
    held=0
    while IFS= read -r sib; do
      [[ -n "$sib" ]] || continue
      all=1 rest="$labels,"
      while [[ -n "$rest" ]]; do
        l="${rest%%,*}" rest="${rest#*,}"
        [[ ",$sib," == *",$l,"* ]] || { all=0; break; }
      done
      [[ "$all" -eq 1 ]] && { held=1; break; }
    done <<<"$busy"
    [[ "$held" -eq 1 ]] && continue
    printf '%s\037%s\n' "$(printf '%s' "$name64" | base64 -d 2>/dev/null | LC_ALL=C tr -c ' -~' ' ')" "$waited"
  done <<<"$rows"
  return 0
}

last=""
reported=""
absent=0
failures=0
started="$(date +%s)"
# One interval, unless the deadline has passed: checked before every wait,
# a failed sweep's included. A wait that would cross the deadline stops at it.
pause() {
  local elapsed=$(( $(date +%s) - started ))
  if [[ "$elapsed" -ge "$max_watch" ]]; then
    echo "gave up after ${elapsed}s (ENQUEUE_WATCH_MAX_SECS=${max_watch}) — #${pr}'s last-seen queue state:" \
      "${seen}; it may still merge: re-run with --resume to keep watching (it never enqueues)," \
      "or check it with \`gh pr view ${pr} --json state\`" >&2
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
  # Only on a sweep that goes on: a run with no conclusion shows its status
  # (GitHub's run statuses), which is when its jobs can still be waiting. A run
  # is read on every such sweep, so a job that starts waiting after another has
  # been reported is still seen; `reported` holds each run:job already named.
  case "${run#* }" in
    requested|queued|pending|waiting|in_progress)
      while IFS=$'\037' read -r job waited; do
        [[ -n "$waited" ]] || continue
        grep -Fxq -- "${run%% *}:${job}" <<<"$reported" && continue
        printf '%s  merge_group run %s: its %s job has waited %ss with no runner (ENQUEUE_STALL_SECS=%s); report only, nothing was changed\n' \
          "$(date -u +%H:%M:%SZ)" "${run%% *}" "$job" "$waited" "$stall"
        reported+="${run%% *}:${job}"$'\n'
      done < <(self_hosted_stalls "${run%% *}") ;;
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
