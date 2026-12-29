#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Archive and export Proxenos Root for App Store Connect from a clean tree,
# one ring per run (release-readiness R2). The ring picks the shared scheme
# and configuration; everything else is read from the project, so a fresh
# clone at the same commit produces the same archive inputs.
#
# Why each step is shaped the way it is:
#
# - The ring is an argument, never inferred: `production` archives the
#   `ProxenosRoot` scheme's Release configuration, `beta` the
#   `ProxenosRoot Beta` scheme's Beta configuration. The resolved bundle id
#   and compilation conditions are read back from xcodebuild and checked
#   against the ring before anything builds, so a scheme edit that
#   archives the wrong configuration refuses here rather than in App Store
#   Connect.
# - The team must be the PBC team's id (UFJ6SAQ6QR), because automatic signing
#   registers App IDs on whatever team a device build names and App IDs never
#   move between teams. Threat model: ACCIDENTAL misconfiguration (an Xcode
#   click, a cleared field, a stray override), not a hostile project file: the
#   repository is single-author and every pbxproj byte is operator-reviewed
#   (operator, 2026-10-12). The project is read DECODED, as Xcode reads it
#   (`plutil -convert json`): every configuration carries a plain
#   DEVELOPMENT_TEAM; every DEVELOPMENT_TEAM and DEVELOPMENT_TEAM[...] value,
#   and any DevelopmentTeam target attribute, is that one team; a team value
#   with a `$(…)` reference, any other key containing DEVELOPMENT_TEAM, a
#   baseConfigurationReference and an XCODE_XCCONFIG_FILE in the environment
#   all refuse. The team xcodebuild resolves for the archive's own
#   invocation must equal it too. A missing, empty, mixed or diverging team
#   refuses even under --print. What this guards is THIS script's archive:
#   an Xcode device build run any other way is not checked here (the project
#   names the PBC team: ios/README.md, "Signing team"); an archive refuses a
#   value that is not a team id and any team id other than the PBC team's
#   (the personal team included), --print only reports it.
# - The build number defaults to `git rev-list --count HEAD`: fixed per
#   commit, and strictly larger on any descendant, so archives taken in
#   order along one line upload in order. It is passed as
#   CURRENT_PROJECT_VERSION on the command line and no file is rewritten.
#   `--build-number` overrides it (a rebuilt commit, or a number App Store
#   Connect already holds).
# - A dirty tree refuses: the record names a commit, and an archive of
#   uncommitted bytes would not be that commit.
# - Export writes an .ipa (`destination export`), never uploads: the upload
#   waits for H6 (counsel on the export-compliance key) and belongs to W2.
#   `manageAppVersionAndBuildNumber` is off so the exported build number is
#   the one recorded here.
# - The record (`archive-record.txt`) names the ring, scheme, configuration,
#   commit, build number, version, bundle id, Xcode and the .ipa's SHA-256;
#   never a certificate, profile, key or account.
#
# Usage: ios/tools/archive.sh <production|beta> [--build-number N] [--out DIR] [--print]
#   --out DIR   must be absent or empty; relative to the caller's directory
#               (default: a fresh temp directory)
#   --print     resolve and check the settings, print the commands, build
#               nothing; a team that is not the PBC team's id is reported,
#               not refused, and a dirty tree is allowed
#        ios/tools/archive.sh --check-archive PATH
#   only judges PATH, an .xcarchive or an .ipa: its signature must hold the
#   Declared Age Range capability, it must be built with the SDK of iOS 27 or
#   newer, and it must carry NOTICE and the licence texts, as files and in
#   the app's Settings page. It compares with
#   what ios/mesh-cert-ffi/target/ holds NOW, and refuses when that holds no
#   texts, so a build since the archive can make a good one refuse. Builds
#   and signs nothing. An archive run makes the same check on its archive,
#   before the export, and on the exported .ipa, before the record. The table
#   over it is ios/tools/test-archive-licences.sh.
# Env:
#   DEVELOPER_DIR   defaulted to /Applications/Xcode.app when xcode-select
#                   points at the Command Line Tools

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PROJECT="$REPO_ROOT/ios/ProxenosRoot/ProxenosRoot.xcodeproj"
PBXPROJ="$PROJECT/project.pbxproj"
RING_FLAG="PROXENOS_RING_BETA"
PBC_TEAM="UFJ6SAQ6QR"

FAIL_TAG="archive"
# shellcheck source=ios/tools/lib.sh
. "$REPO_ROOT/ios/tools/lib.sh"
usage() { echo "usage: $0 <production|beta> [--build-number N] [--out DIR] [--print] | --check-archive PATH" >&2; exit 2; }

# The app must carry the licence texts of what it links, NOTICE, and the
# Settings page that shows both (owed t13/59), equal to what build-ios.sh
# generated in target/ and to the repository's NOTICE. build-ios.sh refuses
# without its tools, but Xcode links and copies whatever an opted-out build
# left, so the finished app is what is judged.
#
# And its signature must hold the Declared Age Range capability (owed t13/69):
# Apple gave a build without it no answer (iOS 26.5 simulator), and the app then
# opens for everybody. Read from the signature, which is what iOS goes by.
# An SDK older than iOS 27's does not know two of Apple's errors, so a build with
# one opens the app on a network fault (AgeCheck.swift); Xcode writes the SDK's
# version into the app.
TEXTS="$REPO_ROOT/ios/mesh-cert-ffi/target/THIRD-PARTY-LICENSES.txt"
check_app() { # <app dir> <what holds it> <what to do about a refusal>
    local bundle="$1/Settings.bundle" i=0 want sdk
    [ -s "$TEXTS" ] || fail "no licence texts at $TEXTS to compare $2 with: run ios/mesh-cert-ffi/build-ios.sh; $3"
    [ -d "$1" ] || fail "$2 holds no ${1##*/}; $3"
    [ "$(codesign -d --entitlements - --xml "$1" 2>/dev/null \
        | plutil -extract 'com\.apple\.developer\.declared-age-range' raw -o - - 2>/dev/null)" = true ] \
        || fail "$2 is not signed with the Declared Age Range capability, which the age check needs; $3"
    sdk="$(plutil -extract DTPlatformVersion raw -o - "$1/Info.plist" 2>/dev/null)" || sdk="none named"
    [ "${sdk%%.*}" -ge 27 ] 2>/dev/null \
        || fail "$2 is not built with the SDK of iOS 27 or newer ($sdk), which the age check needs; $3"
    cmp -s "$TEXTS" "$bundle/THIRD-PARTY-LICENSES.txt" \
        || fail "$2 does not carry this build's licence texts (Settings.bundle/THIRD-PARTY-LICENSES.txt is missing or differs from $TEXTS); $3"
    cmp -s "$REPO_ROOT/NOTICE" "$bundle/NOTICE" \
        || fail "$2 does not carry NOTICE (Settings.bundle/NOTICE is missing or differs from the repository's); $3"
    [ "$(plutil -extract PreferenceSpecifiers.0.File raw -o - "$bundle/Root.plist" 2>/dev/null)" = Licences ] \
        || fail "$2 has no Settings row that opens the licence page (Settings.bundle/Root.plist); $3"
    for want in "$REPO_ROOT/NOTICE" "$TEXTS"; do
        plutil -extract "PreferenceSpecifiers.$i.FooterText" raw -n -o - "$bundle/Licences.plist" 2>/dev/null | cmp -s - "$want" \
            || fail "$2 has no Settings page holding ${want##*/} whole (Settings.bundle/Licences.plist); $3"
        i=$((i + 1))
    done
}
check_archive() { # <.xcarchive or .ipa> <what to do about a refusal>
    local dir rc=0
    case "$1" in
        *.xcarchive) check_app "$1/Products/Applications/ProxenosRoot.app" "$1" "$2" ;;
        *.ipa)
            dir="$(mktemp -d "${TMPDIR:-/tmp}/proxenos-ipa.XXXXXX")" || fail "could not create a temp dir"
            # A subshell, so the unpacked copy goes on a refusal too.
            ( ditto -x -k "$1" "$dir" || fail "could not unpack $1; $2"
                check_app "$dir/Payload/ProxenosRoot.app" "$1" "$2" ) || rc=$?
            rm -rf "$dir"
            [ "$rc" -eq 0 ] || exit "$rc" ;;
        *) fail "$1 is neither an .xcarchive nor an .ipa" ;;
    esac
}

if [ "${1:-}" = --check-archive ]; then
    [ $# -eq 2 ] || usage
    path="${2%/}" # tab completion ends an .xcarchive, a directory, in a slash
    check_archive "$path" "it must not leave the PBC"
    echo "archive.sh: $path has the Declared Age Range capability, is built with the SDK of iOS 27 or newer, and carries NOTICE and the licence texts, in its Settings page too (compared with what $TEXTS holds now)"
    exit 0
fi

ring="${1:-}"
[ $# -gt 0 ] && shift
case "$ring" in
    production) SCHEME="ProxenosRoot"; CONFIG="Release"; BUNDLE_ID="systems.proxenos.Root" ;;
    beta) SCHEME="ProxenosRoot Beta"; CONFIG="Beta"; BUNDLE_ID="systems.proxenos.Root.beta" ;;
    *) usage ;;
esac

BUILD=""
OUT=""
PRINT_ONLY=false
while [ $# -gt 0 ]; do
    case "$1" in
        --build-number) [ $# -ge 2 ] || usage; BUILD="$2"; shift 2 ;;
        --out) [ $# -ge 2 ] || usage
            # Against the caller's directory: the script cd's to the repo
            # root below, where a relative path would land in the checkout.
            case "$2" in /*) OUT="$2" ;; *) OUT="$PWD/$2" ;; esac
            shift 2 ;;
        --print) PRINT_ONLY=true; shift ;;
        *) usage ;;
    esac
done

default_developer_dir

cd "$REPO_ROOT"
head_sha="$(git rev-parse HEAD)" || fail "not a git checkout"
if [ -n "$(git status --porcelain)" ]; then
    $PRINT_ONLY || fail "the tree has uncommitted changes (git status --porcelain); an archive records a commit"
    tree="dirty"
else
    tree="clean"
fi

if [ -z "$BUILD" ]; then
    # Shallow first: `rev-list --count` succeeds there, counting only the
    # commits the clone has.
    [ "$(git rev-parse --is-shallow-repository)" = "false" ] \
        || fail "a shallow clone's commit count is not the commit's; fetch the history or pass --build-number"
    BUILD="$(git rev-list --count HEAD)" || fail "git rev-list --count HEAD failed"
fi
printf '%s' "$BUILD" | grep -qE '^[1-9][0-9]{0,8}$' || fail "build number '$BUILD' is not a positive integer"

# One team on every configuration, read from the DECODED project: plutil
# applies the plist rules Xcode's reader does (escaped key spellings, the
# later of duplicate keys), so the parse sees the value Xcode sees rather
# than the text. -showBuildSettings prints only the value resolved for the
# ONE configuration and SDK it is asked about, never a conditional key
# (measured 2026-10-12, plain and -json), so for every other configuration
# this parse is the only guard. Records, tab-separated: `C <id>` per
# configuration, `M <id>` for one without a plain DEVELOPMENT_TEAM, `V <id>
# <value>` per team value, `U <id> <key>` for any other key containing
# DEVELOPMENT_TEAM, `X <id>` for a baseConfigurationReference.
[ -z "${XCODE_XCCONFIG_FILE:-}" ] \
    || fail "XCODE_XCCONFIG_FILE is set ($XCODE_XCCONFIG_FILE): an xcconfig layered over every configuration, which the team check cannot read"
records="$(plutil -convert json -o - "$PBXPROJ" | jq -r '
    .objects | to_entries[] | .key as $id | .value as $o |
    ( if $o.isa == "XCBuildConfiguration" then
          ["C", $id],
          (if ($o.buildSettings // {} | has("DEVELOPMENT_TEAM")) then empty else ["M", $id] end),
          ($o.buildSettings // {} | to_entries[] | select(.key | test("DEVELOPMENT_TEAM")) |
              if (.key | test("^DEVELOPMENT_TEAM(\\[[^]]*\\])*$")) then ["V", $id, (.value | tostring)]
              else ["U", $id, .key] end),
          (if $o.baseConfigurationReference then ["X", $id] else empty end)
      else empty end ),
    ( $o | .. | objects | to_entries[] | select(.key == "DevelopmentTeam") | ["V", $id, (.value | tostring)] )
    | @tsv')" || fail "could not decode $PBXPROJ (plutil -convert json | jq)"
field() { printf '%s\n' "$records" | awk -F '\t' -v k="$1" '$1 == k { print $2 (NF > 2 ? " " $3 : "") }' | tr '\n' ';'; }
printf '%s\n' "$records" | grep -q '^C' || fail "no XCBuildConfiguration in $PBXPROJ"
missing="$(field M)"; unknown="$(field U)"; layered="$(field X)"; team_values="$(field V)"
[ -z "$missing" ] || fail "a configuration without a plain DEVELOPMENT_TEAM: $missing"
[ -z "$unknown" ] || fail "a key containing DEVELOPMENT_TEAM that is not DEVELOPMENT_TEAM or DEVELOPMENT_TEAM[...]: $unknown"
[ -z "$layered" ] || fail "a baseConfigurationReference (an xcconfig the team check cannot read): $layered"
values="$(printf '%s\n' "$records" | awk -F '\t' '$1 == "V" { print $3 }')"
printf '%s\n' "$values" | grep -qx '' && fail "an empty DEVELOPMENT_TEAM value: $team_values"
printf '%s\n' "$values" | grep -qF '$(' && fail "a DEVELOPMENT_TEAM value with a \$(…) reference: $team_values"
teams="$(printf '%s\n' "$values" | sort -u)"
[ "$(printf '%s\n' "$teams" | grep -c .)" -eq 1 ] \
    || fail "the project names more than one team (every DEVELOPMENT_TEAM value, conditional ones and DevelopmentTeam attributes included): $(printf '%s' "$teams" | tr '\n' ' ')"
TEAM="$teams"
team_problem=""
if ! printf '%s' "$TEAM" | grep -qE '^[A-Z0-9]{10}$'; then
    team_problem="DEVELOPMENT_TEAM is '$TEAM', not a team id (every configuration should name the PBC team, $PBC_TEAM; ios/README.md \"Signing team\")"
elif [ "$TEAM" != "$PBC_TEAM" ]; then
    team_problem="DEVELOPMENT_TEAM is '$TEAM', not the PBC team ($PBC_TEAM; ios/README.md \"Signing team\")"
fi
if [ -n "$team_problem" ]; then
    $PRINT_ONLY || fail "$team_problem"
fi

# stderr goes to a file, not the settings: a diagnostic line must not parse
# as a setting, and must reach the failure message.
settings_err="$(mktemp "${TMPDIR:-/tmp}/proxenos-archive-settings.XXXXXX")"
trap 'rm -f "$settings_err"' EXIT
# The archive's own invocation, shared by the settings read below and the
# archive itself, so what is checked is what runs (the `archive` action
# resolves its own settings; plain -showBuildSettings resolves `build`).
archive_prefix=(xcodebuild archive -project "$PROJECT" -scheme "$SCHEME" -configuration "$CONFIG"
    -destination generic/platform=iOS CURRENT_PROJECT_VERSION="$BUILD")
settings="$("${archive_prefix[@]}" -showBuildSettings 2>"$settings_err")" \
    || fail "xcodebuild archive -showBuildSettings failed for scheme '$SCHEME' ($CONFIG): $(tail -n 5 "$settings_err")"
# Only the app target's block: one block per target the scheme archives,
# each headed "Build settings for action archive and target <name>:", and
# nothing guarantees the app's comes first.
app_settings="$(printf '%s\n' "$settings" | awk '
    /^Build settings for action / { inapp = ($0 == "Build settings for action archive and target ProxenosRoot:"); next }
    inapp')"
[ -n "$app_settings" ] \
    || fail "xcodebuild archive -showBuildSettings printed no block for action archive and target ProxenosRoot (scheme '$SCHEME', $CONFIG)"
setting() { printf '%s\n' "$app_settings" | sed -n "s/^[[:space:]]*$1 = //p" | head -1; }
got_bid="$(setting PRODUCT_BUNDLE_IDENTIFIER)"
got_conditions="$(setting SWIFT_ACTIVE_COMPILATION_CONDITIONS)"
got_team="$(setting DEVELOPMENT_TEAM)"
version="$(setting MARKETING_VERSION)"
icon="$(setting ASSETCATALOG_COMPILER_APPICON_NAME)"

[ "$got_bid" = "$BUNDLE_ID" ] \
    || fail "scheme '$SCHEME' ($CONFIG) resolves bundle id '$got_bid', expected $BUNDLE_ID"
case " $got_conditions " in
    *" $RING_FLAG "*) [ "$ring" = beta ] || fail "the production archive compiles with $RING_FLAG ($got_conditions)" ;;
    *) [ "$ring" = production ] || fail "the beta archive compiles without $RING_FLAG ($got_conditions)" ;;
esac
[ "$got_team" = "$TEAM" ] \
    || fail "scheme '$SCHEME' ($CONFIG) resolves DEVELOPMENT_TEAM '$got_team', not the project's one team '$TEAM'"

archive_name="ProxenosRoot-$ring-$version-$BUILD"
cat <<EOF
ring:           $ring
scheme:         $SCHEME
configuration:  $CONFIG
bundle id:      $got_bid
conditions:     $got_conditions
app icon set:   $icon
version:        $version ($BUILD)
team:           ${TEAM:-<none>}${team_problem:+  <- $team_problem}
commit:         $head_sha ($tree)
EOF

if $PRINT_ONLY; then
    # Nothing is created; without --out the temp directory does not exist yet.
    OUT="${OUT:-<a fresh temp directory>}"
elif [ -z "$OUT" ]; then
    OUT="$(mktemp -d "${TMPDIR:-/tmp}/proxenos-archive.XXXXXX")"
else
    mkdir -p "$OUT"
    [ -z "$(ls -A "$OUT")" ] || fail "--out $OUT is not empty: a previous archive or record would pass for this one"
fi
echo "out:            $OUT"

# The commands --print shows are the ones that run.
archive="$OUT/$archive_name.xcarchive"
archive_cmd=("${archive_prefix[@]}" -archivePath "$archive" -allowProvisioningUpdates)
export_cmd=(xcodebuild -exportArchive -archivePath "$archive"
    -exportPath "$OUT/export" -exportOptionsPlist "$OUT/ExportOptions.plist"
    -allowProvisioningUpdates)

if $PRINT_ONLY; then
    echo
    echo "would run (after ios/mesh-cert-ffi/build-ios.sh, which must make the licence texts; the archive, then the .ipa, is checked for them, for the Declared Age Range capability and for its SDK):"
    printf '  '; printf '%q ' "${archive_cmd[@]}"; echo
    printf '  '; printf '%q ' "${export_cmd[@]}"; echo
    exit 0
fi

# Required whatever the caller's environment says: an inherited opt-out must
# not reach an archive.
PROXENOS_REQUIRE_LICENCES=1 "$REPO_ROOT/ios/mesh-cert-ffi/build-ios.sh" || fail "ios/mesh-cert-ffi/build-ios.sh failed"

/usr/libexec/PlistBuddy -c "Add :method string app-store-connect" \
    -c "Add :destination string export" \
    -c "Add :signingStyle string automatic" \
    -c "Add :teamID string $TEAM" \
    -c "Add :manageAppVersionAndBuildNumber bool false" \
    "$OUT/ExportOptions.plist" >/dev/null || fail "could not write $OUT/ExportOptions.plist"

"${archive_cmd[@]}" || fail "xcodebuild archive failed"
check_archive "$archive" "nothing was exported"
"${export_cmd[@]}" || fail "xcodebuild -exportArchive failed"

ipa="$(find "$OUT/export" -maxdepth 1 -name '*.ipa' | head -1)"
[ -n "$ipa" ] || fail "the export wrote no .ipa under $OUT/export"
# Before the record: a refused .ipa has none.
check_archive "$ipa" "do not upload it"
# Computed first and checked: a command substitution inside the heredoc
# would escape set -e and write an empty field into the record.
xcode_version="$(xcodebuild -version | paste -sd' ' -)" || fail "xcodebuild -version failed"
[ -n "$xcode_version" ] || fail "xcodebuild -version printed nothing"
ipa_sha="$(shasum -a 256 "$ipa" | cut -d' ' -f1)" || fail "shasum of $ipa failed"
[ -n "$ipa_sha" ] || fail "shasum of $ipa printed nothing"
cat > "$OUT/archive-record.txt" <<EOF
ring:          $ring
scheme:        $SCHEME
configuration: $CONFIG
bundle id:     $got_bid
version:       $version ($BUILD)
commit:        $head_sha
xcode:         $xcode_version
ipa:           ${ipa##*/} sha256 $ipa_sha
EOF
cat "$OUT/archive-record.txt"
