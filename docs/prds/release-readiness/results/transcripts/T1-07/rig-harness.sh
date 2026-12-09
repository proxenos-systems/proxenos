#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# t1/07 items 5-6: the rig's own lines, extracted verbatim from the rig file
# given as $1, run against fixtures. Exits 0 iff every case reads as expected.
set -uo pipefail
RIG=$1
T=$(mktemp -d "${TMPDIR:-/tmp}/t107-rig.XXXXXX")
fail=0
check() { # name, expected (pass|fail), actual exit status
  local got=fail; [ "$3" -eq 0 ] && got=pass
  if [ "$got" = "$2" ]; then echo "ok    $1: $got"; else echo "RED   $1: expected $2, got $got"; fail=1; fi
}
# item 6: the helper, verbatim
NSF=$(grep -E '^not_same_file\(\)' "$RIG")
[ "$(printf '%s\n' "$NSF" | wc -l)" -eq 1 ] || { echo "INSTRUMENT: not_same_file not found once"; exit 3; }
echo "extracted: $NSF"
eval "$NSF"
printf 'A' > "$T/ref"; printf 'A' > "$T/same"; printf 'B' > "$T/diff"
not_same_file "$T/ref" "$T/diff";       check "6 ref readable, target differs" pass $?
not_same_file "$T/ref" "$T/absent";     check "6 ref readable, target absent" pass $?
not_same_file "$T/ref" "$T/same";       check "6 ref readable, target same" fail $?
not_same_file "$T/noref" "$T/diff";     check "6 ref missing, target present" fail $?
not_same_file "$T/noref" "$T/absent";   check "6 ref missing, target absent" fail $?
# item 5: the A-voucher resolution, verbatim: from the first line assigning
# A_VOUCHER* to the first line assigning A_VOUCHER2, inclusive
RES=$(awk '/^A_VOUCHER/ && !s {s=1} s {print} s && /^A_VOUCHER2=/ {exit}' "$RIG")
[ -n "$RES" ] || { echo "INSTRUMENT: A_VOUCHER2 resolution not found"; exit 3; }
printf 'extracted:\n%s\n' "$RES"
resolve() { # kit dir -> prints A_VOUCHER2, exit status of the block
  ( die() { printf 'FAIL  %s\n' "$*"; exit 1; }
    KIT2=$1; eval "$RES"; printf '%s\n' "$A_VOUCHER2"; [ -s "$A_VOUCHER2" ] )
}
k=$T/one;   mkdir -p "$k/displaced-switch-1"; printf 'v' > "$k/displaced-switch-1/voucher"
out=$(resolve "$k"); check "5 one non-empty voucher resolves" pass $?
[ "$out" = "$k/displaced-switch-1/voucher" ] || { echo "RED   5 resolved path: $out"; fail=1; }
k=$T/none;  mkdir -p "$k"
out=$(resolve "$k"); grep -q '^FAIL' <<<"$out"; check "5 no voucher: the block refuses (FAIL line)" pass $?
k=$T/two;   mkdir -p "$k/displaced-switch-1" "$k/displaced-switch-2"
printf 'v1' > "$k/displaced-switch-1/voucher"; printf 'v2' > "$k/displaced-switch-2/voucher"
out=$(resolve "$k"); grep -q '^FAIL' <<<"$out"; check "5 two vouchers: the block refuses (FAIL line)" pass $?
k=$T/empty; mkdir -p "$k/displaced-switch-1"; : > "$k/displaced-switch-1/voucher"
out=$(resolve "$k"); grep -q '^FAIL' <<<"$out"; check "5 one empty voucher: the block refuses (FAIL line)" pass $?
echo "result: $([ $fail -eq 0 ] && echo GREEN || echo RED)"
exit $fail
