#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for yield.sh, with a PATH-shimmed `gh`. One row per thing
# the script decides: each status-comment shape becomes its run row (a
# certified whole-PR run with inline and listed counts, a certified `delta`,
# a `delta` that fell back to the whole PR (and one whose prose only quotes
# the notice, which did not), an incomplete run, a run that did
# not complete, a withheld run, and report.py's early "did not complete" that carries no
# model or effort), read across two pages; what is not a run is left out (the
# `/review help` reply, a human quoting a status line, a bot comment that is
# not a status); marked threads are counted per run (replied, resolved), a
# run without them shows `-`, and a pre-marker thread or a human's thread
# quoting a marker counts for no run; the per-PR rounds table, a PR with no
# runs included; a failed comment or thread read prints no table; usage
# errors. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/yield-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
fails=0

# Only the calls the script makes; anything else is a loud failure, recorded.
# Both reads answer raw JSON: the comments one array per page, as
# `--paginate` prints them.
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
case "$*" in
  'api --paginate repos/{owner}/{repo}/issues/'*'/comments')
    pr="${3#repos/\{owner\}/\{repo\}/issues/}"; pr="${pr%/comments}"
    if [ -e "$FAKE/commentsfail" ]; then echo 'HTTP 502: Bad Gateway' >&2; exit 1; fi
    cat "$FAKE/comments.$pr".* 2>/dev/null || echo '[]' ;;
  'api graphql -F owner={owner} -F name={repo} -F pr='*' -f query='*'reviewThreads(first: 100)'*)
    pr="${8#pr=}"
    if [ -e "$FAKE/threadsfail" ]; then echo 'HTTP 502: Bad Gateway (https://api.github.com/graphql)' >&2; exit 1; fi
    [ -e "$FAKE/threads.$pr" ] || : >"$FAKE/threads.$pr"
    jq -s '{data: {repository: {pullRequest: {reviewThreads: {nodes: .}}}}}' "$FAKE/threads.$pr" ;;
  *) echo "gh $*" >>"$FAKE/unexpected"; echo "fake gh: unexpected call: gh $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/gh"

mkdir -p "$tmp/instrument"
FAKE="$tmp/instrument" "$tmp/bin/gh" pr merge 1 >/dev/null 2>&1; s=$?
if [ "$s" -eq 99 ] && [ -s "$tmp/instrument/unexpected" ]; then
  echo 'PASS  instrument: the fake gh refuses an unknown call'
else
  echo "FAIL  instrument: the fake gh answered an unknown call (exit $s)"; fails=$((fails + 1))
fi

# row <scenario> <exit> <args> [needle...]: `!TEXT` must NOT appear; a needle
# starting with `|` must be a whole line.
row() {
  local name="$1" want_exit="$2" args="$3"; shift 3
  local fake="$tmp/$name" out status needle verdict=PASS
  # shellcheck disable=SC2086 # the args column is word-split on purpose
  PATH="$tmp/bin:$PATH" FAKE="$fake" "$here/yield.sh" $args >"$fake/out" 2>&1
  status=$?
  out="$(cat "$fake/out")"
  if [ -e "$fake/unexpected" ]; then verdict="FAIL (unexpected call: $(head -n 1 "$fake/unexpected"))"
  elif [ "$status" -ne "$want_exit" ]; then verdict="FAIL (exit $status, expected $want_exit)"
  else
    for needle in "$@"; do
      case "$needle" in
        '!'*) if grep -Fq -- "${needle#!}" <<<"$out"; then verdict="FAIL (present: ${needle#!})"; break; fi ;;
        '|'*) grep -Fxq -- "$needle" <<<"$out" || { verdict="FAIL (no line: $needle)"; break; } ;;
        *) grep -Fq -- "$needle" <<<"$out" || { verdict="FAIL (missing: $needle)"; break; } ;;
      esac
    done
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$out"; fi
}
scenario() { mkdir -p "$tmp/$1"; }
# comment <scenario> <pr> <page> <login> <created_at> <body>
comment() {
  local f="$tmp/$1/comments.$2.$3"
  [ -e "$f" ] || echo '[]' >"$f"
  jq --arg who "$4" --arg at "$5" --arg body "$(printf '%b' "$6")" '. + [{user: {login: $who}, created_at: $at, body: $body}]' \
    "$f" >"$f.new" && mv "$f.new" "$f"
}
# thread <scenario> <pr> <marker run/n|-> <comment count> <resolved> [author]
thread() {
  local body="**A finding**"
  [ "$3" = - ] || body="$body"$'\n\n'"<!-- claude-review finding=$3 -->"
  jq -n --arg body "$body" --argjson n "$4" --argjson res "$5" --arg who "${6:-github-actions}" \
    '{isResolved: $res, comments: {totalCount: $n, nodes: [{body: $body, author: {login: $who}}]}}' >>"$tmp/$1/threads.$2"
}
B='github-actions[bot]'
U='https://github.com/o/r/actions/runs'

# --- one PR, every shape -----------------------------------------------------
scenario shapes
comment shapes 1 1 "$B" 2026-10-09T05:00:41Z "**Claude review** of \`aaaaaaa\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · 3 inline finding(s) · 1 listed in the summary · [run]($U/11)\n\nCoverage certified."
comment shapes 1 1 "$B" 2026-10-09T05:10:00Z "**Claude review — usage**\n\n\`/review [range] [effort] [model]\` … [run]($U/99)"
comment shapes 1 1 someone 2026-10-09T05:11:00Z "**Claude review** of \`aaaaaaa\` (the whole PR, from \`bbbbbbb\`) · quoted · [run]($U/98)"
comment shapes 1 1 "$B" 2026-10-09T05:12:00Z "Started a review: [run]($U/97)"
comment shapes 1 2 "$B" 2026-10-09T06:00:00Z "**Claude review** of \`aaaaaaa..ccccccc\` (the commits since \`aaaaaaa\`) · \`claude-opus-5-5\` · effort \`medium\` · 0 inline finding(s) · [run]($U/12)"
comment shapes 1 2 "$B" 2026-10-09T07:00:00Z "**Claude review** of \`ddddddd\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · 2 inline finding(s) · [run]($U/13)\n\nCoverage certified.\n\n\`delta\` had no certified review on this PR to start from, so this reviewed the whole PR."
comment shapes 1 2 "$B" 2026-10-09T08:00:00Z "**Claude review incomplete** for \`eeeeeee\` (the whole PR, from \`bbbbbbb\`) · \`claude-fable-5-1\` · effort \`high\` · 0 inline finding(s) · 9 listed in the summary · [run]($U/14)"
comment shapes 1 2 "$B" 2026-10-09T09:00:00Z "**Claude review did not complete** for \`fffffff\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · 0 inline finding(s) · [run]($U/15)"
comment shapes 1 2 "$B" 2026-10-09T10:00:00Z "**Claude review did not complete** for \`1234567\` · [run]($U/16)\n\nThe Report step failed."
comment shapes 1 2 "$B" 2026-10-09T11:00:00Z "**Claude review** of \`2345678\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · 0 inline finding(s) · [run]($U/17)\n\nCoverage certified.\n\nThe prose quotes yield.sh: \`delta\` had no certified review on this PR to start from, so this reviewed the whole PR."
comment shapes 1 2 "$B" 2026-10-09T12:00:00Z "**Claude review withheld** for \`3456789\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · 0 inline finding(s) · [run]($U/18)\n\nThe session's final message holds the review's OAuth token or a string shaped like a credential."
comment shapes 1 2 "$B" 2026-12-23T01:00:00Z "**Claude review** of \`4567890\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · no inline findings · 3 listed in the summary · [run]($U/19)"
comment shapes 1 2 "$B" 2026-12-23T02:00:00Z "**Claude review incomplete** for \`5678901\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · findings not read · [run]($U/20)"
comment shapes 1 2 "$B" 2026-12-23T03:00:00Z "**Claude review withheld** for \`6789012\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · findings withheld · [run]($U/22)"
thread shapes 1 11/1 2 true
thread shapes 1 11/2 2 false
thread shapes 1 11/3 1 false
thread shapes 1 13/1 1 true
thread shapes 1 - 3 true
thread shapes 1 11/9 2 true someone
row shapes 0 '1' \
  '| PR | run | when (UTC) | kind | reviewed | model | effort | state | inline | listed | marked threads | replied | resolved |' \
  '| #1 | 11 | 2026-10-09 05:00Z | whole PR | `aaaaaaa` | claude-opus-5-5 | medium | certified | 3 | 1 | 3 | 2 | 1 |' \
  '| #1 | 12 | 2026-10-09 06:00Z | commits since | `aaaaaaa..ccccccc` | claude-opus-5-5 | medium | certified | 0 | 0 | - | - | - |' \
  '| #1 | 13 | 2026-10-09 07:00Z | whole PR (delta fell back) | `ddddddd` | claude-opus-5-5 | medium | certified | 2 | 0 | 1 | 0 | 1 |' \
  '| #1 | 14 | 2026-10-09 08:00Z | whole PR | `eeeeeee` | claude-fable-5-1 | high | incomplete | 0 | 9 | - | - | - |' \
  '| #1 | 15 | 2026-10-09 09:00Z | whole PR | `fffffff` | claude-opus-5-5 | medium | did not complete | 0 | 0 | - | - | - |' \
  '| #1 | 16 | 2026-10-09 10:00Z | - | `1234567` | - | - | did not complete | - | - | - | - | - |' \
  '| #1 | 17 | 2026-10-09 11:00Z | whole PR | `2345678` | claude-opus-5-5 | medium | certified | 0 | 0 | - | - | - |' \
  '| #1 | 18 | 2026-10-09 12:00Z | whole PR | `3456789` | claude-opus-5-5 | medium | withheld | 0 | 0 | - | - | - |' \
  '| #1 | 19 | 2026-12-23 01:00Z | whole PR | `4567890` | claude-opus-5-5 | medium | certified | - | 3 | - | - | - |' \
  '| #1 | 20 | 2026-12-23 02:00Z | whole PR | `5678901` | claude-opus-5-5 | medium | incomplete | - | - | - | - | - |' \
  '| #1 | 22 | 2026-12-23 03:00Z | whole PR | `6789012` | claude-opus-5-5 | medium | withheld | - | - | - | - | - |' \
  '| PR | rounds | certified | incomplete | did not complete | withheld |' \
  '| #1 | 11 | 5 | 2 | 2 | 2 |' \
  '!| 99 |' '!| 98 |' '!| 97 |'

# --- two PRs, one with no runs -----------------------------------------------
scenario two-prs
comment two-prs 3 1 "$B" 2026-10-09T05:00:00Z "**Claude review** of \`aaaaaaa\` (the whole PR, from \`bbbbbbb\`) · \`claude-opus-5-5\` · effort \`medium\` · 1 inline finding(s) · [run]($U/21)"
row two-prs 0 '3 2' \
  '| #3 | 21 | 2026-10-09 05:00Z | whole PR | `aaaaaaa` | claude-opus-5-5 | medium | certified | 1 | 0 | - | - | - |' \
  '| #3 | 1 | 1 | 0 | 0 | 0 |' '| #2 | 0 | 0 | 0 | 0 | 0 |' '!| #2 | 2'

# --- failed reads and usage --------------------------------------------------
scenario comments-fail
: >"$tmp/comments-fail/commentsfail"
row comments-fail 1 '1' 'HTTP 502' '!| PR |'
scenario threads-fail
: >"$tmp/threads-fail/threadsfail"
row threads-fail 1 '1' 'HTTP 502' '!| PR |'
scenario usage-none
row usage-none 1 '' 'usage: tools/review/yield.sh <pr>...'
scenario usage-bad-pr
row usage-bad-pr 1 '1 01' 'not a PR number: 01'

if [ "$fails" -ne 0 ]; then echo "test-yield: $fails row(s) FAILED"; exit 1; fi
echo 'test-yield: every row PASSED'
