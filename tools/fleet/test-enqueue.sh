#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for enqueue.sh, with a PATH-shimmed `gh`, `sleep` and `date`
# (a virtual clock that only `sleep` advances). One row per thing the script
# decides: each usage error (no --head, no value, a prefix, an unknown
# argument, a non-canonical PR number, a bad ENQUEUE_POLL_SECS or
# ENQUEUE_WATCH_MAX_SECS, no gh), each read that must fail closed (the PR, a
# head that is not a full SHA, the queue before the enqueue), each refusal
# (a head from another repository or a null isCrossRepository, closed, draft,
# a base other than main, CONFLICTING, UNKNOWN, a null field,
# every merge state but CLEAN, a moved head, already queued), the enqueue
# itself — the fake must be sent the FULL head — a failed enqueue call (exit
# 4), a queued or merged PR watched again (--watch, --resume), --resume
# refusing a PR neither queued nor merged, and --watch's exits: merged, ejected,
# closed, a merge whose state lags its entry's removal, an entry that shows
# up a sweep late, a queue or PR state that cannot be read, and the deadline
# (set, reached on a failed sweep, cut short to, and the 3 h default), and the
# stall line: once per run and job at or past ENQUEUE_STALL_SECS (a job other
# than linux, two jobs in one run, a second job that starts waiting after the
# first was named, a job beside others that must not be named), silent below
# it, while a sibling in progress on a runner asked for all its labels, on
# hosted labels (ubuntu-, windows-, macos-), on a job with a runner or
# already started, on a wait that is not a whole number, on a run with no
# jobs, on a failed jobs read and on a concluded run (no jobs read at all),
# never printing the labels and printing a name's control bytes as spaces,
# and a bad ENQUEUE_STALL_SECS. The fake counts queue reads (the check before the PR's
# own state is read 1, each watch sweep one more); a scenario's `queue.N` /
# `state.N` / `run.N` / `jobs.N` answer from read N on until a higher N takes
# over. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/enqueue-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/nogh"

# Only the calls the script makes; anything else is a loud failure — recorded
# too, because the script deliberately ignores a failed merge_group run read,
# and an exit 99 there would pass unseen. `--jq` is gh's, so the fake answers
# with what the filter would have printed. The PR reads take any number, so a
# PR number the script should have refused reaches the queue check instead of
# failing as an unexpected call.
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
latest() {
  local reads k best=""
  reads="$(cat "$FAKE/reads")"
  for k in $(seq 0 "$reads"); do [ -e "$FAKE/$1.$k" ] && best="$FAKE/$1.$k"; done
  if [ -n "$best" ]; then cat "$best"; else printf '%s' "${2:-}"; fi
  return 0
}
case "$*" in
  'pr view '[0-9]*' --json id,state,isDraft,baseRefName,mergeable,mergeStateStatus,headRefOid,isCrossRepository,title --jq '*)
    if [ -e "$FAKE/prfail" ]; then cat "$FAKE/prfail" >&2; exit 1; fi
    # A gh-shaped object goes through the script's own --jq filter (the last
    # argument) with real jq, as gh does, so the filter's field order is tested.
    if [ -e "$FAKE/pr.json" ]; then jq -r "${@: -1}" "$FAKE/pr.json"; exit; fi
    # The stored row is unit-separated; a tab-separated filter (@tsv) gets
    # tabs, so a script reading tabs is tested on its own terms.
    case "$*" in
      *'@tsv'*) tr '\037' '\t' <"$FAKE/pr" ;;
      *) cat "$FAKE/pr" ;;
    esac ;;
  'api graphql -F owner={owner} -F name={repo} -f query=query'*'mergeQueue(branch:"main")'*)
    n=$(( $(cat "$FAKE/reads") + 1 )); echo "$n" >"$FAKE/reads"
    # `queuefail` holds the first read that fails; every later one fails too.
    # `queuefail_at` holds the one read that fails.
    if { [ -e "$FAKE/queuefail" ] && [ "$n" -ge "$(cat "$FAKE/queuefail")" ]; } \
      || { [ -e "$FAKE/queuefail_at" ] && [ "$n" -eq "$(cat "$FAKE/queuefail_at")" ]; }; then
      echo 'HTTP 502: Bad Gateway (https://api.github.com/graphql)' >&2; exit 1
    fi
    latest queue ;;
  'api graphql -f query=mutation'*'enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$oid})'*)
    for a in "$@"; do
      case "$a" in
        id=*) echo "${a#id=}" >"$FAKE/sent_id" ;;
        oid=*) echo "${a#oid=}" >"$FAKE/sent_oid" ;;
      esac
    done
    if [ -e "$FAKE/enqueue_fails" ]; then cat "$FAKE/enqueue_fails" >&2; exit 1; fi
    echo 'position 2, AWAITING_CHECKS' ;;
  # Without a state.N the PR stays OPEN. `statefail` = error: gh fails;
  # empty: gh succeeds and prints nothing.
  'pr view '[0-9]*' --json state --jq .state')
    case "$(cat "$FAKE/statefail" 2>/dev/null)" in
      error) echo 'HTTP 503: Service Unavailable' >&2; exit 1 ;;
      empty) exit 0 ;;
    esac
    latest state OPEN; echo ;;
  'run list --event merge_group --limit 100 --json databaseId,headBranch,status,conclusion --jq '*)
    latest run ;;
  # A run's jobs, as the filter prints them: one row per job, its name in
  # base64, then status, runner name, labels and seconds waited,
  # unit-separated; nothing for a run with no jobs. Each read records its run
  # id.
  'api repos/{owner}/{repo}/actions/runs/'*'/jobs?per_page=100 --jq .jobs[] | [(.name | @base64), '*)
    # The whole filter, not only this prefix: a filter that changes (fields
    # reordered, one dropped) no longer prints what these rows answer with.
    if [ "$4" != "$(cat "$FAKE/../jobs_filter")" ]; then
      echo "$*" >>"$FAKE/unexpected"; echo "fake gh: not the jobs filter the table pins" >&2; exit 99
    fi
    id="${2#repos/\{owner\}/\{repo\}/actions/runs/}"; echo "${id%%/*}" >>"$FAKE/jobs_read"
    if [ -e "$FAKE/jobsfail" ]; then echo 'HTTP 502: Bad Gateway' >&2; exit 1; fi
    latest jobs ;;
  *) echo "$*" >>"$FAKE/unexpected"; echo "fake gh: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
# The poll interval is recorded and added to the virtual clock, not slept, so
# a watch row runs at full speed with the real default (60) and the row can
# check every interval used. `date` answers only the two forms the script
# uses, from that clock.
cat >"$tmp/bin/sleep" <<'EOF'
#!/usr/bin/env bash
echo "$*" >>"$FAKE/slept"
echo $(( $(cat "$FAKE/clock" 2>/dev/null || echo 0) + $1 )) >"$FAKE/clock"
EOF
cat >"$tmp/bin/date" <<'EOF'
#!/usr/bin/env bash
c="$(cat "$FAKE/clock" 2>/dev/null || echo 0)"
case "$*" in
  +%s) echo "$c" ;;
  '-u +%H:%M:%SZ') printf '%02d:%02d:%02dZ\n' $(( c / 3600 )) $(( c % 3600 / 60 )) $(( c % 60 )) ;;
  *) echo "date $*" >>"$FAKE/unexpected"; echo "fake date: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/sleep" "$tmp/bin/date"
# The jobs filter enqueue.sh must send, byte for byte: its own copy here, so a
# change to the script's filter fails every row that reads jobs until the
# rows' answers (and this copy) follow it.
printf '%s' "$(cat <<'F'
.jobs[] | [(.name | @base64), .status, (.runner_name // ""), (.labels | join(",")),
         (now - (.created_at | fromdateiso8601) | floor | tostring)] | join("\u001f")
F
)" >"$tmp/jobs_filter"
# A PATH with no gh at all, for the row that needs one: only what the script
# runs before it looks for gh.
ln -s "$(command -v bash)" "$tmp/nogh/bash"
ln -s "$(command -v tr)" "$tmp/nogh/tr"

SHA=0123456789abcdef0123456789abcdef01234567
OTHER=deadbeefdeadbeefdeadbeefdeadbeefdeadbeef
US=$'\037'
fails=0
# row <name> <expected exit> <expected queue reads> <args> <needle>...
# <args> is everything after the script name, PR number included. A needle
# `once:TEXT` must appear on exactly one line (a watch prints only on change).
# A scenario with `want_oid` must enqueue exactly that oid with the PR's node
# id; one without must never call the enqueue mutation. `poll_secs` and
# `watch_max` set ENQUEUE_POLL_SECS and ENQUEUE_WATCH_MAX_SECS, and every
# interval the watch sleeps must equal the first (60 when unset), unless
# `want_slept` lists the exact waits, one a line. `no_gh` runs the script with
# no gh on PATH. `stall_secs` sets ENQUEUE_STALL_SECS. A needle `none:TEXT`
# must appear on no line. A scenario with `want_jobs` must read the jobs of
# exactly those runs, one a line in order (an empty file: no jobs read).
row() {
  local name="$1" want_exit="$2" want_reads="$3" args="$4"; shift 4
  local fake="$tmp/$name" out status reads pid killer needle poll max stall path="$tmp/bin:$PATH" verdict=PASS
  echo 0 >"$fake/reads"
  poll="$(cat "$fake/poll_secs" 2>/dev/null)"
  max="$(cat "$fake/watch_max" 2>/dev/null)"
  stall="$(cat "$fake/stall_secs" 2>/dev/null)"
  [ -e "$fake/no_gh" ] && path="$tmp/nogh"
  # shellcheck disable=SC2086 # the args column is word-split on purpose
  PATH="$path" FAKE="$fake" ENQUEUE_POLL_SECS="$poll" ENQUEUE_WATCH_MAX_SECS="$max" ENQUEUE_STALL_SECS="$stall" \
    "$here/enqueue.sh" $args >"$fake/out" 2>&1 &
  pid=$!
  # A watch that never decides is a failed row, not a hung table. The killer
  # is ended with the row and takes its own `sleep` with it (a plain
  # `( sleep 20; kill … ) &` leaves that sleep behind, holding the table's
  # stdout); macOS has no `timeout(1)`.
  ( trap 'kill "$s" 2>/dev/null; exit 0' TERM
    sleep 20 & s=$!
    wait "$s"; kill "$pid" 2>/dev/null ) >/dev/null 2>&1 &
  killer=$!
  wait "$pid"; status=$?
  kill "$killer" 2>/dev/null; wait "$killer" 2>/dev/null
  out="$(cat "$fake/out")"; reads="$(cat "$fake/reads")"
  if [ -e "$fake/unexpected" ]; then verdict="FAIL (unexpected call: $(head -n 1 "$fake/unexpected"))"
  elif [ "$status" -ne "$want_exit" ]; then verdict="FAIL (exit $status, expected $want_exit)"
  elif [ "$reads" -ne "$want_reads" ]; then verdict="FAIL (decided at queue read $reads, expected $want_reads)"
  elif [ -e "$fake/want_oid" ]; then
    if [ "$(cat "$fake/sent_oid" 2>/dev/null)" != "$(cat "$fake/want_oid")" ]; then
      verdict="FAIL (enqueued oid '$(cat "$fake/sent_oid" 2>/dev/null)', expected the full head)"
    elif [ "$(cat "$fake/sent_id" 2>/dev/null)" != PR_kwDOtest ]; then
      verdict="FAIL (enqueued node id '$(cat "$fake/sent_id" 2>/dev/null)', expected PR_kwDOtest)"
    fi
  elif [ -e "$fake/sent_oid" ]; then verdict="FAIL (called the enqueue mutation; this row must not)"
  fi
  # The waits are checked on their own, after the enqueue checks, so a row
  # that pins its waits still has its oid and node id checked.
  if [ "$verdict" = PASS ]; then
    if [ -e "$fake/want_slept" ]; then
      [ "$(cat "$fake/slept" 2>/dev/null)" = "$(cat "$fake/want_slept")" ] \
        || verdict="FAIL (slept $(tr '\n' ' ' <"$fake/slept" 2>/dev/null)between sweeps, expected $(tr '\n' ' ' <"$fake/want_slept"))"
    elif [ -e "$fake/slept" ] && grep -qvxF -- "${poll:-60}" "$fake/slept"; then
      verdict="FAIL (slept $(sort -u "$fake/slept" | tr '\n' ' ')between sweeps, expected ${poll:-60})"
    fi
  fi
  if [ "$verdict" = PASS ] && [ -e "$fake/want_jobs" ] \
    && [ "$(cat "$fake/jobs_read" 2>/dev/null)" != "$(cat "$fake/want_jobs")" ]; then
    verdict="FAIL (read the jobs of runs '$(tr '\n' ' ' <"$fake/jobs_read" 2>/dev/null)', expected '$(tr '\n' ' ' <"$fake/want_jobs")')"
  fi
  if [ "$verdict" = PASS ]; then
    for needle in "$@"; do
      case "$needle" in
        once:*)
          if [ "$(grep -Fc -- "${needle#once:}" <<<"$out")" -ne 1 ]; then
            verdict="FAIL (not on exactly one line: ${needle#once:})"; break
          fi ;;
        none:*)
          if grep -Fq -- "${needle#none:}" <<<"$out"; then
            verdict="FAIL (present, must not be: ${needle#none:})"; break
          fi ;;
        *) grep -Fq -- "$needle" <<<"$out" || { verdict="FAIL (missing: $needle)"; break; } ;;
      esac
    done
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$out"; fi
}
scenario() { mkdir -p "$tmp/$1"; }
put() { printf '%b' "$3" >"$tmp/$1/$2"; }
# pr <scenario> <state> <isDraft> <base> <mergeable> <mergeStateStatus> [head]
# [isCrossRepository]: the one PR read, as the script's filter prints it
# (unit-separated; a null field is empty, so an explicit '' is a null
# isCrossRepository; unset is false).
pr() {
  local IFS="$US" fields=(PR_kwDOtest "$2" "$3" "$4" "$5" "$6" "${7:-$SHA}" "${8-false}" 'tools(fleet): a title')
  printf '%s\n' "${fields[*]}" >"$tmp/$1/pr"
}
ok_pr() { scenario "$1"; pr "$1" OPEN false main MERGEABLE CLEAN; }

# --- usage: exit 2 before anything is read ---------------------------------

# The operator approves a head; an unpinned enqueue has no opt-out.
ok_pr head-missing
row head-missing 2 0 '1' '--head is required' 'usage:'

ok_pr head-no-value
row head-no-value 2 0 '1 --head' '--head needs a value'

# A prefix of any length can be ground for by someone who can push.
ok_pr head-prefix
row head-prefix 2 0 '1 --head 0123456789ab' 'must be the full 40-hex-digit SHA you approved: 0123456789ab'

ok_pr unknown-arg
row unknown-arg 2 0 "1 --head $SHA --frobnicate" 'unknown argument: --frobnicate'

# `01` while #1 is queued would not match `^#1:` and would be enqueued again.
ok_pr pr-leading-zero
put pr-leading-zero queue.1 '#1:1:QUEUED\n'
row pr-leading-zero 2 0 "01 --head $SHA" 'not a PR number: 01'

ok_pr poll-secs-zero
put poll-secs-zero poll_secs '0'
row poll-secs-zero 2 0 "1 --head $SHA --watch" 'ENQUEUE_POLL_SECS must be a positive integer'

ok_pr watch-max-invalid
put watch-max-invalid watch_max '3h'
row watch-max-invalid 2 0 "1 --head $SHA --watch" 'ENQUEUE_WATCH_MAX_SECS must be a positive integer'

ok_pr watch-max-zero
put watch-max-zero watch_max '0'
row watch-max-zero 2 0 "1 --head $SHA --watch" 'ENQUEUE_WATCH_MAX_SECS must be a positive integer of seconds: 0'

# Bash arithmetic would read 010 as octal 8.
ok_pr watch-max-octal
put watch-max-octal watch_max '010'
row watch-max-octal 2 0 "1 --head $SHA --watch" 'ENQUEUE_WATCH_MAX_SECS must be a positive integer of seconds: 010'

ok_pr stall-secs-octal
put stall-secs-octal stall_secs '010'
row stall-secs-octal 2 0 "1 --head $SHA --watch" 'ENQUEUE_STALL_SECS must be a positive integer of seconds: 010'

ok_pr gh-missing
put gh-missing no_gh ''
row gh-missing 2 0 "1 --head $SHA" 'gh is not installed'

# --- reads that must fail closed --------------------------------------------

scenario pr-unreadable
put pr-unreadable prfail 'GraphQL: Could not resolve to a PullRequest with the number of 1. (repository.pullRequest)\n'
# It stops at the failed read: the head check after it would refuse an empty
# row too, and must not be what this row sees.
row pr-unreadable 2 0 "1 --head $SHA" 'cannot read #1: GraphQL: Could not resolve to a PullRequest' 'none:not a full SHA'

# A head that is not 40 hex digits can never be a valid expectedHeadOid.
scenario head-not-full
pr head-not-full OPEN false main MERGEABLE CLEAN 0123456789ab
row head-not-full 2 0 "1 --head $SHA" 'the head GitHub returned is not a full SHA: 0123456789ab'

# A queue that cannot be read (or is null: no queue on main) is no answer to
# "is it already queued?", so nothing is enqueued.
ok_pr queue-unreadable
put queue-unreadable queuefail '1\n'
row queue-unreadable 2 1 "1 --head $SHA" "cannot read main's merge queue: HTTP 502"

# --- refusals: exit 1, nothing enqueued --------------------------------------

# A fork's pull request, or one GitHub does not say is from this repository,
# is refused before the queue is read.
scenario cross-repo
pr cross-repo OPEN false main MERGEABLE CLEAN "$SHA" true
row cross-repo 1 0 "1 --head $SHA" "#1's head is not a branch of this repository (isCrossRepository true)" 'never enqueued'

scenario cross-repo-null
pr cross-repo-null OPEN false main MERGEABLE CLEAN "$SHA" ''
row cross-repo-null 1 0 "1 --head $SHA" '(isCrossRepository <null>)'

# The read itself, through the script's filter: a fork titled "false" is still
# refused, so the field that is checked is isCrossRepository.
scenario cross-repo-json
printf '{"id":"PR_kwDOtest","state":"OPEN","isDraft":false,"baseRefName":"main","mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","headRefOid":"%s","isCrossRepository":true,"title":"false"}\n' "$SHA" >"$tmp/cross-repo-json/pr.json"
row cross-repo-json 1 0 "1 --head $SHA" '(isCrossRepository true)'
scenario same-repo-json
printf '{"id":"PR_kwDOtest","state":"OPEN","isDraft":false,"baseRefName":"main","mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","headRefOid":"%s","isCrossRepository":false,"title":"true"}\n' "$SHA" >"$tmp/same-repo-json/pr.json"
put same-repo-json queue ''
put same-repo-json want_oid "$SHA"
row same-repo-json 0 1 "1 --head $SHA" 'position 2'

scenario closed
pr closed CLOSED false main UNKNOWN UNKNOWN
row closed 1 1 "1 --head $SHA" '#1 is CLOSED, not OPEN' "head $SHA" '#1  tools(fleet): a title'

scenario draft
pr draft OPEN true main MERGEABLE DRAFT
row draft 1 1 "1 --head $SHA" 'a draft cannot be enqueued'

scenario not-main
pr not-main OPEN false release MERGEABLE CLEAN
row not-main 1 1 "1 --head $SHA" 'based on release'

scenario conflicting
pr conflicting OPEN false main CONFLICTING DIRTY
row conflicting 1 1 "1 --head $SHA" 'CONFLICTING, not MERGEABLE'

scenario mergeable-unknown
pr mergeable-unknown OPEN false main UNKNOWN UNKNOWN
row mergeable-unknown 1 1 "1 --head $SHA" 'UNKNOWN, not MERGEABLE: GitHub is still computing it'

# A null field must stay in its own slot. Read as tab-separated, the empty
# mergeable collapses and every later field shifts (merge state into
# mergeable, the head into merge state, the title into the head).
scenario null-field
pr null-field OPEN false main '' CLEAN
row null-field 1 1 "1 --head $SHA" '#1 is <null>, not MERGEABLE'

# Mergeable and its required checks green, a check that is not required red
# or still running: refused by choice, and the reason says so.
scenario unstable
pr unstable OPEN false main MERGEABLE UNSTABLE
row unstable 1 1 "1 --head $SHA" 'UNSTABLE, not CLEAN: a check that is not required failed or is still running'

# A required check (ci-gate) still running or red.
scenario not-clean
pr not-clean OPEN false main MERGEABLE BLOCKED
row not-clean 1 1 "1 --head $SHA" "BLOCKED, not CLEAN: a required check (ci-gate) has not passed, the maintainer's approval is missing"

scenario behind
pr behind OPEN false main MERGEABLE BEHIND
row behind 1 1 "1 --head $SHA" 'BEHIND, not CLEAN: the head is behind main'

# The rest of the merge-state arms, each reached with mergeable MERGEABLE and
# isDraft false so no earlier check refuses first.
scenario dirty
pr dirty OPEN false main MERGEABLE DIRTY
row dirty 1 1 "1 --head $SHA" 'DIRTY, not CLEAN: it conflicts with main'

scenario has-hooks
pr has-hooks OPEN false main MERGEABLE HAS_HOOKS
row has-hooks 1 1 "1 --head $SHA" 'HAS_HOOKS, not CLEAN: mergeable and green, but pre-receive hooks apply'

scenario merge-state-draft
pr merge-state-draft OPEN false main MERGEABLE DRAFT
row merge-state-draft 1 1 "1 --head $SHA" 'DRAFT, not CLEAN: it is a draft'

scenario merge-state-unknown
pr merge-state-unknown OPEN false main MERGEABLE UNKNOWN
row merge-state-unknown 1 1 "1 --head $SHA" 'UNKNOWN, not CLEAN: GitHub is still computing it'

# A state GitHub adds later is refused, never enqueued.
scenario merge-state-new
pr merge-state-new OPEN false main MERGEABLE SOMETHING_NEW
row merge-state-new 1 1 "1 --head $SHA" 'SOMETHING_NEW, not CLEAN: a state this script does not know'

# The head moved after the operator approved $OTHER.
ok_pr head-mismatch
row head-mismatch 1 0 "1 --head $OTHER" "head is $SHA, not the approved $OTHER"

ok_pr already-queued
put already-queued queue.1 '#7:1:AWAITING_CHECKS\n#1:2:QUEUED\n'
row already-queued 1 1 "1 --head $SHA" 'already in the merge queue (#1:2:QUEUED)' 'or pass --resume to watch it'

# With --watch, a PR already queued at the approved head is watched, not
# enqueued again, and its merge state (BLOCKED here) is not a refusal: what a
# queued PR's merge state reads is not something this script relies on.
scenario already-queued-watch
pr already-queued-watch OPEN false main MERGEABLE BLOCKED
put already-queued-watch queue.1 '#1:2:QUEUED\n'
put already-queued-watch state.3 'MERGED'
row already-queued-watch 0 3 "1 --head $SHA --watch" \
  'already in the merge queue at the approved head (#1:2:QUEUED); watching it' 'MERGED #1 after 60s'

# A watch picked back up after exit 3 or 4 finds the PR merged: 0, not the
# "not OPEN" refusal, and without reading the queue. Without --watch a merged
# PR is still refused (the `closed` row's path).
scenario already-merged-watch
pr already-merged-watch MERGED false main UNKNOWN UNKNOWN
row already-merged-watch 0 0 "1 --head $SHA --watch" 'MERGED #1 at the approved head (before this run)'

# --resume watches a queued PR like --watch, and ends at once on a merged one.
scenario resume-queued
pr resume-queued OPEN false main MERGEABLE BLOCKED
put resume-queued queue.1 '#1:2:QUEUED\n'
put resume-queued state.3 'MERGED'
row resume-queued 0 3 "1 --head $SHA --resume" \
  'already in the merge queue at the approved head (#1:2:QUEUED); watching it' 'MERGED #1 after 60s'

scenario resume-merged
pr resume-merged MERGED false main UNKNOWN UNKNOWN
row resume-merged 0 0 "1 --head $SHA --resume" 'MERGED #1 at the approved head (before this run)'

# A green PR that is neither queued nor merged (ejected since the last run, or
# never queued) is refused. Never an enqueue: an entry that left the queue goes
# back only after the cause was read.
ok_pr resume-not-queued
row resume-not-queued 1 1 "1 --head $SHA --resume" \
  'not in the merge queue and has not merged; enqueueing it again is a new enqueue: see docs/build/agent-workflow.md for when that is allowed'

scenario already-merged
pr already-merged MERGED false main UNKNOWN UNKNOWN
row already-merged 1 1 "1 --head $SHA" '#1 is MERGED, not OPEN'

# --- the enqueue ------------------------------------------------------------

# #12 and #10 in the queue are not #1.
ok_pr enqueue
put enqueue queue.1 '#12:1:AWAITING_CHECKS\n#10:2:QUEUED\n'
put enqueue want_oid "$SHA\n"
row enqueue 0 1 "1 --head $SHA" \
  '= the approved --head' "ENQUEUED #1 at $SHA: position 2, AWAITING_CHECKS" \
  'keep the branch until #1 shows MERGED'

# A SHA pasted in upper case is the same SHA.
ok_pr enqueue-uppercase-head
put enqueue-uppercase-head want_oid "$SHA\n"
row enqueue-uppercase-head 0 1 '1 --head 0123456789ABCDEF0123456789ABCDEF01234567' \
  '= the approved --head' "ENQUEUED #1 at $SHA"

# GitHub refusing (the head moved between the read and the call) and a lost
# response look the same here; neither may claim more than "failed", and the
# exit is 4 (outcome unknown), not 1 (refused, nothing happened).
ok_pr enqueue-call-fails
put enqueue-call-fails want_oid "$SHA\n"
put enqueue-call-fails enqueue_fails 'GraphQL: expected head oid does not match the current head oid (enqueuePullRequest)\n'
row enqueue-call-fails 4 1 "1 --head $SHA" \
  'the enqueue call failed: GraphQL: expected head oid does not match' 'whether #1 is queued is unknown: re-run with --resume'

# --- --watch ----------------------------------------------------------------

# Two identical sweeps print one line; the merge ends it with 0; every sweep
# waits the default 60 s.
ok_pr watch-merged
put watch-merged want_oid "$SHA\n"
put watch-merged queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-merged run.2 '901 in_progress\n'
put watch-merged queue.4 ''
put watch-merged state.4 'MERGED'
put watch-merged run.4 '901 success\n'
row watch-merged 0 4 "1 --head $SHA --watch" \
  'once:state OPEN  queue #1:1:AWAITING_CHECKS  merge_group run 901 in_progress' \
  'state MERGED  queue (empty)  merge_group run 901 success' 'MERGED #1 after 120s'

ok_pr watch-poll-secs
put watch-poll-secs want_oid "$SHA\n"
put watch-poll-secs poll_secs '7'
put watch-poll-secs queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-poll-secs state.3 'MERGED'
row watch-poll-secs 0 3 "1 --head $SHA --watch" 'MERGED #1 after 7s'

# Out of the queue and still OPEN on two sweeps in a row.
ok_pr watch-ejected
put watch-ejected want_oid "$SHA\n"
put watch-ejected queue.2 '#7:1:AWAITING_CHECKS\n#1:2:AWAITING_CHECKS\n'
put watch-ejected queue.3 '#7:1:AWAITING_CHECKS\n'
row watch-ejected 1 4 "1 --head $SHA --watch" 're-reading once' 'left the queue without merging (ejected?)'

# The entry is gone a sweep before the PR reads MERGED: still a merge.
ok_pr watch-merge-lags
put watch-merge-lags want_oid "$SHA\n"
put watch-merge-lags queue.2 '#1:1:MERGEABLE\n'
put watch-merge-lags queue.3 ''
put watch-merge-lags state.4 'MERGED'
row watch-merge-lags 0 4 "1 --head $SHA --watch" 'MERGED #1 after'

# The first sweep does not show the new entry yet; it appears, then leaves
# once before the merge reads. An absence the entry's return interrupted does
# not count towards an ejection.
ok_pr watch-entry-late
put watch-entry-late want_oid "$SHA\n"
put watch-entry-late queue.3 '#1:1:QUEUED\n'
put watch-entry-late queue.4 ''
put watch-entry-late state.5 'MERGED'
row watch-entry-late 0 5 "1 --head $SHA --watch" 'MERGED #1 after'

ok_pr watch-closed
put watch-closed want_oid "$SHA\n"
put watch-closed queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-closed state.3 'CLOSED'
row watch-closed 1 3 "1 --head $SHA --watch" 'CLOSED without merging'

# A queue that cannot be read is no verdict — never an empty queue, which
# would read as an ejection.
ok_pr watch-queue-unreadable
put watch-queue-unreadable want_oid "$SHA\n"
put watch-queue-unreadable queuefail '2\n'
row watch-queue-unreadable 2 4 "1 --head $SHA --watch" 'a read failed (1/3): queue read: HTTP 502' 'no verdict is possible'

# Neither is a PR state that cannot be read, whether gh fails or prints
# nothing; the entry is still queued, so only the failed read can end it.
ok_pr watch-state-fails
put watch-state-fails want_oid "$SHA\n"
put watch-state-fails queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-state-fails statefail 'error'
row watch-state-fails 2 4 "1 --head $SHA --watch" 'a read failed (1/3): PR state read: HTTP 503' 'no verdict is possible'

ok_pr watch-state-empty
put watch-state-empty want_oid "$SHA\n"
put watch-state-empty queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-state-empty statefail 'empty'
row watch-state-empty 2 4 "1 --head $SHA --watch" 'a read failed (1/3): the PR state read returned nothing' 'no verdict is possible'

# Still queued at the deadline: exit 3, naming where the PR last stood. The
# sweeps at 0, 60 and 120 s read it; the third finds the deadline passed.
ok_pr watch-deadline
put watch-deadline want_oid "$SHA\n"
put watch-deadline watch_max '120'
put watch-deadline queue.2 '#1:1:AWAITING_CHECKS\n'
row watch-deadline 3 4 "1 --head $SHA --watch" \
  "gave up after 120s (ENQUEUE_WATCH_MAX_SECS=120) — #1's last-seen queue state: #1:1:AWAITING_CHECKS"

# The deadline is checked before a failed sweep's wait too: the sweep at 60 s
# fails, and the watch ends there rather than one interval later.
ok_pr watch-deadline-on-failed-read
put watch-deadline-on-failed-read want_oid "$SHA\n"
put watch-deadline-on-failed-read watch_max '60'
put watch-deadline-on-failed-read queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-deadline-on-failed-read queuefail_at '3\n'
row watch-deadline-on-failed-read 3 3 "1 --head $SHA --watch" \
  'a read failed (1/3): queue read: HTTP 502' "gave up after 60s (ENQUEUE_WATCH_MAX_SECS=60) — #1's last-seen queue state: #1:1:AWAITING_CHECKS"

# An interval that does not divide the deadline: the second wait is cut to
# the 300 s left, and the watch ends at 900 s, not 1200.
ok_pr watch-deadline-cut-short
put watch-deadline-cut-short want_oid "$SHA\n"
put watch-deadline-cut-short poll_secs '600'
put watch-deadline-cut-short watch_max '900'
put watch-deadline-cut-short want_slept '600\n300'
put watch-deadline-cut-short queue.2 '#1:1:AWAITING_CHECKS\n'
row watch-deadline-cut-short 3 4 "1 --head $SHA --watch" \
  "gave up after 900s (ENQUEUE_WATCH_MAX_SECS=900)" 'gh pr view 1 --json state' 're-run with --resume to keep watching (it never enqueues)'

# The default is 3 h. At a 600 s poll that is 19 sweeps (0 … 10800 s) plus
# the pre-enqueue read; the 60 s default would take 181 sweeps, about 8 s of
# real time against the row's 20 s killer.
ok_pr watch-deadline-default
put watch-deadline-default want_oid "$SHA\n"
put watch-deadline-default poll_secs '600'
put watch-deadline-default queue.2 '#1:3:QUEUED\n'
row watch-deadline-default 3 20 "1 --head $SHA --watch" \
  "gave up after 10800s (ENQUEUE_WATCH_MAX_SECS=10800) — #1's last-seen queue state: #1:3:QUEUED"

# --- the stall line: report only ---------------------------------------------

# jobs <scenario> <N> <name> <status> <runner name> <labels> <seconds waited>:
# one job, as the jobs filter prints it, added to what the jobs read answers
# from queue read N on. The labels are made up; the script never prints them.
jobs() {
  local IFS="$US" f=("$(printf '%s' "$3" | base64 | tr -d '\n')" "$4" "$5" "$6" "$7")
  printf '%s\n' "${f[*]}" >>"$tmp/$1/jobs.$2"
}
# A queue run in progress at sweep 2 (read 2) whose PR merges at sweep 3.
stall_pr() {
  ok_pr "$1"
  put "$1" want_oid "$SHA\n"
  put "$1" queue.2 '#1:1:AWAITING_CHECKS\n'
  put "$1" run.2 '901 in_progress\n'
  put "$1" state.3 'MERGED'
}
STALL='job has waited'

# Past the 300 s default: one line naming the run, the job and the wait. The
# run is read again on the next sweep, and the job is not named again; the
# exit is the merge's.
stall_pr watch-stall-fires
put watch-stall-fires state.3 'OPEN'
put watch-stall-fires state.4 'MERGED'
jobs watch-stall-fires 2 linux queued '' pool-a 412
jobs watch-stall-fires 3 linux queued '' pool-a 472
put watch-stall-fires want_jobs '901\n901'
row watch-stall-fires 0 4 "1 --head $SHA --watch" 'none:a read failed' \
  "once:$STALL" 'merge_group run 901: its linux job has waited 412s with no runner (ENQUEUE_STALL_SECS=300); report only' \
  'MERGED #1 after 120s'

# A second run (an entry re-built) gets its own line.
stall_pr watch-stall-new-run
put watch-stall-new-run state.3 'OPEN'
put watch-stall-new-run run.3 '902 in_progress\n'
put watch-stall-new-run state.4 'MERGED'
jobs watch-stall-new-run 2 linux queued '' pool-a 412
jobs watch-stall-new-run 3 linux queued '' pool-a 330
put watch-stall-new-run want_jobs '901\n902'
row watch-stall-new-run 0 4 "1 --head $SHA --watch" \
  'merge_group run 901: its linux job has waited 412s' 'merge_group run 902: its linux job has waited 330s'

# Any job, not only linux: a windows job on its self-hosted runner's labels.
stall_pr watch-stall-windows-job
jobs watch-stall-windows-job 2 windows queued '' win-pool 412
put watch-stall-windows-job want_jobs '901'
row watch-stall-windows-job 0 3 "1 --head $SHA --watch" "once:$STALL" \
  'merge_group run 901: its windows job has waited 412s with no runner'

# Two jobs waiting in one run: one line each, each once over two sweeps.
stall_pr watch-stall-two-jobs
put watch-stall-two-jobs state.3 'OPEN'
put watch-stall-two-jobs state.4 'MERGED'
jobs watch-stall-two-jobs 2 linux queued '' pool-a 412
jobs watch-stall-two-jobs 2 macos queued '' mac-pool 500
jobs watch-stall-two-jobs 3 linux queued '' pool-a 472
jobs watch-stall-two-jobs 3 macos queued '' mac-pool 560
put watch-stall-two-jobs want_jobs '901\n901'
row watch-stall-two-jobs 0 4 "1 --head $SHA --watch" \
  'once:its linux job has waited' 'once:its macos job has waited' \
  'its linux job has waited 412s' 'its macos job has waited 500s'

# A job that crosses the threshold a sweep after another job in the SAME run
# was named still gets its line.
stall_pr watch-stall-second-job-later
put watch-stall-second-job-later state.3 'OPEN'
put watch-stall-second-job-later state.4 'MERGED'
jobs watch-stall-second-job-later 2 linux queued '' pool-a 412
jobs watch-stall-second-job-later 2 ios queued '' mac-pool 250
jobs watch-stall-second-job-later 3 linux queued '' pool-a 472
jobs watch-stall-second-job-later 3 ios queued '' mac-pool 310
put watch-stall-second-job-later want_jobs '901\n901'
row watch-stall-second-job-later 0 4 "1 --head $SHA --watch" \
  'once:its linux job has waited' 'its linux job has waited 412s' 'once:its ios job has waited 310s'

# Busy, not down: a sibling in progress on a runner asked for every label
# the waiting job asks for (macos and ios share one runner and serialize).
stall_pr watch-stall-sibling-busy
jobs watch-stall-sibling-busy 2 macos in_progress 'runner-mac' 'self-hosted,proxenos-ci,macos,arm64' 900
jobs watch-stall-sibling-busy 2 ios queued '' 'self-hosted,proxenos-ci,macos,arm64' 900
put watch-stall-sibling-busy want_jobs '901'
row watch-stall-sibling-busy 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

# The same for linux-app-check beside a running linux on the guest pool's label.
stall_pr watch-stall-sibling-linux-app
jobs watch-stall-sibling-linux-app 2 linux in_progress 'runner-guest' 'linux-vm' 900
jobs watch-stall-sibling-linux-app 2 linux-app-check queued '' 'linux-vm' 900
put watch-stall-sibling-linux-app want_jobs '901'
row watch-stall-sibling-linux-app 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

# No sibling holds ios's runner: one finished on its labels, one running on
# other labels. ios is named.
stall_pr watch-stall-sibling-none
jobs watch-stall-sibling-none 2 macos completed 'runner-mac' 'self-hosted,proxenos-ci,macos,arm64' 900
jobs watch-stall-sibling-none 2 linux in_progress 'runner-guest' 'linux-vm' 900
jobs watch-stall-sibling-none 2 ios queued '' 'self-hosted,proxenos-ci,macos,arm64' 900
put watch-stall-sibling-none want_jobs '901'
row watch-stall-sibling-none 0 3 "1 --head $SHA --watch" "once:$STALL" 'its ios job has waited 900s'

# A running sibling that asked for only some of the waiting job's labels does
# not hold it: every label must be among the sibling's (rr-928-fix1-precheck-1).
stall_pr watch-stall-sibling-partial
jobs watch-stall-sibling-partial 2 macos in_progress 'runner-mac' 'self-hosted,proxenos-ci,macos' 900
jobs watch-stall-sibling-partial 2 ios queued '' 'self-hosted,proxenos-ci,ios' 900
put watch-stall-sibling-partial want_jobs '901'
row watch-stall-sibling-partial 0 3 "1 --head $SHA --watch" "once:$STALL" 'its ios job has waited 900s'

# A sibling in progress with no runner named holds nothing.
stall_pr watch-stall-sibling-no-runner
jobs watch-stall-sibling-no-runner 2 macos in_progress '' 'self-hosted,proxenos-ci,macos,arm64' 900
jobs watch-stall-sibling-no-runner 2 ios queued '' 'self-hosted,proxenos-ci,macos,arm64' 900
put watch-stall-sibling-no-runner want_jobs '901'
row watch-stall-sibling-no-runner 0 3 "1 --head $SHA --watch" "once:$STALL" 'its ios job has waited 900s'

# Only the job that is waiting is named: not one on hosted labels, one with a
# runner, or one below the threshold, in the same run.
stall_pr watch-stall-mixed-run
jobs watch-stall-mixed-run 2 factor-helper queued '' 'ubuntu-latest' 900
jobs watch-stall-mixed-run 2 linux-app-check queued '' pool-a 900
jobs watch-stall-mixed-run 2 windows queued 'runner-1' win-pool 900
jobs watch-stall-mixed-run 2 macos queued '' mac-pool 299
put watch-stall-mixed-run want_jobs '901'
row watch-stall-mixed-run 0 3 "1 --head $SHA --watch" "once:$STALL" \
  'its linux-app-check job has waited 900s' 'none:factor-helper' 'none:its windows job' 'none:its macos job'

# The labels decide and are never printed.
stall_pr watch-stall-labels-unprinted
jobs watch-stall-labels-unprinted 2 linux queued '' 'self-hosted,guest-pool-label' 900
put watch-stall-labels-unprinted want_jobs '901'
row watch-stall-labels-unprinted 0 3 "1 --head $SHA --watch" "once:$STALL" 'its linux job has waited 900s' \
  'none:guest-pool-label' 'none:self-hosted'

# A name's bytes outside printable ASCII print as spaces: an escape sequence,
# a newline, the unit separator and a C1 control (U+009B, 0xC2 0x9B) reach
# the terminal as plain text. The C1 control's two bytes are the two spaces
# before `e` (a lone 0xC2 cannot be a grep needle in a UTF-8 locale).
stall_pr watch-stall-control-chars
jobs watch-stall-control-chars 2 $'a\033[2Jb\nc\037d\302\233e' queued '' pool-a 900
put watch-stall-control-chars want_jobs '901'
row watch-stall-control-chars 0 3 "1 --head $SHA --watch" "once:$STALL" \
  'its a [2Jb c d  e job has waited 900s' "none:"$'\033'

# "Or longer": the wait at exactly the threshold fires.
stall_pr watch-stall-at-threshold
jobs watch-stall-at-threshold 2 linux queued '' pool-a 300
put watch-stall-at-threshold want_jobs '901'
row watch-stall-at-threshold 0 3 "1 --head $SHA --watch" "once:$STALL" 'has waited 300s with no runner'

stall_pr watch-stall-below
jobs watch-stall-below 2 linux queued '' pool-a 299
put watch-stall-below want_jobs '901'
row watch-stall-below 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

stall_pr watch-stall-threshold
put watch-stall-threshold stall_secs '900'
jobs watch-stall-threshold 2 linux queued '' pool-a 899
put watch-stall-threshold want_jobs '901'
row watch-stall-threshold 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

stall_pr watch-stall-hosted
jobs watch-stall-hosted 2 linux queued '' 'ubuntu-latest' 900
put watch-stall-hosted want_jobs '901'
row watch-stall-hosted 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

# One label that is not a hosted image name is enough.
stall_pr watch-stall-mixed-labels
jobs watch-stall-mixed-labels 2 linux queued '' 'ubuntu-latest,pool-a' 900
put watch-stall-mixed-labels want_jobs '901'
row watch-stall-mixed-labels 0 3 "1 --head $SHA --watch" "once:$STALL"

stall_pr watch-stall-assigned
jobs watch-stall-assigned 2 linux queued 'runner-1' pool-a 900
put watch-stall-assigned want_jobs '901'
row watch-stall-assigned 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

stall_pr watch-stall-started
jobs watch-stall-started 2 linux in_progress '' pool-a 900
put watch-stall-started want_jobs '901'
row watch-stall-started 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

# The other hosted image names are hosted too.
stall_pr watch-stall-hosted-windows
jobs watch-stall-hosted-windows 2 windows queued '' 'windows-latest' 900
put watch-stall-hosted-windows want_jobs '901'
row watch-stall-hosted-windows 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

stall_pr watch-stall-hosted-macos
jobs watch-stall-hosted-macos 2 macos queued '' 'macos-15' 900
put watch-stall-hosted-macos want_jobs '901'
row watch-stall-hosted-macos 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

# A wait that is not a whole number of seconds never reaches the comparison.
stall_pr watch-stall-bad-wait
jobs watch-stall-bad-wait 2 linux queued '' pool-a '12:00'
put watch-stall-bad-wait want_jobs '901'
row watch-stall-bad-wait 0 3 "1 --head $SHA --watch" "none:$STALL" 'none:syntax error' 'MERGED #1 after 60s'

# A run with no jobs: the filter prints nothing, and nothing is said.
stall_pr watch-stall-no-jobs
put watch-stall-no-jobs want_jobs '901'
row watch-stall-no-jobs 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

# A jobs read that fails is "none": no line, no failed-read count, the same
# exit and sweeps as without it.
stall_pr watch-stall-read-fails
put watch-stall-read-fails jobsfail ''
jobs watch-stall-read-fails 2 linux queued '' pool-a 900
put watch-stall-read-fails want_jobs '901'
row watch-stall-read-fails 0 3 "1 --head $SHA --watch" "none:$STALL" 'none:a read failed' 'none:HTTP 502' \
  'MERGED #1 after 60s'

# A concluded run's jobs are never read.
stall_pr watch-stall-concluded
put watch-stall-concluded run.2 '901 failure\n'
jobs watch-stall-concluded 2 linux queued '' pool-a 900
put watch-stall-concluded want_jobs ''
row watch-stall-concluded 0 3 "1 --head $SHA --watch" "none:$STALL" 'MERGED #1 after 60s'

if [ "$fails" -ne 0 ]; then echo "test-enqueue: $fails row(s) FAILED"; exit 1; fi
echo 'test-enqueue: every row PASSED'
