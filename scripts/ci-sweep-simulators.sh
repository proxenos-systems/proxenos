#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Delete every simulator device ios/tools/simulator-tests.sh created that is
# still present, and fail if any survives. The script deletes its own device
# on exit; this catches the runs that never reached their exit trap (a
# cancelled or killed job), on a self-hosted runner that keeps its simulators
# between jobs. CI only, before and after the `ios` lane's test step: one
# runner serializes jobs, so no device with the prefix belongs to a live run.
set -euo pipefail
cd "$(dirname "$0")/.."

prefix="$(sed -n 's/^DEVICE_PREFIX="\(.*\)"$/\1/p' ios/tools/simulator-tests.sh)"
[ -n "$prefix" ] || { echo "::error::no DEVICE_PREFIX= line in ios/tools/simulator-tests.sh"; exit 1; }

ours() {
    xcrun simctl list devices -j \
        | jq -r --arg p "$prefix" '.devices[][] | select(.name | startswith($p)) | .udid'
}

swept=0
for udid in $(ours); do
    xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true
    xcrun simctl delete "$udid" && swept=$((swept + 1)) || true
done
echo "swept $swept leftover simulator(s) named $prefix*"
left="$(ours)"
if [ -n "$left" ]; then
    echo "::error::simulators survived the sweep: $(printf '%s' "$left" | tr '\n' ' ')"
    exit 1
fi
