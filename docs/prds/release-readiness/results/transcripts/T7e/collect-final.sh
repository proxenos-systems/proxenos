#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T7e evidence collection on odin, on EXACTLY the record's rev. The caller
# streams `git archive <rev>` into <scratch>/t7e-export-<rev> (a fresh dir;
# <scratch> = $HOME/fleet); every leg runs in <scratch>/t7e-scratch, re-synced from that export (its
# target/ cache kept). Rootless only; no host setting is changed and the
# seat's live daemon is only READ (its .hash). Run under
# tools/fleet/fleet-lock.sh. Prints one `== LEG` header per leg.
set -u
REV="$1"
X="$HOME/fleet/t7e-export-$REV"; S="$HOME/fleet/t7e-scratch"; M="$HOME/fleet/t7e-measure-$REV"
sync() { rsync -a --delete --exclude target/ "$X/" "$S/"; }
mkdir -p "$S" "$M"
source "$HOME/.fleet-toolchain-env"
echo "== HOST $(uname -r) uid=$(id -u) rev=$REV $(grep -E '^(NAME|VERSION)=' /etc/os-release | tr '\n' ' ')"
sync; cd "$S"
export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
REQ="PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1 PROXENOS_REQUIRE_LIVE_SANDBOX=1"
summarize() {
  grep -E "Summary" "$1"
  echo "DEFERRED lines: $(grep -c 'DEFERRED' "$1")"
  grep -oE 'DEFERRED\[[^]]*\]' "$1" | sort | uniq -c
  grep -E "^\s+FAIL \[" "$1" | sort -u
}
# The daemon's CLI legs look for proxenos-test-client beside proxd, which a
# per-package nextest does not build (the gate builds the workspace).
cargo build -q -p proxenos-test-client; echo "test_client_build_exit=$?"
echo "== LEG require-gated suites, TMPDIR=/tmp ($(findmnt -no FSTYPE,OPTIONS -T /tmp))"
env $REQ TMPDIR=/tmp cargo nextest run -p proxenos-sandbox -p proxenos-daemon \
  --success-output immediate --no-fail-fast > "$M/require-tmp.log" 2>&1
echo "nextest_exit=$?"; summarize "$M/require-tmp.log"
# Short on purpose: a sandbox's control socket lives under TMPDIR, and a
# long prefix overruns sun_path (108 bytes; "path must be shorter than SUN_LEN").
H="$HOME/t7e"; mkdir -p "$H"
echo "== LEG T7e pins, TMPDIR on the home fs ($(findmnt -no FSTYPE -T "$H"))"
F='test(/a_sandbox_cannot_change_the_shared_rootfs|the_rootfs_refuses_xattr_and_inode_flag_writes|landlock_blocks_|live_landlock_and_seccomp_deny|base_image::/)'
env $REQ TMPDIR="$H" cargo nextest run -p proxenos-sandbox -p proxenos-daemon -E "$F" \
  --success-output immediate --no-fail-fast > "$M/require-home.log" 2>&1
echo "nextest_exit=$?"; summarize "$M/require-home.log"
grep -E "^\s+PASS \[" "$M/require-home.log" | sed -E 's/^\s+PASS \[[^]]*\] *//' | sort
echo "== LEG hash BEFORE: the live seat's base-image sentinel (read only)"
ST="$HOME/.proxenos/selfhost/state"; CUR="$HOME/.proxenos/selfhost/bin/current"
echo "current -> $(readlink "$CUR")"; "$CUR" --version 2>&1 | head -1
echo "before_hash=$(cat "$ST/base-image/.hash")"; stat -c 'before_mtime=%y' "$ST/base-image/.hash"
echo "== LEG hash AFTER: a release-style build of the rev (no prebuilt image, zstd 22 as release.yml)"
sync
( unset PROXENOS_PREBUILT_BASE_IMAGE; export PROXENOS_BASE_IMAGE_ZSTD_LEVEL=22
  echo "PROXENOS_PREBUILT_BASE_IMAGE=${PROXENOS_PREBUILT_BASE_IMAGE-<unset>}"
  export CARGO_TARGET_DIR="$HOME/fleet/t7e-hash-target-$REV"
  cargo build -q -p proxenos-sandbox --release; echo "build_exit=$?"
  A=$(ls -t "$CARGO_TARGET_DIR"/release/build/proxenos-sandbox-*/out/proxenos-base-image.tar.zst | head -1)
  echo "after_archive=${A#$HOME/} bytes=$(stat -c %s "$A")"; echo "after_hash=$(sha256sum "$A" | cut -d' ' -f1)" )
echo "== DONE rev=$REV"
