#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for threads.sh, with a PATH-shimmed `gh`. One row per thing
# the script decides: the list (marked and pre-marker threads, outdated with
# only an original line, resolved, replied, another author's thread and a
# deleted author's left out, a backslash shown as written, the totals) and a
# thread read that fails (never "0 threads"); each reply (--fixed by comment
# id, --not-changed by thread id, --pending left open) and each refusal (an
# unknown id, another author's thread, no text, --fixed without a sha);
# close-round refusing while a finding has no reply (a resolved thread without
# one included), with no marked thread, with no status comment, and closing:
# the run's status comment only (not run 770's, not a human's quoting the
# link) plus the given summary ids, --legacy in any position; unminimize; and
# usage errors. Every write the fake receives is logged, and a row that does
# not name its expected writes must make none. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/threads-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
fails=0

# Only the calls the script makes; anything else is a loud failure, recorded
# so a call the script ignores cannot pass unseen. The thread and comment
# reads answer raw JSON (the script filters it with its own jq); the writes
# use `--jq`, gh's, so the fake prints what that filter would have.
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
case "$*" in
  'api graphql -F owner={owner} -F name={repo} -F pr=1 -f query='*'reviewThreads(first: 100)'*)
    if [ -e "$FAKE/threadsfail" ]; then echo 'HTTP 502: Bad Gateway (https://api.github.com/graphql)' >&2; exit 1; fi
    jq -s '{data: {repository: {pullRequest: {reviewThreads: {nodes: .}}}}}' "$FAKE/threads" ;;
  'api -X POST repos/{owner}/{repo}/pulls/1/comments/'*'/replies -f body='*' --jq .html_url // .id')
    cid="${4#repos/\{owner\}/\{repo\}/pulls/1/comments/}"; cid="${cid%/replies}"
    printf '%s %s\n' "$cid" "${6#body=}" >>"$FAKE/posted"
    echo "https://github.com/o/r/pull/1#discussion_r9$cid" ;;
  'api graphql -F t='*' -f query=mutation($t: ID!) { resolveReviewThread'*)
    echo "${4#t=}" >>"$FAKE/resolved"; echo 'resolved: true' ;;
  'api --paginate repos/{owner}/{repo}/issues/1/comments')
    cat "$FAKE/issues" ;;
  'api repos/{owner}/{repo}/issues/comments/'*' --jq .node_id')
    echo "IC_${2##*/}" ;;
  'api repos/{owner}/{repo}/issues/comments/'*' --jq "\(.issue_url) \(.node_id) \(.user.login)"')
    # `on.<id>` names the PR a comment is on (default 1), `by.<id>` its author
    # (default op); `gone.<id>` is a 404.
    id="${2##*/}"
    if [ -e "$FAKE/gone.$id" ]; then echo 'gh: Not Found (HTTP 404)' >&2; exit 1; fi
    echo "https://api.github.com/repos/o/r/issues/$(cat "$FAKE/on.$id" 2>/dev/null || echo 1) IC_$id $(cat "$FAKE/by.$id" 2>/dev/null || echo op)" ;;
  'api user --jq .login')
    echo op ;;
  'api repos/{owner}/{repo}/collaborators/'*'/permission --jq .permission')
    # `perm.<login>` holds a login's permission; none = a 404, as for a stranger.
    login="${2#repos/\{owner\}/\{repo\}/collaborators/}"; login="${login%/permission}"
    if [ -e "$FAKE/perm.$login" ]; then cat "$FAKE/perm.$login"; else echo 'gh: Not Found (HTTP 404)' >&2; exit 1; fi ;;
  'api graphql -F id=IC_'*' -f query=mutation($id: ID!) { minimizeComment(input: {subjectId: $id, classifier: RESOLVED})'*)
    id="${4#id=IC_}"; echo "$id" >>"$FAKE/minimized"; echo "comment $id minimized: true" ;;
  'api graphql -F id=IC_'*' -f query=mutation($id: ID!) { unminimizeComment'*)
    id="${4#id=IC_}"; echo "$id" >>"$FAKE/unminimized"; echo "comment $id minimized: false" ;;
  *) echo "gh $*" >>"$FAKE/unexpected"; echo "fake gh: unexpected call: gh $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/gh"

# The fake must refuse what it does not know, or a row's "no unexpected call"
# proves nothing.
mkdir -p "$tmp/instrument"
FAKE="$tmp/instrument" "$tmp/bin/gh" pr merge 1 >/dev/null 2>&1; s=$?
if [ "$s" -eq 99 ] && [ -s "$tmp/instrument/unexpected" ]; then
  echo 'PASS  instrument: the fake gh refuses an unknown call'
else
  echo "FAIL  instrument: the fake gh answered an unknown call (exit $s)"; fails=$((fails + 1))
fi

# row <scenario> <exit> <args> [needle...]: run threads.sh against the
# scenario's fake; `!TEXT` must NOT appear. Each of the write logs (posted,
# resolved, minimized, unminimized) must equal the scenario's `want_<log>`, or
# be absent when the scenario names none.
row() {
  local name="$1" want_exit="$2" args="$3"; shift 3
  local fake="$tmp/$name" out status needle log verdict=PASS
  # shellcheck disable=SC2086 # the args column is word-split on purpose
  PATH="$tmp/bin:$PATH" FAKE="$fake" "$here/threads.sh" $args >"$fake/out" 2>&1
  status=$?
  out="$(cat "$fake/out")"
  if [ -e "$fake/unexpected" ]; then verdict="FAIL (unexpected call: $(head -n 1 "$fake/unexpected"))"
  elif [ "$status" -ne "$want_exit" ]; then verdict="FAIL (exit $status, expected $want_exit)"
  fi
  if [ "$verdict" = PASS ]; then
    for log in posted resolved minimized unminimized; do
      if [ -e "$fake/want_$log" ]; then
        [ "$(cat "$fake/$log" 2>/dev/null)" = "$(cat "$fake/want_$log")" ] \
          || { verdict="FAIL ($log: '$(tr '\n' '|' <"$fake/$log" 2>/dev/null)', expected '$(tr '\n' '|' <"$fake/want_$log")')"; break; }
      elif [ -e "$fake/$log" ]; then
        verdict="FAIL ($log must be empty: '$(tr '\n' '|' <"$fake/$log")')"; break
      fi
    done
  fi
  if [ "$verdict" = PASS ]; then
    for needle in "$@"; do
      case "$needle" in
        '!'*) if grep -Fq -- "${needle#!}" <<<"$out"; then verdict="FAIL (present: ${needle#!})"; break; fi ;;
        *) grep -Fq -- "$needle" <<<"$out" || { verdict="FAIL (missing: $needle)"; break; } ;;
      esac
    done
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$out"; fi
}
scenario() { mkdir -p "$tmp/$1"; : >"$tmp/$1/threads"; echo '[]' >"$tmp/$1/issues"; }
put() { printf '%b' "$3" >"$tmp/$1/$2"; }
# thread <scenario> <thread id> <comment id> <marker run/n|-> <path> <line|null>
#   <original line> <outdated> <resolved> <replies> <author|null> <first line>
# <replies> is `-` or a comma list of <login>:<kind>, oldest first, kind one of
# fixed / not / pending (threads.sh's three openings) or text (anything else).
thread() {
  local marker="" r replies='[]' body
  [ "$4" = - ] || marker="\n\n<!-- claude-review finding=$4 -->"
  if [ "${10}" != - ]; then
    for r in $(tr ',' ' ' <<<"${10}"); do
      case "${r#*:}" in
        fixed) body='**Fixed in `abcdef1`.** pinned' ;;
        not) body='**Not changed.** by ruling' ;;
        pending) body='**Not changed, awaiting ruling.** which way?' ;;
        *) body='done?' ;;
      esac
      replies=$(jq -c --arg who "${r%%:*}" --arg body "$body" '. + [{databaseId: 1, body: $body, author: {login: $who}}]' <<<"$replies")
    done
  fi
  jq -n --arg t "$2" --argjson c "$3" --arg path "$5" --argjson line "$6" --argjson orig "$7" \
    --argjson out "$8" --argjson res "$9" --argjson replies "$replies" --arg who "${11}" \
    --arg body "$(printf '**%s**\n\nThe failure scenario.%b' "${12}" "$marker")" \
    '{id: $t, isResolved: $res, isOutdated: $out, comments: {totalCount: (1 + ($replies | length)),
      nodes: ([{databaseId: $c, body: $body, path: $path, line: $line, originalLine: $orig,
      author: (if $who == "null" then null else {login: $who} end)}] + $replies)}}' >>"$tmp/$1/threads"
}
# status <scenario> <comment id> <login> <run id> [inline count|-] [run the
# body's prose links]: an issue comment naming that run on its first line, as
# the Report step's do; `-` (the default) leaves the inline count out, and
# words stand as they are.
status() {
  local prose="Summary." count=""
  case "${5:--}" in
    -) ;;
    *[!0-9]*) count=" · $5" ;;
    *) count=" · $5 inline finding(s)" ;;
  esac
  [ -z "${6:-}" ] || prose="Summary; see the earlier [run](https://github.com/o/r/actions/runs/$6)."
  jq --argjson id "$2" --arg who "$3" --arg run "$4" --arg count "$count" --arg prose "$prose" \
    '. + [{id: $id, node_id: ("IC_" + ($id|tostring)), user: {login: $who},
      body: ("**Claude review** of `abc1234`" + $count + " · [run](https://github.com/o/r/actions/runs/" + $run + ")\n\n" + $prose)}]' \
    "$tmp/$1/issues" >"$tmp/$1/issues.new" && mv "$tmp/$1/issues.new" "$tmp/$1/issues"
}

# round <scenario> <replies on 77/1> <replies on 77/2>: a PR as the round
# leaves it — run 77's two findings, run 78's one, two threads from before the
# markers, another author's thread, a deleted author's thread; `op` has write
# access, `ro` read access, a stranger none. Run 79's status comment links run
# 77 in its prose (a final message citing an earlier review).
round() {
  scenario "$1"
  put "$1" perm.op 'write'
  put "$1" perm.ro 'read'
  thread "$1" PRRT_a 101 77/1 src/a.rs 12 12 false false "$2" github-actions 'Finding one'
  thread "$1" PRRT_b 102 77/2 src/b.rs null 40 true false "$3" github-actions 'Finding two'
  thread "$1" PRRT_c 103 78/1 src/c.rs 7 7 false false - github-actions 'Run 78 finding'
  thread "$1" PRRT_d 104 - docs/d.md 3 3 false true op:not github-actions 'Old \"quoted\" finding'
  thread "$1" PRRT_e 105 - docs/e.md null 9 true false - github-actions 'Old outdated finding'
  thread "$1" PRRT_h 106 - src/h.rs 5 5 false false - someone 'A human comment'
  thread "$1" PRRT_g 107 - src/g.rs 6 6 false false - null 'A ghost comment'
  status "$1" 900 'github-actions[bot]' 770 2
  status "$1" 901 'github-actions[bot]' 77 2
  status "$1" 902 someone 77 2
  status "$1" 903 'github-actions[bot]' 79 3 77
}

# --- list --------------------------------------------------------------------
round list op:pending,op:fixed op:fixed,op:pending
row list 0 'list 1' \
  'PRRT_a  comment=101  run=77/1  src/a.rs:12  open  replies=2  answer=fixed  | Finding one' \
  'PRRT_b  comment=102  run=77/2  src/b.rs:40~  open  replies=2  answer=pending  | Finding two' \
  'PRRT_d  comment=104  run=-  docs/d.md:3  resolved  replies=1  answer=not-changed  | Old \"quoted\" finding' \
  'PRRT_e  comment=105  run=-  docs/e.md:9~  open  replies=0  answer=-' \
  '5 bot thread(s) on #1: 1 resolved, 2 outdated, 3 with a reply' \
  '!PRRT_h' '!PRRT_g' '!\\'

scenario list-read-fails
put list-read-fails threadsfail ''
row list-read-fails 1 'list 1' 'HTTP 502' '!bot thread(s)'

# --- reply -------------------------------------------------------------------
round reply-fixed - -
put reply-fixed want_posted '101 **Fixed in `abcdef1`.** the test pins it\n'
put reply-fixed want_resolved 'PRRT_a\n'
row reply-fixed 0 'reply 1 101 --fixed abcdef1234567 the test pins it' 'resolved: true'

round reply-not-changed-by-thread - -
put reply-not-changed-by-thread want_posted '102 **Not changed.** by ruling\n'
put reply-not-changed-by-thread want_resolved 'PRRT_b\n'
row reply-not-changed-by-thread 0 'reply 1 PRRT_b --not-changed by ruling' 'resolved: true'

round reply-pending - -
put reply-pending want_posted '103 **Not changed, awaiting ruling.** needs the operator\n'
row reply-pending 0 'reply 1 103 --pending needs the operator' 'left open (awaiting ruling)'

round reply-unknown-id - -
row reply-unknown-id 1 'reply 1 999 --fixed abcdef1 proof' 'no bot thread on #1 has id 999'

round reply-human-thread - -
row reply-human-thread 1 'reply 1 PRRT_h --not-changed why' 'no bot thread on #1 has id PRRT_h'

round reply-no-text - -
row reply-no-text 1 'reply 1 101 --not-changed' 'a reply needs the proof or the reason'

round reply-fixed-no-sha - -
row reply-fixed-no-sha 1 'reply 1 101 --fixed the test pins it' "--fixed needs the fix commit's sha first: the"

round reply-fixed-sha-only - -
row reply-fixed-sha-only 1 'reply 1 101 --fixed abcdef1' 'a reply needs the proof or the reason'

round reply-bad-mode - -
row reply-bad-mode 1 'reply 1 101 --done proof' 'tools/review/threads.sh reply'

# --- close-round -------------------------------------------------------------
round close-unanswered - op:not
row close-unanswered 2 'close-round 1 77' '1 finding(s) of run 77 are not answered' \
  '77/1 src/a.rs:12 (comment 101) no reply: Finding one' '!77/2'

scenario close-resolved-no-reply
thread close-resolved-no-reply PRRT_a 101 77/1 src/a.rs 12 12 false true - github-actions 'Finding one'
status close-resolved-no-reply 901 'github-actions[bot]' 77
row close-resolved-no-reply 2 'close-round 1 77' '1 finding(s) of run 77 are not answered' '77/1'

round close-pending op:fixed op:pending
row close-pending 2 'close-round 1 77' '77/2 src/b.rs:40 (comment 102) awaiting ruling: Finding two' '!77/1'

round close-ruled-after-pending op:fixed op:pending,op:not
put close-ruled-after-pending want_minimized '901\n'
row close-ruled-after-pending 0 'close-round 1 77' 'round 77 closed: 2 marked finding(s) answered'

round close-other-text op:fixed op:text
row close-other-text 2 'close-round 1 77' '77/2 src/b.rs:40 (comment 102) no reply'

round close-read-only-reply op:fixed ro:fixed
row close-read-only-reply 2 'close-round 1 77' '77/2 src/b.rs:40 (comment 102) no reply'

round close-stranger-reply op:fixed stranger:not
row close-stranger-reply 2 'close-round 1 77' '77/2 src/b.rs:40 (comment 102) no reply'

round close-answered op:fixed op:not
put close-answered want_minimized '901\n555\n'
row close-answered 0 'close-round 1 77 555' 'comment 901 minimized: true' \
  'round 77 closed: 2 marked finding(s) answered'

round close-summary-elsewhere op:fixed op:not
put close-summary-elsewhere on.556 '2'
row close-summary-elsewhere 1 'close-round 1 77 555 556' 'comment 556 is not on #1 (it is on 2); nothing was minimized'

round close-summary-gone op:fixed op:not
put close-summary-gone gone.557 ''
row close-summary-gone 1 'close-round 1 77 557' 'cannot read comment 557'

round close-no-markers op:fixed op:not
row close-no-markers 2 'close-round 1 79' 'run 79 posted 3 inline finding(s) and none carries its finding marker' '--legacy closes it'

scenario close-no-markers-no-count
status close-no-markers-no-count 905 'github-actions[bot]' 82
row close-no-markers-no-count 2 'close-round 1 82' 'a status comment of run 82 gives no inline count'

# A re-run keeps the run id: every status comment of it counts, in either order.
scenario close-rerun-not-read
status close-rerun-not-read 905 'github-actions[bot]' 82 0
status close-rerun-not-read 906 'github-actions[bot]' 82 'findings not read'
row close-rerun-not-read 2 'close-round 1 82' 'a status comment of run 82 gives no inline count' '--legacy closes it'

scenario close-rerun-read-later
status close-rerun-read-later 905 'github-actions[bot]' 82 'findings not read'
status close-rerun-read-later 906 'github-actions[bot]' 82 0
row close-rerun-read-later 2 'close-round 1 82' 'a status comment of run 82 gives no inline count'

scenario close-rerun-unmarked
status close-rerun-unmarked 905 'github-actions[bot]' 82 0
status close-rerun-unmarked 906 'github-actions[bot]' 82 3
status close-rerun-unmarked 907 'github-actions[bot]' 82 0
row close-rerun-unmarked 2 'close-round 1 82' 'run 82 posted 3 inline finding(s) and none carries its finding marker'

scenario close-rerun-zero
status close-rerun-zero 905 'github-actions[bot]' 82 0
status close-rerun-zero 906 'github-actions[bot]' 82 0
put close-rerun-zero want_minimized '905\n906\n'
row close-rerun-zero 0 'close-round 1 82' 'round 82 closed: 0 marked finding(s) answered'

# The Report step crashed after it had posted: both threads are answered, and
# findings that had none are lost.
for flag in '' ' --legacy'; do
  name="close-crashed-report${flag// --/-}"
  scenario "$name"
  put "$name" perm.op 'write'
  thread "$name" PRRT_a 101 77/1 src/a.rs 12 12 false false op:fixed github-actions 'Finding one'
  thread "$name" PRRT_b 102 77/2 src/b.rs null 40 true false op:not github-actions 'Finding two'
  status "$name" 901 'github-actions[bot]' 77
  if [ -z "$flag" ]; then
    row "$name" 2 'close-round 1 77' 'a status comment of run 77 gives no inline count' '--legacy closes it'
  else
    put "$name" want_minimized '901\n'
    row "$name" 0 "close-round 1 77$flag" 'round 77 closed: 2 marked finding(s) answered'
  fi
done

# More findings than report.py handles: every thread is answered, and the rest
# are only in the final message.
scenario close-over-cap
put close-over-cap perm.op 'write'
thread close-over-cap PRRT_a 101 77/1 src/a.rs 12 12 false false op:fixed github-actions 'Finding one'
status close-over-cap 901 'github-actions[bot]' 77 '40 findings reported, inline findings for the first 32 at most'
row close-over-cap 2 'close-round 1 77' 'a status comment of run 77 gives no inline count' \
  'or more were reported than are handled and the rest are only in its final message' '--legacy closes it'

# report.py's three first lines for findings that have no thread at all.
for words in 'findings not read' 'findings withheld' 'no inline findings · 3 listed in the summary'; do
  name="close-${words%% ·*}"; name="${name// /-}"
  scenario "$name"
  status "$name" 905 'github-actions[bot]' 82 "$words"
  row "$name" 2 'close-round 1 82' 'its findings could not be read or were withheld, or none got a thread (all outside the diff, or refused by GitHub)' '--legacy closes it'
  scenario "$name-legacy"
  status "$name-legacy" 905 'github-actions[bot]' 82 "$words"
  put "$name-legacy" want_minimized '905\n558\n'
  row "$name-legacy" 0 'close-round 1 82 558 --legacy' 'round 82 closed'
done

scenario close-zero-inline
status close-zero-inline 906 'github-actions[bot]' 81 0
put close-zero-inline want_minimized '906\n558\n'
row close-zero-inline 0 'close-round 1 81 558' 'round 81 closed: 0 marked finding(s) answered'

round close-summary-not-mine op:fixed op:not
put close-summary-not-mine by.559 'someone'
row close-summary-not-mine 1 'close-round 1 77 559' "comment 559 is someone's, not yours (op); nothing was minimized"

scenario close-legacy
status close-legacy 904 'github-actions[bot]' 80
put close-legacy want_minimized '904\n556\n'
row close-legacy 0 'close-round 1 80 556 --legacy' 'round 80 closed: 0 marked finding(s) answered'

scenario close-legacy-first
status close-legacy-first 904 'github-actions[bot]' 80
put close-legacy-first want_minimized '904\n'
row close-legacy-first 0 'close-round 1 80 --legacy' 'round 80 closed'

scenario close-no-status
put close-no-status perm.op 'write'
thread close-no-status PRRT_c 103 78/1 src/c.rs 7 7 false false op:fixed github-actions 'Run 78 finding'
status close-no-status 901 'github-actions[bot]' 77
row close-no-status 1 'close-round 1 78' 'no status comment of run 78 on #1'

round close-bad-summary-id op:fixed op:not
row close-bad-summary-id 1 'close-round 1 77 abc' 'not a summary comment id: abc'

# --- unminimize and usage ----------------------------------------------------
scenario unminimize
put unminimize want_unminimized '901\n'
row unminimize 0 'unminimize 901' 'comment 901 minimized: false'

scenario usage-none
row usage-none 1 '' 'tools/review/threads.sh list <pr>' 'tools/review/threads.sh unminimize <issue-comment-id>'
scenario usage-unknown
row usage-unknown 1 'resolve 1' 'tools/review/threads.sh list <pr>'
scenario usage-bad-pr
row usage-bad-pr 1 'list 01' 'not a PR number: 01'
scenario usage-bad-run
row usage-bad-run 1 'close-round 1 run77' 'not a run id: run77'

if [ "$fails" -ne 0 ]; then echo "test-threads: $fails row(s) FAILED"; exit 1; fi
echo 'test-threads: every row PASSED'
