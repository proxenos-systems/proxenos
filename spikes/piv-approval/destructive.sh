#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The spike's ONLY token writes (gortyn/7.0): slot 9c on the dedicated fixture
# key, serial 39070350, by a LITERAL. Any other --serial refuses before ykman
# runs; every ykman call names the literal, never a variable taken from input.
# The operator says "go" before each run.
#
#   destructive.sh --serial 39070350 --pin-file <0600 file> --out-dir <scratch> setup
#       generate 9c (ECCP256, PIN ALWAYS, touch ALWAYS) + its self-signed holder
#       certificate (one PIN + touch) so CryptoTokenKit sees the identity
#   destructive.sh ... import-arm
#       a software key IMPORTED into 9c (G5: ATTEST must be absent for it)
#   destructive.sh ... regenerate
#       = setup again (after the import arm; G6's key_invalidated arm)
#
# The management key is the factory default (both keys, 2026-10-12): passed
# explicitly so ykman never stops at a prompt. No `ykman piv reset` here.
set -eu

FIXTURE_SERIAL=39070350
DEFAULT_MGMT=010203040506070801020304050607080102030405060708

serial="" pin_file="" out="" arm=""
while [ $# -gt 0 ]; do
    case "$1" in
    --serial) serial=$2; shift 2 ;;
    --pin-file) pin_file=$2; shift 2 ;;
    --out-dir) out=$2; shift 2 ;;
    setup | import-arm | regenerate) arm=$1; shift ;;
    *) echo "destructive.sh: unknown argument $1" >&2; exit 64 ;;
    esac
done
[ -n "$serial" ] || { echo "refusing to start: no --serial" >&2; exit 64; }
[ "$serial" = "39070350" ] || { echo "refusing: the destructive arms run on 39070350 ONLY (got $serial)" >&2; exit 64; }
[ -n "$arm" ] && [ -n "$out" ] && [ -n "$pin_file" ] || { echo "usage: see the header" >&2; exit 64; }
# The PIN goes to ykman on argv (its only non-interactive way); at least keep
# the file itself 0600, as piv-spike's --pin-file does.
[ -z "$(find "$pin_file" -prune \( -perm -040 -o -perm -004 -o -perm -020 -o -perm -002 -o -perm -010 -o -perm -001 \) 2>/dev/null)" ] && [ -r "$pin_file" ] ||
    { echo "refusing: --pin-file must exist and be mode 0600" >&2; exit 64; }
ykman list --serials | grep -qx 39070350 || { echo "39070350 is not attached" >&2; exit 2; }
mkdir -p "$out"

# BSD date (mac-dev) prints an unknown %3N literally and exits 0, so the
# fallback is chosen by the output, not the status.
stamp() {
    s=$(date -u +%Y-%m-%dT%H:%M:%S.%3NZ 2>/dev/null) || s=
    case "$s" in *N* | "") date -u +%Y-%m-%dT%H:%M:%SZ ;; *) echo "$s" ;; esac
}
gen9c() {
    echo "$(stamp) generate 9c on 39070350"
    ykman --device 39070350 piv keys generate -m "$DEFAULT_MGMT" -a ECCP256 \
        --pin-policy ALWAYS --touch-policy ALWAYS 9c "$out/pub-9c-39070350.pem"
    echo "$(stamp) self-signed holder certificate — TOUCH when it blinks"
    ykman --device 39070350 piv certificates generate -m "$DEFAULT_MGMT" -P "$(cat "$pin_file")" \
        -s "CN=gortyn 7.0 spike 9c" 9c "$out/pub-9c-39070350.pem"
    echo "$(stamp) done"
}

case "$arm" in
setup | regenerate) gen9c ;;
import-arm)
    echo "$(stamp) a software P-256 key, imported into 9c on 39070350"
    openssl ecparam -name prime256v1 -genkey -noout -out "$out/import-key-39070350.pem"
    ykman --device 39070350 piv keys import -m "$DEFAULT_MGMT" \
        --pin-policy ALWAYS --touch-policy ALWAYS 9c "$out/import-key-39070350.pem"
    echo "$(stamp) imported"
    ;;
esac
