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
# (closed, draft, a base other than main, CONFLICTING, UNKNOWN, a null field,
# UNSTABLE, BLOCKED, BEHIND, a moved head, already queued), the enqueue itself
# — the fake must be sent the FULL head — a failed enqueue call, and --watch's
# exits: merged, ejected, closed, a merge whose state lags its entry's
# removal, an entry that shows up a sweep late, a queue or PR state that
# cannot be read, and the deadline (set, reached on a failed sweep, cut
# short to, and the 3 h default). The fake counts
# queue reads (the pre-enqueue check is read 1, each watch sweep one more); a
# scenario's `queue.N` / `state.N` / `run.N` answer from read N on until a
# higher N takes over. Registered in panoptest.toml.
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
  'pr view '[0-9]*' --json id,state,isDraft,baseRefName,mergeable,mergeStateStatus,headRefOid,title --jq '*)
    if [ -e "$FAKE/prfail" ]; then cat "$FAKE/prfail" >&2; exit 1; fi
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
# no gh on PATH.
row() {
  local name="$1" want_exit="$2" want_reads="$3" args="$4"; shift 4
  local fake="$tmp/$name" out status reads pid killer needle poll max path="$tmp/bin:$PATH" verdict=PASS
  echo 0 >"$fake/reads"
  poll="$(cat "$fake/poll_secs" 2>/dev/null)"
  max="$(cat "$fake/watch_max" 2>/dev/null)"
  [ -e "$fake/no_gh" ] && path="$tmp/nogh"
  # shellcheck disable=SC2086 # the args column is word-split on purpose
  PATH="$path" FAKE="$fake" ENQUEUE_POLL_SECS="$poll" ENQUEUE_WATCH_MAX_SECS="$max" \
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
  elif [ -e "$fake/want_slept" ]; then
    [ "$(cat "$fake/slept" 2>/dev/null)" = "$(cat "$fake/want_slept")" ] \
      || verdict="FAIL (slept $(tr '\n' ' ' <"$fake/slept" 2>/dev/null)between sweeps, expected $(tr '\n' ' ' <"$fake/want_slept"))"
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
# the one PR read, as the script's filter prints it (unit-separated; a null
# field is empty).
pr() {
  local IFS="$US" fields=(PR_kwDOtest "$2" "$3" "$4" "$5" "$6" "${7:-$SHA}" 'tools(fleet): a title')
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

ok_pr gh-missing
put gh-missing no_gh ''
row gh-missing 2 0 "1 --head $SHA" 'gh is not installed'

# --- reads that must fail closed --------------------------------------------

scenario pr-unreadable
put pr-unreadable prfail 'GraphQL: Could not resolve to a PullRequest with the number of 1. (repository.pullRequest)\n'
row pr-unreadable 2 0 "1 --head $SHA" 'cannot read #1: GraphQL: Could not resolve to a PullRequest'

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

scenario closed
pr closed CLOSED false main UNKNOWN UNKNOWN
row closed 1 0 "1 --head $SHA" '#1 is CLOSED, not OPEN' "head $SHA" '#1  tools(fleet): a title'

scenario draft
pr draft OPEN true main MERGEABLE DRAFT
row draft 1 0 "1 --head $SHA" 'a draft cannot be enqueued'

scenario not-main
pr not-main OPEN false release MERGEABLE CLEAN
row not-main 1 0 "1 --head $SHA" 'based on release'

scenario conflicting
pr conflicting OPEN false main CONFLICTING DIRTY
row conflicting 1 0 "1 --head $SHA" 'CONFLICTING, not MERGEABLE'

scenario mergeable-unknown
pr mergeable-unknown OPEN false main UNKNOWN UNKNOWN
row mergeable-unknown 1 0 "1 --head $SHA" 'UNKNOWN, not MERGEABLE: GitHub is still computing it'

# A null field must stay in its own slot. Read as tab-separated, the empty
# mergeable collapses and every later field shifts (merge state into
# mergeable, the head into merge state, the title into the head).
scenario null-field
pr null-field OPEN false main '' CLEAN
row null-field 1 0 "1 --head $SHA" '#1 is <null>, not MERGEABLE'

# Mergeable and its required checks green, a check that is not required red
# or still running: refused by choice, and the reason says so.
scenario unstable
pr unstable OPEN false main MERGEABLE UNSTABLE
row unstable 1 0 "1 --head $SHA" 'UNSTABLE, not CLEAN: a check that is not required failed or is still running'

# A required check (ci-gate) still running or red.
scenario not-clean
pr not-clean OPEN false main MERGEABLE BLOCKED
row not-clean 1 0 "1 --head $SHA" 'BLOCKED, not CLEAN: a required check (ci-gate) has not passed'

scenario behind
pr behind OPEN false main MERGEABLE BEHIND
row behind 1 0 "1 --head $SHA" 'BEHIND, not CLEAN: the head is behind main'

# The head moved after the operator approved $OTHER.
ok_pr head-mismatch
row head-mismatch 1 0 "1 --head $OTHER" "head is $SHA, not the approved $OTHER"

ok_pr already-queued
put already-queued queue.1 '#7:1:AWAITING_CHECKS\n#1:2:QUEUED\n'
row already-queued 1 1 "1 --head $SHA" 'already in the merge queue (#1:2:QUEUED)'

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
# response look the same here; neither may claim more than "failed".
ok_pr enqueue-call-fails
put enqueue-call-fails want_oid "$SHA\n"
put enqueue-call-fails enqueue_fails 'GraphQL: expected head oid does not match the current head oid (enqueuePullRequest)\n'
row enqueue-call-fails 1 1 "1 --head $SHA" \
  'the enqueue call failed: GraphQL: expected head oid does not match' 're-run to retry'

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
  "gave up after 900s (ENQUEUE_WATCH_MAX_SECS=900)" 'gh pr view 1 --json state'

# The default is 3 h: 181 sweeps 60 s apart (0 … 10800 s), plus the
# pre-enqueue read.
ok_pr watch-deadline-default
put watch-deadline-default want_oid "$SHA\n"
put watch-deadline-default queue.2 '#1:3:QUEUED\n'
row watch-deadline-default 3 182 "1 --head $SHA --watch" \
  "gave up after 10800s (ENQUEUE_WATCH_MAX_SECS=10800) — #1's last-seen queue state: #1:3:QUEUED"

if [ "$fails" -ne 0 ]; then echo "test-enqueue: $fails row(s) FAILED"; exit 1; fi
echo 'test-enqueue: every row PASSED'
