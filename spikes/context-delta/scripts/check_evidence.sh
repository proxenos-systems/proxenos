#!/usr/bin/env bash
# Token-hygiene sweep (PRD ledger entry 7 / "Token hygiene" contract clause):
# no Authorization header, api-key header, or key-shaped string may appear
# anywhere under results/. Run as part of every capture/measurement run and
# before every commit that touches results/.
set -euo pipefail

dir="$(cd "$(dirname "$0")/.." && pwd)/results"
if [ ! -d "$dir" ]; then
  echo "evidence hygiene: no results/ dir yet — clean"
  exit 0
fi

# `sk-` alone would false-positive on prose; require the key-ish tail.
pattern='authorization|x-api-key|sk-[A-Za-z0-9_-]{8}'
if matches=$(grep -riE "$pattern" "$dir" 2>/dev/null) && [ -n "$matches" ]; then
  echo "EVIDENCE HYGIENE FAIL — matches under results/:"
  echo "$matches"
  exit 1
fi
echo "evidence hygiene: clean"
