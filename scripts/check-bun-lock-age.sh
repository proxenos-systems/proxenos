#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# check-bun-lock-age.sh <base-rev> — run from the repo root: every package
# entry a change adds or changes in app/bun.lock passes
# scripts/advisories/bun-lock-age.ts against the lock at <base-rev>: a new
# name@version published at least 3 days ago (operator ruling 2026-10-21),
# and each changed entry's dependency lists and integrity equal to the npm
# registry's. The Cargo twin is check-cargo-lock-age.sh; this is the fix
# for owed release-readiness/t9/15.
#
# Why: app/bunfig.toml's minimumReleaseAge steers a resolve and rejects no
# lockfile, so a resolve that skips it or a hand edit can add a fresh
# release, and a lockfile line carries no date.
#
# Exempt from the AGE rule only, exactly: each name@version target of
# `bun audit fix --dry-run --json` over the BASE lock (as the advisories
# lane's verify job reads its plan), an advisory's lowest safe release, which
# is usually younger than the minimum. A fix bun does not pick itself, such
# as a major bump, is not a target and still waits out the minimum. This
# replaced the exceptions file the item proposed (the operator's pick,
# 2026-12-15).
#
# The dry-run runs on a copy of the base's app/package.json, bun.lock and
# bunfig.toml, and must give a plan, leave the copy's bun.lock as it was,
# and create no node_modules: each checked, as in the verify job. No
# dependency code runs.
#
# Environment (tests override): BUN, and bun-lock-age.ts's MIN_AGE_SECONDS,
# NPM_REGISTRY and NOW_EPOCH. Prints one line per changed entry; exit 1 if
# any check failed.
set -euo pipefail

base="${1:?usage: check-bun-lock-age.sh <base-rev>}"
BUN="${BUN:-bun}"
AGE="$(cd "$(dirname "$0")" && pwd)/advisories/bun-lock-age.ts"
lock=app/bun.lock

git rev-parse --verify --quiet "$base^{commit}" >/dev/null || { echo "FAIL  base $base is not a commit here"; exit 1; }
if git diff --quiet "$base" -- "$lock"; then
  echo "OK    $lock unchanged since $base"
  exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/plan"
for f in package.json bun.lock bunfig.toml; do
  git show "$base:app/$f" >"$work/plan/$f" 2>/dev/null || { echo "FAIL  app/$f is not at $base: no plan to read"; exit 1; }
done
cp "$work/plan/bun.lock" "$work/base.lock"
(cd "$work/plan" && "$BUN" audit fix --dry-run --json 2>/dev/null) >"$work/plan.json" || true
jq -e '.dryRun == true and (.fixes | type == "array")' "$work/plan.json" >/dev/null 2>&1 \
  || { echo "FAIL  bun audit fix --dry-run gave no plan over $base's lock"; exit 1; }
cmp -s "$work/plan/bun.lock" "$work/base.lock" && [ ! -e "$work/plan/node_modules" ] \
  || { echo "FAIL  bun audit fix --dry-run wrote to its copy; refusing to judge the lock"; exit 1; }
jq -r '.fixes[] | "\(.name)@\(.to)"' "$work/plan.json" >"$work/targets.txt"
# shellcheck disable=SC2046 # name@version ids hold no spaces
"$BUN" "$AGE" "$work/base.lock" "$lock" $(cat "$work/targets.txt")
