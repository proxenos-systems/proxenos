#!/usr/bin/env bash
# byzantion/8.5 — the m85 capstone runner. Runs ON the Odin devbox, inside
# the synced fleet tree (see tools/fleet/README.md), and drives the recorded
# arms as the env-gated integration tests, one nextest invocation per arm,
# teeing per-arm transcripts and emitting the machine-checkable record
# docs/prds/byzantion/results/M8.5.jsonl (the spike-capstone schema —
# spikes/iroh-mesh/results/M7.4.jsonl is the shape reference).
#
# Deferred-never-masks-pass, MECHANIZED: an arm whose test self-skipped
# (a `skipping <test>` marker in its transcript) records status:"deferred",
# pass:false — a skip can never read as a pass. The two gate criteria
# (arm e) are operator-supplied and default to deferred:
#
#   tools/m85/run-odin.sh [--gate-hosted=pass|fail] [--gate-odin=pass|fail]
#
# Env (defaults match the Odin dev loop; see the phase-8 PRD Odin runbook):
#   PROXENOS_FIRECRACKER_BINARY                (~/fc-spike/bin/firecracker; that
#                                              spike VMM is v1.16.1, below the
#                                              daemon's v1.16.2 floor, so set this
#                                              to a fetch.sh output or the seat's
#                                              bundled VMM)
#   PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE  (~/fc-guest-out/proxenos-firecracker-guest.tar.zst)
#   PROXENOS_PREBUILT_BASE_IMAGE               (unset => the youki half of the
#                                              coexistence arm self-skips => DEFERRED)
#   M85_ENGINE=vllm|lmstudio                   (default vllm — the executor's call)
#   PROXENOS_LIVE_VLLM_MODEL / PROXENOS_LIVE_LMSTUDIO_MODEL
#                                              (unset => auto-detected from /v1/models)
#
# Warm the engine FIRST (the vLLM quadlet takes ~75 s; the in-test pool
# discovery window is 30 s) — the preflight polls /v1/models but will not
# start an engine for you.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
results_dir="${repo_root}/docs/prds/byzantion/results"
transcripts="${results_dir}/transcripts"
mkdir -p "$transcripts"

# ---- operator-supplied gate results (arm e) ---------------------------------
gate_hosted=""
gate_odin=""
for arg in "$@"; do
  case "$arg" in
    --gate-hosted=pass|--gate-hosted=fail) gate_hosted="${arg#*=}" ;;
    --gate-odin=pass|--gate-odin=fail) gate_odin="${arg#*=}" ;;
    *) echo "error: unknown arg $arg" >&2; exit 2 ;;
  esac
done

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
if [[ -z "${PROXENOS_PREBUILT_BASE_IMAGE:-}" && -f "$HOME/.cache/proxenos-base-image-real.tar.zst" ]]; then
  export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
fi
if [[ -z "${PROXENOS_PREBUILT_BASE_IMAGE:-}" ]]; then
  echo "warning: PROXENOS_PREBUILT_BASE_IMAGE unset — the youki half of the coexistence arm will DEFER." >&2
fi

engine="${M85_ENGINE:-vllm}"
case "$engine" in
  vllm)
    base_url="${PROXENOS_LIVE_VLLM_BASE_URL:-http://127.0.0.1:8000/v1}"
    model_var="PROXENOS_LIVE_VLLM_MODEL"
    export PROXENOS_LIVE_VLLM_TESTS=1
    flagship_test="live_fc_recipe_launch_claude_code_broker_vllm"
    ;;
  lmstudio)
    base_url="${PROXENOS_LIVE_LMSTUDIO_BASE_URL:-http://127.0.0.1:1234/v1}"
    model_var="PROXENOS_LIVE_LMSTUDIO_MODEL"
    export PROXENOS_LIVE_LMSTUDIO_TESTS=1
    flagship_test="live_fc_recipe_launch_claude_code_broker_lmstudio"
    ;;
  *) echo "error: M85_ENGINE must be vllm or lmstudio" >&2; exit 1 ;;
esac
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
  # First model id in the listing (bash+coreutils only — no jq dependency).
  detected="$(printf '%s' "$models_json" | tr ',' '\n' | grep -o '"id":"[^"]*"' | head -1 | cut -d'"' -f4)"
  [[ -n "$detected" ]] || { echo "error: could not auto-detect a model id; set ${model_var}" >&2; exit 1; }
  export "${model_var}=${detected}"
  echo ">> ${model_var} auto-detected: ${detected}"
fi

# ---- per-arm driver ----------------------------------------------------------
# run_arm <arm-id> <test-name> <marker...>: one nextest invocation, tee'd to
# transcripts/<arm-id>.log; pass = exit 0 AND every marker present AND no
# skip marker. A skip marker forces status=deferred (pass=false) regardless.
declare -a criteria=()
declare -a notes=()

json_escape() { printf '%s' "$1" | tr -d '\r' | sed 's/\\/\\\\/g; s/"/\\"/g'; }

run_arm() {
  local arm="$1" test="$2"; shift 2
  local log="${transcripts}/${arm}.log"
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

  # The recorded detail: the first transcript line matching each marker.
  local detail="" line
  for m in "$@"; do
    line="$(grep -F "$m" "$log" | head -1 || true)"
    [[ -n "$line" ]] && detail+="\"$(json_escape "$line")\","
  done
  detail="[${detail%,}]"

  criteria+=("{\"id\":\"M8.5.${arm}\",\"expected\":true,\"actual\":${pass},\"pass\":${pass},\"status\":\"${status}\"}")
  criteria+=("{\"id\":\"M8.5.${arm}_detail\",\"expected\":\"(recorded)\",\"actual\":{\"marker_lines\":${detail},\"transcript\":\"transcripts/${arm}.log\"},\"pass\":${pass},\"status\":\"${status}\"}")
}

# gate_criterion <arm-id> <pass|fail|""(deferred)>
gate_criterion() {
  local arm="$1" result="$2" pass=false status="deferred"
  if [[ "$result" == "pass" ]]; then pass=true; status="evaluated";
  elif [[ "$result" == "fail" ]]; then pass=false; status="evaluated";
  else notes+=("\"${arm}: DEFERRED — gate result not supplied (--${arm/_/-}=pass|fail)\""); fi
  criteria+=("{\"id\":\"M8.5.${arm}\",\"expected\":true,\"actual\":$([[ $status == deferred ]] && echo '"deferred"' || echo $pass),\"pass\":${pass},\"status\":\"${status}\"}")
}

cd "$repo_root"

# Arm (c): the typed refusals, hermetic (binary path stubbed by the test).
# byzantion/9.5 recast the first marker in lockstep with the test: supplying
# host paths no longer refuses `bad_request` (they realize as 9p shares), so
# that leg now proves the launch reached the tier check. The m85 evidence
# recorded in results/M8.5.jsonl is untouched — this runner is the live
# reproducer and tracks current behaviour.
run_arm "refusals" "fc_vm_floor_launch_refusals_bad_request_and_unavailable" \
  "Bind × floor reached the tier check: unavailable" \
  "tier-less VM-floor launch refused: unavailable"

# Arm (d): orphan-kill under a real daemon crash (the surviving VMM reaped).
run_arm "orphan_kill" "live_fc_daemon_restart_reconciles_orphan" \
  "ORPHAN-KILL" \
  "reason=daemon_restart"

# Arm (b): coexistence — micro-VM + youki container under one daemon.
run_arm "coexistence" "live_fc_coexists_with_youki_sandbox" \
  "COEXISTENCE" \
  "both served execs concurrently"

# Arm (a): the FLAGSHIP — seeded claude-code → FC sandbox → claude -p →
# daemon → the local engine, route.decided sandbox-attributed.
run_arm "flagship" "$flagship_test" \
  "(kind native_linux_vm)" \
  "npm install -g @anthropic-ai/claude-code OK" \
  "replied:" \
  "route.decided sandbox:"

# Arm (e): the two gates, operator-supplied.
gate_criterion "gate_hosted" "$gate_hosted"
gate_criterion "gate_odin" "$gate_odin"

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
record="{\"hypothesis\":\"M8.5\",\"run_id\":\"${run_id}\",\"host\":\"${host}\",\"firecracker_version\":\"$(json_escape "$fc_version")\",\"criteria\":[${criteria_json}],\"verdict\":\"${verdict}\",\"notes\":[${notes_json}]}"

printf '%s\n' "$record" >> "${results_dir}/M8.5.jsonl"
echo ""
echo ">> ${verdict} — record appended to docs/prds/byzantion/results/M8.5.jsonl"
echo ">> transcripts under docs/prds/byzantion/results/transcripts/"
