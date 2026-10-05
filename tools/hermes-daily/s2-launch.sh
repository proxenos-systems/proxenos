#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Host runner (S2, S3): one recipe launch whose --exec steps run $SCRIPT stages
# in the guest (default s2.sh; copy it to <workspace>/.hermes-daily/ first).
# Usage: [SCRIPT=s3.sh] s2-launch.sh <tag> <stage>...; output $D/<tag>.json/.err,
# where D defaults to the gitignored .claude/hermes-daily/<script name>.
set -u
SCRIPT=${SCRIPT:-s2.sh}
D=${D:-$(git -C "$(dirname "$0")" rev-parse --show-toplevel)/.claude/hermes-daily/${SCRIPT%.sh}}
mkdir -p "$D"
TC=~/.proxenos/selfhost/bin/test-client; SD=~/.proxenos/selfhost/state
R=${R:-c3417947-f0d1-4b50-9bf5-63c8af9c6163}
WALL=${WALL:-1800000}
tag=$1; shift
args=()
for s in "$@"; do args+=(--exec "sh /workspace/.hermes-daily/$SCRIPT $s"); done
echo "start $(date -u +%FT%TZ) recipe=$R tag=$tag stages=$*" | tee -a "$D/runs.txt"
$TC --state-dir "$SD" recipe launch "$R" --workspace ~/.proxenos/hermes-fn/workspace \
  --harness ~/.proxenos/hermes-fn/harness "${args[@]}" --exec-wall-ms "$WALL" \
  >"$D/$tag.json" 2>"$D/$tag.err"
rc=$?
echo "end $(date -u +%FT%TZ) tag=$tag exit=$rc" | tee -a "$D/runs.txt"
exit $rc
