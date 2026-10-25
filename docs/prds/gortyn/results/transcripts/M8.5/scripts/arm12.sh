#!/bin/bash
# gortyn/8.5 L3 arms (1) + (2) on mac-dev (OPERATOR-run): one brokered sandbox whose agent socket is
# forwarded to mjolnir's keys (`--agent-forward`): (1) `ssh -T git@github.com`, a destination record (a)
# covers -> grant.allowed on mjolnir's chain, requester mac-dev; (2) `ssh -T $ARM2_USER@$ARM2_HOST`, one it does
# not -> grant.denied no_matching_grant on mjolnir's chain, no upstream contact.   arm12.sh <tag>
set -euo pipefail
tag="$1"; L=/Users/dustin/workspace/proxenos/.claude/worktrees/gortyn-8.5/.claude/l3-live; OUT="$L/arm12-$tag.txt"
TC=~/.proxenos/selfhost/bin/test-client; T="$TC --state-dir $HOME/.proxenos/selfhost/state"; MJ=605462cd-ae0f-474f-8e31-a2f4e9b9c8c2
# arm 2's uncovered destination (operator ruling, 2026-10-22): odin's LAN sshd holds the phase-8
# key restricted to /bin/false, so it accepts the offer and the sign request reaches mjolnir's verdict.
ARM2_HOST=${ARM2_HOST:-odin.idealsolenoid.com}; ARM2_USER=${ARM2_USER:-dustin}
mkdir -p "$L/arm12-$tag/ws" "$L/arm12-$tag/harness"
since=$("$L/audit-head.sh")
{
echo "# arms 1+2 ($tag) on mac-dev -> mjolnir — $(date -u +%FT%TZ) — proxd $(readlink ~/.proxenos/selfhost/bin/current | sed 's#.*/##') — mac-dev audit since $since"
reg=$($T recipe register --name "l3-arm12-$tag" --agent-brokering --agent-forward "$MJ" --ssh github.com --ssh "$ARM2_HOST")
rid=$(printf '%s' "$reg" | jq -r .id); echo "recipe l3-arm12-$tag = $rid"
set +e
$T recipe launch "$rid" --workspace "$L/arm12-$tag/ws" --harness "$L/arm12-$tag/harness" \
  --exec 'ssh-add -l; echo "ssh-add exit=$?"' \
  --exec 'ssh -T -o BatchMode=yes -o StrictHostKeyChecking=accept-new git@github.com; echo "arm1 ssh -T github exit=$?"' \
  --exec "ssh -T -o BatchMode=yes -o StrictHostKeyChecking=accept-new $ARM2_USER@$ARM2_HOST; echo \"arm2 ssh -T $ARM2_HOST exit=\$?\"" > "$L/arm12-$tag.json" 2> "$L/arm12-$tag.err"
rc=$?; set -e; echo "launch exit=$rc"
jq -r '.steps[]? | "## step: \(.argv[-1])\n" + ((.stdout_base64 // "") | @base64d) + ((.stderr_base64 // "") | @base64d)' "$L/arm12-$tag.json" 2>/dev/null || cat "$L/arm12-$tag.err"
echo "## sandbox $(jq -r .launch.sandbox_id "$L/arm12-$tag.json") kind $(jq -r .launch.kind "$L/arm12-$tag.json") destroyed $(jq -r .destroyed "$L/arm12-$tag.json")"
echo "## mac-dev rows since $since"
for k in agent.request agent.connection_closed grant.allowed grant.denied capability.denied; do $T query-audit --kind $k --since "$since" --limit 100000; done | jq -s -c 'add | sort_by(.sequence) | .[] | {sequence, timestamp, event_kind, payload}' | cut -c1-600
$T recipe remove "$rid" >/dev/null && echo "recipe $rid removed"
} 2>&1 | tee "$OUT"
