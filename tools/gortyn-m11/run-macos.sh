#!/usr/bin/env bash
# gortyn/1.1 Chunk D — the local spike legs (G3 A/B, G4, G5, G6-simulated).
#
# Runs from the repo root on the workstation. Each leg is an ordinary,
# always-on test; what this runner adds is COLLECTION: the measurement JSON
# the spike tests emit when PROXENOS_SPIKE_EVIDENCE_DIR is set, renamed into
# the `M1.1-d-*` transcript convention, plus the teed nextest output. The
# JSONL record itself is hand-assembled from these (the M1.1-b4 precedent);
# nothing here computes a verdict.
#
#   tools/gortyn-m11/run-macos.sh [out-dir]        # default: docs/prds/gortyn/results/transcripts
#
# The G2 netns leg is Linux-only and lives in run-linux-netns.sh (run it on a
# native-Linux seat via tools/fleet).
set -euo pipefail

out="${1:-docs/prds/gortyn/results/transcripts}"
mkdir -p "$out"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

echo "== spike legs (daemon: G3 run A/B + G6-simulated; evidence -> $stage) =="
PROXENOS_SPIKE_EVIDENCE_DIR="$stage" \
  cargo nextest run -p proxenos-daemon -E 'test(/grants::spike::/)' \
  2>&1 | tee "$out/M1.1-d-spike-legs.txt"

echo "== G4 + G2 pins (kernel: ledger + verdict-path + offline lifecycle) =="
cargo nextest run -p proxenos-kernel -E 'test(/grant_ledger::/)' \
  2>&1 | tee "$out/M1.1-d-g4-kernel-pins.txt"

echo "== G5 pins (grants: mint-comparison, signed leg + every axis) =="
cargo nextest run -p proxenos-grants \
  -E 'test(/mint_compare|g5_a_root_signed_widened_child/)' \
  2>&1 | tee "$out/M1.1-d-g5-mint-compare-pins.txt"

for f in "$stage"/*.json; do
  [ -e "$f" ] || continue
  cp "$f" "$out/M1.1-d-$(basename "$f")"
done

echo "== collected =="
ls -l "$out"/M1.1-d-*
