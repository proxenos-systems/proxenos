#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# READ-ONLY ykman readings of one key (G5's Mac enroll inputs; the before /
# after retry counters): info, the slot's metadata, the 9c attestation leaf
# and the f9 certificate as ykman exports them. Safe on any serial: nothing
# here VERIFYs a PIN or writes a slot.
#
#   ykman-reads.sh --serial <n> --out-dir <scratch>
set -eu
serial="" out=""
while [ $# -gt 0 ]; do
    case "$1" in
    --serial) serial=$2; shift 2 ;;
    --out-dir) out=$2; shift 2 ;;
    *) echo "ykman-reads.sh: unknown argument $1" >&2; exit 64 ;;
    esac
done
[ -n "$serial" ] || { echo "refusing to start: no --serial" >&2; exit 64; }
[ -n "$out" ] || { echo "--out-dir" >&2; exit 64; }
mkdir -p "$out"
y() { ykman --device "$serial" "$@"; }
echo "== $(date -u +%FT%TZ) ykman --device $serial info"; y info
echo "== piv info"; y piv info
echo "== piv keys info 9c"; y piv keys info 9c || echo "(no key in 9c)"
echo "== piv keys attest 9c"
y piv keys attest -F DER 9c "$out/attest-9c-$serial.ykman.der" && openssl x509 -inform DER -in "$out/attest-9c-$serial.ykman.der" -noout -subject -issuer || echo "(attest failed)"
echo "== piv certificates export f9"
y piv certificates export -F DER f9 "$out/f9-$serial.ykman.der" && openssl x509 -inform DER -in "$out/f9-$serial.ykman.der" -noout -subject -issuer -text | sed -n '1,40p' || echo "(no f9 certificate)"
