#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Is a version closed? docs/versioning.md: "a version rev's close includes its
# artifacts" — the merge to `main` that carries the version bump is not a close
# until a CI run of THAT commit has produced all three bundles:
#
#   proxd-artifact-linux, proxd-artifact-macos, proxd-artifact-windows
#
# (the guest-image jobs feed all three producers, so their failure shows here
# as a producer that never succeeded).
#
#   tools/release/verify-close.sh 0.27.1
#
# This replaces a procedural rule and its hand-written record: GitHub cannot
# gate a merge on post-merge jobs, so the close used to be claimed in prose and
# an exception recorded by a docs commit. The facts all live in git and in the
# run, so they are read, not written: the bump commit is the first-parent
# commit on `main` whose `[workspace.package].version` became <version> (its
# first parent's did not), and the run is that commit's newest
# `workflow_dispatch` run of CI on main — its latest attempt, so a re-run of a
# cancelled producer counts.
#
# The producers run on demand since 2026-10-14 (a merge builds no bundle), so
# the close procedure dispatches them while the bump is main's tip:
#
#   gh workflow run ci.yml --ref main
#
# A dispatch builds the branch's tip, so once a later merge lands the bump can
# no longer get one. A version closed before the change was judged on its
# `push` run, which carried the producers then; with no dispatch run, that push
# run is judged when it has producer jobs.
#
# Exit: 0 closed (all three producers succeeded), 1 not closed (a producer did
# not succeed, or the run has not finished or does not exist), 2 usage or a
# lookup failure (no such version on main, git or gh unavailable).
set -uo pipefail

version="${1:-}"
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "usage: $0 <major.minor.patch>" >&2
  exit 2
fi
command -v gh >/dev/null || { echo "gh is not installed" >&2; exit 2; }
git fetch -q origin main || { echo "cannot fetch origin/main" >&2; exit 2; }

# `[workspace.package].version` at a commit — the one version every crate
# inherits, never a dependency's `version = "…"` elsewhere in the file.
workspace_version() {
  git show "$1:Cargo.toml" 2>/dev/null | awk '
    /^\[workspace\.package\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && /^version[ \t]*=/ { sub(/^[^"]*"/, ""); sub(/".*/, ""); print; exit }'
}

# Candidates from the pickaxe (any change to the count of the version string
# in Cargo.toml, on main's first-parent line, merges diffed against their first
# parent), oldest first; the bump is the first that sets the workspace version.
bump=""
while read -r commit; do
  [[ -z "$commit" ]] && continue
  if [[ "$(workspace_version "$commit")" == "$version" &&
        "$(workspace_version "${commit}^1")" != "$version" ]]; then
    bump="$commit"
    break
  fi
done < <(git log origin/main --first-parent --diff-merges=first-parent --reverse \
           -S"\"${version}\"" --format=%H -- Cargo.toml)
if [[ -z "$bump" ]]; then
  echo "no commit on origin/main sets [workspace.package].version to ${version}" >&2
  exit 2
fi
echo "version ${version}: bumped on main by $(git log -1 --format='%h %s' "$bump")"

# The newest CI run of the bump commit on main for one event, as
# "<id>\t<url>\t<status>\t<conclusion>", or nothing.
ci_run() {
  gh run list --workflow ci.yml --commit "$bump" --branch main --event "$1" --limit 1 \
    --json databaseId,url,status,conclusion \
    --jq '.[0] | select(. != null) | [(.databaseId|tostring), .url, .status, (.conclusion // "")] | @tsv' \
    2>/dev/null
}
run_jobs() {
  gh run view "$1" --json jobs \
    --jq '.jobs[] | [.name, .status, (.conclusion // "")] | @tsv' 2>/dev/null
}

run="$(ci_run workflow_dispatch)" || { echo "cannot list CI runs for ${bump}" >&2; exit 2; }
if [[ -n "$run" ]]; then
  IFS=$'\t' read -r run_id run_url run_status run_conclusion <<<"$run"
  jobs="$(run_jobs "$run_id")" || { echo "cannot read the jobs of run ${run_id}" >&2; exit 2; }
else
  # Before 2026-10-14 the push run carried the producers; it counts only if
  # it has them, since a push run after that date never does.
  run="$(ci_run push)" || { echo "cannot list CI runs for ${bump}" >&2; exit 2; }
  if [[ -n "$run" ]]; then
    IFS=$'\t' read -r run_id run_url run_status run_conclusion <<<"$run"
    jobs="$(run_jobs "$run_id")" || { echo "cannot read the jobs of run ${run_id}" >&2; exit 2; }
    awk -F'\t' '$1 ~ /^proxd-artifact-/ { found = 1 } END { exit !found }' <<<"$jobs" || run=""
  fi
fi
if [[ -z "$run" ]]; then
  echo "NOT CLOSED: no CI workflow_dispatch run on main for ${bump}"
  tip="$(git rev-parse origin/main)"
  if [[ "$tip" == "$bump" ]]; then
    echo "build the bundles: gh workflow run ci.yml --ref main (main's tip is the bump), then re-run this check when its producers finish"
  else
    echo "main's tip is now $(git log -1 --format='%h %s' "$tip"): a dispatch builds the tip, not ${bump:0:12}, so it cannot close ${version}; ask the operator how to close it"
  fi
  exit 1
fi
echo "run ${run_id} (${run_status}${run_conclusion:+ / $run_conclusion}): ${run_url}"

closed=1
for producer in proxd-artifact-linux proxd-artifact-macos proxd-artifact-windows; do
  line="$(awk -F'\t' -v p="$producer" '$1 == p' <<<"$jobs")"
  if [[ -z "$line" ]]; then
    printf '  %-24s missing from the run\n' "$producer"
    closed=0
    continue
  fi
  IFS=$'\t' read -r _ job_status job_conclusion <<<"$line"
  printf '  %-24s %s\n' "$producer" "${job_conclusion:-$job_status}"
  [[ "$job_conclusion" == success ]] || closed=0
done

if [[ "$closed" -eq 1 ]]; then
  echo "CLOSED: ${version}'s three bundle producers succeeded"
  exit 0
fi
echo "NOT CLOSED: fix forward, or re-run the failed or cancelled producers (gh run rerun ${run_id} --failed)"
exit 1
