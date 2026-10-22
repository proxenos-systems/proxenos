#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# check-cargo-lock-age.sh <base-rev> — every crates.io package a change ADDS
# to a checked-in Cargo.lock was published at least MIN_AGE_SECONDS ago
# (default 3 days, operator ruling 2026-10-21), or is listed in the
# exceptions file with the advisory it fixes.
#
# Why: a resolve picks the newest release a range admits, so a hijacked
# release can land in a lock within minutes of its publication. A minimum
# age gives a hijack that long to be noticed first. Cargo's own
# `[registry] global-min-publish-age` (stable from 1.100) gates only the
# resolver on the machine that runs it; nothing fails a build on a too-new
# entry already in the lock (rust-lang/cargo#17246), so the check that holds
# for every author and for Dependabot is this one, in CI.
#
# Rules:
#   - Locks are every tracked Cargo.lock (`git ls-files`). An entry is ADDED
#     when its name@version AND source are in the lock now and not in the
#     same lock at <base-rev> (a lock absent at the base adds all its
#     entries). Per lock, not across locks: a release another lock held is
#     not thereby vetted (locks committed before this check never were), and
#     a same-version change of source is added, so it reaches the source
#     check.
#   - Only crates.io entries are checked (both the git and the sparse index
#     spellings). An added entry from any other source fails: deny.toml's
#     [sources] gate admits crates.io only, so this never fires on a tree
#     that passes it. Path packages carry no source and are skipped.
#   - The publish time is crates.io's `version.created_at`
#     (GET /api/v1/crates/<name>/<version>), one request per added entry,
#     REQUEST_GAP seconds apart (crates.io's crawler policy asks for at
#     most one request a second, with a User-Agent naming a contact).
#   - A failed or unreadable lookup FAILS: the gate never passes on a
#     missing answer.
#   - Exceptions: EXCEPTIONS (default .github/cargo-lock-age-exceptions.txt)
#     holds `name@version ADVISORY-ID` lines, one exact version each, with
#     the RUSTSEC or GHSA id it fixes. An advisory's fixed release is
#     usually younger than the minimum age, so a Dependabot security PR
#     needs a human commit adding its line. A malformed line FAILS.
#
# Environment (tests override): MIN_AGE_SECONDS, CRATES_API, EXCEPTIONS,
# REQUEST_GAP, NOW_EPOCH. Prints one line per added entry; exit 1 if any
# failed.
set -euo pipefail

base="${1:?usage: check-cargo-lock-age.sh <base-rev>}"
min_age="${MIN_AGE_SECONDS:-259200}"
api="${CRATES_API:-https://crates.io/api/v1}"
exceptions="${EXCEPTIONS:-.github/cargo-lock-age-exceptions.txt}"
gap="${REQUEST_GAP:-1}"
now="${NOW_EPOCH:-$(date -u +%s)}"
ua="proxenos-ci cargo-lock-age (https://github.com/proxenos-systems/proxenos)"
fails=0
fail() { echo "FAIL  $1"; fails=$((fails + 1)); }

git rev-parse --verify --quiet "$base^{commit}" >/dev/null || { echo "FAIL  base $base is not a commit here"; exit 1; }

# name@version<TAB>source for every [[package]] (source empty for a path package).
entries() {
  awk '
    function flush() { if (name != "") printf "%s@%s\t%s\n", name, version, source; name = version = source = "" }
    /^\[\[package\]\]$/ { flush(); next }
    /^\[/ { flush(); next }
    match($0, /^name = "[^"]*"$/)    { name = substr($0, 9, length($0) - 9) }
    match($0, /^version = "[^"]*"$/) { version = substr($0, 12, length($0) - 12) }
    match($0, /^source = "[^"]*"$/)  { source = substr($0, 11, length($0) - 11) }
    END { flush() }'
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
: >"$work/allowed.tsv"
if [ -f "$exceptions" ]; then
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    line="${line%%#*}"
    spec="" id="" extra=""
    read -r spec id extra <<<"$line" || true
    [ -n "$spec" ] || continue
    if [[ "$spec" =~ ^[A-Za-z0-9_-]+@[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]] &&
      [[ "$id" =~ ^(RUSTSEC-[0-9]{4}-[0-9]{4}|GHSA(-[23456789cfghjmpqrvwx]{4}){3})$ ]] && [ -z "$extra" ]; then
      printf '%s\t%s\n' "$spec" "$id" >>"$work/allowed.tsv"
    else
      fail "$exceptions:$n: want \`name@version RUSTSEC-YYYY-NNNN|GHSA-xxxx-xxxx-xxxx\`, got: $line"
    fi
  done <"$exceptions"
fi

# Each lock against the same lock at <base-rev>, keyed name@version + source.
# The base is read in BEGIN, not by the NR == FNR idiom: a lock new since the
# base has an empty before.tsv, and the idiom would then file the lock's own
# entries as "had".
: >"$work/added.tsv"
while IFS= read -r -d '' lock; do
  [ "${lock##*/}" = Cargo.lock ] && [ -f "$lock" ] || continue
  { git show "$base:$lock" 2>/dev/null || true; } | entries >"$work/before.tsv"
  entries <"$lock" | awk -F'\t' -v lock="$lock" -v before="$work/before.tsv" '
    BEGIN { while ((getline line < before) > 0) had[line] = 1 }
    $2 != "" && !(($1 "\t" $2) in had) { print $1 "\t" $2 "\t" lock }' >>"$work/added.tsv"
done < <(git ls-files -z -- '*Cargo.lock')
# One line per name@version AND source: a crate added from crates.io in one
# lock and from a git source in another must reach the source check.
awk -F'\t' '!seen[$1 FS $2]++' "$work/added.tsv" >"$work/unique.tsv"

first=1
count=0
while IFS=$'\t' read -r spec source lock; do
  count=$((count + 1))
  case "$source" in
    registry+https://github.com/rust-lang/crates.io-index | sparse+https://index.crates.io/) ;;
    *) fail "$spec ($lock): source $source is not crates.io"; continue ;;
  esac
  id="$(awk -F'\t' -v s="$spec" '$1 == s { print $2; exit }' "$work/allowed.tsv")"
  if [ -n "$id" ]; then
    echo "OK    $spec — exception, fixes $id"
    continue
  fi
  [ "$first" = 1 ] || sleep "$gap"
  first=0
  name="${spec%@*}"; version="${spec#*@}"
  # A transient 5xx/429 or a hung connection is retried, bounded; a
  # persistent failure still fails the check.
  if ! body="$(curl -fsS --retry 3 --retry-all-errors --max-time 30 -A "$ua" "$api/crates/$name/$version" </dev/null)"; then
    fail "$spec — no publish time from $api (the gate never passes on a missing answer)"
    continue
  fi
  if ! published="$(jq -er '.version.created_at | sub("\\.[0-9]+"; "") | sub("\\+00:00$"; "Z") | fromdateiso8601' <<<"$body" 2>/dev/null)"; then
    fail "$spec — unreadable created_at in the crates.io answer"
    continue
  fi
  age=$((now - published))
  if [ "$age" -lt "$min_age" ]; then
    fail "$spec — published $((age / 3600)) h ago, under the $((min_age / 3600)) h minimum; add \`$spec <advisory id>\` to $exceptions only if it is an advisory's fixed release"
  else
    echo "OK    $spec — published $((age / 86400)) d ago"
  fi
done <"$work/unique.tsv"

[ "$count" -gt 0 ] || echo "OK    no crates.io package added to any Cargo.lock since $base"
if [ "$fails" != 0 ]; then echo "$fails failure(s)"; exit 1; fi
