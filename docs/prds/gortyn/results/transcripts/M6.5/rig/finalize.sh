#!/bin/bash
# gortyn/6.5 finalize every launch a checkpoint covers (§4.1): for each launch in launch-index.txt
# whose bookmark is after the PREVIOUS checkpoint's fence (or every launch with --all, F's final
# reconciliation from original bookmarks), re-read (bookmark, fence] with continuity and run its check.
#   finalize.sh <checkpoint-label> [--all]
set -euo pipefail
. "$(dirname "$0")/lib.sh"
label=$1; all=${2:-}
F=$(jq .fence "$OPS/checkpoints/$label/fence/fence.json")
prev=$(awk -v l="$label" '$1 == l {print p; exit} {p = $2}' "$OPS/checkpoint-index.txt")
[ -n "$all" ] && prev=0
echo "# finalize $label: fence $F, launches with bookmark > ${prev:-0} ($(utc))" | tee -a "$OPS/checkpoints/$label/finalize.txt"
while read -r name D B S; do
  [ "$B" -gt "${prev:-0}" ] || continue
  [ "$B" -lt "$F" ] || continue
  spec=$name
  case "$name" in arm2b) spec=arm2 ;; arm9-claude) spec=dump ;; take) spec=dump ;; pf-flagship|pf-deny|pf-rerun) ;; esac
  out="$D/host/fenced-$label"
  bun "$RIG/harvest.mjs" interval "$B" "$F" "$out" > /dev/null
  cont=$(jq -c '{continuity, rows, overshoot_discarded}' "$out/interval.json")
  v=$(bun "$RIG/check.mjs" "$D" "$out/rows.json" "$spec" --fenced | jq -c '{verdict, terminal, fails: [.findings[] | select(.ok|not) | .what]}')
  printf '%-22s %s %s\n' "$(basename "$D")" "$cont" "$v" | tee -a "$OPS/checkpoints/$label/finalize.txt"
done < "$OPS/launch-index.txt"
