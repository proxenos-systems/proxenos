#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/3.4 S9b — the M3.4 collection runner, one leg per invocation.
#
# 2026-12-27 (ADR 0039): the `g3` leg can no longer run. Its test needed the
# Linux container tier and went with it, so nextest selects nothing. The
# recorded evidence and its validator stand.
#
#   tools/gortyn-m34/run-m34.sh g3 [out-dir]
#       The G3 rig leg on the Linux collection seat (odin's rsynced tree,
#       under tools/fleet/fleet-lock.sh): runs
#       `ssh_e2e::g1::g3_brokered_sign_latency_vs_direct_upstream` — BOTH
#       postures in one test — with PROXENOS_SPIKE_EVIDENCE_DIR set, and
#       collects `M3.4-<host>-g3.json`, `-g3-nextest.txt`, `-g3-run.json`
#       (tools/gortyn-m23/write-run-sidecar.mjs reused as-is), `-g3-host.txt`
#       (the OS image + OpenSSH the numbers came from —
#       odin changed image at P0, so an anchor shift against M3.2's `off`
#       series may be the image, not the code), and the leg's m34 sidecar
#       `M3.4-g3-run.json` (leg "g3", claiming the four). The m33 runner's shape:
#       `--no-capture --no-fail-fast`, ANSI stripped, either self-skip shape
#       in a green run is a hard failure, nothing published until the leg
#       passed and the evidence exists, the sidecar installed last.
#       Knobs (recorded): PROXENOS_BASELINE_SAMPLES (default 30);
#       PROXENOS_BASELINE_HEAD / _TREE_CLEAN / _DIRTY for a tree without
#       .git (the FULL sha — the validator refuses an abbreviated head);
#       PROXENOS_PREBUILT_BASE_IMAGE passes through.
#
#   tools/gortyn-m34/run-m34.sh seat --leg <thor|odin> --test-client PATH
#       --state-dir DIR --since SEQ --until SEQ --head SHA --proxd-current SHORT
#       [--ssh TARGET] [--out DIR] --evidence FILE [--evidence FILE...]
#       A seat leg AFTER the hand-driven collection: harvests the seat's
#       audit log over `--since` (exclusive) .. `--until` (inclusive, REQUIRED:
#       every read appends rows of its own, so "to the end" is a moving
#       target) with harvest-m34.mjs (paged, all kinds, contiguous) into
#       `M3.4-<leg>-audit.jsonl`, copies the operator-supplied payloads
#       (`--evidence`: the driver record as `M3.4-<leg>-driver.json`, the
#       delete's second launch as `-driver-delete.json`, the recipe as
#       `-recipe.json`, the facts as `-facts.json`, thor's pre-arm
#       `-backends.json` — each named by its FINAL basename) into
#       the out dir, and writes the seat sidecar `M3.4-<leg>-run.json`
#       LAST: {leg, host, os, kernel, ssh, proxd_current, head, tree_clean,
#       dirty, started, ended, sequence_range, evidence_files}. `--head`
#       is the FULL sha of the promoted 3.4-branch bundle the seat runs
#       (`--proxd-current` its short form, the selfhost `current` link's
#       target); the validator requires the one to prefix the other.
#
# Neither leg computes a verdict. `validate-m34-evidence.mjs --assemble`
# turns the whole transcript set into the record line; the default mode
# re-derives and compares.
#
# The S9a trap, restated for the g3 leg: `scripts/gate.sh` never builds
# `proxenos-test-client`, so a hand-run daemon nextest after a CLI change
# tests the STALE sibling binary; the g3 leg needs no client, but the seat
# legs read the log THROUGH the client — build it from the collected head.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
cd "$repo_root"
sidecar="$repo_root/tools/gortyn-m23/write-run-sidecar.mjs"
harvest="$repo_root/tools/gortyn-m34/harvest-m34.mjs"

js_runtime="$(command -v node || command -v bun || true)"
if [[ -z "$js_runtime" ]]; then
  echo "error: neither node nor bun on PATH (the sidecar and the harvest need one)" >&2
  exit 2
fi

leg="${1:-}"
[[ -n "$leg" ]] && shift
case "$leg" in
  g3) ;;
  seat) ;;
  *) echo "usage: run-m34.sh g3 [out-dir] | run-m34.sh seat --leg <thor|odin> ..." >&2; exit 2 ;;
esac

stage="$(mktemp -d)"
# bash 3.2 (macOS /bin/bash) hands the EXIT trap `$?` = 0 after a failed
# `${x:?}` expansion, so a missing argument or an empty probe used to end
# the run "successfully" with nothing written. Success is therefore the
# flag each leg sets on its last line, never the status alone.
completed=0
finish() {
  local rc="$1"
  if [[ "$rc" == 0 && "$completed" == 1 ]]; then
    rm -rf "$stage"
  else
    [[ "$rc" == 0 ]] && rc=1
    echo "error: collection failed (exit $rc); its staging directory is retained for diagnosis: $stage" >&2
    exit "$rc"
  fi
}
trap 'finish "$?"' EXIT
started="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

if [[ "$leg" == g3 ]]; then
  out="${1:-docs/prds/gortyn/results/transcripts}"
  mkdir -p "$out"
  out="$(cd "$out" && pwd -P)"
  host="$(hostname -s)"
  prefix="$out/M3.4-$host-g3"
  samples="${PROXENOS_BASELINE_SAMPLES:-30}"
  if [[ -z "$samples" || "$samples" == *[!0-9]* ]] || ((10#$samples < 2)); then
    echo "error: PROXENOS_BASELINE_SAMPLES must be a decimal integer ≥ 2 (got $samples)" >&2
    exit 2
  fi
  samples=$((10#$samples))
  if [[ "$(uname -s)" != Linux ]]; then
    echo "error: the G3 leg is Linux-only (the container tier)" >&2
    exit 2
  fi
  nextest_log="$stage/nextest.txt"
  tree_identity="$stage/tree-identity.json"
  "$js_runtime" "$sidecar" \
    --capture-tree "$tree_identity" \
    --fallback-head "${PROXENOS_BASELINE_HEAD:-unknown}" \
    --fallback-tree-clean "${PROXENOS_BASELINE_TREE_CLEAN:-unknown}" \
    --fallback-dirty "${PROXENOS_BASELINE_DIRTY:-[]}"

  echo "== $host: the G3 leg, both postures, SAMPLES=$samples (evidence -> $stage) =="
  set +e
  PROXENOS_BASELINE_SAMPLES="$samples" \
  PROXENOS_SPIKE_EVIDENCE_DIR="$stage" \
    cargo nextest run -p proxenos-daemon --no-capture --no-fail-fast \
      -E 'test(/^ssh_e2e::g1::g3_brokered_sign_latency_vs_direct_upstream$/)' \
      2>&1 | perl -pe 's/\e\[[0-9;]*[A-Za-z]//g' | tee "$nextest_log"
  statuses=("${PIPESTATUS[@]}")
  set -e
  for status in "${statuses[@]}"; do
    if [[ "$status" != 0 ]]; then
      echo "error: the collection pipeline exited $status — see the transcript above" >&2
      exit "$status"
    fi
  done
  if grep -nE '^[[:space:]]*skip: |^skipping g[13]_' "$nextest_log"; then
    echo "error: the leg self-skipped inside a green run (above) — the collection is incomplete" >&2
    exit 1
  fi
  if ! grep -qE '^[[:space:]]*PASS \[' "$nextest_log"; then
    echo "error: no PASS line in the transcript (the filter matched nothing?)" >&2
    exit 1
  fi
  summary_line="$(grep -E '^\s*Summary' "$nextest_log" | tail -1 | sed 's/^[[:space:]]*//' || true)"
  if [[ ! -s "$stage/g3.json" ]]; then
    echo "error: leg evidence missing: $stage/g3.json" >&2
    exit 1
  fi
  if ! grep -q '"verdict_cost_p95_us"' "$stage/g3.json"; then
    echo "error: g3.json carries no on series (a pre-S9b test binary?)" >&2
    exit 1
  fi

  kernel_v="$(uname -sr)"
  rustc_v="$(rustc -V)"
  nextest_v="$(cargo nextest --version | head -n 1)"
  ssh_v="$(ssh -V 2>&1 | head -n 1)"
  js_v="$("$js_runtime" --version | head -n 1) (${js_runtime##*/})"
  image_v="$( (. /etc/os-release 2>/dev/null && printf '%s' "${PRETTY_NAME:-}${IMAGE_ID:+ }${IMAGE_ID:-}${IMAGE_VERSION:+ }${IMAGE_VERSION:-}") || true)"
  : "${kernel_v:?uname -sr printed nothing}" "${rustc_v:?rustc -V printed nothing}" \
    "${nextest_v:?cargo nextest --version printed nothing}" "${ssh_v:?ssh -V printed nothing}"
  printf '%s; %s; %s\n' "${image_v:-unknown image}" "$kernel_v" "$ssh_v" > "$stage/host.txt"
  "$js_runtime" "$sidecar" \
    --out "$stage/run.json" \
    --tree-identity "$tree_identity" \
    --host "$host" \
    --os linux \
    --kernel "$kernel_v" \
    --rustc "$rustc_v" \
    --cargo-nextest "$nextest_v" \
    --ssh "$ssh_v" \
    --js-runtime "$js_v" \
    --started "$started" \
    --ended "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
    --samples "$samples" \
    --boots 2 \
    --nextest-summary "$summary_line" \
    --evidence-files "g3.json"
  # `--boots 2`: the leg boots two rigs (off, then on) — two proxds.

  # The leg's m34 sidecar (leg "g3") claims the four files above in the
  # record's partition; the m23 sidecar is one of its payloads.
  head_full="$("$js_runtime" -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")).head))' "$tree_identity")"
  "$js_runtime" -e '
const [host, os, kernel, ssh, head, started, ended, files] = process.argv.slice(1);
process.stdout.write(JSON.stringify({ leg: "g3", host, os, kernel, ssh, proxd_current: head.slice(0, 7), head, tree_clean: true, dirty: [], started, ended, evidence_files: JSON.parse(files) }, null, 2) + "\n");
' "$host" "$image_v" "$kernel_v" "$ssh_v" "$head_full" "$started" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
    "[\"M3.4-$host-g3.json\",\"M3.4-$host-g3-host.txt\",\"M3.4-$host-g3-nextest.txt\",\"M3.4-$host-g3-run.json\"]" > "$stage/g3-run.json"

  rm -f "$out/M3.4-g3-run.json" "$prefix-run.json"
  cp "$stage/g3.json" "$prefix.json"
  cp "$stage/host.txt" "$prefix-host.txt"
  cp "$nextest_log" "$prefix-nextest.txt"
  cp "$stage/run.json" "$prefix-run.json"
  cp "$stage/g3-run.json" "$out/M3.4-g3-run.json"
  echo "== collected =="
  ls -l "$prefix"* "$out/M3.4-g3-run.json"
  completed=1
  exit 0
fi

# --- the seat leg -----------------------------------------------------------

seat_leg="" test_client="" state_dir="" since="" until_seq="" head="" proxd_current="" ssh_target="" out="docs/prds/gortyn/results/transcripts"
evidence=()
while (($#)); do
  case "$1" in
    --leg) seat_leg="${2:?}"; shift 2 ;;
    --test-client) test_client="${2:?}"; shift 2 ;;
    --state-dir) state_dir="${2:?}"; shift 2 ;;
    --since) since="${2:?}"; shift 2 ;;
    --until) until_seq="${2:?}"; shift 2 ;;
    --head) head="${2:?}"; shift 2 ;;
    --proxd-current) proxd_current="${2:?}"; shift 2 ;;
    --ssh) ssh_target="${2:?}"; shift 2 ;;
    --out) out="${2:?}"; shift 2 ;;
    --evidence) evidence+=("${2:?}"); shift 2 ;;
    *) echo "error: unknown argument $1" >&2; exit 2 ;;
  esac
done
case "$seat_leg" in thor|odin) ;; *) echo "error: --leg must be thor or odin" >&2; exit 2 ;; esac
: "${test_client:?--test-client is required}" "${state_dir:?--state-dir is required}" "${since:?--since is required}" "${until_seq:?--until is required}" \
  "${head:?--head is required}" "${proxd_current:?--proxd-current is required}"
if [[ ! "$since" =~ ^[0-9]+$ || ! "$until_seq" =~ ^[0-9]+$ || "$until_seq" -le "$since" ]]; then echo "error: --since and --until must be decimal sequences with --until > --since (got $since..$until_seq)" >&2; exit 2; fi
if [[ ! "$head" =~ ^[0-9a-f]{40}$ ]]; then echo "error: --head must be the FULL sha (got $head)" >&2; exit 2; fi
if [[ ${#proxd_current} -lt 7 || "$head" != "$proxd_current"* ]]; then echo "error: --proxd-current must be a >= 7-char prefix of --head" >&2; exit 2; fi
if ((${#evidence[@]} == 0)); then echo "error: at least one --evidence file (the driver record)" >&2; exit 2; fi
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"
prefix="M3.4-$seat_leg"

files=("$prefix-audit.jsonl")
for f in "${evidence[@]}"; do
  base="$(basename "$f")"
  if [[ ! -s "$f" ]]; then echo "error: evidence file missing or empty: $f" >&2; exit 2; fi
  if [[ "$base" != "$prefix-"* || "$base" == "$prefix-run.json" ]]; then
    echo "error: an evidence file must be named by its final M3.4-$seat_leg-* basename, never the sidecar: $base" >&2
    exit 2
  fi
  cp "$f" "$stage/$base"
  files+=("$base")
done

echo "== $seat_leg: harvest sequences $since (exclusive) .. $until_seq (inclusive) =="
harvest_args=(--test-client "$test_client" --state-dir "$state_dir" --since "$since" --until "$until_seq" --out "$stage/$prefix-audit.jsonl")
[[ -n "$ssh_target" ]] && harvest_args+=(--ssh "$ssh_target")
"$js_runtime" "$harvest" "${harvest_args[@]}"
first="$(head -n 1 "$stage/$prefix-audit.jsonl" | "$js_runtime" -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(0,"utf8")).sequence))')"
last="$(tail -n 1 "$stage/$prefix-audit.jsonl" | "$js_runtime" -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(0,"utf8")).sequence))')"

probe() { # $1 = command, run locally or on the seat
  if [[ -n "$ssh_target" ]]; then ssh -o BatchMode=yes "$ssh_target" "$1"; else /bin/sh -c "$1"; fi
}
# Each sub-probe may be absent on the other OS; the line always exits 0.
os_v="$(probe 'uname -s; (. /etc/os-release && printf " %s" "$PRETTY_NAME") 2>/dev/null; (sw_vers -productVersion 2>/dev/null | sed "s/^/ macOS /"); true' | tr '\n' ' ' | sed 's/ *$//')"
kernel_v="$(probe 'uname -sr')"
ssh_v="$(probe 'ssh -V 2>&1' | head -n 1)"
: "${os_v:?os probe printed nothing}" "${kernel_v:?kernel probe printed nothing}" "${ssh_v:?ssh probe printed nothing}"
files_json="$(printf '%s\n' "${files[@]}" | "$js_runtime" -e 'process.stdout.write(JSON.stringify(require("fs").readFileSync(0,"utf8").trim().split("\n")))')"
"$js_runtime" -e '
const [leg, host, os, kernel, ssh, proxd, head, started, ended, first, last, files] = process.argv.slice(1);
process.stdout.write(JSON.stringify({ leg, host: leg, os, kernel, ssh, proxd_current: proxd, head, tree_clean: true, dirty: [], started, ended, sequence_range: [Number(first), Number(last)], evidence_files: JSON.parse(files) }, null, 2) + "\n");
' "$seat_leg" "$seat_leg" "$os_v" "$kernel_v" "$ssh_v" "$proxd_current" "$head" "$started" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$first" "$last" "$files_json" > "$stage/$prefix-run.json"

rm -f "$out/$prefix-run.json"
for f in "${files[@]}"; do cp "$stage/$f" "$out/$f"; done
cp "$stage/$prefix-run.json" "$out/$prefix-run.json"
echo "== collected =="
ls -l "$out/$prefix"*
completed=1
