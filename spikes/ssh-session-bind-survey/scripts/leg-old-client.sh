#!/usr/bin/env bash
# leg-old-client.sh — the pre-8.9 OpenSSH client leg, in a container, with the
# tap exposed on loopback TCP (a bind-mounted unix socket does not survive
# Docker Desktop's filesystem).
#
# Prerequisite: scripts/rig.sh start, and a running Docker daemon.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
rt="$here/rt"
port="${SURVEY_TAP_PORT:-22023}"
image="proxenos-survey-oldclient"
# shellcheck disable=SC1091
source "$rt/env.sh"

docker build -q -t "$image" "$here/scripts/old-client" >/dev/null

export SURVEY_CLIENT="ssh|OpenSSH_8.4p1-container"
export SURVEY_TAP_PORT="$port"
export SURVEY_OUT="$here/results/session-bind.jsonl"
unset SURVEY_TAP_SOCK || true
mkdir -p "$here/results"

bun "$here/agent-tap.ts" &
tap_pid=$!
trap 'kill -TERM "$tap_pid" 2>/dev/null || true; wait "$tap_pid" 2>/dev/null || true' EXIT
sleep 1

echo "--- leg: $SURVEY_CLIENT"
docker run --rm \
  --add-host=host.docker.internal:host-gateway \
  -e TAP_PORT="$port" \
  -v "$rt/id_survey.pub:/survey/id_survey.pub:ro" \
  "$image" && rc=0 || rc=$?
echo "--- leg: $SURVEY_CLIENT exit=$rc"
exit "$rc"
