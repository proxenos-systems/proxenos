#!/bin/bash
# READ-ONLY: print this seat's audit head sequence (the server caps a page at 10_000, so page by --since).
set -euo pipefail
TC=$HOME/.proxenos/selfhost/bin/test-client; SD=$HOME/.proxenos/selfhost/state
s=0
while :; do
  page=$("$TC" --state-dir "$SD" query-audit --since "$s" --limit 10000)
  n=$(printf '%s' "$page" | jq length)
  [ "$n" -gt 0 ] && s=$(printf '%s' "$page" | jq '.[-1].sequence')
  [ "$n" -lt 10000 ] && break
done
echo "$s"
