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
# - The team must be ONE real team id on every configuration. The project
#   carries the `__PBC_TEAM_ID__` placeholder until W1 records the PBC team
#   (ios/README.md, "Signing team"); an archive refuses on it, and on mixed
#   teams, because automatic signing registers App IDs on whatever team a
#   device build names and App IDs never move between teams.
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
#               nothing; works before W1 (the placeholder team is reported,
#               not refused) and on a dirty tree
# Env:
#   DEVELOPER_DIR   defaulted to /Applications/Xcode.app when xcode-select
#                   points at the Command Line Tools

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PROJECT="$REPO_ROOT/ios/ProxenosRoot/ProxenosRoot.xcodeproj"
PBXPROJ="$PROJECT/project.pbxproj"
RING_FLAG="PROXENOS_RING_BETA"

fail() { echo "FAIL: $1" >&2; exit 1; }
usage() { echo "usage: $0 <production|beta> [--build-number N] [--out DIR] [--print]" >&2; exit 2; }

ring="${1:-}"
[ $# -gt 0 ] && shift
case "$ring" in
    production) SCHEME="ProxenosRoot"; CONFIG="Release"; BUNDLE_ID="systems.proxenos.ProxenosRoot" ;;
    beta) SCHEME="ProxenosRoot Beta"; CONFIG="Beta"; BUNDLE_ID="systems.proxenos.ProxenosRoot.beta" ;;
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

if [ -z "${DEVELOPER_DIR:-}" ]; then
    case "$(xcode-select -p 2>/dev/null || true)" in
        *CommandLineTools*)
            [ -d /Applications/Xcode.app ] || fail "xcode-select points at the Command Line Tools and /Applications/Xcode.app is absent"
            export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer ;;
    esac
fi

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

# One team on every configuration, and a real one.
teams="$(sed -n 's/^[[:space:]]*DEVELOPMENT_TEAM = \([^;]*\);$/\1/p' "$PBXPROJ" | tr -d '"' | sort -u)"
team_count="$(printf '%s\n' "$teams" | grep -c . || true)"
team_problem=""
if [ "$team_count" -ne 1 ]; then
    team_problem="expected one DEVELOPMENT_TEAM across the project, found: $(printf '%s' "$teams" | tr '\n' ' ')"
elif ! printf '%s' "$teams" | grep -qE '^[A-Z0-9]{10}$'; then
    team_problem="DEVELOPMENT_TEAM is '$teams', not a team id (W1 records the PBC team; ios/README.md \"Signing team\")"
fi
if [ -n "$team_problem" ]; then
    $PRINT_ONLY || fail "$team_problem"
fi
TEAM="$teams"

# stderr goes to a file, not the settings: a diagnostic line must not parse
# as a setting, and must reach the failure message.
settings_err="$(mktemp "${TMPDIR:-/tmp}/proxenos-archive-settings.XXXXXX")"
trap 'rm -f "$settings_err"' EXIT
settings="$(xcodebuild -showBuildSettings -project "$PROJECT" -scheme "$SCHEME" \
    -configuration "$CONFIG" -destination generic/platform=iOS \
    CURRENT_PROJECT_VERSION="$BUILD" 2>"$settings_err")" \
    || fail "xcodebuild -showBuildSettings failed for scheme '$SCHEME' ($CONFIG): $(tail -n 5 "$settings_err")"
# The first target block is the app: a scheme's archive builds only it.
setting() { printf '%s\n' "$settings" | sed -n "s/^[[:space:]]*$1 = //p" | head -1; }
got_bid="$(setting PRODUCT_BUNDLE_IDENTIFIER)"
got_conditions="$(setting SWIFT_ACTIVE_COMPILATION_CONDITIONS)"
got_build="$(setting CURRENT_PROJECT_VERSION)"
version="$(setting MARKETING_VERSION)"
icon="$(setting ASSETCATALOG_COMPILER_APPICON_NAME)"

[ "$got_bid" = "$BUNDLE_ID" ] \
    || fail "scheme '$SCHEME' ($CONFIG) resolves bundle id '$got_bid', expected $BUNDLE_ID"
case " $got_conditions " in
    *" $RING_FLAG "*) [ "$ring" = beta ] || fail "the production archive compiles with $RING_FLAG ($got_conditions)" ;;
    *) [ "$ring" = production ] || fail "the beta archive compiles without $RING_FLAG ($got_conditions)" ;;
esac
[ "$got_build" = "$BUILD" ] || fail "CURRENT_PROJECT_VERSION resolves to '$got_build', expected $BUILD"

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
archive_cmd=(xcodebuild archive -project "$PROJECT" -scheme "$SCHEME" -configuration "$CONFIG"
    -destination generic/platform=iOS -archivePath "$archive"
    CURRENT_PROJECT_VERSION="$BUILD" -allowProvisioningUpdates)
export_cmd=(xcodebuild -exportArchive -archivePath "$archive"
    -exportPath "$OUT/export" -exportOptionsPlist "$OUT/ExportOptions.plist"
    -allowProvisioningUpdates)

if $PRINT_ONLY; then
    echo
    echo "would run (after ios/mesh-cert-ffi/build-ios.sh):"
    printf '  '; printf '%q ' "${archive_cmd[@]}"; echo
    printf '  '; printf '%q ' "${export_cmd[@]}"; echo
    exit 0
fi

"$REPO_ROOT/ios/mesh-cert-ffi/build-ios.sh" || fail "ios/mesh-cert-ffi/build-ios.sh failed"

/usr/libexec/PlistBuddy -c "Add :method string app-store-connect" \
    -c "Add :destination string export" \
    -c "Add :signingStyle string automatic" \
    -c "Add :teamID string $TEAM" \
    -c "Add :manageAppVersionAndBuildNumber bool false" \
    "$OUT/ExportOptions.plist" >/dev/null || fail "could not write $OUT/ExportOptions.plist"

"${archive_cmd[@]}" || fail "xcodebuild archive failed"
"${export_cmd[@]}" || fail "xcodebuild -exportArchive failed"

ipa="$(find "$OUT/export" -maxdepth 1 -name '*.ipa' | head -1)"
[ -n "$ipa" ] || fail "the export wrote no .ipa under $OUT/export"
cat > "$OUT/archive-record.txt" <<EOF
ring:          $ring
scheme:        $SCHEME
configuration: $CONFIG
bundle id:     $got_bid
version:       $version ($BUILD)
commit:        $head_sha
xcode:         $(xcodebuild -version | tr '\n' ' ')
ipa:           $(basename "$ipa") sha256 $(shasum -a 256 "$ipa" | cut -d' ' -f1)
EOF
cat "$OUT/archive-record.txt"
