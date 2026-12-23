#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# What each Claude review round on a PR produced, as a Markdown table.
#
#   tools/review/yield.sh <pr>...
#
# One row per review run, read from the bot's status comments (`**Claude
# review** of …`, `… incomplete** for …`, `… did not complete** for …`,
# `… withheld** for …`; the
# `/review help` reply is not a run): run id, when (UTC), kind (whole PR,
# commits since, or a `delta` that fell back to the whole PR), the reviewed
# range, model, effort, state (certified / incomplete / did not complete /
# withheld: report.py found a credential in the final message or in the
# review agent's last one, or the session's permission mode was not `default`),
# inline and listed counts; then, from the review threads carrying that run's
# finding marker (tools/review/report.py), how many have a reply and how many
# are resolved — `-` for a run from before the markers. A last table gives
# each PR's rounds by state. A field the status comment does not carry (a
# Report step that failed before it knew the model; the inline count of a run
# whose findings were not read, were withheld or got no thread, or that
# reported more than are handled) is `-`.
# `listed` changed meaning with report.py: before it, the count of findings
# in the summary's JSON, which carried every finding (so it was the run's
# total); after it,
# only the findings that could not be anchored inline.
#
# Classification (real / earlier-fix / polish / false) stays manual, in a
# yield file kept outside the repository (docs/build/review-process.md,
# Metrics); this is the mechanical half. Reads the first 100 review threads
# per PR (the most any PR has had is 15). Needs `gh` and a checkout of the
# repo (gh's `{owner}`/`{repo}` placeholders). Exit: 0 printed; 1 usage or
# a failed call. Tested by tools/review/test-yield.sh.
set -euo pipefail

usage() { sed -n '7p' "$0" | sed 's/^# \{0,3\}/usage: /' >&2; exit 1; }

[ $# -ge 1 ] || usage
for pr in "$@"; do
  [[ "$pr" =~ ^[1-9][0-9]*$ ]] || { echo "yield.sh: not a PR number: $pr" >&2; exit 1; }
done

runs=""
summary=""
for pr in "$@"; do
  # Captured first, so a failed read stops the script instead of printing an
  # empty table. `--paginate` prints one array per page.
  comments=$(gh api --paginate "repos/{owner}/{repo}/issues/${pr}/comments")
  threads=$(gh api graphql -F owner='{owner}' -F name='{repo}' -F pr="$pr" -f query='
    query($owner: String!, $name: String!, $pr: Int!) {
      repository(owner: $owner, name: $name) { pullRequest(number: $pr) {
        reviewThreads(first: 100) { nodes { isResolved comments(first: 1) { totalCount nodes { body author { login } } } } } } } }')
  # Both through files, not argv: one argument over 128 KiB fails on Linux.
  out=$(jq -rn --arg pr "$pr" --slurpfile t <(printf '%s' "$threads") --slurpfile pages <(printf '%s' "$comments") '
    def field(re): (capture(re) | .v) // "-";
    ([ $t[0].data.repository.pullRequest.reviewThreads.nodes[]
       | select((.comments.nodes[0].author.login // "") | startswith("github-actions"))
       | (.comments.nodes[0].body | capture("<!-- claude-review finding=(?<run>[0-9]+)/[0-9]+ -->") | .run) as $run
       | {run: $run, replied: (.comments.totalCount > 1), resolved: .isResolved} ]
     | group_by(.run) | map({key: .[0].run, value: .}) | from_entries) as $marked
    | [ $pages[][]
        | select(.user.login == "github-actions[bot]")
        | (.body | split("\n")[0]) as $head
        | select($head | test("^\\*\\*Claude review( incomplete| did not complete| withheld)?\\*\\* (of|for) "))
        | ($head | field("/actions/runs/(?<v>[0-9]+)")) as $run
        | {
            run: $run,
            when: (.created_at | sub("T"; " ") | sub(":[0-9]{2}Z$"; "Z")),
            # report.py writes the fallback notice as a line of its own; the
            # session prose below it may quote the words.
            kind: (if (.body | split("\n") | any(. == "`delta` had no certified review on this PR to start from, so this reviewed the whole PR.")) then "whole PR (delta fell back)"
                   elif ($head | test("\\(the whole PR, from ")) then "whole PR"
                   elif ($head | test("\\(the commits since ")) then "commits since"
                   else "-" end),
            range: ($head | field("(of|for) `(?<v>[0-9a-f.]+)`")),
            model: ($head | field(" · `(?<v>[^`]+)` · effort")),
            effort: ($head | field("effort `(?<v>[^`]+)`")),
            state: (if ($head | startswith("**Claude review** ")) then "certified"
                    elif ($head | startswith("**Claude review incomplete** ")) then "incomplete"
                    elif ($head | startswith("**Claude review withheld** ")) then "withheld"
                    else "did not complete" end),
            inline: ($head | field("(?<v>[0-9]+) inline finding")),
            listed: (if ($head | test("inline finding")) then ($head | field("(?<v>[0-9]+) listed in the summary") | if . == "-" then "0" else . end) else "-" end),
            threads: ($marked[$run] // null)
          } ]
    | (.[] | "| #\($pr) | \(.run) | \(.when) | \(.kind) | `\(.range)` | \(.model) | \(.effort) | \(.state) | \(.inline) | \(.listed) | "
             + (if .threads == null then "- | - | - |"
                else "\(.threads | length) | \(.threads | map(select(.replied)) | length) | \(.threads | map(select(.resolved)) | length) |" end)),
      "\u001f| #\($pr) | \(length) | \(map(select(.state == "certified")) | length) | \(map(select(.state == "incomplete")) | length) | \(map(select(.state == "did not complete")) | length) | \(map(select(.state == "withheld")) | length) |"')
  runs+=$(grep -v $'^\037' <<<"$out" || true)$'\n'
  summary+=$(grep $'^\037' <<<"$out" | tr -d $'\037')$'\n'
done

echo '| PR | run | when (UTC) | kind | reviewed | model | effort | state | inline | listed | marked threads | replied | resolved |'
echo '|---|---|---|---|---|---|---|---|---|---|---|---|---|'
printf '%s' "$runs" | grep . || true
echo
echo '| PR | rounds | certified | incomplete | did not complete | withheld |'
echo '|---|---|---|---|---|---|'
printf '%s' "$summary" | grep .
