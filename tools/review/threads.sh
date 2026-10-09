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
#       the first line of the finding; then the totals
#   tools/review/threads.sh reply <pr> <comment-id|thread-id> --fixed <sha> <text...>
#   tools/review/threads.sh reply <pr> <comment-id|thread-id> --not-changed <text...>
#   tools/review/threads.sh reply <pr> <comment-id|thread-id> --pending <text...>
#       posts the reply ("**Fixed in `<sha7>`.** …", "**Not changed.** …",
#       "**Not changed, awaiting ruling.** …") and RESOLVES the thread — both
#       outcomes resolve; only --pending leaves it open for the operator
#   tools/review/threads.sh close-round <pr> <run-id> [<issue-comment-id>...] [--legacy]
#       once every finding of that run has a reply, minimizes the run's status
#       comment, and the given summary-reply comments, as RESOLVED (collapsed,
#       still expandable; the delta marker inside stays readable to the API);
#       refuses, naming them, while a finding has no reply (resolving without
#       one does not count). A run from before the markers has no findings to
#       check: pass --legacy to minimize anyway (it checks nothing). Findings
#       listed only in the status comment have no thread: answer them in a
#       summary-reply comment and pass its id; nothing checks those answers.
#   tools/review/threads.sh unminimize <issue-comment-id>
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
# Reads the first 100 review threads of a PR and does not paginate: the most
# any PR has had is 15. Needs `gh` authenticated as the operator (resolving and
# minimizing are the PR author's or a maintainer's rights) and a checkout of
# the repo: the `{owner}`/`{repo}` placeholders are gh's, filled in `-F` values
# too. Exit: 0 done; 1 usage or a failed call; 2 close-round refused (findings
# unanswered, or none marked). Tested by tools/review/test-threads.sh.
set -euo pipefail

US=$'\037'

usage() { sed -n '8,28p' "$0" | sed 's/^# \{0,3\}//' >&2; exit 1; }
die() { echo "threads.sh: $*" >&2; exit 1; }
number() { [[ "$2" =~ ^[1-9][0-9]*$ ]] || die "not a $1: $2"; }

# The bot's threads, one unit-separated row each (not @tsv: it escapes the
# backslashes a finding quotes):
#   <thread id> <comment id> <run/n|-> <path> <line|-> <outdated 1/0> <resolved 1/0> <replies> <first line>
# The caller captures it in a variable, so a failed call stops the script
# instead of reading as "no threads".
threads() {
  gh api graphql -F owner='{owner}' -F name='{repo}' -F pr="$1" -f query='
    query($owner: String!, $name: String!, $pr: Int!) {
      repository(owner: $owner, name: $name) { pullRequest(number: $pr) {
        reviewThreads(first: 100) { nodes {
          id isResolved isOutdated
          comments(first: 1) { totalCount nodes { databaseId body path line originalLine author { login } } } } } } } }' \
  | jq -r '
      .data.repository.pullRequest.reviewThreads.nodes[]
      | select((.comments.nodes[0].author.login // "") | startswith("github-actions"))
      | .comments.nodes[0] as $c
      | [ .id, ($c.databaseId|tostring),
          (($c.body | capture("<!-- claude-review finding=(?<m>[0-9]+/[0-9]+) -->") | .m) // "-"),
          $c.path, (($c.line // $c.originalLine // "-")|tostring),
          (if .isOutdated then "1" else "0" end), (if .isResolved then "1" else "0" end),
          ((.comments.totalCount - 1)|tostring),
          ($c.body | split("\n")[0] | gsub("\\*\\*"; "") | gsub("[\u001f\t\r]"; " ") | .[0:110]) ]
      | join("\u001f")'
}

cmd_list() {
  local pr="$1" rows n=0 nres=0 nout=0 nrep=0 tid cid run path line outdated resolved replies first
  rows=$(threads "$pr")
  while IFS="$US" read -r tid cid run path line outdated resolved replies first; do
    [ -n "$tid" ] || continue
    n=$((n + 1))
    [ "$resolved" = 1 ] && nres=$((nres + 1))
    [ "$outdated" = 1 ] && nout=$((nout + 1))
    [ "$replies" -gt 0 ] && nrep=$((nrep + 1))
    printf '%s  comment=%s  run=%s  %s:%s%s  %s  replies=%s  | %s\n' \
      "$tid" "$cid" "$run" "$path" "$line" "$([ "$outdated" = 1 ] && echo '~' || true)" \
      "$([ "$resolved" = 1 ] && echo resolved || echo open)" "$replies" "$first"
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

minimize() { # <issue comment id> <RESOLVED|unminimize>
  local node
  node=$(gh api "repos/{owner}/{repo}/issues/comments/$1" --jq .node_id)
  if [ "$2" = unminimize ]; then
    gh api graphql -F id="$node" -f query='mutation($id: ID!) { unminimizeComment(input: {subjectId: $id}) { unminimizedComment { isMinimized } } }' \
      --jq '"comment '"$1"' minimized: \(.data.unminimizeComment.unminimizedComment.isMinimized)"'
  else
    gh api graphql -F id="$node" -f query='mutation($id: ID!) { minimizeComment(input: {subjectId: $id, classifier: RESOLVED}) { minimizedComment { isMinimized } } }' \
      --jq '"comment '"$1"' minimized: \(.data.minimizeComment.minimizedComment.isMinimized)"'
  fi
}

cmd_close_round() {
  local pr="$1" run="$2"; shift 2
  local legacy=0 marked=0 extra=() unanswered=() rows status_ids a id tid cid r path line outdated resolved replies first
  for a in "$@"; do
    if [ "$a" = --legacy ]; then legacy=1; else number "summary comment id" "$a"; extra+=("$a"); fi
  done
  rows=$(threads "$pr")
  while IFS="$US" read -r tid cid r path line outdated resolved replies first; do
    case "$r" in "$run"/*) ;; *) continue ;; esac
    marked=$((marked + 1))
    [ "$replies" -gt 0 ] || unanswered+=("$r $path:$line (comment $cid) $first")
  done <<<"$rows"
  if [ "$marked" = 0 ] && [ "$legacy" = 0 ]; then
    echo "threads.sh: no thread on #$pr carries a finding marker of run $run; a run from before the markers needs --legacy" >&2
    exit 2
  fi
  if [ "${#unanswered[@]}" -gt 0 ]; then
    echo "threads.sh: ${#unanswered[@]} finding(s) of run $run have no reply yet:" >&2
    printf '  %s\n' "${unanswered[@]}" >&2
    exit 2
  fi
  # The status comment links its run: `[run](…/actions/runs/<id>)`. The digit
  # guard keeps run 77 from matching run 770's comment.
  status_ids=$(gh api --paginate "repos/{owner}/{repo}/issues/${pr}/comments" \
    | jq -r --arg run "$run" '.[] | select(.user.login == "github-actions[bot]"
        and (.body | test("/actions/runs/" + $run + "([^0-9]|$)"))) | .id')
  [ -n "$status_ids" ] || die "no status comment of run $run on #$pr"
  for id in $status_ids ${extra[@]+"${extra[@]}"}; do minimize "$id" RESOLVED; done
  echo "round $run closed: $marked marked finding(s) answered"
}

[ $# -ge 1 ] || usage
case "$1" in
  list) [ $# -eq 2 ] || usage; number "PR number" "$2"; cmd_list "$2" ;;
  reply) [ $# -ge 4 ] || usage; number "PR number" "$2"; cmd_reply "$2" "$3" "$4" "${@:5}" ;;
  close-round) [ $# -ge 3 ] || usage; number "PR number" "$2"; number "run id" "$3"; cmd_close_round "$2" "$3" "${@:4}" ;;
  unminimize) [ $# -eq 2 ] || usage; number "comment id" "$2"; minimize "$2" unminimize ;;
  *) usage ;;
esac
