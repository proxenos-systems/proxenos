#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T9 AVF control: one macOS guest build. Args: SCRIPT(build.sh|build-nocache.sh) OUT_DIR
set -euo pipefail
WS="$(cd "$(dirname "$0")/avf-src" && pwd)"; OUT="$2"
mkdir "$OUT"
cd "$WS"
start=$(date +%s)
OUT_DIR="$OUT" WORKSPACE_DIR="$WS" bash "assets/macos-guest/$1" > "$OUT.build.log" 2>&1
echo "duration_s=$(( $(date +%s) - start ))" >> "$OUT.build.log"
shasum -a 256 "$OUT/proxenos-macos-guest.tar.zst"
mkdir "$OUT/members"
zstd -dc "$OUT/proxenos-macos-guest.tar.zst" | tar -xf - -C "$OUT/members"
(cd "$OUT/members" && shasum -a 256 * && ls -l)
