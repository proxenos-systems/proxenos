#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G12, one arm (gortyn/7.2b): CryptoTokenKit signs on 39070350 with the PIN
# entered and the touch WITHHELD, so it ends -3/6982; at once a raw GENERAL
# AUTHENTICATE with NO VERIFY (`piv-spike g12 --arm select|noselect`). When the
# GA starts the Mac says "touch now" (and posts a banner): the key blinks
# straight through both windows, so the human cannot see the boundary. A
# signature after that touch would mean the PIN-verified state survived.
# Run it under the spike's LaunchAgent (mac/agent.sh run <run-dir> -- …).
#
#   mac/g12.sh <select|noselect> <enrolled-file> <run-dir> <piv-spike-ctk>
#
# 2026-10-14: both arms said no (M7.2b-sub-pr-2-arms.txt): G12 fails.
set -u
arm=$1; enr=$2; out=$3; ctk=$4
here=$(cd "$(dirname "$0")" && pwd)
S=$here/../target/release/piv-spike
N=1212121212121212121212121212121212121212121212121212121212121212
req=$("$S" request --serial 39070350 --nonce-hex "$N" | sed -n 's/.*"request_hex": *"\([0-9a-f]*\)".*/\1/p')
[ -n "$req" ] || { echo "no request" > "$out/g12.err"; exit 1; }
date -u +%H:%M:%S > "$out/ctk-started"
printf '%s\n%s\n' "$req" "G12 $arm: enter the PIN, then do NOT touch the key" \
  | "$ctk" sign --serial 39070350 --enrolled "$enr" --log "$out/ctk.jsonl" > "$out/ctk.out" 2> "$out/ctk.err"
date -u +%H:%M:%S > "$out/ctk-returned"
( say "touch now" & osascript -e 'display notification "G12: TOUCH the key now" with title "Proxenos G12"' ) >/dev/null 2>&1 &
"$S" g12 --serial 39070350 --arm "$arm" --nonce-hex "$N" --log "$out/raw.jsonl" > "$out/g12.json" 2> "$out/g12.err"
date -u +%H:%M:%S > "$out/g12-returned"
