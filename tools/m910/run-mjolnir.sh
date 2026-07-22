#!/usr/bin/env bash
# byzantion/9.10 -- the recorded VHDX brokered-flagship runner (the phase-9 Windows
# MERGE GATE). Runs ON THE MAC, driving Mjolnir over tools/fleet/win-pwsh (the
# m99/m98/m74 idiom): builds proxd + the HCS helper + the daemon e2e test with the
# EMBEDDED VHDX guest archive, runs the ONE brokered LM Studio flagship
# (`windows_daemon_brokered_flagship_lmstudio`) on Mjolnir with plain `cargo test`
# (no cargo-nextest there), scp's the transcript back (CRLF + ANSI stripped), greps
# the markers, and appends ONE record to docs/prds/byzantion/results/M9.10.jsonl
# (the M9.9/M9.6/M8.5 schema).
#
# The flagship (M12.6b's test, re-pointed at the VHDX guest by byzantion/9.10 --
# workspace-only, model-driven edit): register LM Studio (keyless, local) -> the
# daemon's own probe discovers the unclassified pool (NO class override) -> launch
# the seeded `claude-code` recipe UNEDITED (/workspace is a vp9fs share of a host
# TempDir; /harness stays guest tmpfs -- `launch_realization`'s Windows arm) ->
# `claude -p --permission-mode acceptEdits` EDITS /workspace/flagship.txt -> the
# edit is observed HOST-SIDE through the vp9fs backing dir -> route.decided is
# sandbox-attributed to the LM Studio pool via the seeded `Any` alias.
#
# THE RUN VEHICLE (resolved empirically 2026-07-22, the DPAPI/token matrix):
#   - The test spawns its OWN privileged helper as a CHILD (spawn_helper_and_proxd),
#     so the helper inherits the cargo-test process token: HcsCreateComputeSystem
#     needs a HIGH-INTEGRITY token. The Mjolnir SSH session is ELEVATED (Mandatory
#     Label\High, S-1-16-12288) -> HCS create succeeds DIRECTLY (S1-proven; no
#     SYSTEM helper task, unlike the m74 capstone's separately-launched seat).
#   - proxd's startup backend doctor (un-skipped since byzantion/7.2) probes the
#     Credential Manager, which a key-based SSH session (session 0, non-interactive)
#     CANNOT reach (Win32 1312 -- the 7.2 DPAPI matrix, re-confirmed live). This
#     flagship is KEYLESS (local LM Studio), so the doctor's credential-store check
#     attests nothing it proves; the run sets PROXENOS_SKIP_BACKEND_DOCTOR=1 (proxd
#     INHERITS the test env -- spawn_helper_and_proxd does not env_clear). This is
#     exactly how the ORIGINAL M12.6b flagship ran (the harness skip was retired
#     only at 7.2, for the m74 capstone's interactive-token doctor proof). DPAPI
#     custody is proven separately (7.2 + M7.4). Recorded in the JSONL notes.
#
# Prerequisites (the PRD 9.10 spec + the Mjolnir runbook, phase-7 PRD):
#   - the VHDX guest ARCHIVE staged on Mjolnir at $M910_ARCHIVE (built on Odin via
#     assets/windows-guest/build.sh -> tar.zst). Read at BUILD time by the build
#     user (dustin) and include_bytes!'d into proxd -- so NO runtime vmwp icacls
#     grant (the embed is not an env-pointed runtime file, unlike m98/m99's kernel/
#     rootdisk, which the VM process opens as S-1-5-83-0).
#   - the branch pushed; the Mjolnir checkout reset to it (the preflight VERIFIES
#     the HEAD match but never resets for you -- never pull, never commit on Mjolnir).
#   - an ELEVATED SSH session (the Mjolnir default; vmcompute is auto-start).
#   - LM Studio serving the model under test at >= ~24k context: `lms server start &&
#     lms load qwen/qwen3.5-9b -c 40960 -y`. The flagship SCOPES its registration to
#     that model (model_filter, windows_daemon_e2e.rs), so OTHER downloaded models are
#     fine -- no manual set-aside. qwen3.5-9b is the canonical Mjolnir flagship model
#     (M12.6b/m74): it handles this tool-use edit (a simple single-file write) AND
#     finishes Claude Code's agentic loop well within the 300s exec wall (the whole
#     flagship runs ~145s). A bigger model (qwen3.6-35b-a3b) is more capable but TOO
#     SLOW on Mjolnir's Strix Halo iGPU: prompt-processing Claude Code's ~20k-token
#     context blows the 300s budget (measured 2026-07-22 -- claude -p exited 1 at
#     298.79s, empty output). LM Studio's default 8k context 500s every request.
#   - the Bitwarden SSH agent unlocked (a silent auth failure looks like a hang).
# Everything sent through win-pwsh is ASCII-ONLY (the UTF-16LE re-encode trap).
# A panicking test leaks proxd/vmwp/helper orphans; the preflight LISTS them (never
# auto-kills -- a live vmwp may be a real VM) so you can Stop-Process by pid.
#
#   tools/m910/run-mjolnir.sh
#
# Env (all optional; forward-slash Windows paths):
#   M910_WIN_REPO          (C:/Users/dustin/workspace/proxenos)
#   M910_ARCHIVE           (C:/Users/Public/proxenos-windows-guest-archive/proxenos-windows-guest.tar.zst)
#   M910_LOG_DIR           (C:/Users/dustin/m910-logs)
#   M910_LMSTUDIO_MODEL    (qwen/qwen3.6-35b-a3b)
#   M910_LMSTUDIO_BASE_URL (http://127.0.0.1:1234/v1)
#   M910_ARCHIVE_SHA256    (the Odin pin; verified if set)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
results_dir="${repo_root}/docs/prds/byzantion/results"
transcripts="${results_dir}/transcripts"
mkdir -p "$transcripts"
win_pwsh="${here}/../fleet/win-pwsh"
[[ -x "$win_pwsh" ]] || { echo "error: ${win_pwsh} missing or not executable" >&2; exit 1; }

[[ $# -eq 0 ]] || { echo "error: this runner takes no args (the milestone record is the one flagship arm)" >&2; exit 2; }

# The scp host must match win-pwsh's (it sources fleet.env itself).
env_file="${here}/../fleet/fleet.env"
# shellcheck disable=SC1090
[[ -f "$env_file" ]] && source "$env_file"
WIN_HOST="${FLEET_WIN_HOST:-mjolnir}"

M910_WIN_REPO="${M910_WIN_REPO:-C:/Users/dustin/workspace/proxenos}"
M910_ARCHIVE="${M910_ARCHIVE:-C:/Users/Public/proxenos-windows-guest-archive/proxenos-windows-guest.tar.zst}"
M910_LOG_DIR="${M910_LOG_DIR:-C:/Users/dustin/m910-logs}"
M910_LMSTUDIO_MODEL="${M910_LMSTUDIO_MODEL:-qwen/qwen3.5-9b}"
M910_LMSTUDIO_BASE_URL="${M910_LMSTUDIO_BASE_URL:-http://127.0.0.1:1234/v1}"
# The Odin build pin (114,778,039 B). Overridable; verified iff set.
M910_ARCHIVE_SHA256="${M910_ARCHIVE_SHA256:-4063af8b92cacbaf81a156965afda4f359ad647dff3626e310c9f8380a9f002b}"

# Backslash forms for PowerShell/cmd (build.rs env + `cmd /d cd` want them).
repo_bs="${M910_WIN_REPO//\//\\}"
archive_bs="${M910_ARCHIVE//\//\\}"
log_bs="${M910_LOG_DIR//\//\\}"
# The native probe origin (strip the OpenAI-compat `/v1` suffix; the LmStudioAdapter
# hits {origin}/api/v1/models) -- used by the one-generative-pool preflight guard.
lmstudio_origin="${M910_LMSTUDIO_BASE_URL%/v1}"

# CRLF + ANSI strip before any matching (the m74/m98/m99 idiom: the seat colors
# key=value pairs with separate ANSI runs, breaking contiguous matching).
clean() { tr -d '\r' < "$1" | sed -E $'s/\x1b\\[[0-9;]*[A-Za-z]//g'; }
json_escape() { printf '%s' "$1" | tr -d '\r' | sed 's/\\/\\\\/g; s/"/\\"/g'; }

# ---- local preflight ---------------------------------------------------------
local_head="$(git -C "$repo_root" rev-parse HEAD)"
if [[ -n "$(git -C "$repo_root" status --porcelain)" ]]; then
  echo ">> WARNING: local tree is dirty; Mjolnir runs the PUSHED branch (sync is git-based, never rsync)" >&2
fi
echo ">> local HEAD: ${local_head}"

# ---- remote preflight --------------------------------------------------------
preflight_log="$(mktemp "${TMPDIR:-/tmp}/m910-preflight.XXXXXX")"
echo ">> remote preflight on ${WIN_HOST}"
set +e
# PIPESTATUS[0]: the pipeline's rc must be win-pwsh's (the remote rc), not tee's.
"$win_pwsh" <<EOF | tee "$preflight_log"
\$ErrorActionPreference = 'Stop'
\$build = [System.Environment]::OSVersion.Version.Build
if (\$build -lt 17763) { Write-Output "PREFLIGHT-FAIL: build \$build below 17763 (no HCS UVM)"; exit 1 }
Write-Output "PREFLIGHT: host=\$env:COMPUTERNAME build=\$build"
# The elevated-token check: the test's child helper needs a high-integrity token
# for HcsCreateComputeSystem (a LIMITED token fails hr=0x8037011b).
\$id = [Security.Principal.WindowsIdentity]::GetCurrent()
\$pr = New-Object Security.Principal.WindowsPrincipal(\$id)
if (-not \$pr.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  Write-Output "PREFLIGHT-FAIL: SSH session is NOT elevated (HcsCreateComputeSystem will fail 0x8037011b)"; exit 1
}
Write-Output "PREFLIGHT: token=elevated/high-integrity"
\$head = (git -C '$repo_bs' rev-parse HEAD | Out-String).Trim()
Write-Output "PREFLIGHT: repo-head=\$head"
# The embedded guest archive (read at build time; no runtime icacls).
if (-not (Test-Path '$archive_bs')) { Write-Output "PREFLIGHT-FAIL: staged archive missing: $archive_bs"; exit 1 }
\$fi = Get-Item '$archive_bs'
\$h = (Get-FileHash -Algorithm SHA256 '$archive_bs').Hash.ToLower()
Write-Output "PREFLIGHT: archive size=\$(\$fi.Length) sha256=\$h"
# vmcompute must be up for HCS.
\$svc = Get-Service vmcompute -ErrorAction SilentlyContinue
if (\$svc.Status -ne 'Running') { Write-Output "PREFLIGHT-FAIL: vmcompute not Running (status=\$(\$svc.Status))"; exit 1 }
Write-Output "PREFLIGHT: vmcompute=Running"
# LM Studio: server up + the model loaded (the probe hits the native /api/v1/models).
# The lms CLI writes its status to STDERR; under 'Stop', PowerShell 5.1 escalates a
# native command's stderr write to a terminating error even with 2>&1 -- toggle to
# 'Continue' across the two lms calls (the explicit -match guards carry the checks).
\$ErrorActionPreference = 'Continue'
\$srv = (& lms server status 2>&1 | Out-String)
\$ps = (& lms ps 2>&1 | Out-String)
\$ErrorActionPreference = 'Stop'
if (\$srv -notmatch 'running') { Write-Output "PREFLIGHT-FAIL: LM Studio server not running (lms server start)"; exit 1 }
Write-Output "PREFLIGHT: lmstudio-server=running"
if (\$ps -notmatch [regex]::Escape('$M910_LMSTUDIO_MODEL')) {
  Write-Output "PREFLIGHT-WARN: model '$M910_LMSTUDIO_MODEL' not in 'lms ps' (load it with >= ~24k ctx: lms load $M910_LMSTUDIO_MODEL -c 40960 -y)"
} else {
  Write-Output "PREFLIGHT: lmstudio-model '$M910_LMSTUDIO_MODEL' loaded"
}
# Downloaded generative models (informational): the LM Studio probe lists ALL
# DOWNLOADED generative models (not loaded-only -- confirmed 2026-07-22), but the
# flagship SCOPES its registration to the model under test (model_filter,
# windows_daemon_e2e.rs), so multiple downloaded LLMs no longer create competing
# pools -- the router's pick stays deterministic. We only assert the named model is
# actually downloaded (else the filter matches nothing and no pool is discovered).
\$gen = @(((Invoke-WebRequest -Uri '$lmstudio_origin/api/v1/models' -TimeoutSec 15 -UseBasicParsing).Content | ConvertFrom-Json).models | Where-Object { \$_.type -eq 'llm' -or \$_.type -eq 'vlm' })
Write-Output ("PREFLIGHT: generative-models-downloaded=" + \$gen.Count + " [" + ((\$gen | ForEach-Object { \$_.key }) -join ', ') + "] (flagship scopes to '$M910_LMSTUDIO_MODEL')")
if (-not (\$gen | Where-Object { \$_.key -eq '$M910_LMSTUDIO_MODEL' })) {
  Write-Output "PREFLIGHT-FAIL: model under test '$M910_LMSTUDIO_MODEL' not in LM Studio's downloaded models (model_filter would match nothing -> no pool)"
  exit 1
}
New-Item -ItemType Directory -Force -Path '$log_bs' | Out-Null
\$orphans = Get-Process -Name vmwp,proxd,proxenos-hcs-helper -ErrorAction SilentlyContinue
if (\$orphans) {
  Write-Output "PREFLIGHT-WARN: leftover vmwp/proxd/helper processes (Stop-Process by pid before a re-run if they are strays):"
  \$orphans | ForEach-Object { Write-Output ("PREFLIGHT-WARN:   " + \$_.Name + " pid=" + \$_.Id) }
}
exit 0
EOF
rc=${PIPESTATUS[0]}
set -e
[[ $rc -eq 0 ]] || { echo "error: remote preflight failed (rc=$rc); see above" >&2; exit 1; }

remote_head="$(grep -o 'PREFLIGHT: repo-head=[0-9a-f]*' "$preflight_log" | head -1 | cut -d= -f2)"
if [[ "$remote_head" != "$local_head" ]]; then
  echo "error: Mjolnir checkout HEAD (${remote_head:-unparsed}) != local HEAD (${local_head})." >&2
  echo "  Fix (on Mjolnir; NEVER automated): git -C ${M910_WIN_REPO} fetch && git -C ${M910_WIN_REPO} reset --hard origin/byzantion/phase-9" >&2
  exit 1
fi
archive_sha="$(grep -o 'PREFLIGHT: archive size=[0-9]* sha256=[0-9a-f]*' "$preflight_log" | head -1 | grep -o 'sha256=[0-9a-f]*' | cut -d= -f2)"
win_build="$(grep -o 'PREFLIGHT: host=[^ ]* build=[0-9]*' "$preflight_log" | head -1 | grep -o 'build=[0-9]*' | cut -d= -f2)"
# tr, not ${var,,}: the Mac's stock bash is 3.2 (no case expansion).
lower() { printf '%s' "$1" | tr '[:upper:]' '[:lower:]'; }
if [[ -n "${M910_ARCHIVE_SHA256:-}" && "$archive_sha" != "$(lower "$M910_ARCHIVE_SHA256")" ]]; then
  echo "error: staged archive sha (${archive_sha}) != pin (${M910_ARCHIVE_SHA256}) -- a stale archive would embed the wrong guest" >&2
  exit 1
fi

# ---- build (proxd+helper+test with the EMBEDDED VHDX archive) -----------------
# The embed env must be set for BOTH the --no-run build and the run (build.rs's
# `rerun-if-env-changed` would otherwise re-embed an EMPTY image on the run step and
# silently disable the Windows backend). Set it identically everywhere.
echo ">> building proxd + helper + daemon e2e test on ${WIN_HOST} (embedded VHDX; log: ${M910_LOG_DIR}/build.log)"
set +e
"$win_pwsh" <<EOF
\$env:PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE = '$archive_bs'
cmd /c "cd /d $repo_bs && cargo build -p proxenos-hcs-helper > $log_bs\\build.log 2>&1 && cargo test -p proxenos-daemon --test integration --no-run >> $log_bs\\build.log 2>&1"
exit \$LASTEXITCODE
EOF
rc=$?
set -e
if [[ $rc -ne 0 ]]; then
  scp -q "${WIN_HOST}:${M910_LOG_DIR}/build.log" "${transcripts}/M9.10-build-failed.log" || true
  echo "error: remote build failed (rc=$rc); see ${transcripts}/M9.10-build-failed.log" >&2
  exit 1
fi

# ---- the flagship arm --------------------------------------------------------
declare -a criteria=()
declare -a notes=()
arm=flagship
test=windows_daemon_brokered_flagship_lmstudio
log="${transcripts}/M9.10-${arm}.log"
echo ""
echo ">> arm ${arm}: cargo test ${test} -- --nocapture (on ${WIN_HOST}; ~5-10 min: boot + npm install + claude -p edit)"
set +e
"$win_pwsh" <<EOF
\$env:PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE = '$archive_bs'
\$env:PROXENOS_RUN_WINDOWS_DAEMON_E2E = '1'
\$env:PROXENOS_LIVE_INTERNET_TESTS = '1'
\$env:PROXENOS_LIVE_LMSTUDIO_TESTS = '1'
\$env:PROXENOS_LIVE_LMSTUDIO_MODEL = '$M910_LMSTUDIO_MODEL'
\$env:PROXENOS_LIVE_LMSTUDIO_BASE_URL = '$M910_LMSTUDIO_BASE_URL'
# KEYLESS flagship on a DPAPI-dead SSH session: skip the credential-store doctor
# (proxd inherits this; spawn_helper_and_proxd does not env_clear). See the header.
\$env:PROXENOS_SKIP_BACKEND_DOCTOR = '1'
cmd /c "cd /d $repo_bs && cargo test -p proxenos-daemon --test integration $test -- --nocapture > $log_bs\\M9.10-$arm.log 2>&1"
exit \$LASTEXITCODE
EOF
DRIVE_RC=$?
set -e
scp -q "${WIN_HOST}:${M910_LOG_DIR}/M9.10-${arm}.log" "${log}.raw"
clean "${log}.raw" > "$log"
rm -f "${log}.raw"
echo ">> arm ${arm}: remote rc=${DRIVE_RC}; transcript ${log}"

# ---- evaluate ----------------------------------------------------------------
# The flagship's own eprintln markers (windows_daemon_e2e::run_brokered_flagship).
# A self-skip (any opt-in unset) prints "skipping windows brokered flagship" and
# returns Ok -- record deferred, never a masked pass (the m98/m99 idiom).
declare -a markers=(
  "npm install completed over the CONNECT egress"
  "broker env translated in-guest"
  "WORKSPACE-RW host observed edit"
  "alias proxenos/default -> LM Studio pool"
  "test result: ok"
)
status="evaluated" pass=true
if grep -qF "skipping windows brokered flagship" "$log"; then
  status="deferred"; pass=false
  notes+=("\"${arm}: DEFERRED -- the test self-skipped (an opt-in env var was unset; see transcripts/M9.10-${arm}.log)\"")
else
  [[ $DRIVE_RC -eq 0 ]] || { pass=false; notes+=("\"${arm}: cargo rc=${DRIVE_RC} (nonzero)\""); }
  for m in "${markers[@]}"; do
    grep -qF "$m" "$log" || { pass=false; notes+=("\"${arm}: marker missing: $(json_escape "$m")\""); }
  done
fi
criteria+=("{\"id\":\"M9.10.flagship\",\"expected\":true,\"actual\":${pass},\"pass\":${pass},\"status\":\"${status}\"}")

# The recorded detail criterion: the first transcript line matching each marker.
detail=""
for m in "${markers[@]}"; do
  line="$(grep -F "$m" "$log" | head -1 || true)"
  [[ -n "$line" ]] && detail+="\"$(json_escape "$line")\","
done
detail="[${detail%,}]"
criteria+=("{\"id\":\"M9.10.flagship_detail\",\"expected\":\"(recorded)\",\"actual\":{\"marker_lines\":${detail},\"transcript\":\"transcripts/M9.10-${arm}.log\"},\"pass\":${pass},\"status\":\"${status}\"}")

# A panic/oops in the captured COM0 console is a hard warning even if markers landed.
if grep -qiE 'kernel panic|Oops:|thread .main. panicked' "$log"; then
  notes+=("\"${arm}: WARNING -- 'kernel panic'/'Oops'/'panicked' seen in the transcript; read it before trusting the record\"")
fi

# ---- the record --------------------------------------------------------------
verdict="PASS"
for c in "${criteria[@]}"; do
  [[ "$c" == *'"pass":true'* ]] || verdict="PARTIAL"
done
notes+=("\"embedded VHDX archive sha256=${archive_sha} (staged at ${M910_ARCHIVE})\"")
notes+=("\"LM Studio model=${M910_LMSTUDIO_MODEL} base_url=${M910_LMSTUDIO_BASE_URL} (keyless, local)\"")
notes+=("\"run vehicle: ELEVATED SSH (HCS-capable, high-integrity) + PROXENOS_SKIP_BACKEND_DOCTOR=1 -- the session is DPAPI-dead (Win32 1312) and the flagship is keyless; DPAPI custody proven separately at 7.2 + M7.4\"")
notes+=("\"the workspace edit is model-driven under --permission-mode acceptEdits (root refuses --dangerously-skip-permissions) and observed host-side through the vp9fs backing dir\"")
notes+=("\"HEAD: ${local_head}\"")

# BSD date has no %N; seconds + RANDOM suffices for a run id on the Mac.
run_id="$(date +%s)-${RANDOM}-$$"
criteria_json="$(IFS=,; echo "${criteria[*]}")"
notes_json="$(IFS=,; echo "${notes[*]}")"
record="{\"hypothesis\":\"M9.10\",\"run_id\":\"${run_id}\",\"host\":\"${WIN_HOST}\",\"windows_build\":\"${win_build}\",\"criteria\":[${criteria_json}],\"verdict\":\"${verdict}\",\"notes\":[${notes_json}]}"

printf '%s\n' "$record" >> "${results_dir}/M9.10.jsonl"
echo ""
echo ">> ${verdict} -- record appended to docs/prds/byzantion/results/M9.10.jsonl"
echo ">> transcript under docs/prds/byzantion/results/transcripts/ (M9.10-flagship.log)"
if [[ "$verdict" != "PASS" ]]; then
  echo ">> PARTIAL/DEFERRED: read the transcript before rerunning (a genuine failure, not a flake)" >&2
fi
