#!/usr/bin/env bash
# leg.sh — run one survey leg with the tap spliced between the client and the
# throwaway agent.
#
#   scripts/leg.sh <label> <command...>
#
# The tap is started labelled <label>, SSH_AUTH_SOCK is pointed at it, the
# command runs, and the tap is stopped so its per-leg totals land in the JSONL.
# SURVEY_TAP_PORT=<n> additionally exposes the tap on loopback TCP for the
# containerised old-client leg.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
rt="$here/rt"
label="${1:?usage: leg.sh <label> <command...>}"
shift

# shellcheck disable=SC1091
source "$rt/env.sh"

slug="$(printf '%s' "$label" | tr -c 'A-Za-z0-9._-' '-')"
tap_sock="$rt/tap-$slug.sock"
rm -f "$tap_sock"

export SURVEY_CLIENT="$label"
export SURVEY_TAP_SOCK="$tap_sock"
export SURVEY_OUT="$here/results/session-bind.jsonl"
mkdir -p "$here/results"

bun "$here/agent-tap.ts" &
tap_pid=$!
trap 'kill -TERM "$tap_pid" 2>/dev/null || true; wait "$tap_pid" 2>/dev/null || true' EXIT

for _ in $(seq 1 50); do
  [ -S "$tap_sock" ] && break
  sleep 0.1
done
[ -S "$tap_sock" ] || { echo "leg: tap socket never appeared" >&2; exit 1; }

# An isolated client config, so a leg measures the CLIENT and not the
# operator's personal setup. This is load-bearing here: a global
# `IdentityAgent` in ~/.ssh/config overrides $SSH_AUTH_SOCK outright, so a leg
# that relied on the environment variable alone would silently bypass the tap
# and record nothing. (Recorded as a finding — the same precedence bites any
# host-side agent-brokering flow.)
cat > "$rt/ssh_config" <<EOF
Host survey
  HostName 127.0.0.1
  Port $SURVEY_SSHD_PORT
  User $(whoami)
  IdentityAgent $tap_sock
  StrictHostKeyChecking no
  UserKnownHostsFile $rt/known_hosts
  LogLevel ERROR
EOF
export SURVEY_SSH_CONFIG="$rt/ssh_config"
export SURVEY_SSH="ssh -F $SURVEY_SSH_CONFIG"

echo "--- leg: $label"
SSH_AUTH_SOCK="$tap_sock" "$@" && rc=0 || rc=$?
echo "--- leg: $label exit=$rc"
exit "$rc"
