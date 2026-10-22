#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Publish ONE file change as ONE GitHub-signed commit on a standing branch,
# reset onto the base each time — the advisories lane's frontend-autofix
# commit path (.github/workflows/advisories.yml).
#
# Why the API, not `git commit` + `git push --force`: main requires signed
# commits, and a locally made bot commit is unsigned, so its PR can never
# merge (#339; #705, merged only as a hand-cut signed copy, #706).
# createCommitOnBranch commits "are
# automatically signed by GitHub ... and will be marked as verified" (the
# mutation's own schema description) and cannot carry a custom author —
# the commit is the App's.
#
# Why a run-scoped staging branch: createCommitOnBranch only appends to an
# existing branch head. Resetting the standing branch to the base first
# would leave the open PR at zero commits between two calls (an extra
# synchronize and a full CI run on an empty diff). Instead the
# commit is built on a throwaway ref at the base, checked Verified, and only
# then is the standing branch moved to it — one ref update, from the old
# head straight to the new signed commit. Nothing is published if any step
# before that move fails.
#
# Environment (all required):
#   GH_TOKEN              the App installation token (contents: write)
#   REPO                  owner/name
#   BASE_BRANCH           the PR base (main)
#   HEAD_BRANCH           the standing branch (advisories/bun-autofix)
#   STAGING_BRANCH        a run-scoped scratch branch name
#   FILE_PATH             the repo path committed (app/bun.lock)
#   FILE_SRC              the local file holding its new contents
#   EXPECTED_BASE_BLOB    git blob id of FILE_PATH the fix started from;
#                         refuse (exit 3) if the base has since moved it
#   MSG_HEADLINE          commit headline
#   MSG_BODY_FILE         file holding the commit body
# Prints the new commit oid on stdout. Exit 3 = stale base (nothing done).
set -euo pipefail

for v in GH_TOKEN REPO BASE_BRANCH HEAD_BRANCH STAGING_BRANCH FILE_PATH FILE_SRC \
  EXPECTED_BASE_BLOB MSG_HEADLINE MSG_BODY_FILE; do
  [ -n "${!v:-}" ] || { echo "signed-commit: $v is unset" >&2; exit 2; }
done
[ "$STAGING_BRANCH" != "$HEAD_BRANCH" ] && [ "$STAGING_BRANCH" != "$BASE_BRANCH" ] \
  || { echo "signed-commit: STAGING_BRANCH must be a scratch name" >&2; exit 2; }

work="$(mktemp -d)"
staged=0
cleanup() {
  if [ "$staged" = 1 ]; then
    gh api -X DELETE "repos/$REPO/git/refs/heads/$STAGING_BRANCH" >/dev/null \
      || echo "::warning::could not delete the staging branch $STAGING_BRANCH — delete it by hand" >&2
  fi
  rm -rf "$work"
}
trap cleanup EXIT

base="$(gh api "repos/$REPO/git/ref/heads/$BASE_BRANCH" --jq .object.sha)"
[[ "$base" =~ ^[0-9a-f]{40}$ ]] || { echo "signed-commit: bad base oid '$base'" >&2; exit 1; }
base_blob="$(gh api "repos/$REPO/contents/$FILE_PATH?ref=$base" --jq .sha)"
if [ "$base_blob" != "$EXPECTED_BASE_BLOB" ]; then
  echo "signed-commit: $BASE_BRANCH's $FILE_PATH moved during the run ($EXPECTED_BASE_BLOB -> $base_blob); the next firing retries" >&2
  exit 3
fi

gh api -X POST "repos/$REPO/git/refs" -f "ref=refs/heads/$STAGING_BRANCH" -f "sha=$base" >/dev/null
staged=1

# Contents go through files, never argv: a base64 lockfile can outgrow
# Linux's 128 KiB single-argument cap.
base64 <"$FILE_SRC" | tr -d '\n' >"$work/contents.b64"
jq -n \
  --arg query 'mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid } } }' \
  --arg repo "$REPO" --arg branch "$STAGING_BRANCH" --arg head "$base" \
  --arg headline "$MSG_HEADLINE" --rawfile body "$MSG_BODY_FILE" \
  --arg path "$FILE_PATH" --rawfile contents "$work/contents.b64" \
  '{query: $query, variables: {input: {
      branch: {repositoryNameWithOwner: $repo, branchName: $branch},
      expectedHeadOid: $head,
      message: {headline: $headline, body: $body},
      fileChanges: {additions: [{path: $path, contents: $contents}]}}}}' \
  >"$work/payload.json"
oid="$(gh api graphql --input "$work/payload.json" --jq '.data.createCommitOnBranch.commit.oid')"
[[ "$oid" =~ ^[0-9a-f]{40}$ ]] || { echo "signed-commit: createCommitOnBranch returned no commit ('$oid')" >&2; exit 1; }

# Check before publishing: signed + Verified, parented on the base, touching
# exactly the one file. A miss here leaves the standing branch untouched.
check="$(gh api "repos/$REPO/commits/$oid" \
  --jq '[.commit.verification.verified, ([.parents[].sha] | join(",")), ([.files[].filename] | join(","))] | @tsv')"
IFS=$'\t' read -r verified parents files <<<"$check"
if [ "$verified" != true ] || [ "$parents" != "$base" ] || [ "$files" != "$FILE_PATH" ]; then
  echo "signed-commit: $oid failed the pre-publish check (verified=$verified parents=$parents files=$files); the standing branch is untouched" >&2
  exit 1
fi

exists="$(gh api "repos/$REPO/git/matching-refs/heads/$HEAD_BRANCH" \
  --jq "map(select(.ref == \"refs/heads/$HEAD_BRANCH\")) | length")"
if [ "$exists" = 1 ]; then
  gh api -X PATCH "repos/$REPO/git/refs/heads/$HEAD_BRANCH" -f "sha=$oid" -F force=true >/dev/null
else
  gh api -X POST "repos/$REPO/git/refs" -f "ref=refs/heads/$HEAD_BRANCH" -f "sha=$oid" >/dev/null
fi
echo "$oid"
