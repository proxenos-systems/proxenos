#!/bin/bash
# gortyn/6.5 preflight (§4.0) — before compose; spends nothing, raises no Touch ID sheet.
# One touch-flagship launch (facts · handshake · lsremote · refusal · inference) and one
# touch-flagship-deny launch (facts), each archived; the sampler's controls; the inference gate
# BEFORE any claude -p. Finalized only at checkpoint P (checkpoint.sh P <first bookmark>).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
P="$OPS/preflight"
mkdir "$P"
exec > >(tee -a "$P/preflight.log") 2>&1
echo "# preflight start $(utc) $(stamp)"

echo "## 1. the sampler's controls (non-gating)"
mkdir "$P/controls" "$P/controls/decoy"
printf '#!/bin/sh\nsleep 1\nexit 0\n' > "$P/controls/decoy/proxenos-approval"; chmod +x "$P/controls/decoy/proxenos-approval"
: > "$P/controls/decoy/factor"
perl "$RIG/sampler.pl" "$P/controls/negative.log" 3
perl "$RIG/sampler.pl" "$P/controls/positive.log" 3 & sp=$!
sleep 0.5; "$P/controls/decoy/proxenos-approval" sign "$P/controls/decoy/factor"; wait "$sp"
neg=$(grep -c -v '^#' "$P/controls/negative.log" || true); pos=$(grep -c -v '^#' "$P/controls/positive.log" || true)
echo "negative control lines=$neg (expect 0); decoy control lines=$pos (expect > 0): $([ "$neg" = 0 ] && [ "$pos" -gt 0 ] && echo PASS || echo 'FAILED — recorded; the sampler stays advisory')"

echo "## 2. the inference gate, BEFORE any claude -p (CX-Q23, FB-Q39)"
"$TC" --state-dir "$SD" route-alias list > "$P/alias-before.json"
"$TC" --state-dir "$SD" recipe get "$RID_FLAG" > "$P/recipe-flag.json"
"$TC" --state-dir "$SD" recipe get "$RID_DENY" > "$P/recipe-deny.json"
"$TC" --state-dir "$SD" pool list > "$P/pools-before.json" 2>&1 || true
jq -c '{name, id, agent_approval, endpoint}' "$P/recipe-flag.json" "$P/recipe-deny.json"
ov=$(jq -r '.endpoint.model_override' "$P/recipe-flag.json")
gate=$(jq --arg ov "$ov" '[.[] | select(.name == $ov or (.name | test("^(claude|anthropic)|haiku|sonnet|opus"; "i")))] | {reachable: map({name, allow_hosted}), ok: ((map(select(.name == $ov)) | length) == 1 and all(.allow_hosted == false))}' "$P/alias-before.json")
echo "gate: $gate" | tr -d '\n'; echo
gate_ok=$(jq -r .ok <<< "$gate")
phases=(facts handshake lsremote refusal)
if [ "$gate_ok" = true ]; then phases+=(inference); else echo "FINDING: a reachable alias opts into hosted — no claude -p this preflight"; fi

echo "## 3. launch: touch-flagship (${phases[*]})"
prep_launch pf-flagship "$RIG/guest/pf-flagship.sh"; PF1="$D"
start_launch "$RID_FLAG" 300000 "${phases[@]}"
perl "$RIG/handshake-host.pl" "$D/ws/hs" "$D/host/handshake.tsv" "$LPID" 10 900 & HPID=$!
finish_launch
wait "$HPID" || echo "handshake host exit=$?"
B1=$BOOKMARK
echo "flagship: exit=$LRC sandbox=$SANDBOX bookmark=$B1 T0=$T0 dir=$PF1"
grep -E '^# (hello|summary)' "$D/host/handshake.tsv" || true
"$TC" --state-dir "$SD" route-alias list > "$P/alias-after.json"
"$TC" --state-dir "$SD" pool list > "$P/pools-after.json" 2>&1 || true
cmp -s "$P/alias-before.json" "$P/alias-after.json" && echo "alias registry unchanged across the inference launch" || echo "FINDING: the alias registry changed"

echo "## 4. launch: touch-flagship-deny (facts)"
prep_launch pf-deny "$RIG/guest/pf-deny.sh"; PF2="$D"
start_launch "$RID_DENY" 120000 facts
finish_launch
echo "deny: exit=$LRC sandbox=$SANDBOX bookmark=$BOOKMARK T0=$T0 dir=$PF2"
printf 'PF1=%s\nPF2=%s\nB1=%s\n' "$PF1" "$PF2" "$B1" > "$P/launches.env"
echo "# preflight launches done $(utc) — finalize at checkpoint P: checkpoint.sh P $B1"
