#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Run Proxenos Root's unit tests (ProxenosRootTests) on an iOS simulator with
# every environment-gated test armed, and refuse a green-by-skip. CI's `ios`
# lane runs this; it is also the by-hand recipe.
#
# Why each step is shaped the way it is:
#
# - The vector-conformance tests are `@Test(.enabled(if: vectorsDir != nil))`.
#   Without PROXENOS_VECTORS_DIR they SKIP and xcodebuild still prints
#   "TEST SUCCEEDED", so the exit code proves nothing about Swift<->Rust parity.
# - Environment reaches an app-hosted test process only through the
#   .xctestrun: a plain `env VAR=… xcodebuild test` does not, and neither does
#   the TEST_RUNNER_ prefix (that is for UI-test runners). So the bundle is
#   built, the variables are written into the .xctestrun, then it runs.
#   The test target is found BY NAME: its index among the scheme's test
#   targets is not guaranteed, and PlistBuddy did not persist the edit in the
#   gortyn/6.3 hand runs where plistlib did.
# - The two tests gated on OUTPUT directories (produceSwiftFixture,
#   GrantCardSnapshots) are armed too, into this run's work directory, never
#   the repo: then the verdict can demand ZERO skips, with no allowlist to
#   drift, and a new environment-gated test fails here until it is armed
#   HERE. (The fixture writer also never races the test that reads the
#   committed fixture: they no longer share a directory.)
# - A fresh simulator device per run, deleted afterwards: the subscription
#   tests touch the keychain, and nothing should carry from one run, or one
#   caller, to the next. Parallel testing is off, so the tests run on THAT
#   device rather than on clones xcodebuild would leave behind if killed.
# - The verdict comes from the result bundle's counts, never the exit code:
#   zero failed, zero skipped, and every @Test function in the sources passed
#   (the bundle counts a parameterized test once, as the source does).
#
# Usage: ios/tools/simulator-tests.sh [WORK_DIR | --check-prereqs]
#   WORK_DIR defaults to a fresh temp directory and holds the derived data,
#   the result bundle, the snapshot PNGs and the fixture produceSwiftFixture
#   wrote (WORK_DIR/fixture — to regenerate the committed swift-* fixtures,
#   copy them from there; crates/proxenos-mesh-cert/tests/vectors/README.md).
#   A WORK_DIR given must NOT exist yet: this script claims it with a plain
#   `mkdir`, so no two runs can share one (an existing dir, even an empty
#   one, is refused), and no previous run's result bundle, verdict or fixture
#   can pass for this run's.
#   CI passes one under $RUNNER_TEMP so a failure can upload it.
#   --check-prereqs resolves only what a run needs from the box (the
#   deployment target, an iphonesimulator SDK at or above it, exactly one
#   available runtime at it, the device type), prints it, and exits.
#   scripts/runner-bootstrap-assert-macos.sh --ios calls it, so the box
#   assertion and this script cannot judge the box differently.
#
#        ios/tools/simulator-tests.sh --select TEST_ID WORK_DIR
#   runs ONE `-only-testing:` identifier through the same build, arming and
#   device instead of the whole target, and does NOT judge it: it writes the
#   result bundle's counts to WORK_DIR/counts (`<xcodebuild exit> <result>
#   <total> <passed> <failed> <skipped> <expected failures>`) and the
#   device's udid to WORK_DIR/device.udid, and exits 0 once the counts are
#   written. Its caller judges: scripts/discriminate-ios.sh, panoptest's
#   `discriminate-ios` suite, where a FAILING test is the point. A flag, not
#   an environment variable, so no inherited setting can turn the whole-run
#   verdict above into this verdict-less exit 0; without it nothing this
#   script runs or prints changes.
# Env:
#   DEVELOPER_DIR             defaulted to /Applications/Xcode.app when
#                             xcode-select points at the Command Line Tools
#   PROXENOS_IOS_DEVICE       simulator device type (default "iPhone 17")
#   PANOPTEST_COUNTS_FILE     set by panoptest: a whole run writes
#                             {"run": N, "failed": M} there when the bundle
#                             is complete (the check before the verdict);
#                             --select never writes it

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PROJECT="$REPO_ROOT/ios/ProxenosRoot/ProxenosRoot.xcodeproj"
VECTORS="$REPO_ROOT/crates/proxenos-mesh-cert/tests/vectors"
DEVICE="${PROXENOS_IOS_DEVICE:-iPhone 17}"
TEST_TARGET="ProxenosRootTests"
# The CI job sweeps leftover devices by this prefix followed by a run id (a
# killed run's trap never fires); a by-hand run's `local` device is not swept.
DEVICE_PREFIX="proxenos-tests-"

FAIL_TAG="simulator-tests"
# shellcheck source=ios/tools/lib.sh
. "$REPO_ROOT/ios/tools/lib.sh"

CHECK_ONLY=false
WORK=""
SELECT=""
case "${1:-}" in
    --check-prereqs) CHECK_ONLY=true ;;
    --select)
        if [ "$#" -ne 3 ] || [ -z "$2" ] || [ -z "$3" ]; then
            echo "usage: $0 --select TEST_ID WORK_DIR" >&2; exit 2
        fi
        SELECT="$2" WORK="$3" ;;
    -*) echo "usage: $0 [WORK_DIR | --check-prereqs]" >&2; exit 2 ;;
    *) WORK="${1:-}" ;;
esac

# build-ios.sh builds into and links from the literal target/ under
# ios/mesh-cert-ffi, whatever CARGO_TARGET_DIR says. A value that names
# another dir would be ignored without a word, so it is refused here, before
# any probe or build: the caller learns that it has no effect. And if
# build-ios.sh ever followed it again without this guard, the verdict below
# would judge the Swift against an old FFI. A relative value is resolved from
# ios/mesh-cert-ffi, as cargo would resolve it there, never from
# this script's working directory. The comparison takes the parent's physical
# path (`cd -P`: a `..` after a symlink is resolved through the link, as the
# OS and cargo resolve it, never folded away as text) plus the last component
# as text. So these spellings of that directory pass, even before it exists:
# the absolute path, one with trailing slashes, one through symlinked parent
# directories, and a relative one. A last component of `.` or `..`, or one
# that is itself a symlink to the target, is refused: fail-closed, never a
# stale link. Not for --check-prereqs, which builds nothing (the runner's box
# assertion calls it).
if ! "$CHECK_ONLY" && [ -n "${CARGO_TARGET_DIR+set}" ]; then
    ffi_target="$(cd "$REPO_ROOT" && pwd -P)/ios/mesh-cert-ffi/target"
    [ -n "$CARGO_TARGET_DIR" ] || fail "CARGO_TARGET_DIR is set but empty: unset it or set it to $ffi_target"
    ctd="$CARGO_TARGET_DIR"
    while [ "${ctd%/}" != "$ctd" ]; do ctd="${ctd%/}"; done
    case "$ctd" in /*) ;; *) ctd="$REPO_ROOT/ios/mesh-cert-ffi/$ctd" ;; esac
    parent="$(CDPATH='' cd -P -- "$(dirname -- "$ctd")" 2>/dev/null && pwd -P)" || parent=""
    [ -n "$ctd" ] && [ -n "$parent" ] && [ "$parent/$(basename -- "$ctd")" = "$ffi_target" ] \
        || fail "CARGO_TARGET_DIR is '$CARGO_TARGET_DIR': unset it or set it to $ffi_target (build-ios.sh links from that literal path)"
fi

default_developer_dir

# The runtime is the project's deployment target: the floor the app claims to
# support, and one value read from the project rather than a second pin here.
targets="$(sed -n 's/^[[:space:]]*IPHONEOS_DEPLOYMENT_TARGET = \([0-9.]*\);$/\1/p' "$PROJECT/project.pbxproj" | sort -u)" \
    || fail "could not read $PROJECT/project.pbxproj"
[ "$(printf '%s\n' "$targets" | grep -c .)" -eq 1 ] \
    || fail "expected one IPHONEOS_DEPLOYMENT_TARGET in the project, found: $(printf '%s' "$targets" | tr '\n' ' ')"
OS="$targets"

ver_ge() { awk -v a="$1" -v b="$2" 'BEGIN { na = split(a, x, "."); nb = split(b, y, ".");
    for (i = 1; i <= (na > nb ? na : nb); i++) { if (x[i] + 0 > y[i] + 0) exit 0; if (x[i] + 0 < y[i] + 0) exit 1 } exit 0 }'; }
sdk="$(xcrun --sdk iphonesimulator --show-sdk-version)" \
    || fail "no iphonesimulator SDK (xcrun --sdk iphonesimulator --show-sdk-version)"
ver_ge "$sdk" "$OS" || fail "iphonesimulator SDK $sdk is below the deployment target $OS"
runtime="$(xcrun simctl list runtimes -j | jq -r --arg v "$OS" \
    '[.runtimes[] | select(.platform == "iOS" and .version == $v and .isAvailable)] | if length == 1 then .[0].identifier else empty end')" \
    || fail "xcrun simctl list runtimes failed (\"Authorization is required\" means Xcode's first launch is owed: sudo xcodebuild -runFirstLaunch)"
[ -n "$runtime" ] || fail "no single available iOS $OS simulator runtime (xcrun simctl list runtimes) — install it through Xcode's Components settings"
devtype="$(xcrun simctl list devicetypes -j | jq -r --arg n "$DEVICE" \
    '[.devicetypes[] | select(.name == $n)] | if length == 1 then .[0].identifier else empty end')" \
    || fail "xcrun simctl list devicetypes failed"
[ -n "$devtype" ] || fail "no single simulator device type named '$DEVICE'"
echo "simulator: $DEVICE on iOS $OS ($runtime), iphonesimulator SDK $sdk"
if "$CHECK_ONLY"; then exit 0; fi

if [ -z "$WORK" ]; then
    WORK="$(mktemp -d "${TMPDIR:-/tmp}/proxenos-ios.XXXXXX")" || fail "could not create a temp work dir"
else
    # The claim is the mkdir itself, which succeeds for exactly one run: a
    # check made before it, or an emptiness test after a `mkdir -p`, would
    # let two runs handed one fresh path both pass (owed t13/91). The
    # parent's own failure shows up as the claim's error.
    mkdir -p -- "$(dirname -- "$WORK")" 2>/dev/null || true
    if ! claim_err="$(mkdir -- "$WORK" 2>&1)"; then
        if [ -e "$WORK" ] || [ -L "$WORK" ]; then
            fail "the work dir $WORK already exists: pass a path that does not exist yet (another run may be using it, or a previous run's result bundle, verdict or fixture would pass for this run's)"
        fi
        fail "the work dir $WORK cannot be made: $claim_err"
    fi
fi
# Absolute: the output directories below are armed into the test process,
# whose working directory is not this one, so a relative WORK_DIR armed paths
# under `/` there (read-only: the snapshot and fixture tests failed).
WORK="$(CDPATH='' cd -- "$WORK" && pwd)" || fail "could not resolve the work dir to an absolute path"
echo "work dir: $WORK"

# Every @Test function the target compiles (the synchronized group builds
# every file under the folder), counted from source so the expectation cannot
# drift from the code. `|| true`: grep -c exits 1 on zero matches, and a zero
# is the diagnostic below, not a silent exit.
expected="$(find "$REPO_ROOT/ios/ProxenosRoot/$TEST_TARGET" -type f -name '*.swift' -exec cat {} + \
    | grep -cE '^[[:space:]]*@Test\b' || true)"
[ "${expected:-0}" -gt 0 ] || fail "found no @Test functions under ios/ProxenosRoot/$TEST_TARGET"

# A simulator build never leaves the machine, so it may build without the
# licence texts (rr-licence-texts-36); with cargo-about present they generate.
PROXENOS_ALLOW_NO_LICENCES=1 "$REPO_ROOT/ios/mesh-cert-ffi/build-ios.sh" || fail "ios/mesh-cert-ffi/build-ios.sh failed"

udid="$(xcrun simctl create "$DEVICE_PREFIX${GITHUB_RUN_ID:-local}-$(date +%Y%m%dT%H%M%S)-$$" "$devtype" "$runtime")" \
    || fail "could not create a simulator ($DEVICE, $runtime)"
cleanup() {
    xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true
    xcrun simctl delete "$udid" || echo "WARN: could not delete simulator $udid" >&2
}
trap cleanup EXIT
echo "device: $udid"
# After the trap, so a failed write still deletes the device. The caller
# deletes it from here if this script's own delete failed.
if [ -n "$SELECT" ]; then
    echo "$udid" >"$WORK/device.udid" || fail "could not write $WORK/device.udid"
fi

xcodebuild build-for-testing -quiet \
    -project "$PROJECT" -scheme ProxenosRoot \
    -destination "id=$udid" -derivedDataPath "$WORK/dd" \
    || fail "xcodebuild build-for-testing failed"

shopt -s nullglob
runs=("$WORK"/dd/Build/Products/*.xctestrun)
shopt -u nullglob
[ "${#runs[@]}" -eq 1 ] || fail "expected one .xctestrun under $WORK/dd/Build/Products, found ${#runs[@]}"
xctestrun="${runs[0]}"

python3 -I - "$xctestrun" "$TEST_TARGET" \
    "PROXENOS_VECTORS_DIR=$VECTORS" \
    "PROXENOS_SNAPSHOT_DIR=$WORK/snapshots" \
    "PROXENOS_FIXTURE_OUT_DIR=$WORK/fixture" <<'PY' || fail "could not arm $TEST_TARGET in $xctestrun"
import plistlib, sys
path, target, *pairs = sys.argv[1:]
env = dict(p.split("=", 1) for p in pairs)
with open(path, "rb") as f:
    plist = plistlib.load(f)
hits = [t for c in plist.get("TestConfigurations", [])
          for t in c.get("TestTargets", [])
          if t.get("ProductModuleName") == target]
if not hits:
    sys.exit(f"no TestTargets entry with ProductModuleName {target!r} in {path}")
for t in hits:
    t.setdefault("EnvironmentVariables", {}).update(env)
with open(path, "wb") as f:
    plistlib.dump(plist, f)
print(f"armed {len(hits)} {target} entr{'y' if len(hits) == 1 else 'ies'}: {', '.join(sorted(env))}")
PY

xcrun simctl bootstatus "$udid" -b >/dev/null || fail "simulator $udid did not boot"
result="$WORK/result.xcresult"
rc=0
xcodebuild test-without-building -parallel-testing-enabled NO \
    -xctestrun "$xctestrun" -destination "id=$udid" \
    -only-testing:"${SELECT:-$TEST_TARGET}" -resultBundlePath "$result" || rc=$?

[ -d "$result" ] || fail "no result bundle at $result (xcodebuild exit $rc)"
summary="$(xcrun xcresulttool get test-results summary --path "$result")" \
    || fail "xcresulttool could not read the summary of $result"
# A missing key is an error, never a zero. The fields are space-joined and
# read back by position, so the result must be exactly one token: a run of
# whitespace (a space in "Expected Failure", a tab, a newline) rides as one
# underscore, and an empty result as `-`, instead of shifting every count. A
# result that is not a string (an object, an array) is an unreadable summary,
# like a missing one, never stringified into tokens.
counts="$(printf '%s\n' "$summary" | jq -r '[(.result | if . == null then null elif type != "string" then error("summary result is not a string: \(tojson)") elif . == "" then "-" else gsub("\\s+"; "_") end), .totalTestCount, .passedTests, .failedTests, .skippedTests, .expectedFailures]
    | if any(. == null) then error("summary lacks a count: \(.)") else map(tostring) | join(" ") end')" \
    || fail "unreadable result summary in $result"
read -r outcome total passed failed skipped xfail <<<"$counts"
echo "result: $outcome — $total tests: $passed passed, $failed failed, $skipped skipped, $xfail expected failures (source declares $expected)"

if [ -n "$SELECT" ]; then
    echo "$rc $outcome $total $passed $failed $skipped $xfail" >"$WORK/counts" \
        || fail "could not write $WORK/counts"
    echo "simulator-tests: --select $SELECT: counts in $WORK/counts, not judged here"
    exit 0
fi

problems=()
[ "$rc" -eq 0 ] || problems+=("xcodebuild exited $rc")
[ "$outcome" = "Passed" ] || problems+=("result is $outcome")
[ "$failed" -eq 0 ] || problems+=("$failed failed")
[ "$xfail" -eq 0 ] || problems+=("$xfail expected failures")
if [ "$skipped" -ne 0 ]; then
    names="$(xcrun xcresulttool get test-results tests --path "$result" \
        | jq -r '.. | objects | select(.nodeType? == "Test Case" and .result? == "Skipped") | .nodeIdentifier // .name' | tr '\n' ' ')" \
        || names="(xcresulttool could not list them)"
    problems+=("$skipped skipped — every environment-gated test must be armed here: $names")
fi
[ "$total" -eq "$expected" ] && [ "$passed" -eq "$expected" ] \
    || problems+=("$passed of $total passed, but the sources declare $expected @Test functions")

# panoptest's ios-simulator suite (parser `declared`) gets counts only from a
# bundle that measured every @Test the sources declare, with nothing skipped
# or expected-failing and xcodebuild agreeing with the failed count. Then the
# exit below agrees with them: 0 with no failure, 1 with one. Any other
# problem writes none, which panoptest reads as instrument_error.
if [ -n "${PANOPTEST_COUNTS_FILE:-}" ] && [ "$skipped" -eq 0 ] && [ "$xfail" -eq 0 ] \
    && [ "$total" -eq "$expected" ] && [ "$total" -eq $((passed + failed)) ] \
    && { { [ "$failed" -eq 0 ] && [ "$rc" -eq 0 ] && [ "$outcome" = "Passed" ]; } \
        || { [ "$failed" -gt 0 ] && [ "$rc" -ne 0 ] && [ "$outcome" = "Failed" ]; }; }; then
    printf '{"run": %d, "failed": %d}\n' "$total" "$failed" >"$PANOPTEST_COUNTS_FILE" \
        || fail "could not write the counts to $PANOPTEST_COUNTS_FILE"
fi

if [ "${#problems[@]}" -ne 0 ]; then
    fail "$(printf '%s; ' "${problems[@]}")result bundle: $result"
fi
# The verdict is the last FILE this script writes. After it come only the
# success line on stdout and the EXIT trap (the simulator's deletion, whose
# warning goes to stderr), so a caller that closes stdout or stderr early can
# still see exit 1 with both files on disk. If the verdict write fails, the
# counts are removed, best effort (a failed removal is not reported), and the
# run fails.
echo "passed $passed" >"$WORK/verdict" \
    || { [ -z "${PANOPTEST_COUNTS_FILE:-}" ] || rm -f "$PANOPTEST_COUNTS_FILE"; fail "could not write $WORK/verdict"; }
echo "simulator-tests: all $passed passed, 0 failed, 0 skipped"
