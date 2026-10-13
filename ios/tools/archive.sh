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
# - The team must be ONE real team id, because automatic signing registers
#   App IDs on whatever team a device build names and App IDs never move
#   between teams. Every XCBuildConfiguration block carries exactly one
#   plain DEVELOPMENT_TEAM, and EVERY DEVELOPMENT_TEAM assignment in the
#   project (conditional variants and any DevelopmentTeam attribute
#   included) names that one non-empty value; a line naming
#   DEVELOPMENT_TEAM in a shape the parse does not know refuses. The value
#   xcodebuild RESOLVES for the ring's archive must equal it too. A
#   missing, empty, mixed or diverging team refuses even under --print.
#   What this guards is THIS script's archive: an Xcode device build run
#   any other way is not checked here, and until W1 records the PBC team
#   the project's `__PBC_TEAM_ID__` placeholder is what makes such a build
#   fail (ios/README.md, "Signing team"); an archive refuses on the
#   placeholder, --print only reports it.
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

FAIL_TAG="archive"
# shellcheck source=ios/tools/lib.sh
. "$REPO_ROOT/ios/tools/lib.sh"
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

# One team on every configuration. Every assignment whose key starts with
# DEVELOPMENT_TEAM counts — plain, quoted, or with an SDK/arch condition
# (`"DEVELOPMENT_TEAM[sdk=iphoneos*]" = X;`) — because -showBuildSettings
# prints only the value resolved for the ONE configuration and SDK it is
# asked about, never a conditional key (measured 2026-10-12, plain and
# -json): for every other configuration this parse is the only guard.
# Records: `B <line> <plain-count>` per block, `V <line> <value>` per
# assignment, `U <line>` for a line naming DEVELOPMENT_TEAM in a shape this
# parse does not recognise (refused, never skipped). A block the parser
# cannot close (no `name` line before the next block or end of file, or a
# whole block on one line) is `B <line> -1`. A `DevelopmentTeam` target
# attribute anywhere in the file is a `V` record too.
records="$(awk '
    function flush_unclosed() { if (inb) print "B", start, -1; inb = 0 }
    /isa = XCBuildConfiguration;/ {
        flush_unclosed()
        inb = 1; start = NR; n = 0
        if ($0 ~ /name = /) { print "B", start, -1; inb = 0 }
        next
    }
    /DevelopmentTeam = / {
        v = $0; sub(/^.*DevelopmentTeam = /, "", v); sub(/;.*$/, "", v); gsub(/"/, "", v)
        print "V", NR, (v == "" ? "<empty>" : v)
    }
    inb && /DEVELOPMENT_TEAM/ {
        if (match($0, /^[[:space:]]*"?DEVELOPMENT_TEAM(\[[^]"]*\])*"?[[:space:]]*=[[:space:]]*/)) {
            key = substr($0, RSTART, RLENGTH); v = substr($0, RSTART + RLENGTH)
            sub(/;[[:space:]]*$/, "", v); gsub(/"/, "", v)
            if (key !~ /\[/) n++
            print "V", NR, (v == "" ? "<empty>" : v)
        } else print "U", NR
        next
    }
    !inb && /DEVELOPMENT_TEAM/ { print "U", NR }
    inb && /^[[:space:]]*name = .*;[[:space:]]*$/ { print "B", start, n; inb = 0 }
    END { flush_unclosed() }
' "$PBXPROJ")"
printf '%s\n' "$records" | grep -q '^B ' || fail "no XCBuildConfiguration block in $PBXPROJ"
unrecognized="$(printf '%s\n' "$records" | awk '$1 == "U" { printf "line %s; ", $2 }')"
[ -z "$unrecognized" ] \
    || fail "a DEVELOPMENT_TEAM line in a shape this script does not parse (refused, never skipped): $unrecognized"
bad_blocks="$(printf '%s\n' "$records" | awk '$1 == "B" && $3 != 1 { printf "line %s: %s plain DEVELOPMENT_TEAM line(s); ", $2, $3 }')"
[ -z "$bad_blocks" ] \
    || fail "every configuration must carry exactly one plain DEVELOPMENT_TEAM: $bad_blocks"
empty="$(printf '%s\n' "$records" | awk '$1 == "V" && $3 == "<empty>" { printf "line %s; ", $2 }')"
[ -z "$empty" ] || fail "an empty DEVELOPMENT_TEAM: $empty"
teams="$(printf '%s\n' "$records" | awk '$1 == "V" { print $3 }' | sort -u)"
[ "$(printf '%s\n' "$teams" | grep -c .)" -eq 1 ] \
    || fail "the project names more than one team (every DEVELOPMENT_TEAM assignment, conditional ones included): $(printf '%s' "$teams" | tr '\n' ' ')"
TEAM="$teams"
team_problem=""
printf '%s' "$TEAM" | grep -qE '^[A-Z0-9]{10}$' \
    || team_problem="DEVELOPMENT_TEAM is '$TEAM', not a team id (W1 records the PBC team; ios/README.md \"Signing team\")"
if [ -n "$team_problem" ]; then
    $PRINT_ONLY || fail "$team_problem"
fi

# stderr goes to a file, not the settings: a diagnostic line must not parse
# as a setting, and must reach the failure message.
settings_err="$(mktemp "${TMPDIR:-/tmp}/proxenos-archive-settings.XXXXXX")"
trap 'rm -f "$settings_err"' EXIT
settings="$(xcodebuild -showBuildSettings -project "$PROJECT" -scheme "$SCHEME" \
    -configuration "$CONFIG" -destination generic/platform=iOS \
    CURRENT_PROJECT_VERSION="$BUILD" 2>"$settings_err")" \
    || fail "xcodebuild -showBuildSettings failed for scheme '$SCHEME' ($CONFIG): $(tail -n 5 "$settings_err")"
# Only the app target's block: -showBuildSettings prints one block per
# target the scheme builds, each headed "Build settings for action <a> and
# target <name>:", and nothing guarantees the app's comes first.
app_settings="$(printf '%s\n' "$settings" | awk '
    /^Build settings for action .* and target / { inapp = ($0 ~ / and target ProxenosRoot:$/); next }
    inapp')"
[ -n "$app_settings" ] \
    || fail "xcodebuild -showBuildSettings printed no block for target ProxenosRoot (scheme '$SCHEME', $CONFIG)"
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
# Computed first and checked: a command substitution inside the heredoc
# would escape set -e and write an empty field into the record.
xcode_version="$(xcodebuild -version | tr '\n' ' ')" || fail "xcodebuild -version failed"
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
