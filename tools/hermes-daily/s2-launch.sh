#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# S2 host runner: one recipe launch whose --exec steps run s2.sh stages in the
# guest (copy s2.sh to <workspace>/.hermes-daily/ first).
# Usage: s2-launch.sh <tag> <stage>...; output $D/<tag>.json/.err, where D
# defaults to the gitignored .claude/hermes-daily/s2.
set -u
D=${D:-$(git -C "$(dirname "$0")" rev-parse --show-toplevel)/.claude/hermes-daily/s2}
mkdir -p "$D"
TC=~/.proxenos/selfhost/bin/test-client; SD=~/.proxenos/selfhost/state
R=${R:-afc2365e-ec4b-466a-bf57-10d842115948}
WALL=${WALL:-1800000}
tag=$1; shift
args=()
for s in "$@"; do args+=(--exec "sh /workspace/.hermes-daily/s2.sh $s"); done
echo "start $(date -u +%FT%TZ) recipe=$R tag=$tag stages=$*" | tee -a "$D/runs.txt"
$TC --state-dir "$SD" recipe launch "$R" --workspace ~/.proxenos/hermes-fn/workspace \
  --harness ~/.proxenos/hermes-fn/harness "${args[@]}" --exec-wall-ms "$WALL" \
  >"$D/$tag.json" 2>"$D/$tag.err"
rc=$?
echo "end $(date -u +%FT%TZ) tag=$tag exit=$rc" | tee -a "$D/runs.txt"
exit $rc
