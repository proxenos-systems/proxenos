#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The fix session's end of a Claude review round: reply on a finding's thread,
# resolve it, and collapse the round's comments once every finding is answered.
#
#   tools/review/threads.sh list <pr>
#       every review thread the bot opened on the PR: thread id, comment id,
#       the finding marker (run/n, or `-` for a thread posted before markers),
#       path:line (`~` = outdated: the anchor moved), open/resolved, replies,
#       the answer (below), the first line of the finding; then the totals
#   tools/review/threads.sh reply <pr> <comment-id|thread-id> --fixed <sha> <text...>
#   tools/review/threads.sh reply <pr> <comment-id|thread-id> --not-changed <text...>
#   tools/review/threads.sh reply <pr> <comment-id|thread-id> --pending <text...>
#       posts the reply ("**Fixed in `<sha7>`.** …", "**Not changed.** …",
#       "**Not changed, awaiting ruling.** …") and RESOLVES the thread — both
#       outcomes resolve; only --pending leaves it open for the operator
#   tools/review/threads.sh close-round <pr> <run-id> [<issue-comment-id>...] [--legacy]
#       once every finding of that run is answered, minimizes the run's status
#       comment, and the given summary-reply comments (each checked to be yours
#       and on <pr> before anything is minimized), as RESOLVED (collapsed,
#       still expandable; the delta marker inside stays readable to the API).
#       Refuses, naming them, while a finding is unanswered or awaits a ruling.
#       A run that posted inline findings none of which carries its marker is
#       from before the markers: --legacy minimizes anyway (it checks nothing);
#       a run with a status comment that gives no inline count needs --legacy
#       too (a re-run on GitHub posts another; each one is read), because no
#       thread holds its answers: its findings could not be read or were
#       withheld, or none got a thread (all outside the diff, or refused by
#       GitHub), or its Report step failed before counting, even if it had
#       posted some. A run with "0 inline finding(s)" needs no flag.
#       Findings listed only in the status comment have no thread: answer
#       them in a summary-reply comment and pass its id; nothing checks those
#       answers.
#   tools/review/threads.sh unminimize <issue-comment-id>
#
# The answer of a finding is its LATEST reply that starts with one of the three
# texts above AND is by someone with write access (admin, maintain or write;
# one permission read per reply author, and an unreadable one does not count):
# fixed, not-changed, pending, or `-` for none. Any other reply — a question, a
# stranger's "done" — answers nothing, and resolving a thread by hand without a
# reply answers nothing either.
#
# Why: on #565 fifteen findings were fixed and zero threads were resolved — the
# fixes lived in commit messages, where a later reader never looks; on #569 the
# replies went into one PR comment because nothing had been posted inline. The
# memory rule (reply on every finding after the fix push: Fixed in <sha> with
# the proof, or Not changed with why; resolve the fixed ones) is now one
# command per finding, and a handled round takes the space of a collapsed
# comment. The marker comes from tools/review/report.py, which ends every
# inline body it posts with `<!-- claude-review finding=<run>/<n> -->`.
#
# Reads the first 100 review threads of a PR and the first 50 comments of each,
# and does not paginate: the most any PR has had is 15 threads. Needs `gh`
# authenticated as the operator (resolving and minimizing are the PR author's
# or a maintainer's rights) and a checkout of the repo: the `{owner}`/`{repo}`
# placeholders are gh's, filled in `-F` values too. Exit: 0 done; 1 usage or a
# failed call; 2 close-round refused (findings unanswered or pending, or none
# marked). Tested by tools/review/test-threads.sh.
set -euo pipefail

US=$'\037'

usage() { sed -n '8,/unminimize <issue-comment-id>$/p' "$0" | sed 's/^# \{0,3\}//' >&2; exit 1; }
die() { echo "threads.sh: $*" >&2; exit 1; }
number() { [[ "$2" =~ ^[1-9][0-9]*$ ]] || die "not a $1: $2"; }

# The bot's threads, one unit-separated row each (not @tsv: it escapes the
# backslashes a finding quotes):
#   <thread id> <comment id> <run/n|-> <path> <line|-> <outdated 1/0> <resolved 1/0>
#   <replies> <answer> <first line>
# `threads <pr> answers` also reads each reply author's permission to fill the
# answer; `threads <pr>` leaves it `-`. The caller captures it in a variable,
# so a failed call stops the script instead of reading as "no threads".
threads() {
  local raw login perm maint=() maint_json='[]'
  raw=$(gh api graphql -F owner='{owner}' -F name='{repo}' -F pr="$1" -f query='
    query($owner: String!, $name: String!, $pr: Int!) {
      repository(owner: $owner, name: $name) { pullRequest(number: $pr) {
        reviewThreads(first: 100) { nodes {
          id isResolved isOutdated
          comments(first: 50) { totalCount nodes { databaseId body path line originalLine author { login } } } } } } } }') \
    || return 1
  if [ "${2:-}" = answers ]; then
    for login in $(jq -r '[.data.repository.pullRequest.reviewThreads.nodes[]
        | select((.comments.nodes[0].author.login // "") | startswith("github-actions"))
        | .comments.nodes[1:][] | .author.login // empty] | unique[]' <<<"$raw"); do
      perm=$(gh api "repos/{owner}/{repo}/collaborators/${login}/permission" --jq .permission 2>/dev/null) || perm=unreadable
      case "$perm" in admin | maintain | write) maint+=("$login") ;; esac
    done
    [ "${#maint[@]}" -eq 0 ] || maint_json=$(printf '%s\n' "${maint[@]}" | jq -R . | jq -sc .)
  fi
  jq -r --argjson maint "$maint_json" '
      def kind: if startswith("**Fixed in `") then "fixed"
                elif startswith("**Not changed, awaiting ruling.**") then "pending"
                elif startswith("**Not changed.**") then "not-changed" else empty end;
      .data.repository.pullRequest.reviewThreads.nodes[]
      | select((.comments.nodes[0].author.login // "") | startswith("github-actions"))
      | .comments.nodes[0] as $c
      | ([ .comments.nodes[1:][] | select((.author.login // "") as $l | $maint | any(. == $l))
           | .body | kind ] | last // "-") as $answer
      | [ .id, ($c.databaseId|tostring),
          (($c.body | capture("<!-- claude-review finding=(?<m>[0-9]+/[0-9]+) -->") | .m) // "-"),
          $c.path, (($c.line // $c.originalLine // "-")|tostring),
          (if .isOutdated then "1" else "0" end), (if .isResolved then "1" else "0" end),
          ((.comments.totalCount - 1)|tostring), $answer,
          ($c.body | split("\n")[0] | gsub("\\*\\*"; "") | gsub("[\u001f\t\r]"; " ") | .[0:110]) ]
      | join("\u001f")' <<<"$raw"
}

cmd_list() {
  local pr="$1" rows n=0 nres=0 nout=0 nrep=0 tid cid run path line outdated resolved replies answer first
  rows=$(threads "$pr" answers)
  while IFS="$US" read -r tid cid run path line outdated resolved replies answer first; do
    [ -n "$tid" ] || continue
    n=$((n + 1))
    [ "$resolved" = 1 ] && nres=$((nres + 1))
    [ "$outdated" = 1 ] && nout=$((nout + 1))
    [ "$replies" -gt 0 ] && nrep=$((nrep + 1))
    printf '%s  comment=%s  run=%s  %s:%s%s  %s  replies=%s  answer=%s  | %s\n' \
      "$tid" "$cid" "$run" "$path" "$line" "$([ "$outdated" = 1 ] && echo '~' || true)" \
      "$([ "$resolved" = 1 ] && echo resolved || echo open)" "$replies" "$answer" "$first"
  done <<<"$rows"
  echo "$n bot thread(s) on #$pr: $nres resolved, $nout outdated, $nrep with a reply"
}

cmd_reply() {
  local pr="$1" id="$2" mode="$3"; shift 3
  local sha text rows t c _rest tid="" cid="" resolve=1
  case "$mode" in
    --fixed)
      sha="${1:-}"
      [[ "$sha" =~ ^[0-9a-fA-F]{7,40}$ ]] || die "--fixed needs the fix commit's sha first: ${sha:-<none>}"
      shift; text="**Fixed in \`${sha:0:7}\`.** $*" ;;
    --not-changed) text="**Not changed.** $*" ;;
    --pending) text="**Not changed, awaiting ruling.** $*"; resolve=0 ;;
    *) usage ;;
  esac
  [ -n "$*" ] || die "a reply needs the proof or the reason"
  rows=$(threads "$pr")
  while IFS="$US" read -r t c _rest; do
    if [ -n "$t" ] && { [ "$t" = "$id" ] || [ "$c" = "$id" ]; }; then tid="$t"; cid="$c"; break; fi
  done <<<"$rows"
  [ -n "$tid" ] || die "no bot thread on #$pr has id $id (see: list $pr)"
  gh api -X POST "repos/{owner}/{repo}/pulls/${pr}/comments/${cid}/replies" -f body="$text" --jq '.html_url // .id'
  if [ "$resolve" = 1 ]; then
    gh api graphql -F t="$tid" -f query='mutation($t: ID!) { resolveReviewThread(input: {threadId: $t}) { thread { isResolved } } }' \
      --jq '"resolved: \(.data.resolveReviewThread.thread.isResolved)"'
  else
    echo "left open (awaiting ruling)"
  fi
}

minimize() { # <issue comment id> <node id> <RESOLVED|unminimize>
  if [ "$3" = unminimize ]; then
    gh api graphql -F id="$2" -f query='mutation($id: ID!) { unminimizeComment(input: {subjectId: $id}) { unminimizedComment { isMinimized } } }' \
      --jq '"comment '"$1"' minimized: \(.data.unminimizeComment.unminimizedComment.isMinimized)"'
  else
    gh api graphql -F id="$2" -f query='mutation($id: ID!) { minimizeComment(input: {subjectId: $id, classifier: RESOLVED}) { minimizedComment { isMinimized } } }' \
      --jq '"comment '"$1"' minimized: \(.data.minimizeComment.minimizedComment.isMinimized)"'
  fi
}

cmd_close_round() {
  local pr="$1" run="$2"; shift 2
  local legacy=0 marked=0 extra=() targets="" open=() rows status inline n me a id node url who tid cid r path line outdated resolved replies answer first
  for a in "$@"; do
    if [ "$a" = --legacy ]; then legacy=1; else number "summary comment id" "$a"; extra+=("$a"); fi
  done
  rows=$(threads "$pr" answers)
  while IFS="$US" read -r tid cid r path line outdated resolved replies answer first; do
    case "$r" in "$run"/*) ;; *) continue ;; esac
    marked=$((marked + 1))
    case "$answer" in
      fixed | not-changed) ;;
      pending) open+=("$r $path:$line (comment $cid) awaiting ruling: $first") ;;
      *) open+=("$r $path:$line (comment $cid) no reply: $first") ;;
    esac
  done <<<"$rows"
  if [ "${#open[@]}" -gt 0 ]; then
    echo "threads.sh: ${#open[@]} finding(s) of run $run are not answered (a Fixed / Not changed reply by someone with write access):" >&2
    printf '  %s\n' "${open[@]}" >&2
    exit 2
  fi
  # The status comment names its run on its FIRST line (`… · N inline
  # finding(s) · [run](…/actions/runs/<id>)`); the session's final message
  # below it may link other runs. The digit guard keeps run 77 from matching
  # run 770. `-` when the line carries no inline count.
  status=$(gh api --paginate "repos/{owner}/{repo}/issues/${pr}/comments" \
    | jq -r --arg run "$run" '.[] | select(.user.login == "github-actions[bot]"
        and (.body | split("\n")[0] | test("/actions/runs/" + $run + "([^0-9]|$)")))
        | "\(.id) \(.node_id) \((.body | split("\n")[0] | capture("(?<n>[0-9]+) inline finding") | .n) // "-")"')
  [ -n "$status" ] || die "no status comment of run $run on #$pr"
  # A re-run on GitHub keeps the run id and posts another status comment: a
  # missing count in any of them stands, else any count that is not 0.
  inline=0
  while read -r _ _ n; do
    case "$n" in 0) ;; -) inline=-; break ;; *) inline=$n ;; esac
  done <<<"$status"
  # report.py writes no count when findings may have no thread, so answered
  # threads do not show that all were answered. A count with no marked thread
  # is a run from before the markers, bar "0 inline finding(s)". Only --legacy
  # closes either.
  if [ "$legacy" = 0 ] && [ "$inline" = - ]; then
    echo "threads.sh: a status comment of run $run gives no inline count (its findings could not be read or were withheld, or none got a thread (all outside the diff, or refused by GitHub), or more were reported than are handled and the rest are only in its final message; or it is from before the markers, or its Report step failed before counting); --legacy closes it without checking" >&2
    exit 2
  fi
  if [ "$legacy" = 0 ] && [ "$marked" = 0 ] && [ "$inline" != 0 ]; then
    echo "threads.sh: run $run posted $inline inline finding(s) and none carries its finding marker (a run from before the markers); --legacy closes it without checking" >&2
    exit 2
  fi
  targets=$(cut -d' ' -f1,2 <<<"$status")
  # Every summary id must be a comment on THIS PR written by whoever runs
  # this, checked before anything is minimized: a stale id from another PR,
  # or someone else's comment here, would be collapsed under the operator's
  # account.
  if [ "${#extra[@]}" -gt 0 ]; then me=$(gh api user --jq .login) || die "cannot read your login"; fi
  for id in ${extra[@]+"${extra[@]}"}; do
    read -r url node who < <(gh api "repos/{owner}/{repo}/issues/comments/$id" --jq '"\(.issue_url) \(.node_id) \(.user.login)"') \
      || die "cannot read comment $id"
    case "$url" in */issues/"$pr") ;; *) die "comment $id is not on #$pr (it is on ${url##*/issues/}); nothing was minimized" ;; esac
    [ "$who" = "$me" ] || die "comment $id is $who's, not yours ($me); nothing was minimized"
    targets="$targets"$'\n'"$id $node"
  done
  while read -r id node; do minimize "$id" "$node" RESOLVED; done <<<"$targets"
  echo "round $run closed: $marked marked finding(s) answered"
}

cmd_unminimize() {
  local node
  node=$(gh api "repos/{owner}/{repo}/issues/comments/$1" --jq .node_id)
  minimize "$1" "$node" unminimize
}

[ $# -ge 1 ] || usage
case "$1" in
  list) [ $# -eq 2 ] || usage; number "PR number" "$2"; cmd_list "$2" ;;
  reply) [ $# -ge 4 ] || usage; number "PR number" "$2"; cmd_reply "$2" "$3" "$4" "${@:5}" ;;
  close-round) [ $# -ge 3 ] || usage; number "PR number" "$2"; number "run id" "$3"; cmd_close_round "$2" "$3" "${@:4}" ;;
  unminimize) [ $# -eq 2 ] || usage; number "comment id" "$2"; cmd_unminimize "$2" ;;
  *) usage ;;
esac
