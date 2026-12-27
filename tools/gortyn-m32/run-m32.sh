#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/3.2 S8 (P3-17 + P3-18) — the M3.2 collection runner.
#
# 2026-12-27 (ADR 0039): this collection can no longer run. The container tests
# that wrote g1.json and g3.json went with the Linux container tier. The
# recorded evidence and its validator stand.
#
# Runs from the repo root on the Linux collection seat (odin's rsynced tree,
# under tools/fleet/fleet-lock.sh). The two G1/G3 legs are ordinary, always-on
# tests; what this adds is COLLECTION: the evidence JSON the rig emits when
# PROXENOS_SPIKE_EVIDENCE_DIR is set, renamed into the `M3.2-<host>-*`
# transcript convention beside the teed nextest output, and a sidecar
# recording what tree and toolchain produced the numbers (the M2.3 shape,
# `tools/gortyn-m23/write-run-sidecar.mjs` reused as-is).
# validate-m32-evidence.mjs --assemble turns these into the JSONL record and
# its default mode checks it; nothing here computes a verdict, and nothing
# here asserts a latency.
#
#   tools/gortyn-m32/run-m32.sh [out-dir]   # default: docs/prds/gortyn/results/transcripts
#
# Knobs (recorded in the sidecar):
#   PROXENOS_BASELINE_SAMPLES   G3 samples per leg                 (default 30)
#   PROXENOS_BASELINE_HEAD      the commit, for a tree without .git (odin's
#                               rsynced tree); PROXENOS_BASELINE_TREE_CLEAN
#                               (true|false) and PROXENOS_BASELINE_DIRTY (a
#                               JSON array of paths) likewise. All three are
#                               read from git when the tree has one.
#
# Properties carried over from run-baselines.sh:
#   1. A self-skip inside a green run FAILS the collection: the legs run
#      `--no-capture` (nextest hides a passing test's stderr) and any `skip:`
#      line in the teed output is a hard failure. `--no-fail-fast` so every
#      leg's output lands in the transcript.
#   2. Nothing is published until every leg passed and every expected
#      evidence file exists; a failed run keeps its staging directory (path
#      printed) for diagnosis.
#   3. The sidecar is installed last.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
cd "$repo_root"
sidecar="$repo_root/tools/gortyn-m23/write-run-sidecar.mjs"

out="${1:-docs/prds/gortyn/results/transcripts}"
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"
host="$(hostname -s)"
prefix="$out/M3.2-$host"

samples="${PROXENOS_BASELINE_SAMPLES:-30}"
if [[ -z "$samples" || "$samples" == *[!0-9]* ]] || ((10#$samples < 2)); then
  echo "error: PROXENOS_BASELINE_SAMPLES must be a decimal integer ≥ 2 (got $samples)" >&2
  exit 2
fi
samples=$((10#$samples))

js_runtime="$(command -v node || command -v bun || true)"
if [[ -z "$js_runtime" ]]; then
  echo "error: neither node nor bun on PATH (the sidecar needs one)" >&2
  exit 2
fi

stage="$(mktemp -d)"
finish() {
  local rc="$1"
  if [[ "$rc" == 0 ]]; then
    rm -rf "$stage"
  else
    echo "error: collection failed (exit $rc); its staging directory is retained for diagnosis: $stage" >&2
  fi
}
trap 'finish "$?"' EXIT
started="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
nextest_log="$stage/nextest.txt"

tree_identity="$stage/tree-identity.json"
"$js_runtime" "$sidecar" \
  --capture-tree "$tree_identity" \
  --fallback-head "${PROXENOS_BASELINE_HEAD:-unknown}" \
  --fallback-tree-clean "${PROXENOS_BASELINE_TREE_CLEAN:-unknown}" \
  --fallback-dirty "${PROXENOS_BASELINE_DIRTY:-[]}"

echo "== $host: the G1 + G3 legs at SAMPLES=$samples (evidence -> $stage) =="
# The perl strips the ANSI colour proxd's tracing writes, so the committed
# transcript is plain text.
set +e
PROXENOS_BASELINE_SAMPLES="$samples" \
PROXENOS_SPIKE_EVIDENCE_DIR="$stage" \
  cargo nextest run -p proxenos-daemon --no-capture --no-fail-fast \
    -E 'test(/^ssh_e2e::g1::/)' \
    2>&1 | perl -pe 's/\e\[[0-9;]*[A-Za-z]//g' | tee "$nextest_log"
statuses=("${PIPESTATUS[@]}")
set -e
for status in "${statuses[@]}"; do
  if [[ "$status" != 0 ]]; then
    echo "error: the collection pipeline exited $status — see the transcript above" >&2
    exit "$status"
  fi
done
if grep -n 'skip:' "$nextest_log"; then
  echo "error: a leg self-skipped inside a green run (above) — the collection is incomplete" >&2
  exit 1
fi
summary_line="$(grep -E '^\s*Summary' "$nextest_log" | tail -1 | sed 's/^[[:space:]]*//' || true)"

echo "== $host: collect =="
expected=(g1.json g3.json)
for f in "${expected[@]}"; do
  if [[ ! -s "$stage/$f" ]]; then
    echo "error: leg evidence missing: $stage/$f" >&2
    exit 1
  fi
done

case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) os="$(uname -s)" ;;
esac
kernel_v="$(uname -sr)"
rustc_v="$(rustc -V)"
nextest_v="$(cargo nextest --version | head -n 1)"
ssh_v="$(ssh -V 2>&1 | head -n 1)"
js_v="$("$js_runtime" --version | head -n 1) (${js_runtime##*/})"
: "${kernel_v:?uname -sr printed nothing}" "${rustc_v:?rustc -V printed nothing}" \
  "${nextest_v:?cargo nextest --version printed nothing}" "${ssh_v:?ssh -V printed nothing}"
"$js_runtime" "$sidecar" \
  --out "$stage/run.json" \
  --tree-identity "$tree_identity" \
  --host "$host" \
  --os "$os" \
  --kernel "$kernel_v" \
  --rustc "$rustc_v" \
  --cargo-nextest "$nextest_v" \
  --ssh "$ssh_v" \
  --js-runtime "$js_v" \
  --started "$started" \
  --ended "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  --samples "$samples" \
  --boots 1 \
  --nextest-summary "$summary_line" \
  --evidence-files "${expected[*]}"

# `--boots 1`: the M2.3 sidecar requires its boots knob ≥ 1; each M3.2 leg
# boots exactly one rig (one proxd), so 1 is also the true value.
# Publish only a complete set; the sidecar lands last.
rm -f "$prefix-run.json"
for f in "${expected[@]}"; do
  cp "$stage/$f" "$prefix-$f"
done
cp "$nextest_log" "$prefix-nextest.txt"
cp "$stage/run.json" "$prefix-run.json"

echo "== collected =="
ls -l "$prefix"-*
