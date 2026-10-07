#!/bin/bash
# gortyn/6.5 the inference wrapper (§4.0's gate, held through arm 9's observation and the demo; rulings A, D).
# BEFORE: the alias registry + the recipe, the registry unchanged since the preflight's gate read, and the gate
# (the recipe's model_override alias and any alias named like a model id the harness sends: allow_hosted false).
# Then the launch; AFTER: the registry again; route.decided rows since the bookmark decoded from a READ-ONLY
# state.db read (raw hex archived beside the decode); counted inference-egress grant rows (expect 0).
#   inference.sh check          one launch: claude -p --effort medium 'reply OK' (spends nothing, no sheet)
#   inference.sh arm9-claude    run-arm.sh arm9-claude inside the same before/after
set -euo pipefail
. "$(dirname "$0")/lib.sh"
mode=$1; P="$OPS/preflight"; I="$OPS/inference/$mode-$(date -u +%Y%m%dT%H%M%SZ)"; mkdir -p "$I"
echo "# inference $mode $(utc) dir=$I"
"$TC" --state-dir "$SD" route-alias list > "$I/alias-before.json"
"$TC" --state-dir "$SD" recipe get "$RID_FLAG" > "$I/recipe-flag.json"
if cmp -s "$P/alias-before.json" "$I/alias-before.json"; then echo "alias registry unchanged since the preflight gate read"
else echo "FINDING: the alias registry changed since the preflight — no claude -p"; exit 4; fi
ov=$(jq -r '.endpoint.model_override' "$I/recipe-flag.json")
gate=$(jq -c --arg ov "$ov" '[.[] | select(.name == $ov or (.name | test("^(claude|anthropic)|haiku|sonnet|opus"; "i")))] | {reachable: map({name, allow_hosted}), ok: ((map(select(.name == $ov)) | length) == 1 and all(.allow_hosted == false))}' "$I/alias-before.json")
echo "gate: $gate"
[ "$(jq -r .ok <<< "$gate")" = true ] || { echo "FINDING: a reachable alias opts into hosted — no claude -p"; exit 4; }
B=$(bun "$RIG/harvest.mjs" newest); echo "bookmark=$B"
case "$mode" in
  check)
    open=$("$TC" --state-dir "$SD" sandbox list | jq 'length'); [ "$open" = 0 ] || { echo "ABORT: $open sandbox(es) open"; exit 3; }
    prep_launch inf-check "$RIG/guest/pf-rerun.sh"
    start_launch "$RID_FLAG" 300000 inference
    echo "== inf-check launched $(utc) dir=$D"; echo "   OPERATOR: expect NO sheet"
    finish_launch
    : > "$D/host/operator-notes.txt"
    echo "inf-check $D $BOOKMARK $SANDBOX" >> "$OPS/launch-index.txt"
    echo "== inf-check done: exit=$LRC sandbox=$SANDBOX"; grep -E 'claude --version|^[0-9]+\.[0-9]+\.[0-9]+ \(Claude Code\)|stdout\||claude exit' "$D/ws/out/"*.log | head -6
    bun "$RIG/check.mjs" "$D" "$D/host/provisional/rows.json" inf-check | jq -c '{verdict, sign_rows, verdict_rows, fails: [.findings[] | select(.ok|not) | .what]}' ;;
  arm9-claude) bash "$RIG/run-arm.sh" arm9-claude ;;
  *) echo "usage: inference.sh check|arm9-claude" >&2; exit 2 ;;
esac
"$TC" --state-dir "$SD" route-alias list > "$I/alias-after.json"
cmp -s "$I/alias-before.json" "$I/alias-after.json" && echo "alias registry unchanged across the launch" || echo "FINDING: the alias registry changed across the launch"
sqlite3 "file:$SD/state.db?mode=ro" "select sequence, event_kind, hex(payload) from audit_entries where sequence > $B and event_kind = 'route.decided' order by sequence" | tr '|' ' ' > "$I/route-decided.hex"
python3 -I "$RIG/tools/pbstr.py" < "$I/route-decided.hex" > "$I/route-decided.decoded" || true
echo "route.decided rows: $(wc -l < "$I/route-decided.hex" | tr -d ' ') (fields 1 target · 2 resolution · 3 outcome · 4 selected_pool_id · 5 preset · 6 candidate_count)"
cut -c1-300 "$I/route-decided.decoded"
"$TC" --state-dir "$SD" query-audit --since "$B" --limit 10000 > "$I/rows.json"
echo "counted inference-egress grant rows: $(jq '[.[] | select((.event_kind | test("^grant\\.")) and .payload.class == "inference-egress" and .payload.counted == true)] | length' "$I/rows.json") (expect 0)"
