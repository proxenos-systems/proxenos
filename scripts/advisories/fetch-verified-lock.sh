#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# fetch-verified-lock.sh <run-id> [owner/repo] — copy the advisories lane's
# checked bun.lock into app/bun.lock, for a person to commit (signed, as a
# normal PR). Run from the repo root.
#
# Why a script and not the run summary's text: the fix job
# (frontend-autofix) runs freshly resolved npm code, which can append its own
# "ready to commit" section to the run's summary and upload artifacts. So
# nothing here comes from the summary. It trusts only what that job cannot
# forge:
#   - the job named frontend-autofix-verify concluded `success`;
#   - that job's OWN log (fetched by its job id) holds exactly one
#     `VERIFIED-SHA256 <hex>` line;
#   - the `bun-autofix-verified` artifact hashes to it. Its name is unique
#     in the run (the second ASSUMED fact below; the pinned v7.0.2's README
#     says so) as long as the verify upload does not set `overwrite: true`,
#     which would delete and replace a same-name artifact; it does not. So if
#     the fix job claimed the name first, the verify job's upload failed and
#     the first check refuses.
# Exit 0 only after the copy; any other outcome changes nothing.
#
# Two platform facts this rests on are ASSUMED: a job cannot write another
# job's log (each log line is attributed to its job; `gh run view --log`
# prints that job's name first, seen on run 39583578755), and
# actions/upload-artifact (v4 and later; pinned at v7.0.2) refuses a second
# artifact of the same name in one run. Advisories was re-enabled on
# 2026-11-04 by the operator's ruling, after a drill that passed the happy
# path (run 41914402338: this script rc 0 against the verify job's hash). A
# happy path tests neither fact. The adversarial drill that does runs after
# the artifact-action bump (owed/release-readiness/t9/31).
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
