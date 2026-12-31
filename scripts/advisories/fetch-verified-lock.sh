#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# fetch-verified-lock.sh <run-id> [owner/repo] — copy the advisories lane's
# checked bun.lock into app/bun.lock, for a person to commit (signed, as a
# normal PR). Run from the repo root.
#
# Why a script and not the run summary's text: the fix job
# (frontend-autofix) handles freshly resolved npm packages. It is made to run
# none of their code, but if some ran, it could append its own "ready to
# commit" section to the run's summary and upload artifacts. So nothing here
# comes from the summary. It trusts only what that job cannot forge:
#   - the job named frontend-autofix-verify concluded `success`;
#   - that job's OWN log (fetched by its job id) holds exactly one
#     `VERIFIED-SHA256 <hex>` line;
#   - the run lists exactly one artifact named `bun-autofix-verified`, and
#     it hashes to that line. The hash is what holds: an artifact name is
#     not unique in a run (measured, below), and a second one may be npm code
#     at work in the fix job, or come from a re-run of the verify job, so a
#     run that lists any count but one is refused before the download.
# Exit 0 only after the copy; any other outcome changes nothing.
#
# Measured by owed/release-readiness/t9/31's adversarial drill (2026-12-15,
# upload-artifact v7.0.2): lines the fix job printed (as plain text, in the
# form gh prints, as notice and warning commands and in a log group) did not
# reach the verify job's log (run 49737496123; this script copied the
# genuine lock); and the verify job's upload of a name the fix job had
# already used succeeded, leaving two artifacts of that name (run
# 49737500030; the script then refused on the hash, and now refuses on the
# count). The drill measures what a step can print or upload, not a direct
# call to GitHub's log or artifact service with the job's own runtime token.
# A later artifact-action pin re-opens both facts.
set -euo pipefail

run="${1:?usage: fetch-verified-lock.sh <run-id> [owner/repo]}"
repo="${2:-proxenos-systems/proxenos}"
fail() { echo "fetch-verified-lock: $1 — nothing copied" >&2; exit 1; }
[[ "$run" =~ ^[0-9]+$ ]] || fail "run id '$run' is not a number"
[ -f app/bun.lock ] || fail "run it from the repo root"

job="$(gh run view "$run" --repo "$repo" --json jobs \
  --jq '[.jobs[] | select(.name == "frontend-autofix-verify")] | if length == 1 and .[0].conclusion == "success" then .[0].databaseId else empty end')"
[[ "$job" =~ ^[0-9]+$ ]] || fail "run $run has no successful frontend-autofix-verify job"

shas="$(gh run view "$run" --repo "$repo" --job "$job" --log \
  | sed -n 's/.*VERIFIED-SHA256 \([0-9a-f]\{64\}\)[[:space:]]*$/\1/p' | sort -u)"
[ -n "$shas" ] && [ "$(printf '%s\n' "$shas" | wc -l | tr -d ' ')" = 1 ] \
  || fail "the verify job's log does not hold exactly one VERIFIED-SHA256 line"

count="$(gh api --paginate "repos/$repo/actions/runs/$run/artifacts?per_page=100" \
  --jq '.artifacts[] | select(.name == "bun-autofix-verified") | .id' | wc -l | tr -d ' ')" \
  || fail "could not list run $run's artifacts (no network?)"
[ "$count" = 1 ] \
  || fail "run $run lists $count artifacts named bun-autofix-verified, not exactly one (a second may be the fix job's, or a re-run of the verify job's; take a fresh run)"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
gh run download "$run" --repo "$repo" --name bun-autofix-verified --dir "$work" \
  || fail "could not download the bun-autofix-verified artifact (expired after 14 days, or no network)"
[ -f "$work/bun.lock" ] || fail "the bun-autofix-verified artifact holds no bun.lock"
got="$(openssl dgst -sha256 -r "$work/bun.lock" | cut -d' ' -f1)"
[ "$got" = "$shas" ] || fail "the artifact hashes to $got, the verify job logged $shas"

cp "$work/bun.lock" app/bun.lock
echo "app/bun.lock now holds the lockfile run $run's verify job checked (sha256 $got)."
echo "Review the diff (git diff app/bun.lock) against the run summary's change list, then commit it signed."
