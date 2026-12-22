#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over scripts/discriminate-ios.sh's OWN logic and the
# `--select` mode of ios/tools/simulator-tests.sh it runs: for each simulator
# outcome, the exit code, the last line and the counts file the wrapper
# writes into PANOPTEST_COUNTS_FILE, which panoptest's `declared` parser
# judges (`expect = "fail"`). An instrument fault (a refused test id, work
# dir or CARGO_TARGET_DIR, a failed FFI or app build, no result bundle, a
# summary that does not parse, a skip, an expected failure, counts that do
# not add up, an xcodebuild exit status that disagrees with them) exits 3
# with no counts file (`instrument_error (unparseable_output)`); zero
# selected writes `{"run": 0, "failed": 0}` and exits 3 (`zero_selected`);
# a caught splice exits 1 (MET) and a control exits 0 (VIOLATED), each with
# its summary line and the counts it states. Every
# row that created a simulator device asserts it was deleted by the end,
# including the row where simulator-tests.sh's own delete fails and the
# wrapper deletes it before its verdict.
#
# The WHOLE-RUN rows run simulator-tests.sh without `--select`, as CI does,
# under the same fakes: a clean run exits 0, and a skip, a failure, or fewer
# passes than the sources' @Test count exit 1. They pin that `--select`
# left CI's verdict as it was, the `-only-testing:` argument included. They
# also pin the counts file the `ios-simulator` suite's declared parser
# reads: `{"run": N, "failed": M}` from a complete bundle only (a clean run
# or a failure xcodebuild agrees with), none from any other problem.
#
# Each row runs the script under python3's subprocess, which reports a
# signal death as a negative returncode ("killed by signal N"), so no row
# can mistake a death for an exit code; every row asserts "exited N".
#
# Nothing real is touched: the rows run in a scratch copy of the tree (the
# two real scripts, a stub build-ios.sh, a one-line project.pbxproj and one
# test source with two @Test lines), never the checkout, whose build-ios.sh
# would remove the real XCFramework. Fake `xcrun` and `xcodebuild` on PATH
# play the simulator, the build and the result bundle, and record each call;
# a fake `xcode-select` names a full Xcode, so neither script points
# DEVELOPER_DIR anywhere (macOS's /usr/bin/python3 is an xcrun shim that a
# made-up DEVELOPER_DIR breaks); a caller's own DEVELOPER_DIR is left alone,
# since neither script then asks. Needs bash, jq
# and python3 only, so it runs on Linux too. One line per row, PASS/FAIL;
# exit 1 if any row failed. Registered as panoptest's
# `discriminate-ios-table` suite.
set -uo pipefail
cd "$(dirname "$0")/.."

# Without python3 or jq every row would FAIL and the suite would read
# VIOLATED, a verdict on scripts it never ran. This table's own suite is
# generic, so it SIGKILLs, which panoptest records as `instrument_error
# (tool_error)`. Checked before the tempdir, since a SIGKILL skips the EXIT
# trap.
for tool in python3 jq; do
  if ! command -v "$tool" >/dev/null; then
    echo "INSTRUMENT: $tool not on PATH (the rows and the scripts under test need it)"
    kill -KILL $$
    exit 3 # reached only if the self-kill failed: an exit code, never MET
  fi
done

T="$(mktemp -d)"
# u+rwx first: a row makes a mode-000 dir, and an interrupt mid-row must not
# leave the scratch tree undeletable.
trap 'chmod -R u+rwx "$T" 2>/dev/null; rm -rf "$T"' EXIT
R="$T/repo"
mkdir -p "$R/scripts" "$R/ios/tools" "$R/ios/mesh-cert-ffi" \
  "$R/ios/ProxenosRoot/ProxenosRoot.xcodeproj" "$R/ios/ProxenosRoot/ProxenosRootTests" "$T/bin" "$T/state"
cp scripts/discriminate-ios.sh "$R/scripts/"
cp ios/tools/simulator-tests.sh ios/tools/lib.sh "$R/ios/tools/"
R="$(cd "$R" && pwd -P)"
printf '\t\t\t\tIPHONEOS_DEPLOYMENT_TARGET = 26.5;\n' >"$R/ios/ProxenosRoot/ProxenosRoot.xcodeproj/project.pbxproj"
printf 'struct S {\n    @Test func a() {}\n    @Test func b() {}\n}\n' >"$R/ios/ProxenosRoot/ProxenosRootTests/S.swift"
cat >"$R/ios/mesh-cert-ffi/build-ios.sh" <<'EOF'
#!/bin/sh
echo "build-ios.sh" >>"$FAKE_LOG"
echo "fake build-ios.sh"
exit "${FAKE_FFI_RC:-0}"
EOF

cat >"$T/bin/xcrun" <<'EOF'
#!/usr/bin/env bash
# The simulator, the SDK query and the result bundle reader. One live device
# at most: create makes it, a successful delete removes it.
live() { cat "$FAKE_STATE/live" 2>/dev/null; }
# Every call is logged (the refusal rows assert none was made); `list
# devices`, `create` and `delete` log their own lines below.
case "$1 ${2:-} ${3:-}" in
  "simctl list devices" | "simctl create "* | "simctl delete "*) ;;
  *) echo "xcrun $*" >>"$FAKE_LOG" ;;
esac
case "$1" in
  --sdk) echo 27.2 ;;
  simctl)
    case "$2" in
      list)
        case "$3" in
          runtimes) echo '{"runtimes":[{"platform":"iOS","version":"26.5","isAvailable":true,"identifier":"fake-runtime"}]}' ;;
          devicetypes) echo '{"devicetypes":[{"name":"iPhone 17","identifier":"fake-devtype"}]}' ;;
          devices)
            echo "list devices" >>"$FAKE_LOG"
            [ "${FAKE_LIST_FAILS:-}" = 1 ] && exit 1
            jq -n --arg u "$(live)" '{devices: {r: (if $u == "" then [] else [{udid: $u, name: "fake"}] end)}}' ;;
          *) exit 1 ;;
        esac ;;
      create) echo "create" >>"$FAKE_LOG"; echo FAKE-UDID >"$FAKE_STATE/live"; echo FAKE-UDID ;;
      bootstatus | shutdown) ;;
      delete)
        echo "delete $3" >>"$FAKE_LOG"
        n=$(($(cat "$FAKE_STATE/deletes" 2>/dev/null || echo 0) + 1))
        echo "$n" >"$FAKE_STATE/deletes"
        if [ "${FAKE_DELETE_FAILS_FIRST:-}" = 1 ] && [ "$n" -eq 1 ]; then exit 1; fi
        rm -f "$FAKE_STATE/live" ;;
      *) exit 1 ;;
    esac ;;
  xcresulttool)
    case "$4" in
      summary) printf '%s\n' "$FAKE_SUMMARY" ;;
      tests) echo '{"testNodes": []}' ;;
      *) exit 1 ;;
    esac ;;
  *) exit 1 ;;
esac
EOF

cat >"$T/bin/xcodebuild" <<'EOF'
#!/usr/bin/env bash
# build-for-testing writes a minimal real .xctestrun (simulator-tests.sh arms
# it with plistlib); test-without-building records its arguments and writes
# the result bundle directory.
verb="$1"; shift
[ "$verb" = test-without-building ] || [ "$verb" = build-for-testing ] || echo "xcodebuild $verb $*" >>"$FAKE_LOG"
arg_after() { local want="$1"; shift; while [ "$#" -gt 1 ]; do [ "$1" = "$want" ] && { printf '%s\n' "$2"; return; }; shift; done; }
case "$verb" in
  build-for-testing)
    echo "build-for-testing" >>"$FAKE_LOG"
    [ "${FAKE_BUILD_RC:-0}" = 0 ] || exit "$FAKE_BUILD_RC"
    dd="$(arg_after -derivedDataPath "$@")"
    mkdir -p "$dd/Build/Products"
    python3 -I -c 'import plistlib, sys; plistlib.dump({"TestConfigurations": [{"TestTargets": [{"ProductModuleName": "ProxenosRootTests"}]}]}, open(sys.argv[1], "wb"))' \
      "$dd/Build/Products/Fake.xctestrun" ;;
  test-without-building)
    echo "test $*" >>"$FAKE_LOG"
    # The output directories simulator-tests.sh armed: the test process runs
    # elsewhere, so each must be absolute.
    python3 -I -c 'import plistlib, sys
p = plistlib.load(open(sys.argv[1], "rb"))
env = p["TestConfigurations"][0]["TestTargets"][0]["EnvironmentVariables"]
print("armed", env["PROXENOS_SNAPSHOT_DIR"], env["PROXENOS_FIXTURE_OUT_DIR"])' \
      "$(arg_after -xctestrun "$@")" >>"$FAKE_LOG"
    [ "${FAKE_NO_BUNDLE:-}" = 1 ] || mkdir -p "$(arg_after -resultBundlePath "$@")"
    # A directory where the verdict file goes, made mid-run (the work dir
    # must not exist at the start): the script's verdict write then fails.
    [ "${FAKE_BLOCK_VERDICT:-}" != 1 ] || mkdir "$(dirname "$(arg_after -resultBundlePath "$@")")/verdict"
    exit "${FAKE_TEST_RC:-0}" ;;
  *) exit 1 ;;
esac
EOF
printf '#!/bin/sh\necho "xcode-select $*" >>"$FAKE_LOG"\necho /Applications/Xcode.app/Contents/Developer\n' >"$T/bin/xcode-select"
chmod +x "$T/bin/xcrun" "$T/bin/xcodebuild" "$T/bin/xcode-select" "$R/ios/mesh-cert-ffi/build-ios.sh"
export PATH="$T/bin:$PATH" FAKE_LOG="$T/log" FAKE_STATE="$T/state"
COUNTS="$T/counts.json"
# No row inherits one from a caller (panoptest sets it): a row that wants
# counts names the file itself.
unset PANOPTEST_COUNTS_FILE
unset CARGO_TARGET_DIR GITHUB_ACTIONS

summary() { # result total passed failed skipped xfail
  printf '{"result":"%s","totalTestCount":%s,"passedTests":%s,"failedTests":%s,"skippedTests":%s,"expectedFailures":%s}' "$@"
}
TEST_ID='ProxenosRootTests/SubscribeBindTests/widthGuardsRefuseBeforeSigning()'

# The command's output (stdout and stderr), then one line: how it ended.
ending() {
  python3 -I -c '
import subprocess, sys
r = subprocess.run(sys.argv[1:], stderr=subprocess.STDOUT)
print(f"killed by signal {-r.returncode}" if r.returncode < 0 else f"exited {r.returncode}")
' "$@"
}

fails=0 rows=0 n=0
reset_fakes() {
  : >"$FAKE_LOG"
  rm -f "$FAKE_STATE"/*
  n=$((n + 1))
  W="$T/work-$n"
}

# The device: "none" (never created) or "deleted" (created, and gone at the end).
device_state() {
  if ! grep -qx create "$FAKE_LOG"; then echo none
  elif [ -s "$FAKE_STATE/live" ]; then echo leaked
  else echo deleted; fi
}

# row <name> <want ending> <want last line (a shell pattern)> <want device>
#     <want -only-testing arg, empty when xcodebuild test must not run> <wrapper args...>
# The FAKE_* variables a row sets are exported by the caller (`VAR=… row …`).
#
# Each row also checks the counts file the wrapper wrote into
# PANOPTEST_COUNTS_FILE: none on an instrument exit (3), `{"run": 0,
# "failed": 0}` on zero selected, and on a verdict exactly the N and M of its
# `discriminate-ios: selected N, failed M` line.
row() {
  local name="$1" want_status="$2" want_last="$3" want_dev="$4" want_only="$5" out status last dev only
  local want_counts got_counts
  shift 5
  rows=$((rows + 1))
  rm -f "$COUNTS"
  out="$(PANOPTEST_COUNTS_FILE="$COUNTS" ending "$R/scripts/discriminate-ios.sh" "$@")"
  LAST_OUT="$out"
  check "$name" "$out" "$want_status" "$want_last" "$want_dev" "$want_only"
  last="$(printf '%s\n' "$out" | tail -2 | head -1)"
  case "$want_status:$last" in
    "exited 3:INSTRUMENT: "*"selected zero tests"*) want_counts='{"run": 0, "failed": 0}' ;;
    "exited 3:"*) want_counts="" ;;
    *) want_counts="$(printf '%s\n' "$last" | sed -nE 's/^discriminate-ios: selected ([0-9]+), failed ([0-9]+)$/{"run": \1, "failed": \2}/p')"
      [ -n "$want_counts" ] || want_counts="(a verdict row with no summary line)" ;;
  esac
  if [ -e "$COUNTS" ]; then got_counts="$(cat "$COUNTS")"; else got_counts=""; fi
  if [ "$got_counts" != "$want_counts" ]; then
    echo "FAIL $name: counts '$got_counts' (want '$want_counts')"
    fails=$((fails + 1))
  fi
}

check() {
  local name="$1" out="$2" want_status="$3" want_last="$4" want_dev="$5" want_only="$6"
  status="$(printf '%s\n' "$out" | tail -1)"
  last="$(printf '%s\n' "$out" | tail -2 | head -1)"
  dev="$(device_state)"
  only="$(sed -n 's/^test .*-only-testing:\([^ ]*\) .*/\1/p' "$FAKE_LOG")"
  # shellcheck disable=SC2053 # want_last is a pattern on purpose
  if [ "$status" = "$want_status" ] && [[ "$last" == $want_last ]] && [ "$dev" = "$want_dev" ] \
    && [ "$only" = "$want_only" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name: status $status (want $want_status), last line '$last' (want '$want_last'), device $dev (want $want_dev), -only-testing '$only' (want '$want_only')"
    fails=$((fails + 1))
  fi
}

# The wrapper's refusal of a work dir that already exists, for the dir $1.
exists_msg() {
  printf '%s' "INSTRUMENT: the work dir $1 already exists: pass a path that does not exist yet (a dir another run may share holds its device.udid, never this run's to delete)"
}

# A refusal row: the row, then its OWN call log must be empty (each row
# starts from an empty log, so this is checked per row, never in aggregate).
refusal() {
  row "$@"
  if [ -s "$FAKE_LOG" ]; then
    echo "FAIL $1: refused, but only after calling a fake: $(tr '\n' ';' <"$FAKE_LOG")"
    fails=$((fails + 1))
  fi
}

# --- refusals before anything runs ------------------------------------------

reset_fakes
refusal "an empty test id: exit 3 before any build" "exited 3" \
  "INSTRUMENT: test id is empty; an iOS proof names its test" none "" "" "$W"
reset_fakes
refusal "a test id starting with '-': exit 3 before any build" "exited 3" \
  "INSTRUMENT: test id '-quiet' starts with '-'; xcodebuild reads it as an option" none "" -quiet "$W"
reset_fakes
refusal "a test id holding whitespace: exit 3 before any build" "exited 3" \
  "INSTRUMENT: test id 'ProxenosRootTests/A/a() ProxenosRootTests/B/b()' holds whitespace; an iOS proof names ONE test" none "" \
  "ProxenosRootTests/A/a() ProxenosRootTests/B/b()" "$W"
reset_fakes
refusal "the bare target (it selects every test): exit 3 before any build" "exited 3" \
  "INSTRUMENT: test id 'ProxenosRootTests/' is not under ProxenosRootTests/ (the bare target selects every test)" none "" \
  "ProxenosRootTests/" "$W"
reset_fakes
refusal "another target: exit 3 before any build" "exited 3" \
  "INSTRUMENT: test id 'OtherTests/S/a()' is not under ProxenosRootTests/ (the bare target selects every test)" none "" \
  "OtherTests/S/a()" "$W"
reset_fakes
refusal "a third argument: exit 3 before any build" "exited 3" \
  "INSTRUMENT: usage: scripts/discriminate-ios.sh <test-id> \\[WORK_DIR\\] (3 arguments given)" none "" "$TEST_ID" "$W" extra
reset_fakes
# CARGO_TARGET_DIR is simulator-tests.sh's guard (both callers get it): the
# wrapper reports its refusal as an instrument fault, and nothing past the
# wrapper's own xcode-select read may have run (no probe, no build).
prebuild_refusal() { # <row name> <want FAIL line>
  rows=$((rows + 1))
  if ! grep -vqx 'xcode-select -p' "$FAKE_LOG" && printf '%s\n' "$LAST_OUT" | grep -qxF -- "$2"; then
    echo "PASS $1: simulator-tests.sh refused it before any probe or build"
  else
    echo "FAIL $1: want '$2' and no probe or build; calls: $(tr '\n' ';' <"$FAKE_LOG")"; fails=$((fails + 1))
  fi
}
CARGO_TARGET_DIR="$T/elsewhere" row "a CARGO_TARGET_DIR other than the FFI's own: exit 3, no device made" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" none "" "$TEST_ID" "$W"
prebuild_refusal "a foreign CARGO_TARGET_DIR" \
  "FAIL: CARGO_TARGET_DIR is '$T/elsewhere': unset it or set it to $R/ios/mesh-cert-ffi/target (build-ios.sh links from that literal path)"

# --- faults after the run starts --------------------------------------------

reset_fakes
FAKE_FFI_RC=1 row "the FFI build failed: exit 3, no device made" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" none "" "$TEST_ID" "$W"
reset_fakes
FAKE_BUILD_RC=65 row "the app build failed: exit 3, the device deleted" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" deleted "" "$TEST_ID" "$W"
reset_fakes
FAKE_NO_BUNDLE=1 FAKE_TEST_RC=70 row "no result bundle: exit 3, the device deleted" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_SUMMARY='not json' row "a summary that is not JSON: exit 3" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_SUMMARY='{"result":"Passed","totalTestCount":1,"passedTests":1,"failedTests":0,"skippedTests":0}' \
  row "a summary lacking a count: exit 3" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_SUMMARY="$(summary unknown 0 0 0 0 0)" row "zero selected (xcodebuild exits 0, totalTestCount 0): exit 3" "exited 3" \
  "INSTRUMENT: test id '$TEST_ID' selected zero tests (result unknown; a function needs its type name and its '()')" \
  deleted "$TEST_ID" "$TEST_ID" "$W"
rows=$((rows + 1))
if [ "$(grep -c '^list devices$' "$FAKE_LOG")" = 1 ]; then echo "PASS a fault after the run lists the simulators once, not again in its INSTRUMENT path"
else echo "FAIL the simulators were listed $(grep -c '^list devices$' "$FAKE_LOG") times on one fault (want 1)"; fails=$((fails + 1)); fi
reset_fakes
FAKE_SUMMARY="$(summary Skipped 1 0 0 1 0)" row "the selected test skipped: exit 3, never VIOLATED" "exited 3" \
  "INSTRUMENT: 1 selected test(s) skipped: a test that never ran proves nothing" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_SUMMARY="$(summary Passed 1 0 0 0 1)" row "an expected failure: exit 3" "exited 3" \
  "INSTRUMENT: 1 expected failure(s) (withKnownIssue): neither a pass nor a failure" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_SUMMARY="$(summary "Expected Failure" 1 0 0 0 1)" row "a two-word result (Expected Failure): the expected-failure exit 3, not a misread" "exited 3" \
  "INSTRUMENT: 1 expected failure(s) (withKnownIssue): neither a pass nor a failure" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary "" 1 0 1 0 0)" row "an EMPTY result: exit 3 (a summary that cannot say how its run ended), never MET" "exited 3" \
  "INSTRUMENT: the result summary's result is empty: a bundle that cannot say how its run ended proves nothing" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY='{"result":{"status":"Expected Failure"},"totalTestCount":1,"passedTests":0,"failedTests":1,"skippedTests":0,"expectedFailures":0}' \
  row "a result that is not a string (an object): exit 3, an unreadable summary, never split into tokens" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" deleted "$TEST_ID" "$TEST_ID" "$W"
# The step that failed must be the summary read, not any other exit 1.
rows=$((rows + 1))
if printf '%s\n' "$LAST_OUT" | grep -q '^FAIL: unreadable result summary in '; then
  echo "PASS a non-string result fails at the summary read (its FAIL line), not elsewhere"
else
  echo "FAIL a non-string result: no 'FAIL: unreadable result summary in …' line"; fails=$((fails + 1))
fi
reset_fakes
FAKE_SUMMARY="$(summary Passed 2 1 0 0 0)" row "counts that do not add up: exit 3" "exited 3" \
  "INSTRUMENT: the bundle counts 2 tests but 1 passed and 0 failed" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Passed 1 1 0 0 0)" row "xcodebuild failed but no counted test did: exit 3" "exited 3" \
  "INSTRUMENT: xcodebuild exited 65 although no counted test failed" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=0 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" row "xcodebuild succeeded but a counted test failed: exit 3" "exited 3" \
  "INSTRUMENT: xcodebuild exited 0 although 1 test(s) failed" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
mkdir -p "$W" && touch "$W/stale"
FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" FAKE_TEST_RC=65 refusal "a work dir that is not empty: exit 3, nothing built" "exited 3" \
  "$(exists_msg "$W")" \
  none "" "$TEST_ID" "$W"
reset_fakes
mkdir -p "$W"
FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" FAKE_TEST_RC=65 refusal "an existing EMPTY work dir (a second run handed the same fresh path): exit 3, nothing built" "exited 3" \
  "$(exists_msg "$W")" none "" "$TEST_ID" "$W"
reset_fakes
mkdir -p "$W" && chmod 000 "$W"
FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" FAKE_TEST_RC=65 refusal "an existing UNREADABLE work dir: exit 3 with 'already exists', not a phantom simulator" "exited 3" \
  "$(exists_msg "$W")" none "" "$TEST_ID" "$W"
chmod 700 "$W"
# A work dir that cannot be made is not "already exists": the claim's own
# error is shown. Its parent is a regular FILE (ENOTDIR), which fails for
# root too, unlike a mode-555 directory.
reset_fakes
: >"$T/notadir-$n"
refusal "a work dir that cannot be made (its parent a regular file): exit 3 naming the mkdir error, not a collision" "exited 3" \
  "INSTRUMENT: the work dir $T/notadir-$n/work cannot be made: *ot a directory*" none "" "$TEST_ID" "$T/notadir-$n/work"
# Another run's device: its udid where that run's own simulator-tests.sh wrote
# it (the reused work dir's `run`, the path the cleanup reads), still live.
reset_fakes
mkdir -p "$W/run" && echo FAKE-OTHER >"$W/run/device.udid" && echo FAKE-OTHER >"$FAKE_STATE/live"
FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" FAKE_TEST_RC=65 refusal "a reused work dir naming ANOTHER run's live device: exit 3, that device untouched" "exited 3" \
  "$(exists_msg "$W")" \
  none "" "$TEST_ID" "$W"
if [ "$(cat "$FAKE_STATE/live" 2>/dev/null)" != FAKE-OTHER ] || grep -q '^delete' "$FAKE_LOG"; then
  echo "FAIL another run's device was touched: live '$(cat "$FAKE_STATE/live" 2>/dev/null)', log: $(tr '\n' ' ' <"$FAKE_LOG")"
  fails=$((fails + 1))
fi

# --- verdicts ---------------------------------------------------------------

reset_fakes
FAKE_TEST_RC=0 FAKE_SUMMARY="$(summary Passed 1 1 0 0 0)" row "the control: selected 1, failed 0 exits 0 with its counts (VIOLATED)" "exited 0" \
  "discriminate-ios: selected 1, failed 0" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" row "a caught splice: selected 1, failed 1 exits 1 with its counts (MET)" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 3 2 1 0 0)" row "a suite id selecting three, one failing: exits 1 (MET)" "exited 1" \
  "discriminate-ios: selected 3, failed 1" deleted "ProxenosRootTests/SubscribeBindTests" "ProxenosRootTests/SubscribeBindTests" "$W"
reset_fakes
FAKE_DELETE_FAILS_FIRST=1 FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "simulator-tests.sh's own delete failed: the wrapper deletes the device, then MET" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID" "$W"
[ "$(grep -c '^delete FAKE-UDID$' "$FAKE_LOG")" = 2 ] \
  || { echo "FAIL the wrapper's delete: want 2 deletes of FAKE-UDID, log: $(tr '\n' ' ' <"$FAKE_LOG")"; fails=$((fails + 1)); }
# That second delete read the udid this run wrote in its own `run` child.
rows=$((rows + 1))
if [ "$(cat "$W/run/device.udid" 2>/dev/null)" = FAKE-UDID ] && [ ! -e "$W/device.udid" ] && [ -f "$W/run/counts" ]; then
  echo "PASS the wrapper hands over its work dir's own 'run' child: the udid and the counts are there"
else
  echo "FAIL the wrapper's 'run' child: want device.udid FAKE-UDID and counts in $W/run, none in $W"; fails=$((fails + 1))
fi
reset_fakes
FAKE_DELETE_FAILS_FIRST=1 FAKE_SUMMARY="$(summary unknown 0 0 0 0 0)" \
  row "an instrument fault after a failed delete: the device deleted BEFORE the instrument exit" "exited 3" \
  "INSTRUMENT: test id '$TEST_ID' selected zero tests (result unknown; a function needs its type name and its '()')" \
  deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_DELETE_FAILS_FIRST=1 FAKE_LIST_FAILS=1 FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "the script's delete AND the simulator list fail: a WARN naming the udid, no blind delete, then MET" "exited 1" \
  "discriminate-ios: selected 1, failed 1" leaked "$TEST_ID" "$TEST_ID" "$W"
rows=$((rows + 1))
if printf '%s\n' "$LAST_OUT" | grep -qx 'WARN: could not list simulators: if FAKE-UDID survived, delete it by hand (xcrun simctl delete FAKE-UDID)' \
  && [ "$(grep -c '^delete' "$FAKE_LOG")" = 1 ]; then echo "PASS a failed list warns and makes no second delete"
else echo "FAIL a failed list: want the WARN and one delete; deletes $(grep -c '^delete' "$FAKE_LOG")"; fails=$((fails + 1)); fi
reset_fakes
CARGO_TARGET_DIR="$R/ios/mesh-cert-ffi/target/" FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "CARGO_TARGET_DIR spelled with a trailing slash is the FFI's own target (MET)" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
ln -s "$R" "$T/repo-link"
CARGO_TARGET_DIR="$T/repo-link/ios/mesh-cert-ffi/target" FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "CARGO_TARGET_DIR spelled through a symlinked checkout is the FFI's own target (MET)" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID" "$W"
# A RELATIVE value is resolved from ios/mesh-cert-ffi, as cargo does after
# build-ios.sh's cd, not from the caller's directory (the wrapper's is the
# tree root): `target` IS the FFI's own target; `ios/mesh-cert-ffi/target`
# would build into ios/mesh-cert-ffi/ios/mesh-cert-ffi/target.
reset_fakes
CARGO_TARGET_DIR=target FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "a RELATIVE CARGO_TARGET_DIR 'target' is the FFI's own target, as cargo resolves it (MET)" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
CARGO_TARGET_DIR=ios/mesh-cert-ffi/target row "a RELATIVE CARGO_TARGET_DIR 'ios/mesh-cert-ffi/target' (cargo would nest it): exit 3, no device made" \
  "exited 3" "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" none "" "$TEST_ID" "$W"
prebuild_refusal "a relative CARGO_TARGET_DIR that cargo would nest" \
  "FAIL: CARGO_TARGET_DIR is 'ios/mesh-cert-ffi/target': unset it or set it to $R/ios/mesh-cert-ffi/target (build-ios.sh links from that literal path)"
# A `..` after a symlink is resolved through the link, as cargo and the OS
# resolve it: ios/mesh-cert-ffi/link -> elsewhere, so link/../target is
# elsewhere's parent's target, not the FFI's.
reset_fakes
mkdir -p "$T/elsewhere/x" && ln -sfn "$T/elsewhere/x" "$R/ios/mesh-cert-ffi/link"
CARGO_TARGET_DIR=link/../target row "CARGO_TARGET_DIR through a symlink and then '..': exit 3, no device made" \
  "exited 3" "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" none "" "$TEST_ID" "$W"
prebuild_refusal "a symlink-then-'..' CARGO_TARGET_DIR" \
  "FAIL: CARGO_TARGET_DIR is 'link/../target': unset it or set it to $R/ios/mesh-cert-ffi/target (build-ios.sh links from that literal path)"
rm -f "$R/ios/mesh-cert-ffi/link"
reset_fakes
CARGO_TARGET_DIR="" row "CARGO_TARGET_DIR set but empty: exit 3, no device made" "exited 3" \
  "INSTRUMENT: simulator-tests.sh --select exited 1 (the FAIL line above names the step: *" none "" "$TEST_ID" "$W"
prebuild_refusal "an empty CARGO_TARGET_DIR" \
  "FAIL: CARGO_TARGET_DIR is set but empty: unset it or set it to $R/ios/mesh-cert-ffi/target"
reset_fakes
CARGO_TARGET_DIR="$R/ios/mesh-cert-ffi/target" FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "CARGO_TARGET_DIR set to the FFI's own target is accepted (MET)" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID" "$W"
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 1 0 1 0 0)" \
  row "no work dir given: one under the tree's target/discriminate-ios (MET)" "exited 1" \
  "discriminate-ios: selected 1, failed 1" deleted "$TEST_ID" "$TEST_ID"
work="$(sed -n 's/^test .*-resultBundlePath \([^ ]*\)\/result\.xcresult.*/\1/p' "$FAKE_LOG")"
case "$work" in
  "$R/target/discriminate-ios/"*) [ -f "$work/counts" ] && echo "PASS the default work dir holds the counts" \
    || { echo "FAIL no counts in the default work dir $work"; fails=$((fails + 1)); } ;;
  *) echo "FAIL the default work dir is '$work', not under $R/target/discriminate-ios/"; fails=$((fails + 1)) ;;
esac
rows=$((rows + 1))

# --- simulator-tests.sh WITHOUT --select: CI's whole-run verdict, unchanged ---
# Its exit codes are CI's; the counts file is panoptest's ios-simulator
# suite's, written only from a complete bundle.

# wrow <name> <want ending> <want last line (a pattern)> <want counts file, empty for none>
wrow() {
  rows=$((rows + 1))
  local out got_counts
  rm -f "$COUNTS"
  out="$(PANOPTEST_COUNTS_FILE="$COUNTS" ending "$R/ios/tools/simulator-tests.sh" "$W")"
  check "$1" "$out" "$2" "$3" deleted "ProxenosRootTests"
  if [ -e "$W/counts" ] || [ -e "$W/device.udid" ]; then
    echo "FAIL $1: the whole run wrote --select's files"; fails=$((fails + 1))
  fi
  if [ -e "$COUNTS" ]; then got_counts="$(cat "$COUNTS")"; else got_counts=""; fi
  if [ "$got_counts" != "$4" ]; then
    echo "FAIL $1: counts '$got_counts' (want '$4')"; fails=$((fails + 1))
  fi
}
reset_fakes
FAKE_SUMMARY="$(summary "Expected Failure" 2 1 0 0 1)" wrow "whole run, a two-word result (Expected Failure): exits 1, every count read in place, no counts" "exited 1" \
  "FAIL: result is Expected_Failure; 1 expected failures; 1 of 2 passed, but the sources declare 2 @Test functions; result bundle: *" ""
reset_fakes
FAKE_SUMMARY="$(summary "Expected\\tFailure" 2 1 0 0 1)" wrow "whole run, a result holding a TAB: exits 1, every count read in place, no counts" "exited 1" \
  "FAIL: result is Expected_Failure; 1 expected failures; 1 of 2 passed, but the sources declare 2 @Test functions; result bundle: *" ""
reset_fakes
FAKE_SUMMARY="$(summary "" 2 2 0 0 0)" wrow "whole run, an EMPTY result: exits 1 on the result alone, every count read in place, no counts" "exited 1" \
  "FAIL: result is -; result bundle: *" ""
reset_fakes
FAKE_SUMMARY='{"result":{"status":"Expected Failure"},"totalTestCount":2,"passedTests":1,"failedTests":0,"skippedTests":0,"expectedFailures":1}' \
  wrow "whole run, a result that is not a string (an object): exits 1, an unreadable summary, no counts" "exited 1" \
  "FAIL: unreadable result summary in *" ""
reset_fakes
FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" wrow "whole run, clean: exits 0, -only-testing the whole target, counts {2,0}" "exited 0" \
  "simulator-tests: all 2 passed, 0 failed, 0 skipped" '{"run": 2, "failed": 0}'
[ "$(cat "$W/verdict" 2>/dev/null)" = "passed 2" ] \
  || { echo "FAIL whole run, clean: no 'passed 2' verdict file"; fails=$((fails + 1)); }
armed_is() { # <row name> <want work dir>
  local got
  got="$(sed -n 's/^armed //p' "$FAKE_LOG")"
  if [ "$got" = "$2/snapshots $2/fixture" ]; then echo "PASS $1"
  else echo "FAIL $1: armed '$got' (want '$2/snapshots $2/fixture')"; fails=$((fails + 1)); fi
  rows=$((rows + 1))
}
armed_is "whole run, an absolute work dir: armed as given" "$W"
reset_fakes
# A clean bundle whose verdict file cannot be written (a directory in its
# place): exit 1, its own FAIL line, and the counts removed, never {2,0}
# beside exit 1.
FAKE_BLOCK_VERDICT=1 FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" wrow "whole run, clean but the verdict cannot be written: exits 1, no counts" "exited 1" \
  "FAIL: could not write */verdict" ""
reset_fakes
# A clean bundle whose counts cannot be written: exit 1 and no verdict file,
# which would say the run finished clean.
mkdir "$T/counts-dir-$n"
out="$(PANOPTEST_COUNTS_FILE="$T/counts-dir-$n" FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "$W")"
rows=$((rows + 1))
check "whole run, clean but the counts cannot be written: exits 1, no verdict file" "$out" "exited 1" \
  "FAIL: could not write the counts to *" deleted "ProxenosRootTests"
if [ -e "$W/verdict" ]; then
  echo "FAIL whole run, clean but the counts cannot be written: a verdict file beside exit 1"; fails=$((fails + 1))
fi
reset_fakes
# From the scratch dir, so the relative work dir is made there, never in the
# checkout.
out="$(cd "$T" && FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "rel-work-$n")"
rows=$((rows + 1))
check "whole run, a RELATIVE work dir: exits 0" "$out" "exited 0" "simulator-tests: all 2 passed, 0 failed, 0 skipped" \
  deleted "ProxenosRootTests"
armed_is "whole run, a RELATIVE work dir: the output dirs armed ABSOLUTE (the test process runs elsewhere)" "$T/rel-work-$n"
reset_fakes
FAKE_SUMMARY="$(summary Passed 2 1 0 1 0)" wrow "whole run, a skip: exits 1, no counts" "exited 1" \
  "FAIL: 1 skipped — every environment-gated test must be armed here: *" ""
reset_fakes
FAKE_SUMMARY="$(summary Passed 1 1 0 0 0)" wrow "whole run, fewer than the sources declare: exits 1, no counts" "exited 1" \
  "FAIL: 1 of 1 passed, but the sources declare 2 @Test functions; result bundle: *" ""
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 2 1 1 0 0)" wrow "whole run, a failure: exits 1, counts {2,1}" "exited 1" \
  "FAIL: xcodebuild exited 65; result is Failed; 1 failed; *" '{"run": 2, "failed": 1}'
reset_fakes
FAKE_SUMMARY="$(summary Failed 2 1 1 0 0)" wrow "whole run, a failure xcodebuild exited 0 on: exits 1, no counts" "exited 1" \
  "FAIL: result is Failed; 1 failed; *" ""
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" wrow "whole run, xcodebuild exited 65 on a clean bundle: exits 1, no counts" "exited 1" \
  "FAIL: xcodebuild exited 65; result bundle: *" ""
reset_fakes
FAKE_TEST_RC=65 FAKE_SUMMARY="$(summary Failed 3 2 1 0 0)" wrow "whole run, a failure in more tests than the sources declare: exits 1, no counts" "exited 1" \
  "FAIL: xcodebuild exited 65; result is Failed; 1 failed; 2 of 3 passed, but the sources declare 2 @Test functions; result bundle: *" ""
reset_fakes
out="$(FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "$W")"
rows=$((rows + 1))
check "whole run, clean, PANOPTEST_COUNTS_FILE unset (CI): exits 0" "$out" "exited 0" \
  "simulator-tests: all 2 passed, 0 failed, 0 skipped" deleted "ProxenosRootTests"

# simulator-tests.sh's OWN claim, reached directly: the wrapper hands it a
# child of a dir it claimed, so no wrapper row gets here. An existing dir is
# refused: one holding a previous run's verdict, which must never pass for
# this run's, and an EMPTY one, which is what the loser of two runs handed one
# fresh path finds. The race itself is not run (it would pass by luck on a
# check-then-use claim); that mkdir has one winner is the OS's promise.
# Refused after the box probes, before the FFI build and any device.
for mode in whole select; do
for kind in stale empty; do
  reset_fakes
  mkdir -p "$W"
  if [ "$kind" = stale ]; then echo "passed 2" >"$W/verdict"; what="a work dir holding a previous run's verdict"
  else what="an existing EMPTY work dir (another run's claim)"; fi
  rows=$((rows + 1))
  if [ "$mode" = whole ]; then out="$(FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "$W")"
  else out="$(FAKE_SUMMARY="$(summary Passed 1 1 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" --select "$TEST_ID" "$W")"; fi
  want="FAIL: the work dir $W already exists: pass a path that does not exist yet (another run may be using it, or a previous run's result bundle, verdict or fixture would pass for this run's)"
  if [ "$(printf '%s\n' "$out" | tail -1)" = "exited 1" ] && [ "$(printf '%s\n' "$out" | tail -2 | head -1)" = "$want" ] \
    && ! grep -qE '^(build-ios\.sh|create)$' "$FAKE_LOG" && [ ! -e "$W/counts" ]; then
    echo "PASS simulator-tests.sh ($mode) refuses $what: exits 1, nothing built, no device"
  else
    echo "FAIL simulator-tests.sh ($mode), $what: $(printf '%s\n' "$out" | tail -2 | tr '\n' '|') calls: $(tr '\n' ';' <"$FAKE_LOG")"; fails=$((fails + 1))
  fi
done
done
# A work dir that cannot be made names mkdir's error, not a collision (its
# parent is a regular FILE, which fails for root too).
reset_fakes
: >"$T/notadir-$n"
rows=$((rows + 1))
out="$(FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "$T/notadir-$n/work")"
check "whole run, a work dir that cannot be made (its parent a regular file): exits 1 naming the mkdir error, not a collision" "$out" "exited 1" \
  "FAIL: the work dir $T/notadir-$n/work cannot be made: *ot a directory*" none ""

# The whole run's own CARGO_TARGET_DIR guard: refused before any probe or
# build; the FFI's own target through a symlinked spelling passes; and
# --check-prereqs (the runner's box assertion) builds nothing, so it is not
# refused.
reset_fakes
rows=$((rows + 1))
out="$(CARGO_TARGET_DIR="$T/elsewhere" ending "$R/ios/tools/simulator-tests.sh" "$W")"
want="FAIL: CARGO_TARGET_DIR is '$T/elsewhere': unset it or set it to $R/ios/mesh-cert-ffi/target (build-ios.sh links from that literal path)"
if [ "$(printf '%s\n' "$out" | tail -1)" = "exited 1" ] && [ "$(printf '%s\n' "$out" | tail -2 | head -1)" = "$want" ] && [ ! -s "$FAKE_LOG" ]; then
  echo "PASS whole run, a foreign CARGO_TARGET_DIR: exits 1 before any probe or build"
else
  echo "FAIL whole run, a foreign CARGO_TARGET_DIR: $(printf '%s\n' "$out" | tail -2 | tr '\n' '|') calls: $(tr '\n' ';' <"$FAKE_LOG")"; fails=$((fails + 1))
fi
reset_fakes
rows=$((rows + 1))
out="$(cd "$R" && CARGO_TARGET_DIR=ios/mesh-cert-ffi/target ending "$R/ios/tools/simulator-tests.sh" "$W")"
want="FAIL: CARGO_TARGET_DIR is 'ios/mesh-cert-ffi/target': unset it or set it to $R/ios/mesh-cert-ffi/target (build-ios.sh links from that literal path)"
if [ "$(printf '%s\n' "$out" | tail -1)" = "exited 1" ] && [ "$(printf '%s\n' "$out" | tail -2 | head -1)" = "$want" ] && [ ! -s "$FAKE_LOG" ]; then
  echo "PASS whole run from the tree root, a relative CARGO_TARGET_DIR cargo would nest: exits 1 before any probe or build"
else
  echo "FAIL whole run, a relative nesting CARGO_TARGET_DIR: $(printf '%s\n' "$out" | tail -2 | tr '\n' '|') calls: $(tr '\n' ';' <"$FAKE_LOG")"; fails=$((fails + 1))
fi
reset_fakes
out="$(cd "$R" && CARGO_TARGET_DIR=target FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "$W")"
rows=$((rows + 1))
check "whole run from the tree root, a relative CARGO_TARGET_DIR 'target' (the FFI's own, as cargo resolves it): exits 0" "$out" "exited 0" \
  "simulator-tests: all 2 passed, 0 failed, 0 skipped" deleted "ProxenosRootTests"
reset_fakes
out="$(CARGO_TARGET_DIR="$T/repo-link/ios/mesh-cert-ffi/target" FAKE_SUMMARY="$(summary Passed 2 2 0 0 0)" ending "$R/ios/tools/simulator-tests.sh" "$W")"
rows=$((rows + 1))
check "whole run, the FFI's own CARGO_TARGET_DIR through a symlinked spelling: exits 0" "$out" "exited 0" \
  "simulator-tests: all 2 passed, 0 failed, 0 skipped" deleted "ProxenosRootTests"
reset_fakes
rows=$((rows + 1))
out="$(CARGO_TARGET_DIR="$T/elsewhere" ending "$R/ios/tools/simulator-tests.sh" --check-prereqs)"
if [ "$(printf '%s\n' "$out" | tail -1)" = "exited 0" ] \
  && [ "$(printf '%s\n' "$out" | tail -2 | head -1)" = "simulator: iPhone 17 on iOS 26.5 (fake-runtime), iphonesimulator SDK 27.2" ]; then
  echo "PASS --check-prereqs with a foreign CARGO_TARGET_DIR: not refused (it builds nothing)"
else
  echo "FAIL --check-prereqs with a foreign CARGO_TARGET_DIR: $(printf '%s\n' "$out" | tail -2 | tr '\n' '|')"; fails=$((fails + 1))
fi

if [ "$fails" -gt 0 ]; then
  echo "discriminate-ios-table: $fails check(s) failed"
  exit 1
fi
echo "discriminate-ios-table: $rows rows passed"
