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
# first parent's did not), and the runs are EVERY `workflow_dispatch` run of CI
# on main for that commit (a second dispatch queues behind the first rather
# than cancelling it, so there can be several), each at its latest attempt,
# so a re-run of a cancelled producer counts. The version is closed when any
# one run has all three producers green; otherwise the newest run is
# reported, with what to do.
#
# The producers run on demand since 2026-10-14 (a merge builds no bundle), so
# the close procedure dispatches them while the bump is main's tip:
#
#   gh workflow run ci.yml --ref main
#
# A dispatch builds the branch's tip, so once a later merge lands the bump can
# no longer get one. A version closed before the change was judged on its
# `push` run, which carried the producers then: a push run is judged too, but
# only when a producer job of it ran (a push run since the change lists them
# as skipped), and the newest dispatch run is the one reported.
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

# Every CI run of the bump commit on main for one event, newest first, as
# "<id>\t<url>\t<status>\t<conclusion>" lines.
ci_runs() {
  gh run list --workflow ci.yml --commit "$bump" --branch main --event "$1" --limit 100 \
    --json databaseId,url,status,conclusion \
    --jq '.[] | [(.databaseId|tostring), .url, .status, (.conclusion // "")] | @tsv' \
    2>/dev/null
}
run_jobs() {
  gh run view "$1" --json jobs \
    --jq '.jobs[] | [.name, .status, (.conclusion // "")] | @tsv' 2>/dev/null
}
# Print the three producers' outcomes from a run's jobs; succeed iff all
# three succeeded.
producers_green() {
  local producer line job_status job_conclusion green=0
  for producer in proxd-artifact-linux proxd-artifact-macos proxd-artifact-windows; do
    line="$(awk -F'\t' -v p="$producer" '$1 == p' <<<"$1")"
    if [[ -z "$line" ]]; then
      printf '  %-24s missing from the run\n' "$producer"
      green=1
      continue
    fi
    IFS=$'\t' read -r _ job_status job_conclusion <<<"$line"
    printf '  %-24s %s\n' "$producer" "${job_conclusion:-$job_status}"
    [[ "$job_conclusion" == success ]] || green=1
  done
  return "$green"
}

# Closed by ANY run with three green producers; otherwise report the newest
# candidate (dispatch runs first, newest first).
run="" jobs=""
for event in workflow_dispatch push; do
  runs="$(ci_runs "$event")" || { echo "cannot list CI runs for ${bump}" >&2; exit 2; }
  while IFS=$'\t' read -r id url status conclusion; do
    [[ -n "$id" ]] || continue
    these="$(run_jobs "$id")" || { echo "cannot read the jobs of run ${id}" >&2; exit 2; }
    # Before 2026-10-14 a push run carried the producers; a later one lists
    # them skipped and built nothing, so it is not a candidate.
    if [[ "$event" == push ]] &&
       ! awk -F'\t' '$1 ~ /^proxd-artifact-/ && $3 != "skipped" { found = 1 } END { exit !found }' <<<"$these"; then
      continue
    fi
    if producers_green "$these" >/dev/null; then
      echo "run ${id} (${status}${conclusion:+ / $conclusion}): ${url}"
      producers_green "$these"
      echo "CLOSED: ${version}'s three bundle producers succeeded"
      exit 0
    fi
    if [[ -z "$run" ]]; then
      run="$id" jobs="$these"
      run_id="$id" run_url="$url" run_status="$status" run_conclusion="$conclusion"
    fi
  done <<<"$runs"
done
if [[ -z "$run" ]]; then
  echo "NOT CLOSED: no CI workflow_dispatch run on main for ${bump}"
  # GitHub's tip NOW, not the fetch at the top: the queue may have merged since.
  tip="$(gh api 'repos/{owner}/{repo}/commits/main' --jq .sha 2>/dev/null)" \
    || { echo "cannot read main's tip from GitHub" >&2; exit 2; }
  [[ -n "$tip" ]] || { echo "cannot read main's tip from GitHub (empty answer)" >&2; exit 2; }
  if [[ "$tip" == "$bump" ]]; then
    echo "main's tip is the bump right now, so a dispatch can still build it: gh workflow run ci.yml --ref main"
    echo "a dispatch builds whatever is main's tip when it starts. Re-run this check once its producers finish: it judges only a run of ${bump:0:12}, so if a merge lands first it still says NOT CLOSED, and then ask the operator how to close ${version}"
  else
    echo "main's tip is now ${tip:0:12}, past the bump: a dispatch builds the tip, not ${bump:0:12}, so it cannot close ${version}; ask the operator how to close it"
  fi
  exit 1
fi
echo "run ${run_id} (${run_status}${run_conclusion:+ / $run_conclusion}): ${run_url}"
producers_green "$jobs" || true
if [[ "$run_status" != completed ]]; then
  echo "NOT CLOSED: run ${run_id} is ${run_status}; re-run this check when it finishes"
  exit 1
fi
# Not "fix forward": a fix lands as a new commit, and only the bump's own
# bundles close the version.
echo "NOT CLOSED: a producer of run ${run_id} did not succeed. Delete the run's artifacts (docs/build/release.md, section 3), then re-run all its jobs: gh run rerun ${run_id} rebuilds the same commit, ${bump:0:12}. Not with --failed: the bundle jobs refuse sources of an earlier attempt. If the bump can no longer be built, ask the operator how to close ${version}"
exit 1
