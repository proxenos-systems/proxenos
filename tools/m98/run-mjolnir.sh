#!/usr/bin/env bash
# byzantion/9.8 -- the Windows-shares semantics matrix runner (A1-A3). Runs ON
# THE MAC, driving Mjolnir over tools/fleet/win-pwsh (the m74 idiom) with the
# tools/m96/run-odin.sh arm/record shape: one `cargo test` invocation per arm
# ON MJOLNIR (no cargo-nextest there -- plain `cargo test`, the sanctioned
# fallback; cmd-style redirection so PowerShell never wraps cargo stderr),
# per-arm transcripts scp'd back (CRLF + ANSI stripped -- the m74 matching
# idiom), marker greps, and ONE record appended to
# docs/prds/byzantion/results/M9.8.jsonl (the M9.6/M8.5 schema).
#
# Deferred-never-masks-pass, MECHANIZED: an arm whose test self-skipped (a
# `skipping <test>` marker in its transcript) records status:"deferred",
# pass:false. The A3 case probe is special-cased: its verdict= is parsed into
# its own criterion -- `case-insensitive` is a VALID recorded finding
# (pass:false, status evaluated) that fires the S3 ladder rung 1 (the
# per-share CaseSensitive flag), NOT a rerun-until-green failure.
#
# Prerequisites (the PRD 9.8 spec + the Mjolnir runbook, phase-7 PRD):
#   - the 9.8 guest kernel + initrd staged on Mjolnir (built on Odin via
#     assets/windows-guest/build.sh); the preflight re-applies the
#     S-1-5-83-0:(RX) icacls grant (needed after EVERY overwrite).
#   - the branch pushed; the Mjolnir checkout reset to it. The preflight
#     VERIFIES the HEAD match but never resets for you (never pull, never
#     commit on Mjolnir).
#   - an elevated SSH session (the Mjolnir default; vmcompute is auto-start).
#   - the Bitwarden SSH agent unlocked (a silent auth failure looks like a
#     hang -- re-unlock and retry).
# Everything sent through win-pwsh is ASCII-ONLY (the UTF-16LE re-encode trap).
# A panicking test leaks proxd/vmwp orphans; the preflight LISTS them (never
# auto-kills -- a live vmwp may be a real VM) so you can Stop-Process by pid.
#
#   tools/m98/run-mjolnir.sh
#
# Env (all optional; forward-slash Windows paths):
#   M98_WIN_REPO       (C:/Users/dustin/workspace/proxenos)
#   M98_GUEST_DIR      (C:/Users/Public/proxenos-windows-guest)
#   M98_LOG_DIR        (C:/Users/dustin/m98-logs)
#   M98_WORKSPACE_DIR  (C:/Users/dustin/m98-workspace)   # the A1 "folder pick"
#   M98_KERNEL_SHA256 / M98_INITRD_SHA256   # the Odin-built pins; verified if set
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
results_dir="${repo_root}/docs/prds/byzantion/results"
transcripts="${results_dir}/transcripts"
mkdir -p "$transcripts"
win_pwsh="${here}/../fleet/win-pwsh"
[[ -x "$win_pwsh" ]] || { echo "error: ${win_pwsh} missing or not executable" >&2; exit 1; }

[[ $# -eq 0 ]] || { echo "error: this runner takes no args (the milestone record is the three matrix arms)" >&2; exit 2; }

# The scp host must match win-pwsh's (it sources fleet.env itself).
env_file="${here}/../fleet/fleet.env"
# shellcheck disable=SC1090
[[ -f "$env_file" ]] && source "$env_file"
WIN_HOST="${FLEET_WIN_HOST:-mjolnir}"

M98_WIN_REPO="${M98_WIN_REPO:-C:/Users/dustin/workspace/proxenos}"
M98_GUEST_DIR="${M98_GUEST_DIR:-C:/Users/Public/proxenos-windows-guest}"
M98_LOG_DIR="${M98_LOG_DIR:-C:/Users/dustin/m98-logs}"
M98_WORKSPACE_DIR="${M98_WORKSPACE_DIR:-C:/Users/dustin/m98-workspace}"
# Backslash forms for PowerShell/cmd (icacls and cmd /d cd want them).
repo_bs="${M98_WIN_REPO//\//\\}"
guest_bs="${M98_GUEST_DIR//\//\\}"
log_bs="${M98_LOG_DIR//\//\\}"
work_bs="${M98_WORKSPACE_DIR//\//\\}"

# CRLF + ANSI strip before any matching (the m74 idiom: the seat colors
# key=value pairs with separate ANSI runs, breaking contiguous matching).
clean() { tr -d '\r' < "$1" | sed -E $'s/\x1b\\[[0-9;]*[A-Za-z]//g'; }

# ---- local preflight ---------------------------------------------------------
local_head="$(git -C "$repo_root" rev-parse HEAD)"
if [[ -n "$(git -C "$repo_root" status --porcelain)" ]]; then
  echo ">> WARNING: local tree is dirty; Mjolnir runs the PUSHED branch (sync is git-based, never rsync)" >&2
fi
echo ">> local HEAD: ${local_head}"

# ---- remote preflight --------------------------------------------------------
preflight_log="$(mktemp "${TMPDIR:-/tmp}/m98-preflight.XXXXXX")"
echo ">> remote preflight on ${WIN_HOST}"
set +e
# PIPESTATUS[0]: the pipeline's rc must be win-pwsh's (the remote rc), not tee's.
"$win_pwsh" <<EOF | tee "$preflight_log"
\$ErrorActionPreference = 'Stop'
\$build = [System.Environment]::OSVersion.Version.Build
if (\$build -lt 17763) { Write-Output "PREFLIGHT-FAIL: build \$build below 17763 (no vp9fs)"; exit 1 }
if (-not (Test-Path "\$env:SystemRoot\\System32\\vp9fs.dll")) { Write-Output "PREFLIGHT-FAIL: vp9fs.dll missing"; exit 1 }
Write-Output "PREFLIGHT: host=\$env:COMPUTERNAME build=\$build vp9fs=present"
\$head = (git -C '$repo_bs' rev-parse HEAD | Out-String).Trim()
Write-Output "PREFLIGHT: repo-head=\$head"
foreach (\$f in @('$guest_bs\\bzImage', '$guest_bs\\initrd.img')) {
  if (-not (Test-Path \$f)) { Write-Output "PREFLIGHT-FAIL: staged guest artifact missing: \$f"; exit 1 }
  \$h = (Get-FileHash -Algorithm SHA256 \$f).Hash.ToLower()
  \$n = [System.IO.Path]::GetFileName(\$f)
  Write-Output "PREFLIGHT: sha256 \$n=\$h"
  icacls \$f /grant "*S-1-5-83-0:(RX)" | Out-Null
}
Write-Output "PREFLIGHT: icacls RX re-applied on kernel+initrd"
New-Item -ItemType Directory -Force -Path '$log_bs' | Out-Null
New-Item -ItemType Directory -Force -Path '$work_bs' | Out-Null
icacls '$work_bs' /grant "*S-1-5-83-0:(OI)(CI)M" | Out-Null
Write-Output "PREFLIGHT: workspace dir ready: $work_bs"
\$orphans = Get-Process -Name vmwp,proxd -ErrorAction SilentlyContinue
if (\$orphans) {
  Write-Output "PREFLIGHT-WARN: leftover vmwp/proxd processes (Stop-Process by pid before a re-run if they are strays):"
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
  echo "  Fix (on Mjolnir; NEVER automated): git -C ${M98_WIN_REPO} fetch && git -C ${M98_WIN_REPO} reset --hard origin/byzantion/phase-9" >&2
  exit 1
fi
kernel_sha="$(grep -o 'PREFLIGHT: sha256 bzImage=[0-9a-f]*' "$preflight_log" | head -1 | cut -d= -f2)"
initrd_sha="$(grep -o 'PREFLIGHT: sha256 initrd.img=[0-9a-f]*' "$preflight_log" | head -1 | cut -d= -f2)"
win_build="$(grep -o 'PREFLIGHT: host=[^ ]* build=[0-9]*' "$preflight_log" | head -1 | grep -o 'build=[0-9]*' | cut -d= -f2)"
# tr, not ${var,,}: the Mac's stock bash is 3.2 (no case expansion).
lower() { printf '%s' "$1" | tr '[:upper:]' '[:lower:]'; }
if [[ -n "${M98_KERNEL_SHA256:-}" && "$kernel_sha" != "$(lower "$M98_KERNEL_SHA256")" ]]; then
  echo "error: staged bzImage sha (${kernel_sha}) != M98_KERNEL_SHA256 -- a stale kernel would false-fail A1 (no 9p in the old config)" >&2
  exit 1
fi
if [[ -n "${M98_INITRD_SHA256:-}" && "$initrd_sha" != "$(lower "$M98_INITRD_SHA256")" ]]; then
  echo "error: staged initrd sha (${initrd_sha}) != M98_INITRD_SHA256 -- a stale initrd has no mount9p branch and silently ignores the share tokens" >&2
  exit 1
fi

# ---- build (compile once, before the timed arms) -----------------------------
echo ">> building the test binary on ${WIN_HOST} (cargo test --no-run; log: ${M98_LOG_DIR}/build.log)"
set +e
"$win_pwsh" <<EOF
cmd /c "cd /d $repo_bs && cargo test -p proxenos-sandbox --test integration --no-run > $log_bs\\build.log 2>&1"
exit \$LASTEXITCODE
EOF
rc=$?
set -e
if [[ $rc -ne 0 ]]; then
  scp -q "${WIN_HOST}:${M98_LOG_DIR}/build.log" "${transcripts}/M9.8-build-failed.log" || true
  echo "error: remote build failed (rc=$rc); see ${transcripts}/M9.8-build-failed.log" >&2
  exit 1
fi

# ---- per-arm driver ----------------------------------------------------------
declare -a criteria=()
declare -a notes=()

json_escape() { printf '%s' "$1" | tr -d '\r' | sed 's/\\/\\\\/g; s/"/\\"/g'; }

# Run one arm's test on Mjolnir, fetch + clean its transcript. Sets DRIVE_RC.
drive_arm() {
  local arm="$1" test="$2"
  local log="${transcripts}/M9.8-${arm}.log"
  echo ""
  echo ">> arm ${arm}: cargo test ${test} -- --nocapture (on ${WIN_HOST})"
  set +e
  "$win_pwsh" <<EOF
\$env:PROXENOS_RUN_WINDOWS_HCS_TESTS = '1'
\$env:PROXENOS_WINDOWS_GUEST_KERNEL = '$guest_bs\\bzImage'
\$env:PROXENOS_WINDOWS_GUEST_INITRD = '$guest_bs\\initrd.img'
\$env:PROXENOS_M98_WORKSPACE_DIR = '$work_bs'
cmd /c "cd /d $repo_bs && cargo test -p proxenos-sandbox --test integration $test -- --nocapture > $log_bs\\M9.8-$arm.log 2>&1"
exit \$LASTEXITCODE
EOF
  DRIVE_RC=$?
  set -e
  scp -q "${WIN_HOST}:${M98_LOG_DIR}/M9.8-${arm}.log" "${log}.raw"
  clean "${log}.raw" > "$log"
  rm -f "${log}.raw"
  echo ">> arm ${arm}: remote rc=${DRIVE_RC}; transcript ${log}"
}

# The recorded detail criterion: the first transcript line matching each marker.
detail_criterion() {
  local id="$1" arm="$2" pass="$3" status="$4"; shift 4
  local log="${transcripts}/M9.8-${arm}.log"
  local detail="" line m
  for m in "$@"; do
    line="$(grep -F "$m" "$log" | head -1 || true)"
    [[ -n "$line" ]] && detail+="\"$(json_escape "$line")\","
  done
  detail="[${detail%,}]"
  criteria+=("{\"id\":\"${id}\",\"expected\":\"(recorded)\",\"actual\":{\"marker_lines\":${detail},\"transcript\":\"transcripts/M9.8-${arm}.log\"},\"pass\":${pass},\"status\":\"${status}\"}")
}

# Generic arm evaluation (A1/A2): remote rc + every marker present.
eval_arm() {
  local id="$1" arm="$2" test="$3"; shift 3
  local log="${transcripts}/M9.8-${arm}.log"
  local status="evaluated" pass=true
  if grep -q "skipping ${test}" "$log"; then
    status="deferred"; pass=false
    notes+=("\"${arm}: DEFERRED -- the test self-skipped (see transcripts/M9.8-${arm}.log)\"")
  else
    [[ $DRIVE_RC -eq 0 ]] || pass=false
    local m
    for m in "$@"; do
      grep -qF "$m" "$log" || { pass=false; notes+=("\"${arm}: marker missing: $(json_escape "$m")\""); }
    done
  fi
  criteria+=("{\"id\":\"${id}\",\"expected\":true,\"actual\":${pass},\"pass\":${pass},\"status\":\"${status}\"}")
  detail_criterion "${id}_detail" "$arm" "$pass" "$status" "$@"
}

# ---- A1: the picked-folder round-trip ---------------------------------------
drive_arm a1 live_hcs_workspace_share_roundtrip
eval_arm "M9.8.A1" a1 live_hcs_workspace_share_roundtrip \
  "HCS-9P-A1: guest->host write OK" \
  "HCS-9P-A1: host->guest live edit visible OK" \
  "HCS-9P-A1: nested mkdir+write OK"
echo ">> A1 used the picked folder ${M98_WORKSPACE_DIR} -- eyeball it in Explorer (from-guest.txt, nested\\d.txt)"

# ---- A2: host-side RO enforcement -------------------------------------------
drive_arm a2 live_hcs_ro_share_host_enforcement
eval_arm "M9.8.A2" a2 live_hcs_ro_share_host_enforcement \
  "HCS-9P-A2: write refused post-remount" \
  "HCS-9P-A2: host dir unchanged OK"

# ---- A3: the decisive matrix (per-probe criteria) ---------------------------
a3_test="live_hcs_share_semantics_matrix"
drive_arm a3 "$a3_test"
a3_log="${transcripts}/M9.8-a3.log"
a3_status="evaluated"
if grep -q "skipping ${a3_test}" "$a3_log"; then
  a3_status="deferred"
  notes+=("\"a3: DEFERRED -- the test self-skipped (see transcripts/M9.8-a3.log)\"")
fi
a3_probe() { # $1 = probe suffix, $2 = its marker
  local pass=true status="$a3_status"
  if [[ "$a3_status" == "deferred" ]]; then
    pass=false
  elif ! grep -qF "$2" "$a3_log"; then
    pass=false
    notes+=("\"a3.$1: marker missing: $(json_escape "$2")\"")
  fi
  criteria+=("{\"id\":\"M9.8.A3.$1\",\"expected\":true,\"actual\":${pass},\"pass\":${pass},\"status\":\"${status}\"}")
}
a3_probe chmod   "HCS-9P-A3-CHMOD: exec bit round-trips via second attach"
a3_probe symlink "HCS-9P-A3-SYMLINK: ln -s + readlink round-trip OK"
a3_probe git     "HCS-9P-A3-GIT: clone + clean status OK"
a3_probe npm     "HCS-9P-A3-NPM: install rc=0; .bin symlink executes OK"
# The case probe: RECORDED either way; case-insensitive is the designed rung-1
# signal (a valid evaluated finding), not a rerun-until-green failure.
case_line="$(grep -F 'HCS-9P-A3-CASE:' "$a3_log" | head -1 || true)"
case_verdict="$(printf '%s' "$case_line" | grep -o 'verdict=[a-z-]*' | cut -d= -f2 || true)"
case_pass=false
[[ "$case_verdict" == "case-sensitive" ]] && case_pass=true
case_status="$a3_status"
[[ -z "$case_verdict" && "$a3_status" == "evaluated" ]] && notes+=("\"a3.case: no verdict line in the transcript\"")
if [[ "$case_verdict" == "case-insensitive" ]]; then
  notes+=("\"a3.case: case-insensitive -- the S3 finding that fires fallback rung 1 (per-share CaseSensitive flag; see the PRD S3 ladder)\"")
fi
criteria+=("{\"id\":\"M9.8.A3.case\",\"expected\":\"case-sensitive\",\"actual\":\"$(json_escape "${case_verdict:-absent}")\",\"pass\":${case_pass},\"status\":\"${case_status}\"}")
a3_overall=true
[[ $DRIVE_RC -eq 0 ]] || a3_overall=false
[[ "$a3_status" == "deferred" ]] && a3_overall=false
detail_criterion "M9.8.A3_detail" a3 "$a3_overall" "$a3_status" \
  "HCS-9P-A3-CHMOD:" \
  "HCS-9P-A3-SYMLINK:" \
  "HCS-9P-A3-SYMLINK-POLICY:" \
  "HCS-9P-A3-SYMLINK-HOST:" \
  "HCS-9P-A3-GIT:" \
  "HCS-9P-A3-NPM:" \
  "HCS-9P-A3-CASE:"

# ---- the record --------------------------------------------------------------
verdict="PASS"
for c in "${criteria[@]}"; do
  [[ "$c" == *'"pass":true'* ]] || verdict="PARTIAL"
done
notes+=("\"guest: bzImage sha256=${kernel_sha} initrd sha256=${initrd_sha} (staged at ${M98_GUEST_DIR})\"")
notes+=("\"workspace dir (A1 folder pick): ${M98_WORKSPACE_DIR}\"")
notes+=("\"HEAD: ${local_head}\"")

# BSD date has no %N; seconds + RANDOM suffices for a run id on the Mac.
run_id="$(date +%s)-${RANDOM}-$$"
criteria_json="$(IFS=,; echo "${criteria[*]}")"
notes_json="$(IFS=,; echo "${notes[*]}")"
record="{\"hypothesis\":\"M9.8\",\"run_id\":\"${run_id}\",\"host\":\"${WIN_HOST}\",\"windows_build\":\"${win_build}\",\"criteria\":[${criteria_json}],\"verdict\":\"${verdict}\",\"notes\":[${notes_json}]}"

printf '%s\n' "$record" >> "${results_dir}/M9.8.jsonl"
echo ""
echo ">> ${verdict} -- record appended to docs/prds/byzantion/results/M9.8.jsonl"
echo ">> transcripts under docs/prds/byzantion/results/transcripts/ (M9.8-a1/a2/a3.log)"
if [[ "$verdict" != "PASS" ]]; then
  echo ">> a PARTIAL from M9.8.A3.case alone = the designed rung-1 signal (per-share CaseSensitive); anything else, read the transcript before rerunning"
fi
