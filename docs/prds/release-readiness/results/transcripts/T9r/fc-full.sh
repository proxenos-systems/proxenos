#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T9: one full assets/firecracker-guest/build.sh run. Args: WORKSPACE_DIR OUT_DIR
set -euo pipefail
WS="$1"; OUT="$2"
mkdir "$OUT"
cp "$HOME/fleet/t7c-fc/vmlinux" "$OUT/vmlinux"
cd "$WS"
start=$(date +%s)
OUT_DIR="$OUT" WORKSPACE_DIR="$WS" bash assets/firecracker-guest/build.sh > "$OUT.build.log" 2>&1
echo "duration_s=$(( $(date +%s) - start ))" >> "$OUT.build.log"
sha256sum "$OUT/rootdisk.ext4" "$OUT/proxenos-firecracker-guest.tar.zst" "$OUT/vmlinux"
