#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Is a version closed? docs/versioning.md: "a version rev's close includes its
# artifacts" — the merge to `main` that carries the version bump is not a close
# until THAT merge's CI run has produced all three bundles:
#
#   proxd-artifact-linux, proxd-artifact-macos, proxd-artifact-windows
#
# (the guest-image jobs feed the macOS and Windows producers, so their failure
# shows here as a producer that never succeeded).
#
#   tools/release/verify-close.sh 0.27.1
#
# This replaces a procedural rule and its hand-written record: GitHub cannot
# gate a merge on post-merge jobs, so the close used to be claimed in prose and
# an exception recorded by a docs commit. The facts all live in git and in the
# run, so they are read, not written: the bump commit is the first-parent
# commit on `main` whose `[workspace.package].version` became <version> (its
# first parent's did not), and the run is that commit's `push` run of CI — its
# latest attempt, so a re-run of a cancelled producer counts.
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

run="$(gh run list --workflow ci.yml --commit "$bump" --event push --limit 1 \
  --json databaseId,url,status,conclusion \
  --jq '.[0] | select(. != null) | [(.databaseId|tostring), .url, .status, (.conclusion // "")] | @tsv' \
  2>/dev/null)" || { echo "cannot list CI runs for ${bump}" >&2; exit 2; }
if [[ -z "$run" ]]; then
  echo "NOT CLOSED: no CI push run for ${bump}"
  exit 1
fi
IFS=$'\t' read -r run_id run_url run_status run_conclusion <<<"$run"
echo "run ${run_id} (${run_status}${run_conclusion:+ / $run_conclusion}): ${run_url}"

jobs="$(gh run view "$run_id" --json jobs \
  --jq '.jobs[] | [.name, .status, (.conclusion // "")] | @tsv' 2>/dev/null)" \
  || { echo "cannot read the jobs of run ${run_id}" >&2; exit 2; }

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
