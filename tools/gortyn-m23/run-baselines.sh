#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.3 C10 (P2-13) — the local-baseline collection runner.
#
# Runs from the repo root on ONE host (thor, or odin's rsynced tree). Every
# leg is an ordinary, always-on test; what this adds is COLLECTION at the
# baseline knobs: the measurement JSON the rigs emit when
# PROXENOS_SPIKE_EVIDENCE_DIR is set, renamed into the `M2.3-<host>-*`
# transcript convention beside the teed nextest output, the two tool
# self-tests, and a sidecar recording what tree and toolchain produced the
# numbers. The JSONL record is hand-assembled from these (the M1.1-d
# precedent; tools/gortyn-m11/run-macos.sh is the shape); nothing here
# computes a verdict, and nothing here asserts a latency.
#
#   tools/gortyn-m23/run-baselines.sh [out-dir]   # default: docs/prds/gortyn/results/transcripts
#   tools/gortyn-m23/run-baselines.sh --self-test # hermetic pipeline accounting
#
# Knobs (all recorded in the sidecar):
#   PROXENOS_BASELINE_SAMPLES   dials per boot / samples per run   (default 30)
#   PROXENOS_BASELINE_BOOTS     G5 pairs booted = cold samples     (default 5)
#   PROXENOS_BASELINE_HEAD      the commit, for a tree without .git (odin's
#                               rsynced tree); PROXENOS_BASELINE_TREE_CLEAN
#                               (true|false) and PROXENOS_BASELINE_DIRTY (a
#                               JSON array of paths) likewise. All three are
#                               read from git when the tree has one.
#
# Two properties this runner exists to guarantee:
#   1. `proxenos-ssh` is BUILT before the e2e legs run. `cargo nextest run
#      -p proxenos-daemon` builds proxd, not the client; the rigs self-skip
#      when the client is not beside proxd (and after a discriminate splice
#      of a bin crate the stale binary is the one that gets measured). The
#      build is the fix; the `skip:` grep below is the backstop.
#   2. A self-skip inside a green run FAILS the collection. nextest hides a
#      passing test's stderr, so the legs run `--no-capture` (which also
#      serializes them — one test at a time is what a latency baseline wants
#      anyway) and any `skip:` line in the teed output is a hard failure.
set -euo pipefail

check_pipeline_statuses() {
  local label="$1"
  shift
  local index=0 status
  for status in "$@"; do
    if [[ "$status" != 0 ]]; then
      echo "error: $label pipeline stage $index exited $status" >&2
      return "$status"
    fi
    index=$((index + 1))
  done
}

pipeline_self_test() {
  local checks=0 failing statuses rc
  check_pipeline_statuses self-test 0 0 0
  checks=$((checks + 1))
  for failing in 0 1 2; do
    statuses=(0 0 0)
    statuses[failing]=17
    if check_pipeline_statuses self-test "${statuses[@]}" >/dev/null 2>&1; then
      echo "FAIL  pipeline stage $failing was ignored" >&2
      return 1
    else
      rc=$?
    fi
    if [[ "$rc" != 17 ]]; then
      echo "FAIL  pipeline stage $failing returned $rc, want 17" >&2
      return 1
    fi
    checks=$((checks + 1))
  done
  echo "run-baselines pipeline self-test: $checks checks, OK"
}

if [[ "${1:-}" == "--self-test" ]]; then
  pipeline_self_test
  exit 0
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
cd "$repo_root"

out="${1:-docs/prds/gortyn/results/transcripts}"
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"
host="$(hostname -s)"
prefix="$out/M2.3-$host"

samples="${PROXENOS_BASELINE_SAMPLES:-30}"
boots="${PROXENOS_BASELINE_BOOTS:-5}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
started="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

# The tree identity. A worktree's .git is a file and odin's rsynced tree has
# none at all, so `git` may be absent here; the caller then passes the
# commit and the porcelain flag it measured on the source host.
dirty_json="[]"
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  head_sha="$(git rev-parse HEAD)"
  dirty="$(git status --porcelain | awk '{ print $2 }')"
  if [[ -z "$dirty" ]]; then tree_clean=true; else tree_clean=false; fi
  # Paths only (never content): what the measured tree had on top of HEAD.
  dirty_json="[$(printf '%s\n' "$dirty" | awk 'NF { printf "%s\"%s\"", (n++ ? ", " : ""), $0 }')]"
else
  head_sha="${PROXENOS_BASELINE_HEAD:-unknown}"
  tree_clean="${PROXENOS_BASELINE_TREE_CLEAN:-\"unknown\"}"
  dirty_json="${PROXENOS_BASELINE_DIRTY:-[]}"
fi

js_runtime="$(command -v node || command -v bun || true)"
if [[ -z "$js_runtime" ]]; then
  echo "error: neither node nor bun on PATH (the G6 twin and the probe self-test need one)" >&2
  exit 2
fi

echo "== $host: build proxenos-ssh (the client the e2e legs drive; nextest builds proxd only) =="
cargo build -p proxenos-ssh

echo "== $host: baseline legs at SAMPLES=$samples BOOTS=$boots (evidence -> $stage) =="
# --no-capture: the rigs' `skip:` / `evidence:` lines are stderr of PASSING
# tests, which nextest would otherwise swallow; it also pins one test at a
# time. --no-fail-fast so every leg's output lands in the transcript. The
# perl strips the ANSI colour the two proxd children's tracing writes, so
# the committed transcript is plain text (the M1.1-d transcripts are).
set +e
PROXENOS_BASELINE_SAMPLES="$samples" \
PROXENOS_BASELINE_BOOTS="$boots" \
PROXENOS_SPIKE_EVIDENCE_DIR="$stage" \
PROXENOS_LIVE_SSH_TESTS=1 \
  cargo nextest run -p proxenos-daemon --no-capture --no-fail-fast \
    -E 'test(/grants::spike::g4_sampled|ssh_e2e::baselines::/)' \
    2>&1 | perl -pe 's/\e\[[0-9;]*[A-Za-z]//g' | tee "$prefix-baselines-nextest.txt"
nextest_statuses=("${PIPESTATUS[@]}")
set -e
if check_pipeline_statuses "baseline nextest → ANSI filter → tee" "${nextest_statuses[@]}"; then
  :
else
  pipeline_rc=$?
  echo "error: baseline collection failed — see $prefix-baselines-nextest.txt" >&2
  exit "$pipeline_rc"
fi
if grep -n 'skip:' "$prefix-baselines-nextest.txt"; then
  echo "error: a leg self-skipped inside a green run (above) — the collection is incomplete" >&2
  exit 1
fi
summary_line="$(grep -E '^\s*Summary' "$prefix-baselines-nextest.txt" | tail -1 | sed 's/^[[:space:]]*//' || true)"

echo "== $host: rtt-probe.mjs --self-test =="
set +e
"$js_runtime" tools/gortyn-m23/rtt-probe.mjs --self-test 2>&1 | tee "$prefix-probe-self-test.txt"
probe_statuses=("${PIPESTATUS[@]}")
set -e
check_pipeline_statuses "RTT self-test → tee" "${probe_statuses[@]}"

echo "== $host: scan-ssh-exposure.sh --self-test =="
set +e
tools/fleet/scan-ssh-exposure.sh --self-test 2>&1 | tee "$prefix-scan-self-test.txt"
scanner_statuses=("${PIPESTATUS[@]}")
set -e
check_pipeline_statuses "scanner self-test → tee" "${scanner_statuses[@]}"

echo "== $host: collect =="
# Every leg emits exactly one file; a missing one means a leg ran without
# recording, which is the same failure as a skip.
expected=(
  g5.json
  g4-delivery.json
  g4-run-a-install-wake.json
  g4-run-b-tick-backstop.json
  g6-local.json
  g6-rtt-samples.jsonl
  g6-rtt-phases.jsonl
)
for f in "${expected[@]}"; do
  if [[ ! -s "$stage/$f" ]]; then
    echo "error: leg evidence missing: $stage/$f" >&2
    exit 1
  fi
  cp "$stage/$f" "$prefix-$f"
done

case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) os="$(uname -s)" ;;
esac
cat >"$prefix-run.json" <<JSON
{
  "leg": "run",
  "host": "$host",
  "os": "$os",
  "kernel": "$(uname -sr)",
  "head": "$head_sha",
  "tree_clean": $tree_clean,
  "dirty": $dirty_json,
  "rustc": "$(rustc -V)",
  "cargo_nextest": "$(cargo nextest --version | head -1)",
  "ssh": "$(ssh -V 2>&1)",
  "js_runtime": "$("$js_runtime" --version 2>&1 | head -1) ($(basename "$js_runtime"))",
  "started": "$started",
  "ended": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "knobs": {
    "PROXENOS_BASELINE_SAMPLES": $samples,
    "PROXENOS_BASELINE_BOOTS": $boots,
    "PROXENOS_LIVE_SSH_TESTS": "1",
    "nextest": "--no-capture --no-fail-fast (one test at a time)"
  },
  "nextest_summary": "$summary_line",
  "legs": ["g5", "g4-delivery", "g4-run-a-install-wake", "g4-run-b-tick-backstop", "g6-local"]
}
JSON

echo "== collected =="
ls -l "$prefix"-*
