#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over LLM Root's licence page (owed t13/59) and its Declared Age
# Range capability (owed t13/69): what ios/mesh-cert-ffi/build-ios.sh leaves in
# Settings.bundle, and what
# `ios/tools/archive.sh --check-archive` refuses. Registered as panoptest's
# `archive-licences-table` suite.
#
# Nothing real is built, archived or signed: the rows run in a scratch
# repository holding the two scripts, the project file, .gitignore, NOTICE and
# Root.plist, with fake node, cargo, rustup, xcodebuild and codesign on PATH, and judge
# made-up archives and .ipa files. The last rows run archive.sh whole against
# those fakes. plutil, ditto and PlistBuddy are the system's own, so it runs
# on macOS only and not in CI, whose script tables run on Linux. That Xcode
# copies the bundle into a real archive, and signs it with the capability, is
# not tested here; archive.sh refuses the archive if it does not.
# One line per row, PASS/FAIL; exit 1 if any row failed.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 3

# Without these no row could judge anything: a kill, which panoptest's generic
# parser records as an instrument error, never a verdict.
for tool in plutil ditto jq git; do
  if ! command -v "$tool" >/dev/null; then
    echo "INSTRUMENT: $tool not on PATH (macOS only)"
    kill -KILL $$
    exit 3
  fi
done

T="$(mktemp -d)" || exit 3
trap 'rm -rf "$T"' EXIT
R="$T/repo"
BUNDLE="$R/ios/ProxenosRoot/ProxenosRoot/Settings.bundle"
TEXTS="$R/ios/mesh-cert-ffi/target/THIRD-PARTY-LICENSES.txt"
mkdir -p "$R/ios/tools" "$R/ios/mesh-cert-ffi/include" "$BUNDLE" "$R/ios/ProxenosRoot/ProxenosRoot.xcodeproj" "$T/bin" "$T/tmp"
cp ios/tools/archive.sh ios/tools/lib.sh "$R/ios/tools/"
cp ios/mesh-cert-ffi/build-ios.sh "$R/ios/mesh-cert-ffi/"
cp NOTICE .gitignore "$R/"
cp ios/ProxenosRoot/ProxenosRoot.xcodeproj/project.pbxproj "$R/ios/ProxenosRoot/ProxenosRoot.xcodeproj/"
cp ios/ProxenosRoot/ProxenosRoot/Settings.bundle/Root.plist "$BUNDLE/"
cp ios/ProxenosRoot/ProxenosRoot/ProxenosRoot.entitlements "$R/ios/ProxenosRoot/ProxenosRoot/"
R="$(cd "$R" && pwd -P)"
BUNDLE="$R/ios/ProxenosRoot/ProxenosRoot/Settings.bundle"
TEXTS="$R/ios/mesh-cert-ffi/target/THIRD-PARTY-LICENSES.txt"

# The generated texts: characters XML must escape, a non-ASCII name, and two
# newlines at the end, which a careless copy into the page would lose.
cat >"$T/bin/node" <<'EOF'
#!/bin/sh
[ "${FAKE_NODE_RC:-0}" = 0 ] || exit "$FAKE_NODE_RC"
for out in "$@"; do :; done
printf 'Licences <a@b.example> & "quotes"\nCopyright J\303\266rg\n  indented\n\n' >"$out"
EOF
# The XCFramework, the settings archive.sh reads back, the archive (the tree's
# bundle inside, or none), its export (the same choice), and the version.
cat >"$T/bin/xcodebuild" <<'EOF'
#!/usr/bin/env bash
arg_after() { local want="$1"; shift; while [ "$#" -gt 1 ]; do [ "$1" = "$want" ] && { printf '%s\n' "$2"; return; }; shift; done; }
app=Products/Applications/ProxenosRoot.app
case " $* " in
  *" -create-xcframework "*) for out in "$@"; do :; done; mkdir -p "$out" ;;
  *" -version "*) echo "Xcode 0.0 (fake)" ;;
  *" -showBuildSettings "*)
    printf 'Build settings for action archive and target ProxenosRoot:\n'
    printf '    PRODUCT_BUNDLE_IDENTIFIER = systems.proxenos.Root\n    SWIFT_ACTIVE_COMPILATION_CONDITIONS = FAKE\n'
    printf '    DEVELOPMENT_TEAM = UFJ6SAQ6QR\n    MARKETING_VERSION = 0.0\n    ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon\n' ;;
  *" -exportArchive "*)
    out="$(arg_after -exportPath "$@")"
    mkdir -p "$out" "$TMPDIR/payload/Payload"
    cp -R "$(arg_after -archivePath "$@")/$app" "$TMPDIR/payload/Payload/"
    [ "${FAKE_IPA_WITHOUT_AGE:-}" != 1 ] || rm "$TMPDIR/payload/Payload/ProxenosRoot.app/fake-signature"
    [ "${FAKE_IPA_WITHOUT_TEXTS:-}" != 1 ] || rm -r "$TMPDIR/payload/Payload/ProxenosRoot.app/Settings.bundle"
    ditto -c -k "$TMPDIR/payload" "$out/ProxenosRoot.ipa"
    rm -r "$TMPDIR/payload" ;;
  *" archive "*)
    a="$(arg_after -archivePath "$@")"
    mkdir -p "$a/$app"
    [ "${FAKE_ARCHIVE_WITHOUT_AGE:-}" = 1 ] || cp ios/ProxenosRoot/ProxenosRoot/ProxenosRoot.entitlements "$a/$app/fake-signature"
    cp "$FAKE_INFO" "$a/$app/Info.plist"
    [ "${FAKE_ARCHIVE_WITHOUT_TEXTS:-}" = 1 ] || cp -R ios/ProxenosRoot/ProxenosRoot/Settings.bundle "$a/$app/" ;;
  *) echo "fake xcodebuild: $*" >&2; exit 64 ;;
esac
EOF
# What an app is signed with: the plist beside it, or nothing.
cat >"$T/bin/codesign" <<'EOF'
#!/bin/sh
[ "$1 $2 $3 $4" = "-d --entitlements - --xml" ] || { echo "fake codesign: $*" >&2; exit 64; }
cat "$5/fake-signature"
EOF
printf '#!/bin/sh\nexit 0\n' >"$T/bin/cargo-about"
printf '#!/bin/sh\nexit "${FAKE_RUSTUP_RC:-0}"\n' >"$T/bin/rustup"
printf '#!/bin/sh\nprintf "%%s\\n" "$*" >>"$FAKE_CARGO_LOG"\n' >"$T/bin/cargo"
chmod +x "$T"/bin/*
printf '{"DTPlatformVersion": "27.3"}' | plutil -convert xml1 -o "$T/Info.plist" - || exit 3
export FAKE_INFO="$T/Info.plist"
export PATH="$T/bin:$PATH" TMPDIR="$T/tmp" FAKE_CARGO_LOG="$T/cargo.log"
unset CARGO_TARGET_DIR CARGO_ABOUT PROXENOS_ALLOW_NO_LICENCES PROXENOS_REQUIRE_LICENCES GITHUB_ACTIONS

fails=0 rows=0
# row <name> <want exit> <want last line, a pattern> <command...>
row() {
  local name="$1" want_rc="$2" want="$3" out rc=0 last
  shift 3
  rows=$((rows + 1))
  out="$("$@" 2>&1)" || rc=$?
  last="$(printf '%s\n' "$out" | tail -1)"
  # shellcheck disable=SC2053 # want is a pattern on purpose
  if [ "$rc" = "$want_rc" ] && [[ "$last" == $want ]]; then echo "PASS $name"
  else echo "FAIL $name: exit $rc (want $want_rc), last line '$last' (want '$want')"; fails=$((fails + 1)); fi
}
# is <name> <command...>: the command succeeds.
is() {
  local name="$1"
  shift
  rows=$((rows + 1))
  if "$@" >/dev/null 2>&1; then echo "PASS $name"; else echo "FAIL $name"; fails=$((fails + 1)); fi
}
build() { "$R/ios/mesh-cert-ffi/build-ios.sh"; }
judge() { "$R/ios/tools/archive.sh" --check-archive "$1"; }
footer_is() { plutil -extract "PreferenceSpecifiers.$1.FooterText" raw -n -o - "$BUNDLE/Licences.plist" | cmp - "$2"; }
none_left() { [ ! -e "$TEXTS" ] && [ "$(ls "$BUNDLE")" = Root.plist ]; }
no_framework() { [ ! -e "$R/ios/mesh-cert-ffi/target/ProxenosMeshCertFFI.xcframework" ]; }
# Both cargo builds, and each names the script's own target dir.
builds_into_target() { [ "$(wc -l <"$FAKE_CARGO_LOG")" -eq 2 ] && [ "$(grep -c -- ' --target-dir target ' "$FAKE_CARGO_LOG")" -eq 2 ]; }

# --- what build-ios.sh leaves ------------------------------------------------

row "build-ios.sh with its tools: builds" 0 "built target/ProxenosMeshCertFFI.xcframework" build
is "the bundle holds the texts, byte-equal to the generated file" cmp "$TEXTS" "$BUNDLE/THIRD-PARTY-LICENSES.txt"
is "the bundle holds NOTICE, byte-equal to the repository's" cmp "$R/NOTICE" "$BUNDLE/NOTICE"
is "the page opens with NOTICE, whole" footer_is 0 "$R/NOTICE"
is "the page then shows the texts, whole, last newlines too" footer_is 1 "$TEXTS"
is "the page is a plist the system accepts" plutil -lint "$BUNDLE/Licences.plist"
CARGO_ABOUT=no-such-tool PROXENOS_ALLOW_NO_LICENCES=1 row "an opted-out build without the tools: builds" 0 \
  "built target/ProxenosMeshCertFFI.xcframework" build
is "it leaves none of an earlier run's texts or page" none_left
build >/dev/null 2>&1
CARGO_ABOUT=no-such-tool row "no tools and no opt-out: refused" 1 "build-ios.sh: LLM Root ships its third-party licence texts: *" build
is "that refusal leaves no texts and no page" none_left
FAKE_NODE_RC=1 row "a failed generation: refused" 1 "build-ios.sh: generating LLM Root's licence texts or their page failed; *" build
is "that failure leaves no texts and no page" none_left
build >/dev/null 2>&1
FAKE_RUSTUP_RC=1 row "a failed rustup: refused" 1 "*" build
is "that failure leaves no texts and no page either" none_left
is "and no XCFramework for Xcode to link" no_framework
: >"$FAKE_CARGO_LOG"
CARGO_TARGET_DIR="$T/elsewhere" row "a CARGO_TARGET_DIR set elsewhere: builds" 0 "built target/ProxenosMeshCertFFI.xcframework" build
is "both cargo builds go to the target dir the XCFramework is made from" builds_into_target

# --- what --check-archive refuses --------------------------------------------

build >/dev/null 2>&1
n=0
# A made-up archive holding the bundle as built, in A.
archive() {
  n=$((n + 1))
  A="$T/a-$n.xcarchive"
  APP="$A/Products/Applications/ProxenosRoot.app"
  mkdir -p "$APP"
  cp -R "$BUNDLE" "$APP/"
  cp "$R/ios/ProxenosRoot/ProxenosRoot/ProxenosRoot.entitlements" "$APP/fake-signature"
  cp "$FAKE_INFO" "$APP/Info.plist"
}
# The same app as an .ipa, in I.
ipa() {
  mkdir -p "$T/i-$n/Payload"
  cp -R "$APP" "$T/i-$n/Payload/"
  I="$T/i-$n.ipa"
  ditto -c -k "$T/i-$n" "$I"
}
archive
row "a complete archive passes, and says what it was compared with" 0 "archive.sh: $A has the Declared Age Range capability, is built with the SDK of iOS 27 or newer, and carries NOTICE and the licence texts, *\\(compared with what $TEXTS holds now\\)" judge "$A"
row "the same archive with a trailing slash, as tab completion leaves it: passes" 0 "archive.sh: $A has the Declared Age Range capability, is built with the SDK of iOS 27 or newer, and carries NOTICE and the licence texts, *" judge "$A/"
ipa
row "a complete .ipa passes" 0 "archive.sh: $I has the Declared Age Range capability, is built with the SDK of iOS 27 or newer, and carries NOTICE and the licence texts, *" judge "$I"
archive; rm -r "$APP/Settings.bundle"
row "no Settings.bundle: refused" 1 "FAIL: $A does not carry this build's licence texts *" judge "$A"
ipa
row "an .ipa without the texts: refused" 1 "FAIL: $I does not carry this build's licence texts *; it must not leave the PBC" judge "$I"
is "no unpacked .ipa is left behind" test -z "$(ls "$T/tmp")"
archive; rm "$APP/Settings.bundle/THIRD-PARTY-LICENSES.txt"
row "no texts file: refused" 1 "FAIL: $A does not carry this build's licence texts *" judge "$A"
archive; printf x >>"$APP/Settings.bundle/THIRD-PARTY-LICENSES.txt"
row "texts one byte longer: refused" 1 "FAIL: $A does not carry this build's licence texts *" judge "$A"
archive; rm "$APP/Settings.bundle/NOTICE"
row "no NOTICE: refused" 1 "FAIL: $A does not carry NOTICE *" judge "$A"
archive; printf x >>"$APP/Settings.bundle/NOTICE"
row "another NOTICE: refused" 1 "FAIL: $A does not carry NOTICE *" judge "$A"
archive; rm "$APP/Settings.bundle/Root.plist"
row "no row that opens the page: refused" 1 "FAIL: $A has no Settings row that opens the licence page *" judge "$A"
archive; rm "$APP/Settings.bundle/Licences.plist"
row "no page: refused" 1 "FAIL: $A has no Settings page holding NOTICE whole *" judge "$A"
archive; plutil -replace PreferenceSpecifiers.0.FooterText -string short "$APP/Settings.bundle/Licences.plist"
row "a page whose NOTICE is cut: refused" 1 "FAIL: $A has no Settings page holding NOTICE whole *" judge "$A"
archive; plutil -replace PreferenceSpecifiers.1.FooterText -string short "$APP/Settings.bundle/Licences.plist"
row "a page whose texts are cut: refused" 1 "FAIL: $A has no Settings page holding THIRD-PARTY-LICENSES.txt whole *" judge "$A"
archive; rm "$APP/fake-signature"
row "a signature without entitlements: refused" 1 "FAIL: $A is not signed with the Declared Age Range capability, *" judge "$A"
ipa
row "an .ipa without them: refused" 1 "FAIL: $I is not signed with the Declared Age Range capability, *; it must not leave the PBC" judge "$I"
archive; plutil -remove 'com\.apple\.developer\.declared-age-range' "$APP/fake-signature"
row "entitlements without the capability: refused" 1 "FAIL: $A is not signed with the Declared Age Range capability, *" judge "$A"
archive; plutil -replace 'com\.apple\.developer\.declared-age-range' -bool NO "$APP/fake-signature"
row "the capability set to false: refused" 1 "FAIL: $A is not signed with the Declared Age Range capability, *" judge "$A"
for sdk in 26.5 9.0 x; do
  archive; plutil -replace DTPlatformVersion -string "$sdk" "$APP/Info.plist"
  row "built with SDK $sdk: refused" 1 "FAIL: $A is not built with the SDK of iOS 27 or newer ($sdk), *" judge "$A"
done
archive; plutil -replace DTPlatformVersion -string 27.0 "$APP/Info.plist"
row "built with SDK 27.0, the first that knows them: passes" 0 "archive.sh: $A has the Declared Age Range capability, *" judge "$A"
archive; rm "$APP/Info.plist"
row "no SDK named: refused" 1 "FAIL: $A is not built with the SDK of iOS 27 or newer (none named), *" judge "$A"
archive; mv "$APP" "$A/Products/Applications/Other.app"
row "no ProxenosRoot.app: refused" 1 "FAIL: $A holds no ProxenosRoot.app; *" judge "$A"
row "neither an .xcarchive nor an .ipa: refused" 1 "FAIL: $R/NOTICE is neither an .xcarchive nor an .ipa" judge "$R/NOTICE"
row "--check-archive with no path: usage" 2 "usage: *" "$R/ios/tools/archive.sh" --check-archive
archive; rm "$TEXTS"
row "nothing generated to compare with: refused" 1 "FAIL: no licence texts at $TEXTS to compare $A with: *" judge "$A"
: >"$TEXTS"; : >"$APP/Settings.bundle/THIRD-PARTY-LICENSES.txt"
row "empty texts on both sides: refused" 1 "FAIL: no licence texts at $TEXTS to compare $A with: *" judge "$A"

# --- a whole archive.sh run, against the fakes ---------------------------------

# A repository of its own, reading no configuration but its own.
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
git -C "$R" init -q --template= && git -C "$R" add -A \
  && git -C "$R" -c user.name=table -c user.email=table@example.invalid commit -q -m fixture \
  || { echo "INSTRUMENT: no scratch repository"; rm -rf "$T"; kill -KILL $$; exit 3; } # a kill skips the trap
is "of the built bundle, git takes Root.plist and none of the generated files" \
  test "$(git -C "$R" ls-files '*Settings.bundle/*')" = ios/ProxenosRoot/ProxenosRoot/Settings.bundle/Root.plist
whole() { "$R/ios/tools/archive.sh" production --out "$T/$1"; }
row "archive.sh, whole: passes and ends with its record" 0 "ipa: *ProxenosRoot.ipa sha256 *" whole out-1
is "it wrote the record" test -s "$T/out-1/archive-record.txt"
is "the generated files leave the tree clean, so the next run is not refused" test -z "$(git -C "$R" status --porcelain)"
FAKE_ARCHIVE_WITHOUT_TEXTS=1 row "an archive without the texts: refused" 1 "FAIL: *.xcarchive does not carry this build's licence texts *; nothing was exported" whole out-2
is "that refusal came before the export" test ! -e "$T/out-2/export"
FAKE_IPA_WITHOUT_TEXTS=1 row "an exported .ipa without the texts: refused" 1 "FAIL: *.ipa does not carry this build's licence texts *; do not upload it" whole out-3
is "that refusal left no record" test ! -e "$T/out-3/archive-record.txt"
FAKE_ARCHIVE_WITHOUT_AGE=1 row "an archive without the capability: refused" 1 "FAIL: *.xcarchive is not signed with the Declared Age Range capability, *; nothing was exported" whole out-5
is "that refusal came before the export too" test ! -e "$T/out-5/export"
FAKE_IPA_WITHOUT_AGE=1 row "an exported .ipa without the capability: refused" 1 "FAIL: *.ipa is not signed with the Declared Age Range capability, *; do not upload it" whole out-6
is "that refusal left no record either" test ! -e "$T/out-6/archive-record.txt"
printf '{"DTPlatformVersion": "26.5"}' | plutil -convert xml1 -o "$T/Info-26.plist" - || exit 3
FAKE_INFO="$T/Info-26.plist" row "an archive built with SDK 26.5: refused" 1 "FAIL: *.xcarchive is not built with the SDK of iOS 27 or newer (26.5), *; nothing was exported" whole out-7
is "that refusal came before the export as well" test ! -e "$T/out-7/export"
CARGO_ABOUT=no-such-tool PROXENOS_ALLOW_NO_LICENCES=1 row "an inherited opt-out without the tools: refused at the build" 1 "FAIL: ios/mesh-cert-ffi/build-ios.sh failed" whole out-4
is "that refusal came before the archive" test -z "$(ls "$T/out-4" 2>/dev/null)"

if [ "$fails" -gt 0 ]; then
  echo "archive-licences-table: $fails check(s) failed"
  exit 1
fi
echo "archive-licences-table: $rows rows passed"
