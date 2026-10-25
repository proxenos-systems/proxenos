#!/bin/bash
# decision 11 signing (seq 12) — runbook §6.5 positive control on ARMED mac-dev: one served sign under the CARRIED
# ssh-signing-mac-dev-github-2 through a brokered sandbox (adapted from 5-ops/positive-control.sh).   positive-control.sh <tag>
set -euo pipefail
tag="$1"; D="$(cd "$(dirname "$0")" && pwd)"; OUT="$D/positive-control-$tag.txt"
TC=~/.proxenos/selfhost/bin/test-client; SD=~/.proxenos/selfhost/state; T="$TC --state-dir $SD"
since=$($T query-audit --kind grant.set_installed --limit 1000000 | jq '.[-1].sequence')  # an unfiltered query returns only the OLDEST 10000 rows
{
echo "# positive control ($tag) on armed mac-dev — $(date -u +%FT%TZ) — proxd $(readlink ~/.proxenos/selfhost/bin/current | sed 's#.*/##') — audit since $since"
reg=$($T recipe register --name "seq12-control-$tag" --agent-brokering --ssh github.com)
rid=$(printf '%s' "$reg" | jq -r .id); echo "recipe seq12-control-$tag = $rid"
set +e
$T recipe launch "$rid" --workspace "$D/control/ws" --harness "$D/control/harness" \
  --exec 'ssh-add -l; echo "ssh-add exit=$?"' \
  --exec 'ssh -T -o BatchMode=yes git@github.com; echo "ssh -T exit=$? (1 is GitHub normal no-shell exit)"' > "$D/positive-control-$tag.json" 2> "$D/positive-control-$tag.err"
rc=$?; set -e; echo "launch exit=$rc"
jq -r '.steps[]? | "## step: \(.argv[-1])\n" + ((.stdout_base64 // "") | @base64d) + ((.stderr_base64 // "") | @base64d)' "$D/positive-control-$tag.json" 2>/dev/null || cat "$D/positive-control-$tag.err"
echo "## sandbox $(jq -r .launch.sandbox_id "$D/positive-control-$tag.json") kind $(jq -r .launch.kind "$D/positive-control-$tag.json") destroyed $(jq -r .destroyed "$D/positive-control-$tag.json")"
echo "## verdict rows since $since"
for k in agent.request grant.allowed grant.denied; do $T query-audit --kind $k --since "$since" --limit 100000; done | jq -s -c 'add | sort_by(.sequence) | .[] | {sequence, timestamp, event_kind, grant_id: .payload.grant_id, outcome: .payload.outcome, reason: (.payload.reason // null), user: .payload.user, sandbox_id: .payload.sandbox_id}'
echo "## grant.denied + refused agent.request since $since (expect 0)"
for k in agent.request grant.denied; do $T query-audit --kind $k --since "$since" --limit 100000; done | jq -s '[add[] | select(.event_kind == "grant.denied" or .payload.outcome != "served")] | length'
$T recipe remove "$rid" >/dev/null && echo "recipe $rid removed"
} 2>&1 | tee "$OUT"
