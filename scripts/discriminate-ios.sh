#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# panoptest's `discriminate-ios` suite: the discriminate proof for a Swift
# test in Proxenos Root's unit tests (ProxenosRootTests), which no nextest
# suite can select.
#
#   scripts/discriminate-ios.sh <test-id> [WORK_DIR]
#
# runs `ios/tools/simulator-tests.sh --select <test-id> WORK_DIR/run` (the same
# FFI build, vectors and output-dir arming and fresh simulator as CI's whole
# run, on ONE `-only-testing:` identifier) and judges the result bundle's
# counts that script writes. It prints `discriminate-ios: selected N, failed
# M` and exits the way a test runner does: 0 when no selected test failed, 1
# when one did.
#
# <test-id> is ONE `-only-testing:` identifier under the test target, as
# xcodebuild spells a Swift Testing function: the target, the suite's TYPE
# name (not its @Suite display name) and the function with its `()`, e.g.
# `ProxenosRootTests/SubscribeBindTests/widthGuardsRefuseBeforeSigning()`.
# Measured 2026-11-13 (Xcode, iphonesimulator SDK 27.2): without the `()`, or
# with the display name, xcodebuild selects ZERO tests, exits 0 and writes a
# bundle whose totalTestCount is 0, so selection is judged from the counts,
# never the exit code.
#
# WORK_DIR must NOT exist yet: this script claims it with a plain `mkdir`, so
# no other run can share it (an existing dir, even an empty one, is refused).
# A dir another run shares would hold that run's device.udid, and the cleanup
# here would delete that run's simulator. simulator-tests.sh claims its own
# work dir the same way, so it is handed WORK_DIR/run, which does not exist
# yet; the derived data, the result bundle, the counts and device.udid are
# there. The bound: a run started by hand on exactly WORK_DIR/run, in the
# seconds before this run claims it, would lose its simulator to this script's
# cleanup. WORK_DIR defaults to target/discriminate-ios/<UTC stamp>-<pid> in
# this tree, which git ignores.
# The FFI's cargo build stays in ios/mesh-cert-ffi/target: build-ios.sh links
# from that literal path, so simulator-tests.sh refuses a CARGO_TARGET_DIR set
# anywhere else, before any probe or build (here, an instrument fault).
#
# The suite's parser is `declared`, with `expect = "fail"`, the
# discriminate-doc contract: when panoptest sets PANOPTEST_COUNTS_FILE, the
# script writes `{"run": N, "failed": M}` there; MET (caught) when tests ran
# and one failed, VIOLATED (the control) when none failed. Zero selected
# writes `{"run": 0, "failed": 0}` and exits 3 (`instrument_error
# (zero_selected)`). Every other instrument fault (a refused identifier, a
# build that broke, no result bundle, counts that do not parse, a skip, an
# expected failure, or an xcodebuild exit status that disagrees with the
# counts) prints its `INSTRUMENT:` line and exits 3 without writing counts
# (`instrument_error (unparseable_output)`). A skipped test never ran, so it
# must not read VIOLATED.
#
# The simulator device: simulator-tests.sh deletes it in its EXIT trap. If
# that delete failed, this script deletes it by udid (WORK_DIR/run/device.udid)
# before any verdict or instrument exit. A panoptest timeout kills the whole
# process group, so nothing runs: the device survives, booted, and its udid
# is the `device:` line in the run's stdout.log; delete it with
# `xcrun simctl delete <udid>`.
#
# macOS only (Xcode and the iOS simulator). The table over this logic is
# scripts/discriminate-ios-table.sh.

cd "$(dirname "$0")/.." || exit 3
REPO="$(pwd -P)"
WORK=""

DEVICE_CHECKED=""
delete_device() {
  # Once per run: the call after the run and the one in instrument() would
  # otherwise each list the simulators.
  [ -z "$DEVICE_CHECKED" ] || return 0
  [ -n "$WORK" ] && [ -f "$WORK/device.udid" ] || return 0
  DEVICE_CHECKED=1
  udid="$(cat "$WORK/device.udid")"
  [ -n "$udid" ] || return 0
  # The list first, on its own: sh has no pipefail, so a failed list piped
  # straight into jq read as an empty, successful answer.
  if ! devices="$(xcrun simctl list devices -j)" || [ -z "$devices" ] \
    || ! listed="$(printf '%s\n' "$devices" | jq -r --arg u "$udid" \
      '[.devices[][] | select(.udid == $u)] | length')" || [ -z "$listed" ]; then
    echo "WARN: could not list simulators: if $udid survived, delete it by hand (xcrun simctl delete $udid)" >&2
    return 0
  fi
  [ "$listed" = 0 ] && return 0
  xcrun simctl shutdown "$udid" >/dev/null 2>&1
  if xcrun simctl delete "$udid"; then
    echo "discriminate-ios: deleted simulator $udid (its own delete had failed)"
  else
    echo "WARN: could not delete simulator $udid: delete it by hand (xcrun simctl delete $udid)" >&2
  fi
}

instrument() {
  delete_device
  echo "INSTRUMENT: $1"
  exit 3
}

# Only when panoptest asked for them: a direct call (the table) reads the
# exit code and the summary line.
counts() {
  [ -n "${PANOPTEST_COUNTS_FILE:-}" ] || return 0
  printf '{"run": %d, "failed": %d}\n' "$1" "$2" >"$PANOPTEST_COUNTS_FILE" \
    || instrument "could not write the counts to $PANOPTEST_COUNTS_FILE"
}

# The bare target selects every test (a splice anywhere would read MET for
# a test it never named); whitespace or a leading `-` would reach xcodebuild
# as several arguments or an option.
[ "$#" -ge 1 ] && [ "$#" -le 2 ] || instrument "usage: scripts/discriminate-ios.sh <test-id> [WORK_DIR] ($# arguments given)"
case "$1" in
  "") instrument "test id is empty; an iOS proof names its test" ;;
  -*) instrument "test id '$1' starts with '-'; xcodebuild reads it as an option" ;;
  *[[:space:]]*) instrument "test id '$1' holds whitespace; an iOS proof names ONE test" ;;
  ProxenosRootTests/?*) ;;
  *) instrument "test id '$1' is not under ProxenosRootTests/ (the bare target selects every test)" ;;
esac


# Claimed HERE, atomically, with WORK still empty: a plain `mkdir` succeeds
# for exactly one run, so a dir another run made (live, or timed out with its
# device surviving) is refused before the cleanup below could read its
# device.udid. A check-then-use emptiness test would race a second run
# handed the same fresh path. Past this point, a device.udid under the work
# dir is this run's, but for the bound in the header.
work="${2:-$REPO/target/discriminate-ios/$(date -u +%Y%m%dT%H%M%SZ)-$$}"
# The parent's own failure shows up as the claim's error below.
mkdir -p -- "$(dirname -- "$work")" 2>/dev/null
if ! claim_err="$(mkdir -- "$work" 2>&1)"; then
  if [ -e "$work" ] || [ -L "$work" ]; then
    instrument "the work dir $work already exists: pass a path that does not exist yet (a dir another run may share holds its device.udid, never this run's to delete)"
  fi
  instrument "the work dir $work cannot be made: $claim_err"
fi
# simulator-tests.sh makes this child itself; everything read below is there.
WORK="$work/run"

# As simulator-tests.sh does, so this script's own simctl calls reach Xcode.
if [ -z "${DEVELOPER_DIR:-}" ]; then
  case "$(xcode-select -p 2>/dev/null)" in
    *CommandLineTools*)
      # simulator-tests.sh refuses a box without it; nothing to point at.
      [ -d /Applications/Xcode.app ] && export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer ;;
  esac
fi
ios/tools/simulator-tests.sh --select "$1" "$WORK"
src=$?
delete_device
if [ "$src" -ne 0 ]; then
  instrument "simulator-tests.sh --select exited $src (the FAIL line above names the step: CARGO_TARGET_DIR, the FFI build, the app build, the result bundle or its summary)"
fi
[ -f "$WORK/counts" ] || instrument "no counts file at $WORK/counts"
read -r rc outcome total passed failed skipped xfail extra <"$WORK/counts"
for n in "$rc" "$total" "$passed" "$failed" "$skipped" "$xfail"; do
  case "$n" in
    "" | *[!0-9]*) instrument "could not read the counts from $WORK/counts: $(cat "$WORK/counts")" ;;
  esac
done
[ -z "$extra" ] || instrument "could not read the counts from $WORK/counts: $(cat "$WORK/counts")"

# An empty result (simulator-tests.sh writes it as `-`) is a summary that
# cannot say how its run ended; the whole run refuses it too.
if [ "$outcome" = "-" ]; then instrument "the result summary's result is empty: a bundle that cannot say how its run ended proves nothing"; fi
if [ "$total" -eq 0 ]; then
  counts 0 0
  instrument "test id '$1' selected zero tests (result $outcome; a function needs its type name and its '()')"
fi
if [ "$skipped" -ne 0 ]; then instrument "$skipped selected test(s) skipped: a test that never ran proves nothing"; fi
if [ "$xfail" -ne 0 ]; then instrument "$xfail expected failure(s) (withKnownIssue): neither a pass nor a failure"; fi
if [ "$total" -ne $((passed + failed)) ]; then instrument "the bundle counts $total tests but $passed passed and $failed failed"; fi
# xcodebuild exits 65 when a test failed (measured) and 0 when all passed;
# a disagreement with the counts means one side is wrong, so neither is
# trusted.
if [ "$failed" -eq 0 ] && [ "$rc" -ne 0 ]; then instrument "xcodebuild exited $rc although no counted test failed"; fi
if [ "$failed" -gt 0 ] && [ "$rc" -eq 0 ]; then instrument "xcodebuild exited 0 although $failed test(s) failed"; fi
counts "$total" "$failed"
echo "discriminate-ios: selected $total, failed $failed"
[ "$failed" -eq 0 ]
