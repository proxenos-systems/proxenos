#!/bin/bash
# Stop the m10.5a observation stack (keeps fixtures/logs for the record).
set -uo pipefail
RUN="$HOME/proxenos-m105a/run"
for p in seat-a seat-b agora entitlementd; do
  if [ -f "$RUN/$p.pid" ]; then
    kill "$(cat "$RUN/$p.pid")" 2>/dev/null && echo "stopped $p"
    rm -f "$RUN/$p.pid"
  fi
done
