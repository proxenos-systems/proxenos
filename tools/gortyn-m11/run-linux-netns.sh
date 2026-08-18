#!/usr/bin/env bash
# gortyn/1.1 Chunk D — the G2 leg: the verify chain exercised with seat
# networking GENUINELY disabled, not asserted-offline.
#
# Runs ON a native-Linux seat (odin; frigg or the container lane as
# fallback), from the synced fleet tree (tools/fleet/README.md). The test
# binaries are built OUTSIDE the namespace (compilation may touch the
# network); the tests then execute inside `unshare -rn` — a fresh user+net
# namespace whose only interface is a DOWN loopback — so any hidden network
# dependency anywhere in install/verify/revocation fails loudly instead of
# silently succeeding. The namespace's `ip link`/`ip addr` are captured into
# the transcript as the proof of posture.
#
#   tools/gortyn-m11/run-linux-netns.sh [out-dir]   # default: /tmp/gortyn-m11
set -euo pipefail

out="${1:-/tmp/gortyn-m11}"
mkdir -p "$out"

filter='test(/grant_ledger::g2_|grant_ledger::g4_/)'

echo "== build outside the namespace =="
cargo nextest run -p proxenos-kernel -E "$filter" --no-run

echo "== run inside unshare -rn (no network namespace) =="
unshare -rn sh -c '
  echo "--- network posture inside the namespace ---"
  ip link
  ip addr
  echo "--- tests ---"
  cargo nextest run --offline -p proxenos-kernel -E '"'$filter'"'
' 2>&1 | tee "$out/M1.1-d-g2-netns.txt"

echo "collected: $out/M1.1-d-g2-netns.txt (copy into docs/prds/gortyn/results/transcripts/)"
