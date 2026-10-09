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
#   <original line> <outdated> <resolved> <comment count> <author|null> <first line>
thread() {
  local marker=""
  [ "$4" = - ] || marker="\n\n<!-- claude-review finding=$4 -->"
  jq -n --arg t "$2" --argjson c "$3" --arg path "$5" --argjson line "$6" --argjson orig "$7" \
    --argjson out "$8" --argjson res "$9" --argjson n "${10}" --arg who "${11}" \
    --arg body "$(printf '**%s**\n\nThe failure scenario.%b' "${12}" "$marker")" \
    '{id: $t, isResolved: $res, isOutdated: $out, comments: {totalCount: $n, nodes: [{databaseId: $c,
      body: $body, path: $path, line: $line, originalLine: $orig,
      author: (if $who == "null" then null else {login: $who} end)}]}}' >>"$tmp/$1/threads"
}
# status <scenario> <comment id> <login> <run id>: an issue comment linking that run.
status() {
  jq --argjson id "$2" --arg who "$3" --arg run "$4" \
    '. + [{id: $id, user: {login: $who}, body: ("**Claude review** of `abc1234` · [run](https://github.com/o/r/actions/runs/" + $run + ")")}]' \
    "$tmp/$1/issues" >"$tmp/$1/issues.new" && mv "$tmp/$1/issues.new" "$tmp/$1/issues"
}

# round <scenario> <comments on 77/1> <comments on 77/2>: a PR as the round
# leaves it — run 77's two findings, run 78's one, two threads from before the
# markers, another author's thread, a deleted author's thread.
round() {
  scenario "$1"
  thread "$1" PRRT_a 101 77/1 src/a.rs 12 12 false false "$2" github-actions 'Finding one'
  thread "$1" PRRT_b 102 77/2 src/b.rs null 40 true false "$3" github-actions 'Finding two'
  thread "$1" PRRT_c 103 78/1 src/c.rs 7 7 false false 1 github-actions 'Run 78 finding'
  thread "$1" PRRT_d 104 - docs/d.md 3 3 false true 2 github-actions 'Old \"quoted\" finding'
  thread "$1" PRRT_e 105 - docs/e.md null 9 true false 1 github-actions 'Old outdated finding'
  thread "$1" PRRT_h 106 - src/h.rs 5 5 false false 1 someone 'A human comment'
  thread "$1" PRRT_g 107 - src/g.rs 6 6 false false 1 null 'A ghost comment'
  status "$1" 900 'github-actions[bot]' 770
  status "$1" 901 'github-actions[bot]' 77
  status "$1" 902 someone 77
}

# --- list --------------------------------------------------------------------
round list 1 1
row list 0 'list 1' \
  'PRRT_a  comment=101  run=77/1  src/a.rs:12  open  replies=0  | Finding one' \
  'PRRT_b  comment=102  run=77/2  src/b.rs:40~  open  replies=0  | Finding two' \
  'PRRT_d  comment=104  run=-  docs/d.md:3  resolved  replies=1  | Old \"quoted\" finding' \
  'PRRT_e  comment=105  run=-  docs/e.md:9~  open  replies=0' \
  '5 bot thread(s) on #1: 1 resolved, 2 outdated, 1 with a reply' \
  '!PRRT_h' '!PRRT_g' '!\\'

scenario list-read-fails
put list-read-fails threadsfail ''
row list-read-fails 1 'list 1' 'HTTP 502' '!bot thread(s)'

# --- reply -------------------------------------------------------------------
round reply-fixed 1 1
put reply-fixed want_posted '101 **Fixed in `abcdef1`.** the test pins it\n'
put reply-fixed want_resolved 'PRRT_a\n'
row reply-fixed 0 'reply 1 101 --fixed abcdef1234567 the test pins it' 'resolved: true'

round reply-not-changed-by-thread 1 1
put reply-not-changed-by-thread want_posted '102 **Not changed.** by ruling\n'
put reply-not-changed-by-thread want_resolved 'PRRT_b\n'
row reply-not-changed-by-thread 0 'reply 1 PRRT_b --not-changed by ruling' 'resolved: true'

round reply-pending 1 1
put reply-pending want_posted '103 **Not changed, awaiting ruling.** needs the operator\n'
row reply-pending 0 'reply 1 103 --pending needs the operator' 'left open (awaiting ruling)'

round reply-unknown-id 1 1
row reply-unknown-id 1 'reply 1 999 --fixed abcdef1 proof' 'no bot thread on #1 has id 999'

round reply-human-thread 1 1
row reply-human-thread 1 'reply 1 PRRT_h --not-changed why' 'no bot thread on #1 has id PRRT_h'

round reply-no-text 1 1
row reply-no-text 1 'reply 1 101 --not-changed' 'a reply needs the proof or the reason'

round reply-fixed-no-sha 1 1
row reply-fixed-no-sha 1 'reply 1 101 --fixed the test pins it' "--fixed needs the fix commit's sha first: the"

round reply-fixed-sha-only 1 1
row reply-fixed-sha-only 1 'reply 1 101 --fixed abcdef1' 'a reply needs the proof or the reason'

round reply-bad-mode 1 1
row reply-bad-mode 1 'reply 1 101 --done proof' 'tools/review/threads.sh reply'

# --- close-round -------------------------------------------------------------
round close-unanswered 1 2
row close-unanswered 2 'close-round 1 77' '1 finding(s) of run 77 have no reply yet' \
  '77/1 src/a.rs:12 (comment 101) Finding one' '!77/2'

scenario close-resolved-no-reply
thread close-resolved-no-reply PRRT_a 101 77/1 src/a.rs 12 12 false true 1 github-actions 'Finding one'
status close-resolved-no-reply 901 'github-actions[bot]' 77
row close-resolved-no-reply 2 'close-round 1 77' '1 finding(s) of run 77 have no reply yet' '77/1'

round close-answered 2 2
put close-answered want_minimized '901\n555\n'
row close-answered 0 'close-round 1 77 555' 'comment 901 minimized: true' \
  'round 77 closed: 2 marked finding(s) answered'

round close-no-markers 2 2
row close-no-markers 2 'close-round 1 79' 'no thread on #1 carries a finding marker of run 79' 'needs --legacy'

scenario close-legacy
status close-legacy 903 'github-actions[bot]' 80
put close-legacy want_minimized '903\n556\n'
row close-legacy 0 'close-round 1 80 556 --legacy' 'round 80 closed: 0 marked finding(s) answered'

scenario close-legacy-first
status close-legacy-first 903 'github-actions[bot]' 80
put close-legacy-first want_minimized '903\n'
row close-legacy-first 0 'close-round 1 80 --legacy' 'round 80 closed'

scenario close-no-status
thread close-no-status PRRT_c 103 78/1 src/c.rs 7 7 false false 2 github-actions 'Run 78 finding'
status close-no-status 901 'github-actions[bot]' 77
row close-no-status 1 'close-round 1 78' 'no status comment of run 78 on #1'

round close-bad-summary-id 2 2
row close-bad-summary-id 1 'close-round 1 77 abc' 'not a summary comment id: abc'

# --- unminimize and usage ----------------------------------------------------
scenario unminimize
put unminimize want_unminimized '901\n'
row unminimize 0 'unminimize 901' 'comment 901 minimized: false'

scenario usage-none
row usage-none 1 '' 'tools/review/threads.sh list <pr>'
scenario usage-unknown
row usage-unknown 1 'resolve 1' 'tools/review/threads.sh list <pr>'
scenario usage-bad-pr
row usage-bad-pr 1 'list 01' 'not a PR number: 01'
scenario usage-bad-run
row usage-bad-run 1 'close-round 1 run77' 'not a run id: run77'

if [ "$fails" -ne 0 ]; then echo "test-threads: $fails row(s) FAILED"; exit 1; fi
echo 'test-threads: every row PASSED'
