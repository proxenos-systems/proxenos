#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# audit-delta.sh <before.json> <after.json> — compare two `bun audit --json`
# outputs for the advisories lane's frontend-autofix jobs.
#
# A fix is offered whenever it strictly REDUCES the advisory set:
# every advisory left after the fix was there before it, and at least one is
# gone (operator ruling, 2026-10-21). One advisory a person must fix, such as
# one behind an exact pin in package.json, then never holds back the fixes
# the lane can make; the summary lists it as remaining instead.
#
# An advisory is identified by its package and its advisory URL. Prints
# `fixed: <pkg> <url> <title>` and `remaining: <pkg> <url> <title>` lines.
# Exit 0: a strict reduction (no remaining line means a clean audit).
# Exit 3: nothing fixed. Exit 4: the after-set holds an advisory the
# before-set did not. Exit 2: an input is neither `{}` nor an object of
# advisory arrays (bun prints `{}` for a clean audit, so an empty, garbled or
# error-shaped file is never read as clean).
set -euo pipefail

[ $# = 2 ] || { echo "usage: audit-delta.sh <before.json> <after.json>" >&2; exit 2; }
rows() { # one "<pkg>\t<url>\t<title>" row per advisory, sorted
  jq -er 'if type == "object" then . else error("not an object") end
    | to_entries[] | .key as $p | .value[] | [$p, (.url // ("id:" + (.id | tostring))), .title] | @tsv' "$1" | LC_ALL=C sort -u
}
# rows() yields nothing for `{}` (jq -e then fails), so only a file that is
# exactly one empty object is let through that way — checked by jq's exit
# status, not its output: `{}` followed by garbage prints `{}` and then fails.
empty() { jq -e 'type == "object" and length == 0' "$1" >/dev/null 2>&1; }
before="$(rows "$1" 2>/dev/null)" || empty "$1" || { echo "audit-delta: $1 is not a bun audit --json object" >&2; exit 2; }
after="$(rows "$2" 2>/dev/null)" || empty "$2" || { echo "audit-delta: $2 is not a bun audit --json object" >&2; exit 2; }

key() { cut -f1,2; }
new="$(LC_ALL=C comm -13 <(printf '%s\n' "$before" | key | sed '/^$/d') <(printf '%s\n' "$after" | key | sed '/^$/d'))"
fixed="$(LC_ALL=C comm -23 <(printf '%s\n' "$before" | key | sed '/^$/d') <(printf '%s\n' "$after" | key | sed '/^$/d'))"
label() { awk -F'\t' 'NR == FNR { keep[$0] = 1; next } ($1 "\t" $2) in keep { print $1 " " $2 " " $3 }' <(printf '%s\n' "$1") <(printf '%s\n' "$2"); }

if [ -n "$new" ]; then
  echo "audit-delta: the fix ADDED advisories:" >&2
  label "$new" "$after" | sed 's/^/new: /' >&2
  exit 4
fi
[ -n "$fixed" ] || { echo "audit-delta: nothing fixed" >&2; exit 3; }
label "$fixed" "$before" | sed 's/^/fixed: /'
[ -z "$after" ] || printf '%s\n' "$after" | awk -F'\t' '{ print "remaining: " $1 " " $2 " " $3 }'
