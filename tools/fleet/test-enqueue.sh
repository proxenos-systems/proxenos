#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for enqueue.sh, with a PATH-shimmed `gh` and `sleep`. One row
# per thing the script decides: each usage error (no --head, a short one, a
# non-canonical PR number, a bad ENQUEUE_POLL_SECS), each refusal (closed,
# draft, a base other than main, CONFLICTING, UNKNOWN, not CLEAN, a moved
# head, already queued), each read that must fail closed (the PR, a head that
# is not a full SHA, the queue before the enqueue), the enqueue itself — the
# fake must be sent the FULL head even when --head was a prefix — a failed
# enqueue call, and --watch's exits: merged, ejected, closed, a merge whose
# state lags its entry's removal, an entry that shows up a sweep late, and a
# queue or PR state that cannot be read. The fake counts queue reads (the
# pre-enqueue check is read 1, each watch sweep one more); a scenario's
# `queue.N` / `state.N` / `run.N` answer from read N on until a higher N takes
# over. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/enqueue-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"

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
  'pr view '[0-9]*' --json id,state,isDraft,baseRefName,mergeable,mergeStateStatus,headRefOid,title --jq '*)
    if [ -e "$FAKE/prfail" ]; then cat "$FAKE/prfail" >&2; exit 1; fi
    cat "$FAKE/pr" ;;
  'api graphql -F owner={owner} -F name={repo} -f query=query'*'mergeQueue(branch:"main")'*)
    n=$(( $(cat "$FAKE/reads") + 1 )); echo "$n" >"$FAKE/reads"
    # `queuefail` holds the first read that fails; every later one fails too.
    if [ -e "$FAKE/queuefail" ] && [ "$n" -ge "$(cat "$FAKE/queuefail")" ]; then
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
  'run list --event merge_group --limit 20 --json databaseId,headBranch,status,conclusion --jq '*)
    latest run ;;
  *) echo "$*" >>"$FAKE/unexpected"; echo "fake gh: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
# The poll interval is recorded, not slept, so a watch row runs at full speed
# with the real default (60) and the row can check every interval used.
cat >"$tmp/bin/sleep" <<'EOF'
#!/usr/bin/env bash
echo "$*" >>"$FAKE/slept"
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/sleep"

SHA=0123456789abcdef0123456789abcdef01234567
H=0123456789ab
fails=0
# row <name> <expected exit> <expected queue reads> <args> <needle>...
# <args> is everything after the script name, PR number included. A needle
# `once:TEXT` must appear on exactly one line (a watch prints only on change).
# A scenario with `want_oid` must enqueue exactly that oid with the PR's node
# id; one without must never call the enqueue mutation. `poll_secs` sets
# ENQUEUE_POLL_SECS, and every interval the watch sleeps must equal it (60
# when unset).
row() {
  local name="$1" want_exit="$2" want_reads="$3" args="$4"; shift 4
  local fake="$tmp/$name" out status reads pid killer needle poll verdict=PASS
  echo 0 >"$fake/reads"
  poll="$(cat "$fake/poll_secs" 2>/dev/null)"
  # shellcheck disable=SC2086 # the args column is word-split on purpose
  PATH="$tmp/bin:$PATH" FAKE="$fake" ENQUEUE_POLL_SECS="$poll" "$here/enqueue.sh" $args >"$fake/out" 2>&1 &
  pid=$!
  # A watch that never decides is a failed row, not a hung table. The killer
  # is reaped with the row, so it cannot outlive it and hit a recycled pid.
  # Its orphaned `sleep` does outlive it, so it must not hold the table's
  # stdout: a reader on a pipe would wait for every row's 20 s to run out.
  ( sleep 20; kill "$pid" 2>/dev/null ) >/dev/null 2>&1 &
  killer=$!
  wait "$pid"; status=$?
  kill "$killer" 2>/dev/null; wait "$killer" 2>/dev/null
  out="$(cat "$fake/out")"; reads="$(cat "$fake/reads")"
  if [ -e "$fake/unexpected" ]; then verdict="FAIL (unexpected gh call: $(head -n 1 "$fake/unexpected"))"
  elif [ "$status" -ne "$want_exit" ]; then verdict="FAIL (exit $status, expected $want_exit)"
  elif [ "$reads" -ne "$want_reads" ]; then verdict="FAIL (decided at queue read $reads, expected $want_reads)"
  elif [ -e "$fake/slept" ] && grep -qvxF -- "${poll:-60}" "$fake/slept"; then
    verdict="FAIL (slept $(sort -u "$fake/slept" | tr '\n' ' ')between sweeps, expected ${poll:-60})"
  elif [ -e "$fake/want_oid" ]; then
    if [ "$(cat "$fake/sent_oid" 2>/dev/null)" != "$(cat "$fake/want_oid")" ]; then
      verdict="FAIL (enqueued oid '$(cat "$fake/sent_oid" 2>/dev/null)', expected the full head)"
    elif [ "$(cat "$fake/sent_id" 2>/dev/null)" != PR_kwDOtest ]; then
      verdict="FAIL (enqueued node id '$(cat "$fake/sent_id" 2>/dev/null)', expected PR_kwDOtest)"
    fi
  elif [ -e "$fake/sent_oid" ]; then verdict="FAIL (called the enqueue mutation; this row must not)"
  fi
  if [ "$verdict" = PASS ]; then
    for needle in "$@"; do
      case "$needle" in
        once:*)
          if [ "$(grep -Fc -- "${needle#once:}" <<<"$out")" -ne 1 ]; then
            verdict="FAIL (not on exactly one line: ${needle#once:})"; break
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
# pr <scenario> <state> <isDraft> <base> <mergeable> <mergeStateStatus> [head]:
# the one PR read, as the script's @tsv filter prints it.
pr() {
  printf 'PR_kwDOtest\t%s\t%s\t%s\t%s\t%s\t%s\ttools(fleet): a title\n' "$2" "$3" "$4" "$5" "$6" "${7:-$SHA}" >"$tmp/$1/pr"
}

# --- usage: exit 2 before anything is read ---------------------------------

# The operator approves a head; an unpinned enqueue has no opt-out.
scenario head-missing
pr head-missing OPEN false main MERGEABLE CLEAN
row head-missing 2 0 '1' '--head is required' 'usage:'

# 11 hex digits: a pin short enough to grind a matching commit for.
scenario head-too-short
pr head-too-short OPEN false main MERGEABLE CLEAN
row head-too-short 2 0 '1 --head 0123456789a' '12 to 40 hex digits'

# `01` while #1 is queued would not match `^#1:` and would be enqueued again.
scenario pr-leading-zero
pr pr-leading-zero OPEN false main MERGEABLE CLEAN
put pr-leading-zero queue.1 '#1:1:QUEUED\n'
row pr-leading-zero 2 0 "01 --head $H" 'not a PR number: 01'

scenario poll-secs-zero
pr poll-secs-zero OPEN false main MERGEABLE CLEAN
put poll-secs-zero poll_secs '0'
row poll-secs-zero 2 0 "1 --head $H --watch" 'ENQUEUE_POLL_SECS must be a positive integer'

# --- reads that must fail closed --------------------------------------------

scenario pr-unreadable
put pr-unreadable prfail 'GraphQL: Could not resolve to a PullRequest with the number of 1. (repository.pullRequest)\n'
row pr-unreadable 2 0 "1 --head $H" 'cannot read #1: GraphQL: Could not resolve to a PullRequest'

# A head that is not 40 hex digits can never be a valid expectedHeadOid, even
# when it starts with the approved prefix.
scenario head-not-full
pr head-not-full OPEN false main MERGEABLE CLEAN "$H"
row head-not-full 2 0 "1 --head $H" "the head GitHub returned is not a full SHA: $H"

# A queue that cannot be read (or is null: no queue on main) is no answer to
# "is it already queued?", so nothing is enqueued.
scenario queue-unreadable
pr queue-unreadable OPEN false main MERGEABLE CLEAN
put queue-unreadable queuefail '1\n'
row queue-unreadable 2 1 "1 --head $H" "cannot read main's merge queue: HTTP 502"

# --- refusals: exit 1, nothing enqueued --------------------------------------

scenario closed
pr closed CLOSED false main UNKNOWN UNKNOWN
row closed 1 0 "1 --head $H" '#1 is CLOSED, not OPEN' "head $SHA" '#1  tools(fleet): a title'

scenario draft
pr draft OPEN true main MERGEABLE DRAFT
row draft 1 0 "1 --head $H" 'a draft cannot be enqueued'

scenario not-main
pr not-main OPEN false release MERGEABLE CLEAN
row not-main 1 0 "1 --head $H" 'based on release'

scenario conflicting
pr conflicting OPEN false main CONFLICTING DIRTY
row conflicting 1 0 "1 --head $H" 'CONFLICTING, not MERGEABLE'

scenario mergeable-unknown
pr mergeable-unknown OPEN false main UNKNOWN UNKNOWN
row mergeable-unknown 1 0 "1 --head $H" 'UNKNOWN, not MERGEABLE: GitHub is still computing it'

# A required check (ci-gate) still running or red.
scenario not-clean
pr not-clean OPEN false main MERGEABLE BLOCKED
row not-clean 1 0 "1 --head $H" 'BLOCKED, not CLEAN'

# The head moved after the operator approved deadbeefcafe.
scenario head-mismatch
pr head-mismatch OPEN false main MERGEABLE CLEAN
row head-mismatch 1 0 '1 --head deadbeefcafe' "head is $SHA, not the approved deadbeefcafe"

scenario already-queued
pr already-queued OPEN false main MERGEABLE CLEAN
put already-queued queue.1 '#7:1:AWAITING_CHECKS\n#1:2:QUEUED\n'
row already-queued 1 1 "1 --head $H" 'already in the merge queue (#1:2:QUEUED)'

# --- the enqueue ------------------------------------------------------------

# A 12-digit --head; GitHub must still be sent all 40. #12 and #10 in the
# queue are not #1.
scenario enqueue-prefix
pr enqueue-prefix OPEN false main MERGEABLE CLEAN
put enqueue-prefix queue.1 '#12:1:AWAITING_CHECKS\n#10:2:QUEUED\n'
put enqueue-prefix want_oid "$SHA\n"
row enqueue-prefix 0 1 "1 --head $H" \
  "pinned: starts with the approved --head $H" "ENQUEUED #1 at $SHA: position 2, AWAITING_CHECKS" \
  'keep the branch until #1 shows MERGED'

scenario enqueue-full-head
pr enqueue-full-head OPEN false main MERGEABLE CLEAN
put enqueue-full-head want_oid "$SHA\n"
row enqueue-full-head 0 1 "1 --head $SHA" "pinned: starts with the approved --head $SHA" "ENQUEUED #1 at $SHA"

# A SHA pasted in upper case is the same SHA.
scenario enqueue-uppercase-head
pr enqueue-uppercase-head OPEN false main MERGEABLE CLEAN
put enqueue-uppercase-head want_oid "$SHA\n"
row enqueue-uppercase-head 0 1 '1 --head 0123456789ABCDEF' \
  'pinned: starts with the approved --head 0123456789abcdef' "ENQUEUED #1 at $SHA"

# GitHub refusing (the head moved between the read and the call) and a lost
# response look the same here; neither may claim more than "failed".
scenario enqueue-call-fails
pr enqueue-call-fails OPEN false main MERGEABLE CLEAN
put enqueue-call-fails want_oid "$SHA\n"
put enqueue-call-fails enqueue_fails 'GraphQL: expected head oid does not match the current head oid (enqueuePullRequest)\n'
row enqueue-call-fails 1 1 "1 --head $H" \
  'the enqueue call failed: GraphQL: expected head oid does not match' 're-run to retry'

# --- --watch ----------------------------------------------------------------

# Two identical sweeps print one line; the merge ends it with 0; every sweep
# waits the default 60 s.
scenario watch-merged
pr watch-merged OPEN false main MERGEABLE CLEAN
put watch-merged want_oid "$SHA\n"
put watch-merged queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-merged run.2 '901 in_progress\n'
put watch-merged queue.4 ''
put watch-merged state.4 'MERGED'
put watch-merged run.4 '901 success\n'
row watch-merged 0 4 "1 --head $H --watch" \
  'once:state OPEN  queue #1:1:AWAITING_CHECKS  merge_group run 901 in_progress' \
  'state MERGED  queue (empty)  merge_group run 901 success' 'MERGED #1 after'

scenario watch-poll-secs
pr watch-poll-secs OPEN false main MERGEABLE CLEAN
put watch-poll-secs want_oid "$SHA\n"
put watch-poll-secs poll_secs '7'
put watch-poll-secs queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-poll-secs state.3 'MERGED'
row watch-poll-secs 0 3 "1 --head $H --watch" 'MERGED #1 after'

# Out of the queue and still OPEN on two sweeps in a row.
scenario watch-ejected
pr watch-ejected OPEN false main MERGEABLE CLEAN
put watch-ejected want_oid "$SHA\n"
put watch-ejected queue.2 '#7:1:AWAITING_CHECKS\n#1:2:AWAITING_CHECKS\n'
put watch-ejected queue.3 '#7:1:AWAITING_CHECKS\n'
row watch-ejected 1 4 "1 --head $H --watch" 're-reading once' 'left the queue without merging (ejected?)'

# The entry is gone a sweep before the PR reads MERGED: still a merge.
scenario watch-merge-lags
pr watch-merge-lags OPEN false main MERGEABLE CLEAN
put watch-merge-lags want_oid "$SHA\n"
put watch-merge-lags queue.2 '#1:1:MERGEABLE\n'
put watch-merge-lags queue.3 ''
put watch-merge-lags state.4 'MERGED'
row watch-merge-lags 0 4 "1 --head $H --watch" 'MERGED #1 after'

# The first sweep does not show the new entry yet; it appears, then leaves
# once before the merge reads. An absence the entry's return interrupted does
# not count towards an ejection.
scenario watch-entry-late
pr watch-entry-late OPEN false main MERGEABLE CLEAN
put watch-entry-late want_oid "$SHA\n"
put watch-entry-late queue.3 '#1:1:QUEUED\n'
put watch-entry-late queue.4 ''
put watch-entry-late state.5 'MERGED'
row watch-entry-late 0 5 "1 --head $H --watch" 'MERGED #1 after'

scenario watch-closed
pr watch-closed OPEN false main MERGEABLE CLEAN
put watch-closed want_oid "$SHA\n"
put watch-closed queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-closed state.3 'CLOSED'
row watch-closed 1 3 "1 --head $H --watch" 'CLOSED without merging'

# A queue that cannot be read is no verdict — never an empty queue, which
# would read as an ejection.
scenario watch-queue-unreadable
pr watch-queue-unreadable OPEN false main MERGEABLE CLEAN
put watch-queue-unreadable want_oid "$SHA\n"
put watch-queue-unreadable queuefail '2\n'
row watch-queue-unreadable 2 4 "1 --head $H --watch" 'a read failed (1/3): HTTP 502' 'no verdict is possible'

# Neither is a PR state that cannot be read, whether gh fails or prints
# nothing; the entry is still queued, so only the failed read can end it.
scenario watch-state-fails
pr watch-state-fails OPEN false main MERGEABLE CLEAN
put watch-state-fails want_oid "$SHA\n"
put watch-state-fails queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-state-fails statefail 'error'
row watch-state-fails 2 4 "1 --head $H --watch" 'a read failed (1/3): HTTP 503' 'no verdict is possible'

scenario watch-state-empty
pr watch-state-empty OPEN false main MERGEABLE CLEAN
put watch-state-empty want_oid "$SHA\n"
put watch-state-empty queue.2 '#1:1:AWAITING_CHECKS\n'
put watch-state-empty statefail 'empty'
row watch-state-empty 2 4 "1 --head $H --watch" 'a read failed (3/3)' 'no verdict is possible'

if [ "$fails" -ne 0 ]; then echo "test-enqueue: $fails row(s) FAILED"; exit 1; fi
echo 'test-enqueue: every row PASSED'
