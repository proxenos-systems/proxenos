#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# rr-owed-verify, mac side: stage the clean proof tree at 024850cb on odin as remote-gate does
# (rsync with its excludes, then an mtime bump skipping every target/), copy the patch and the
# odin-side script, run it inside odin's fleet-lock, and copy the outputs and run folders back.
# Reads tools/fleet/fleet.env like remote-gate. Run only under cf's odin token.
set -euo pipefail
repo=<repo>
tree=$repo/.claude/worktrees/owed-verify-proof
here=$repo/.claude/owed-verify-proofs/batch2-odin
# shellcheck disable=SC1091
source "$repo/tools/fleet/fleet.env"
: "${FLEET_LINUX_HOST:?}"; : "${FLEET_TOOLCHAIN_ENV:=}"
dir=fleet/proxenos-rr-owed-verify
rsync_bin=/opt/homebrew/bin/rsync
[[ "$(git -C "$tree" rev-parse HEAD)" == 024850cbf1668655c44e17f4d3e847180e78a39b ]]
[[ -z "$(git -C "$tree" status --porcelain)" ]]
ssh "$FLEET_LINUX_HOST" "mkdir -p $dir"
"$rsync_bin" -az --delete --checksum --filter=':- .gitignore' \
  --exclude '.git' --exclude 'target/' --exclude 'third_party/*/target/' \
  --exclude 'app/src-tauri/gen' --exclude '.panoptest/' \
  "$tree/" "$FLEET_LINUX_HOST:$dir/"
ssh "$FLEET_LINUX_HOST" "cd $dir && mkdir -p .owed-verify && find . -name target -type d -prune -o -type f -print0 | xargs -0 touch"
"$rsync_bin" -a "$here/t11-07-A.patch" "$here/odin_run.sh" "$FLEET_LINUX_HOST:$dir/.owed-verify/"
ssh "$FLEET_LINUX_HOST" "cd $dir && tools/fleet/fleet-lock.sh --name rr-owed-verify --eta 40 --wait 3600 -- bash .owed-verify/odin_run.sh \"$FLEET_TOOLCHAIN_ENV\"" 2>&1 | tee "$here/odin-console.log"
mkdir -p "$here/out" "$here/runs"
"$rsync_bin" -a "$FLEET_LINUX_HOST:$dir/.owed-verify/" "$here/out/"
"$rsync_bin" -a "$FLEET_LINUX_HOST:$dir/.panoptest/runs/" "$here/runs/"
