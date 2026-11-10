#!/usr/bin/env bash
# byzantion/9.6 — the Linux-arc close runner (FC writable-workspace flagship +
# the 9p-vs-tmpfs-vs-native benchmark). Runs ON the Odin devbox, inside the
# synced fleet tree (see tools/fleet/README.md), driving the two recorded arms
# as env-gated integration tests — one nextest invocation per arm, teeing
# per-arm transcripts and emitting docs/prds/byzantion/results/M9.6.jsonl (the
# M8.5 schema; tools/m85/run-odin.sh is the shape reference).
#
# Deferred-never-masks-pass, MECHANIZED: an arm whose test self-skipped (a
# `skipping <test>` marker in its transcript) records status:"deferred",
# pass:false — a skip can never read as a pass. 9.6 is a milestone (the Linux
# arc close), so the record carries only its two live deliverables (flagship +
# benchmark); the both-lane hermetic-gate attestation is a phase-close concern
# (9.10 + merge), not a per-milestone criterion.
#
#   tools/m96/run-odin.sh
#
# Env (defaults match the Odin dev loop; see the phase-9 PRD Odin runbook):
#   PROXENOS_FIRECRACKER_BINARY                (~/fc-spike/bin/firecracker; that
#                                              spike VMM is v1.16.1, below the
#                                              daemon's v1.16.2 floor, so set this
#                                              to a fetch.sh output or the seat's
#                                              bundled VMM)
#   PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE  (~/fc-guest-out/proxenos-firecracker-guest.tar.zst)
#   M96_ENGINE=vllm|lmstudio                   (default vllm — the flagship arm's engine)
#   PROXENOS_LIVE_VLLM_MODEL / PROXENOS_LIVE_LMSTUDIO_MODEL
#                                              (unset => auto-detected from /v1/models)
#
# Warm the engine FIRST (the vLLM quadlet takes ~75 s; the in-test pool
# discovery window is 30 s) — the preflight polls /v1/models but will not start
# an engine for you. The benchmark arm needs no engine (only the registry, for
# the npm warm) but shares the same guest-image + firecracker prerequisites, so
# it rides the same PROXENOS_LIVE_INTERNET_TESTS gate. Keep ~12 G free in /tmp
# and `pkill -f fc-spike/bin/firecracker` after an aborted run (a VMM survives
# its daemon by design).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
results_dir="${repo_root}/docs/prds/byzantion/results"
transcripts="${results_dir}/transcripts"
mkdir -p "$transcripts"

[[ $# -eq 0 ]] || { echo "error: this runner takes no args (the milestone record is the two live arms)" >&2; exit 2; }

# ---- preflight ---------------------------------------------------------------
FC_BIN="${PROXENOS_FIRECRACKER_BINARY:-$HOME/fc-spike/bin/firecracker}"
GUEST_IMG="${PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE:-$HOME/fc-guest-out/proxenos-firecracker-guest.tar.zst}"
[[ -x "$FC_BIN" ]] || { echo "error: firecracker binary not executable: $FC_BIN" >&2; exit 1; }
fc_version="$("$FC_BIN" --version | head -1)"
case "$fc_version" in
  *v1.16.*) ;;
  *) echo "error: firecracker version pin mismatch (want v1.16.x): $fc_version" >&2; exit 1 ;;
esac
[[ -f "$GUEST_IMG" ]] || { echo "error: FC guest image missing: $GUEST_IMG" >&2; exit 1; }
export PROXENOS_FIRECRACKER_BINARY="$FC_BIN"
# The daemon's probe is the one floor rule: a VMM it refuses (below v1.16.2)
# now fails the run instead of deferring every arm (rr-fc-version-floor-3).
export PROXENOS_REQUIRE_FIRECRACKER_TIER=1
export PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE="$GUEST_IMG"

engine="${M96_ENGINE:-vllm}"
case "$engine" in
  vllm)
    base_url="${PROXENOS_LIVE_VLLM_BASE_URL:-http://127.0.0.1:8000/v1}"
    model_var="PROXENOS_LIVE_VLLM_MODEL"
    export PROXENOS_LIVE_VLLM_TESTS=1
    ;;
  lmstudio)
    base_url="${PROXENOS_LIVE_LMSTUDIO_BASE_URL:-http://127.0.0.1:1234/v1}"
    model_var="PROXENOS_LIVE_LMSTUDIO_MODEL"
    export PROXENOS_LIVE_LMSTUDIO_TESTS=1
    ;;
  *) echo "error: M96_ENGINE must be vllm or lmstudio" >&2; exit 1 ;;
esac
# The workspace flagship is vLLM-only (the single seeded test name); LM Studio
# would need its own wrapper. Guard so a stray M96_ENGINE=lmstudio does not
# silently defer the flagship.
[[ "$engine" == "vllm" ]] || { echo "error: the 9.6 flagship test is vLLM-only; run with M96_ENGINE=vllm" >&2; exit 1; }
export PROXENOS_LIVE_INTERNET_TESTS=1

echo ">> engine preflight: ${engine} at ${base_url}/models (warm it first; ~120s of polling)"
models_json=""
for _ in $(seq 1 24); do
  if models_json="$(curl -fsS --max-time 5 "${base_url}/models" 2>/dev/null)"; then break; fi
  models_json=""
  sleep 5
done
[[ -n "$models_json" ]] || { echo "error: ${engine} not reachable at ${base_url}/models" >&2; exit 1; }
if [[ -z "${!model_var:-}" ]]; then
  detected="$(printf '%s' "$models_json" | tr ',' '\n' | grep -o '"id":"[^"]*"' | head -1 | cut -d'"' -f4)"
  [[ -n "$detected" ]] || { echo "error: could not auto-detect a model id; set ${model_var}" >&2; exit 1; }
  export "${model_var}=${detected}"
  echo ">> ${model_var} auto-detected: ${detected}"
fi

# ---- per-arm driver ----------------------------------------------------------
declare -a criteria=()
declare -a notes=()

json_escape() { printf '%s' "$1" | tr -d '\r' | sed 's/\\/\\\\/g; s/"/\\"/g'; }

run_arm() {
  local arm="$1" test="$2"; shift 2
  # Namespaced by milestone: a bare `<arm>.log` would clobber m85's
  # transcripts/flagship.log (the transcripts dir is shared across runners).
  local log="${transcripts}/M9.6-${arm}.log"
  echo ""
  echo ">> arm ${arm}: cargo nextest run -E 'test(${test})' --no-capture"
  set +e
  cargo nextest run -p proxenos-daemon --test integration -E "test(${test})" --no-capture 2>&1 | tee "$log"
  local rc=${PIPESTATUS[0]}
  set -e

  local status="evaluated" pass=true
  if grep -q "skipping ${test}" "$log"; then
    status="deferred"; pass=false
    notes+=("\"${arm}: DEFERRED — the test self-skipped (see transcripts/${arm}.log)\"")
  else
    [[ $rc -eq 0 ]] || pass=false
    local m
    for m in "$@"; do
      grep -qF "$m" "$log" || { pass=false; notes+=("\"${arm}: marker missing: $(json_escape "$m")\""); }
    done
  fi

  # The recorded detail: the first transcript line matching each marker. For
  # the bench arm these ARE the measured numbers (the BENCH_SUMMARY lines).
  local detail="" line
  for m in "$@"; do
    line="$(grep -F "$m" "$log" | head -1 || true)"
    [[ -n "$line" ]] && detail+="\"$(json_escape "$line")\","
  done
  detail="[${detail%,}]"

  criteria+=("{\"id\":\"M9.6.${arm}\",\"expected\":true,\"actual\":${pass},\"pass\":${pass},\"status\":\"${status}\"}")
  criteria+=("{\"id\":\"M9.6.${arm}_detail\",\"expected\":\"(recorded)\",\"actual\":{\"marker_lines\":${detail},\"transcript\":\"transcripts/M9.6-${arm}.log\"},\"pass\":${pass},\"status\":\"${status}\"}")
}

cd "$repo_root"

# Arm (flagship): the seeded VM-floor claude-code recipe launched WITH a 9p
# workspace share — Claude Code edits /workspace (observed host-side), npm
# install runs on the share (the ADR-0027 headline), route.decided attributed.
run_arm "flagship" "live_fc_recipe_launch_claude_code_workspace_rw" \
  "(kind native_linux_vm)" \
  "npm install -g @anthropic-ai/claude-code OK" \
  "WORKSPACE-RW: host observed edit" \
  "WORKSPACE-RW: npm install on the share OK" \
  "route.decided sandbox:"

# Arm (bench): the 9p-vs-tmpfs-vs-native wall-times. The BENCH_SUMMARY markers'
# recorded first-lines ARE the measured medians + ratios that feed the PRD
# close-text table and future/0049 §2's threshold.
run_arm "bench" "live_fc_workspace_bench_9p_tmpfs_native" \
  "BENCH_SUMMARY workload=repo_gen" \
  "BENCH_SUMMARY workload=git_status" \
  "BENCH_SUMMARY workload=edit_loop" \
  "BENCH_SUMMARY workload=npm_install" \
  "BENCH_META"

# ---- the record --------------------------------------------------------------
verdict="PASS"
for c in "${criteria[@]}"; do
  [[ "$c" == *'"pass":true'* ]] || verdict="PARTIAL"
done
notes+=("\"engine: ${engine} (${base_url}), model ${!model_var}\"")
notes+=("\"firecracker: $(json_escape "$fc_version")\"")

run_id="$(date +%s%N)-$$"
host="$(hostname -s)"
criteria_json="$(IFS=,; echo "${criteria[*]}")"
notes_json="$(IFS=,; echo "${notes[*]}")"
record="{\"hypothesis\":\"M9.6\",\"run_id\":\"${run_id}\",\"host\":\"${host}\",\"firecracker_version\":\"$(json_escape "$fc_version")\",\"criteria\":[${criteria_json}],\"verdict\":\"${verdict}\",\"notes\":[${notes_json}]}"

printf '%s\n' "$record" >> "${results_dir}/M9.6.jsonl"
echo ""
echo ">> ${verdict} — record appended to docs/prds/byzantion/results/M9.6.jsonl"
echo ">> transcripts under docs/prds/byzantion/results/transcripts/"
