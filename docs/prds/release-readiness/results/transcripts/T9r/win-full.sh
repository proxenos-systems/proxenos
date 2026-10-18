#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T9: one full assets/windows-guest/build.sh run. Args: WORKSPACE_DIR OUT_DIR [bzImage to pre-seed]
set -euo pipefail
WS="$1"; OUT="$2"
mkdir "$OUT"
if [[ -n "${3:-}" ]]; then cp "$3" "$OUT/bzImage"; fi
cd "$WS"
start=$(date +%s)
OUT_DIR="$OUT" WORKSPACE_DIR="$WS" bash assets/windows-guest/build.sh > "$OUT.build.log" 2>&1
echo "duration_s=$(( $(date +%s) - start ))" >> "$OUT.build.log"
grep -E "sha256 =" "$OUT.build.log"
