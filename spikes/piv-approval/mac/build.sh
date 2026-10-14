#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the macOS instruments into <out>: piv-spike-ctk twice — ad-hoc signed
# with NO entitlements (the shipped helper's signing today,
# scripts/codesign-proxd-macos.sh) and ad-hoc WITH com.apple.security.smartcard
# (G4's question) — plus the phase-6 window instrument, reused from
# spikes/touch-approval/windows.swift. CLT swiftc, no Xcode project.
#
#   mac/build.sh <out-dir>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?out dir}
mkdir -p "$out/plain" "$out/smartcard"
swiftc -O -framework CryptoTokenKit "$here/ctk.swift" -o "$out/plain/piv-spike-ctk"
cp "$out/plain/piv-spike-ctk" "$out/smartcard/piv-spike-ctk"
codesign -f -s - "$out/plain/piv-spike-ctk"
codesign -f -s - --entitlements "$here/smartcard.entitlements" "$out/smartcard/piv-spike-ctk"
swiftc -O "$here/../../touch-approval/windows.swift" -o "$out/piv-spike-windows"
codesign -f -s - "$out/piv-spike-windows"
for b in plain/piv-spike-ctk smartcard/piv-spike-ctk; do
    echo "== $b"; codesign -d --entitlements - "$out/$b" 2>&1 | tail -n +2
done
