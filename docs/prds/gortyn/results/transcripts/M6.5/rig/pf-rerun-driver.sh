#!/bin/bash
# gortyn/6.5 preflight re-run driver (the operator watching Bitwarden, 2026-10-06 ~03:05Z).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
P="$OPS/preflight"
{ echo "## 5. re-run (operator watching Bitwarden) $(utc)"
  "$TC" --state-dir "$SD" route-alias list > "$P/alias-before-rerun.json"
  cmp -s "$P/alias-before.json" "$P/alias-before-rerun.json" && echo "alias registry unchanged since the first gate read" || echo "FINDING: alias registry changed"
  prep_launch pf-rerun "$RIG/guest/pf-rerun.sh"
  start_launch "$RID_FLAG" 300000 lsremote inference
  echo "launch started $(utc) dir=$D"
  finish_launch
  "$TC" --state-dir "$SD" route-alias list > "$P/alias-after-rerun.json"
  cmp -s "$P/alias-before.json" "$P/alias-after-rerun.json" && echo "alias registry unchanged across the re-run" || echo "FINDING: alias registry changed"
  echo "rerun: exit=$LRC sandbox=$SANDBOX bookmark=$BOOKMARK T0=$T0 dir=$D"
  echo "PF3=$D" >> "$P/launches.env"
} 2>&1 | tee -a "$P/preflight.log"
