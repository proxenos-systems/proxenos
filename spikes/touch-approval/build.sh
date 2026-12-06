#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the gortyn/6.0 spike with the Command Line Tools' swiftc — no Xcode
# project (G8) — and sign the helper every way G1/G2 compare:
#
#   <out>/adhoc/proxenos-approval          ad-hoc, no hardened runtime
#   <out>/adhoc-rt/proxenos-approval       ad-hoc + hardened runtime
#   <out>/devid-rt/proxenos-approval       Developer ID + hardened runtime (selfhost's identity)
#   <out>/app-devid-rt/Proxenos Approval.app/Contents/MacOS/proxenos-approval
#                                          the same, inside an .app wrapper (name + icon)
#
# usage: build.sh <out-dir> [build-stamp]
# env:   APPROVAL_SIGN_ID  the stable signing identity (required)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
out=${1:?usage: build.sh <out-dir> [build-stamp]}
stamp=${2:-$(date -u +%Y%m%dT%H%M%SZ)}
sign_id=${APPROVAL_SIGN_ID:?set APPROVAL_SIGN_ID to the Developer ID signing identity (list them with: security find-identity -v -p codesigning)}
target=arm64-apple-macos14.0
mkdir -p "$out/src"

# The stamp is compiled in so a "rebuild" is a different binary (G2).
sed "s/BUILD_STAMP_PLACEHOLDER/$stamp/" "$here/helper.swift" >"$out/src/helper.swift"

set -x
swiftc -O -swift-version 6 -target "$target" "$out/src/helper.swift" -o "$out/proxenos-approval"
swiftc -O -swift-version 5 -target "$target" "$here/parent.swift" -o "$out/approval-spike-parent"
swiftc -O -swift-version 5 -target "$target" "$here/windows.swift" -o "$out/approval-spike-windows"
set +x

for v in adhoc adhoc-rt devid-rt; do
    mkdir -p "$out/$v"
    cp "$out/proxenos-approval" "$out/$v/proxenos-approval"
done
codesign --force --sign - --identifier proxenos-approval "$out/adhoc/proxenos-approval"
codesign --force --sign - --identifier proxenos-approval --options runtime "$out/adhoc-rt/proxenos-approval"
codesign --force --sign "$sign_id" --identifier proxenos-approval --options runtime "$out/devid-rt/proxenos-approval"

app="$out/app-devid-rt/Proxenos Approval.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$out/proxenos-approval" "$app/Contents/MacOS/proxenos-approval"
# The app's only committed icon is a PNG; iconutil turns it into the .icns a
# bundle names (the sheet's icon question, G1).
iconset="$out/AppIcon.iconset"
mkdir -p "$iconset"
for px in 16 32 128 256 512; do
    sips -z $px $px "$here/../../app/src-tauri/icons/icon.png" --out "$iconset/icon_${px}x${px}.png" >/dev/null
    sips -z $((px * 2)) $((px * 2)) "$here/../../app/src-tauri/icons/icon.png" --out "$iconset/icon_${px}x${px}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>systems.proxenos.approval</string>
    <key>CFBundleName</key><string>Proxenos Approval</string>
    <key>CFBundleDisplayName</key><string>Proxenos Approval</string>
    <key>CFBundleExecutable</key><string>proxenos-approval</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.0.0</string>
    <key>CFBundleVersion</key><string>$stamp</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign "$sign_id" --options runtime "$app"

# The parent is proxd's stand-in: a bare binary, hardened runtime, stable id.
codesign --force --sign "$sign_id" --identifier approval-spike-parent --options runtime "$out/approval-spike-parent"
codesign --force --sign - --identifier approval-spike-windows "$out/approval-spike-windows"

for f in adhoc/proxenos-approval adhoc-rt/proxenos-approval devid-rt/proxenos-approval \
    "app-devid-rt/Proxenos Approval.app" approval-spike-parent; do
    echo "== $f"
    codesign -dvv "$out/$f" 2>&1 | grep -E '^(Identifier|Format|CodeDirectory|Signature|Authority=Developer|TeamIdentifier)'
    codesign -d --entitlements - "$out/$f" 2>/dev/null | grep -c '<key>' | sed 's/^/entitlement keys: /' || true
done
echo "stamp $stamp"
