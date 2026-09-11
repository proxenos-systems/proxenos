#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/3.3 S8b (P3-32b) — the M3.3 collection runner: ONE VM tier per host.
#
# Runs from the repo root on the collection seat. The tier is the host's:
#   Darwin (thor, Apple Silicon) — the AVF leg: PROXENOS_LIVE_AVF_TESTS=1 and
#     `ssh_e2e::g1_macos::g1_avf_clone_push_refusal_and_revocation` (the
#     harness ad-hoc-signs proxd; the guest image is the one proxd embeds —
#     build with PROXENOS_PREBUILT_MACOS_GUEST_IMAGE UNSET after an image
#     change); evidence `g1-avf.json`.
#   Linux (odin) — the Firecracker leg:
#     `ssh_e2e::g1::g1_firecracker_clone_push_refusal_and_revocation`;
#     evidence `g1-firecracker.json`. REQUIRES in the environment
#     PROXENOS_FIRECRACKER_BINARY (the VMM) and
#     PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE (the P3-31 guest archive —
#     a BUILD-time embed, so the test binary relinks; never set it for a
#     gate run: the embedded image's unpack is the ENOSPC trap); an absent
#     embed is a self-skip, which this runner turns into a hard failure.
#     PROXENOS_PREBUILT_BASE_IMAGE passes through if set (the base-image
#     cache; the leg itself boots no container). Run under
#     tools/fleet/fleet-lock.sh on odin's rsynced tree, which has no .git —
#     pass PROXENOS_BASELINE_HEAD=<sha> PROXENOS_BASELINE_TREE_CLEAN=true
#     (the tree must equal that commit).
# What this adds over the test is COLLECTION (the run-m32.sh shape): the
# evidence JSON the rig emits under PROXENOS_SPIKE_EVIDENCE_DIR, renamed
# into the `M3.3-<host>-*` transcript convention beside the teed nextest
# output, and the M2.3 run sidecar (tools/gortyn-m23/write-run-sidecar.mjs
# reused as-is) recording the tree and toolchain. validate-m33-evidence.mjs
# --assemble turns BOTH hosts' transcripts into the one record line and its
# default mode checks it; nothing here computes a verdict.
#
#   tools/gortyn-m33/run-m33.sh [out-dir]   # default: docs/prds/gortyn/results/transcripts
#
# Knobs (recorded in the sidecar): PROXENOS_BASELINE_HEAD /
# PROXENOS_BASELINE_TREE_CLEAN (true|false) / PROXENOS_BASELINE_DIRTY (a JSON
# array) for a tree without .git; read from git when the tree has one. The
# sidecar's samples knob is NOT a knob here: there is no G3 leg on a VM tier,
# and the in-guest holder's timed loop is the rig's constant
# (`HOLDER_G3_SAMPLES` in ssh_e2e/g1.rs, 10) — the sidecar records that
# count and the validator checks the evidence agrees, so a rig that changes
# the constant without this runner is a red, not a silent drift.
#
# Properties carried over from run-m32.sh / run-baselines.sh:
#   1. A self-skip inside a green run FAILS the collection: the leg runs
#      `--no-capture` and either self-skip shape in the teed output — the
#      rig's `skip: <test>: <reason>` or a VM launch helper's
#      `skipping <test>: LaunchRecipe failed …` — is a hard failure. NOT a
#      bare `skip`: proxd's own "skipping backend probe" WARN would match.
#   2. Nothing is published until the leg passed and the evidence file
#      exists; a failed run keeps its staging directory (path printed).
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
prefix="$out/M3.3-$host"

# The in-guest holder's observation count (ssh_e2e/g1.rs HOLDER_G3_SAMPLES).
samples=10

case "$(uname -s)" in
  Darwin)
    os=macos
    tier=avf
    evidence=g1-avf.json
    filter='test(/^ssh_e2e::g1_macos::g1_avf_clone_push_refusal_and_revocation$/)'
    export PROXENOS_LIVE_AVF_TESTS=1
    ;;
  Linux)
    os=linux
    tier=firecracker
    evidence=g1-firecracker.json
    filter='test(/^ssh_e2e::g1::g1_firecracker_clone_push_refusal_and_revocation$/)'
    for v in PROXENOS_FIRECRACKER_BINARY PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE; do
      if [[ -z "${!v:-}" ]]; then
        echo "error: $v must be set for the Firecracker leg (see the header)" >&2
        exit 2
      fi
      if [[ ! -s "${!v}" ]]; then
        echo "error: $v names a missing or empty file: ${!v}" >&2
        exit 2
      fi
    done
    ;;
  *) echo "error: no M3.3 leg for $(uname -s)" >&2; exit 2 ;;
esac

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

echo "== $host: the G1 $tier leg (evidence -> $stage) =="
# The perl strips the ANSI colour proxd's tracing writes, so the committed
# transcript is plain text.
set +e
PROXENOS_SPIKE_EVIDENCE_DIR="$stage" \
  cargo nextest run -p proxenos-daemon --no-capture --no-fail-fast \
    -E "$filter" \
    2>&1 | perl -pe 's/\e\[[0-9;]*[A-Za-z]//g' | tee "$nextest_log"
statuses=("${PIPESTATUS[@]}")
set -e
for status in "${statuses[@]}"; do
  if [[ "$status" != 0 ]]; then
    echo "error: the collection pipeline exited $status — see the transcript above" >&2
    exit "$status"
  fi
done
if grep -nE '^[[:space:]]*skip: |^skipping g1_' "$nextest_log"; then
  echo "error: the leg self-skipped inside a green run (above) — the collection is incomplete" >&2
  exit 1
fi
if ! grep -qE '^[[:space:]]*PASS \[' "$nextest_log"; then
  echo "error: no PASS line in the transcript (the filter matched nothing?)" >&2
  exit 1
fi
summary_line="$(grep -E '^\s*Summary' "$nextest_log" | tail -1 | sed 's/^[[:space:]]*//' || true)"

echo "== $host: collect =="
if [[ ! -s "$stage/$evidence" ]]; then
  echo "error: leg evidence missing: $stage/$evidence" >&2
  exit 1
fi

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
  --evidence-files "$evidence"

# `--boots 1`: the leg boots exactly one VM (one proxd, one sandbox), the
# M2.3 sidecar's knob floor and the true value. Publish only a complete
# set; the sidecar lands last.
rm -f "$prefix-run.json"
cp "$stage/$evidence" "$prefix-$evidence"
cp "$nextest_log" "$prefix-nextest.txt"
cp "$stage/run.json" "$prefix-run.json"

echo "== collected =="
ls -l "$prefix"-*
