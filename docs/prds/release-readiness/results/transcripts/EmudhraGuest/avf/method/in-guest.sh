#!/usr/bin/env bash
# S4 in-guest check, step 1: a scratch proxd (fresh state dir, --backend
# memory, no [mesh], private socket dir) on this head's build, so the
# test-client can boot one AVF sandbox from the embedded macOS guest and run
# `node --version`, `bun --version` and the shipped guest-trust-check.sh
# (bound read-only at /workspace) inside it. Run under the mac-dev lock;
# proxd stays in the foreground so the lock lives as long as it does.
# Usage: in-guest.sh <run-dir>   (a fresh, not-yet-existing directory)
set -eu
wt=~/workspace/proxenos/.claude/worktrees/rr-emudhra-s4
run="$1"
mkdir "$run" "$run/state" "$run/home" "$run/check"
chmod 700 "$run/state"
cp "$wt/assets/guest-trust-check.sh" "$run/check/"
proxd="$wt/target/debug/proxd"
"$wt/scripts/codesign-proxd-macos.sh" "$proxd"
shasum -a 256 "$proxd" "$run/check/guest-trust-check.sh" > "$run/hashes.txt"
echo $$ > "$run/proxd.pid"
exec env -u SSH_AUTH_SOCK HOME="$run/home" TMPDIR="$run/state" XDG_RUNTIME_DIR="$run/state" \
  PROXENOS_SKIP_BACKEND_DOCTOR=1 PROXENOS_POOL_PROBE_INTERVAL=86400 \
  "$proxd" --state-dir "$run/state" --log-level info --backend memory \
  >"$run/proxd.log" 2>&1
