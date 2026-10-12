#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Find and stage a seat's local references to the OLD seat uuids (the
# re-root runbook §References). Never edits a file in place.
#
#   tools/reroot/references.sh --map <identity-map.tsv> FILE...
#       list every line naming an old uuid (case-insensitive)
#   tools/reroot/references.sh --map <identity-map.tsv> --stage <dir> FILE...
#       also write each file's old→new rewrite to <dir>/<n>.staged, record
#       <dir>/targets.tsv (n, target path, target sha256 at staging) and
#       print the diff; seat-switch.sh --staged applies them atomically
#
# Typical files: <state_dir>/config.toml (forwarding, `[[mesh.peers]]`
# comments), <state_dir>/ssh/host-pins (the `<uuid>.mesh` pin keys — the
# rewrite carries each seat's pinned host keys to its new uuid instead of
# re-pinning on first use), ~/.ssh/config `Host <uuid>.mesh` blocks,
# ~/.ssh/known_hosts, recipe files. Capture every staged file in the kit
# first (kit-capture.sh --ref), or the switch refuses it. State held in
# state.db (recipes, issued capabilities) is NOT a file: reissue it through
# the owner-session RPCs after the seat starts (the runbook lists them).
set -euo pipefail
# shellcheck source=lib.sh source-path=SCRIPTDIR
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"

map="" stage="" files=()
while [ $# -gt 0 ]; do
  case "$1" in
    --map) map=$2; shift 2 ;;
    --stage) stage=$2; shift 2 ;;
    -*) die "unknown flag $1 (see the header)" ;;
    *) files+=("$1"); shift ;;
  esac
done
[ -f "$map" ] || die "--map <identity-map.tsv> is required"
[ ${#files[@]} -gt 0 ] || die "name at least one file"
uuid_re='^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
while IFS='	' read -r old new _; do
  printf '%s\n' "$old" | grep -Eq "$uuid_re" || die "$map: $old is not a canonical uuid"
  printf '%s\n' "$new" | grep -Eq "$uuid_re" || die "$map: $new is not a canonical uuid"
done < "$map"
# The rewrite chains one substitution per row, so a new uuid that is also an
# old one would be rewritten again (old_i → new_i → new_j). A re-root map
# never needs that: refuse unless the two sets are disjoint.
overlap=$(awk -F'\t' 'NR == FNR { old[$1] = 1; next } ($2 in old) { print $2 }' "$map" "$map")
[ -z "$overlap" ] || die "$map: $overlap is both an old and a new uuid; the old and new sets must be disjoint"

# One sed program for every pair (uuids are [0-9a-f-]: no escaping needed);
# the I flag is not portable, so upper-case spellings are listed, not staged.
sed_prog=$(awk -F'\t' '{ printf "s/%s/%s/g;", $1, $2 }' "$map")
lower=() upper=()
while IFS='	' read -r old _; do
  lower+=(-e "$old")
  upper+=(-e "$(printf '%s' "$old" | tr 'a-f' 'A-F')")
done < "$map"

if [ -n "$stage" ]; then
  [ -e "$stage" ] && die "$stage exists; stage into a fresh directory"
  mkdir -m 0700 "$stage"
  : > "$stage/targets.tsv"
fi

n=0 total=0
for f in "${files[@]}"; do
  [ -f "$f" ] || die "$f: not a file"
  abs=$(abs_path "$f")
  hits=$(grep -n -i -F "${lower[@]}" "$abs" || true)
  if [ -z "$hits" ]; then
    say "$abs: no old uuid"
    continue
  fi
  count=$(printf '%s\n' "$hits" | wc -l | tr -d ' ')
  total=$((total + count))
  say "$abs: $count line(s)"
  printf '%s\n' "$hits" | sed 's/^/    /'
  if grep -q -F "${upper[@]}" "$abs"; then
    say "    WARNING: an upper-case old uuid is not rewritten; edit it by hand"
  fi
  if [ -n "$stage" ]; then
    n=$((n + 1))
    cp -p "$abs" "$stage/$n.staged" # the target's mode, then its rewritten bytes
    sed "$sed_prog" "$abs" > "$stage/$n.staged"
    printf '%s\t%s\t%s\n' "$n" "$abs" "$(sha256_of "$abs")" >> "$stage/targets.tsv"
    diff -u "$abs" "$stage/$n.staged" || true
  fi
done
say "$total line(s) name an old uuid${stage:+; staged $n file(s) in $stage}"
