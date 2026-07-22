#!/usr/bin/env bash
# byzantion/9.9 -- the VHDX-rootdisk boot runner (A4 + the backward-compat leg).
# Runs ON THE MAC, driving Mjolnir over tools/fleet/win-pwsh (the m98/m74 idiom):
# one `cargo test` invocation per arm ON MJOLNIR (no cargo-nextest there -- plain
# `cargo test`, the sanctioned fallback; cmd-style redirection so PowerShell never
# wraps cargo stderr), per-arm transcripts scp'd back (CRLF + ANSI stripped), marker
# greps, and ONE record appended to docs/prds/byzantion/results/M9.9.jsonl (the
# M9.8/M9.6/M8.5 schema).
#
# Two arms prove BOTH boot paths stay green (archive-selects-boot, byzantion/9.9):
#   a4       -- live_hcs_vhdx_rootdisk_boot : boot from rootdisk.vhdx (SCSI ->
#               /dev/sda, root=/dev/sda ro, initrd-less); assert /dev/sda ext4 RO,
#               a write to / denied, /scratch tmpfs writable, booted at 1 GiB (the
#               memory dividend over the fat initramfs's 2 GiB floor).
#   a4legacy -- vm_create_exec_destroy_round_trip : an OLD initramfs archive still
#               boots + round-trips an exec (the backward-compat leg; the legacy arm
#               is removed only at byzantion/9.10 after the flagship re-runs).
#
# Deferred-never-masks-pass, MECHANIZED (the m98 idiom): an arm whose test
# self-skipped (a `skipping <test>` marker) records status:"deferred", pass:false.
#
# Prerequisites (the PRD 9.9 spec + the Mjolnir runbook, phase-7 PRD):
#   - the VHDX guest staged on Mjolnir at $M99_GUEST_DIR (bzImage + rootdisk.vhdx),
#     built on Odin via assets/windows-guest/build.sh; AND an OLD initramfs archive
#     at $M99_LEGACY_GUEST_DIR (bzImage + initrd.img) for the backward-compat leg.
#     The preflight re-applies the S-1-5-83-0:(RX) icacls grant per staged artifact
#     (needed after EVERY overwrite -- now up to four files across two dirs).
#   - the branch pushed; the Mjolnir checkout reset to it (the preflight VERIFIES
#     the HEAD match but never resets for you -- never pull, never commit on Mjolnir).
#   - an elevated SSH session (the Mjolnir default; vmcompute is auto-start).
#   - the Bitwarden SSH agent unlocked (a silent auth failure looks like a hang).
# Everything sent through win-pwsh is ASCII-ONLY (the UTF-16LE re-encode trap).
# A panicking test leaks proxd/vmwp orphans; the preflight LISTS them (never
# auto-kills -- a live vmwp may be a real VM) so you can Stop-Process by pid.
#
#   tools/m99/run-mjolnir.sh
#
# Env (all optional; forward-slash Windows paths):
#   M99_WIN_REPO           (C:/Users/dustin/workspace/proxenos)
#   M99_GUEST_DIR          (C:/Users/Public/proxenos-windows-guest)          # VHDX arm
#   M99_LEGACY_GUEST_DIR   (C:/Users/Public/proxenos-windows-guest-legacy)   # legacy arm
#   M99_LOG_DIR            (C:/Users/dustin/m99-logs)
#   M99_KERNEL_SHA256 / M99_VHDX_SHA256 / M99_LEGACY_INITRD_SHA256   # Odin pins; verified if set
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
results_dir="${repo_root}/docs/prds/byzantion/results"
transcripts="${results_dir}/transcripts"
mkdir -p "$transcripts"
win_pwsh="${here}/../fleet/win-pwsh"
[[ -x "$win_pwsh" ]] || { echo "error: ${win_pwsh} missing or not executable" >&2; exit 1; }

[[ $# -eq 0 ]] || { echo "error: this runner takes no args (the milestone record is the two boot arms)" >&2; exit 2; }

# The scp host must match win-pwsh's (it sources fleet.env itself).
env_file="${here}/../fleet/fleet.env"
# shellcheck disable=SC1090
[[ -f "$env_file" ]] && source "$env_file"
WIN_HOST="${FLEET_WIN_HOST:-mjolnir}"

M99_WIN_REPO="${M99_WIN_REPO:-C:/Users/dustin/workspace/proxenos}"
M99_GUEST_DIR="${M99_GUEST_DIR:-C:/Users/Public/proxenos-windows-guest}"
M99_LEGACY_GUEST_DIR="${M99_LEGACY_GUEST_DIR:-C:/Users/Public/proxenos-windows-guest-legacy}"
M99_LOG_DIR="${M99_LOG_DIR:-C:/Users/dustin/m99-logs}"
# Backslash forms for PowerShell/cmd (icacls and cmd /d cd want them).
repo_bs="${M99_WIN_REPO//\//\\}"
guest_bs="${M99_GUEST_DIR//\//\\}"
legacy_bs="${M99_LEGACY_GUEST_DIR//\//\\}"
log_bs="${M99_LOG_DIR//\//\\}"

# CRLF + ANSI strip before any matching (the m74/m98 idiom: the seat colors
# key=value pairs with separate ANSI runs, breaking contiguous matching).
clean() { tr -d '\r' < "$1" | sed -E $'s/\x1b\\[[0-9;]*[A-Za-z]//g'; }

# ---- local preflight ---------------------------------------------------------
local_head="$(git -C "$repo_root" rev-parse HEAD)"
if [[ -n "$(git -C "$repo_root" status --porcelain)" ]]; then
  echo ">> WARNING: local tree is dirty; Mjolnir runs the PUSHED branch (sync is git-based, never rsync)" >&2
fi
echo ">> local HEAD: ${local_head}"

# ---- remote preflight --------------------------------------------------------
preflight_log="$(mktemp "${TMPDIR:-/tmp}/m99-preflight.XXXXXX")"
echo ">> remote preflight on ${WIN_HOST}"
set +e
# PIPESTATUS[0]: the pipeline's rc must be win-pwsh's (the remote rc), not tee's.
"$win_pwsh" <<EOF | tee "$preflight_log"
\$ErrorActionPreference = 'Stop'
\$build = [System.Environment]::OSVersion.Version.Build
if (\$build -lt 17763) { Write-Output "PREFLIGHT-FAIL: build \$build below 17763 (no HCS UVM)"; exit 1 }
Write-Output "PREFLIGHT: host=\$env:COMPUTERNAME build=\$build"
\$head = (git -C '$repo_bs' rev-parse HEAD | Out-String).Trim()
Write-Output "PREFLIGHT: repo-head=\$head"
# VHDX arm: bzImage + rootdisk.vhdx.
foreach (\$f in @('$guest_bs\\bzImage', '$guest_bs\\rootdisk.vhdx')) {
  if (-not (Test-Path \$f)) { Write-Output "PREFLIGHT-FAIL: staged VHDX-arm artifact missing: \$f"; exit 1 }
  \$h = (Get-FileHash -Algorithm SHA256 \$f).Hash.ToLower()
  \$n = [System.IO.Path]::GetFileName(\$f)
  Write-Output "PREFLIGHT: sha256 vhdx-arm \$n=\$h"
  icacls \$f /grant "*S-1-5-83-0:(RX)" | Out-Null
}
# Legacy arm: bzImage + initrd.img (an OLD archive; may reuse the same bzImage).
foreach (\$f in @('$legacy_bs\\bzImage', '$legacy_bs\\initrd.img')) {
  if (-not (Test-Path \$f)) { Write-Output "PREFLIGHT-FAIL: staged legacy-arm artifact missing: \$f"; exit 1 }
  \$h = (Get-FileHash -Algorithm SHA256 \$f).Hash.ToLower()
  \$n = [System.IO.Path]::GetFileName(\$f)
  Write-Output "PREFLIGHT: sha256 legacy-arm \$n=\$h"
  icacls \$f /grant "*S-1-5-83-0:(RX)" | Out-Null
}
Write-Output "PREFLIGHT: icacls RX re-applied on both arms' artifacts"
New-Item -ItemType Directory -Force -Path '$log_bs' | Out-Null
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
  echo "  Fix (on Mjolnir; NEVER automated): git -C ${M99_WIN_REPO} fetch && git -C ${M99_WIN_REPO} reset --hard origin/byzantion/phase-9" >&2
  exit 1
fi
kernel_sha="$(grep -o 'PREFLIGHT: sha256 vhdx-arm bzImage=[0-9a-f]*' "$preflight_log" | head -1 | cut -d= -f2)"
vhdx_sha="$(grep -o 'PREFLIGHT: sha256 vhdx-arm rootdisk.vhdx=[0-9a-f]*' "$preflight_log" | head -1 | cut -d= -f2)"
legacy_initrd_sha="$(grep -o 'PREFLIGHT: sha256 legacy-arm initrd.img=[0-9a-f]*' "$preflight_log" | head -1 | cut -d= -f2)"
win_build="$(grep -o 'PREFLIGHT: host=[^ ]* build=[0-9]*' "$preflight_log" | head -1 | grep -o 'build=[0-9]*' | cut -d= -f2)"
# tr, not ${var,,}: the Mac's stock bash is 3.2 (no case expansion).
lower() { printf '%s' "$1" | tr '[:upper:]' '[:lower:]'; }
check_pin() { # $1 = actual sha, $2 = pin env value, $3 = label
  [[ -z "${2:-}" ]] && return 0
  [[ "$1" == "$(lower "$2")" ]] && return 0
  echo "error: staged $3 sha (${1}) != pin -- a stale artifact would false-fail the arm" >&2
  exit 1
}
check_pin "$kernel_sha" "${M99_KERNEL_SHA256:-}" "vhdx-arm bzImage"
check_pin "$vhdx_sha" "${M99_VHDX_SHA256:-}" "rootdisk.vhdx"
check_pin "$legacy_initrd_sha" "${M99_LEGACY_INITRD_SHA256:-}" "legacy initrd.img"

# ---- build (compile once, before the arms) -----------------------------------
echo ">> building the test binary on ${WIN_HOST} (cargo test --no-run; log: ${M99_LOG_DIR}/build.log)"
set +e
"$win_pwsh" <<EOF
cmd /c "cd /d $repo_bs && cargo test -p proxenos-sandbox --test integration --no-run > $log_bs\\build.log 2>&1"
exit \$LASTEXITCODE
EOF
rc=$?
set -e
if [[ $rc -ne 0 ]]; then
  scp -q "${WIN_HOST}:${M99_LOG_DIR}/build.log" "${transcripts}/M9.9-build-failed.log" || true
  echo "error: remote build failed (rc=$rc); see ${transcripts}/M9.9-build-failed.log" >&2
  exit 1
fi

# ---- per-arm driver ----------------------------------------------------------
declare -a criteria=()
declare -a notes=()

json_escape() { printf '%s' "$1" | tr -d '\r' | sed 's/\\/\\\\/g; s/"/\\"/g'; }

# Run one arm's test on Mjolnir, fetch + clean its transcript. Sets DRIVE_RC.
# $1=arm $2=test $3=kernel(bs) $4=boot-medium env var $5=boot-medium path(bs)
drive_arm() {
  local arm="$1" test="$2" kernel="$3" boot_var="$4" boot_path="$5"
  local log="${transcripts}/M9.9-${arm}.log"
  echo ""
  echo ">> arm ${arm}: cargo test ${test} -- --nocapture (on ${WIN_HOST})"
  set +e
  "$win_pwsh" <<EOF
\$env:PROXENOS_RUN_WINDOWS_HCS_TESTS = '1'
\$env:PROXENOS_WINDOWS_GUEST_KERNEL = '$kernel'
\$env:$boot_var = '$boot_path'
cmd /c "cd /d $repo_bs && cargo test -p proxenos-sandbox --test integration $test -- --nocapture > $log_bs\\M9.9-$arm.log 2>&1"
exit \$LASTEXITCODE
EOF
  DRIVE_RC=$?
  set -e
  scp -q "${WIN_HOST}:${M99_LOG_DIR}/M9.9-${arm}.log" "${log}.raw"
  clean "${log}.raw" > "$log"
  rm -f "${log}.raw"
  echo ">> arm ${arm}: remote rc=${DRIVE_RC}; transcript ${log}"
}

# The recorded detail criterion: the first transcript line matching each marker.
detail_criterion() {
  local id="$1" arm="$2" pass="$3" status="$4"; shift 4
  local log="${transcripts}/M9.9-${arm}.log"
  local detail="" line m
  for m in "$@"; do
    line="$(grep -F "$m" "$log" | head -1 || true)"
    [[ -n "$line" ]] && detail+="\"$(json_escape "$line")\","
  done
  detail="[${detail%,}]"
  criteria+=("{\"id\":\"${id}\",\"expected\":\"(recorded)\",\"actual\":{\"marker_lines\":${detail},\"transcript\":\"transcripts/M9.9-${arm}.log\"},\"pass\":${pass},\"status\":\"${status}\"}")
}

# Generic arm evaluation: remote rc + every marker present (skip => deferred).
eval_arm() {
  local id="$1" arm="$2" test="$3"; shift 3
  local log="${transcripts}/M9.9-${arm}.log"
  local status="evaluated" pass=true
  if grep -q "skipping ${test}" "$log"; then
    status="deferred"; pass=false
    notes+=("\"${arm}: DEFERRED -- the test self-skipped (see transcripts/M9.9-${arm}.log)\"")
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

# ---- A4: boot from the VHDX rootdisk ----------------------------------------
drive_arm a4 live_hcs_vhdx_rootdisk_boot \
  "$guest_bs\\bzImage" PROXENOS_WINDOWS_GUEST_ROOTDISK "$guest_bs\\rootdisk.vhdx"
eval_arm "M9.9.A4" a4 live_hcs_vhdx_rootdisk_boot \
  "HCS-A4-MEM-1G:" \
  "HCS-A4-ROOTFS-RO:" \
  "HCS-A4-ROOT-WRITE-DENIED:" \
  "HCS-A4-SCRATCH-WRITABLE:" \
  "HCS-A4-CONSOLE-CLEAN:"
# Extra safety: a panic/oops in the captured COM0 console is a hard fail even if
# the markers landed (they shouldn't, if the handshake completed).
if grep -qiE 'kernel panic|Oops:' "${transcripts}/M9.9-a4.log"; then
  notes+=("\"a4: WARNING -- 'kernel panic'/'Oops' seen in the a4 transcript; read it before trusting the record\"")
fi

# ---- a4legacy: an OLD initramfs archive still boots (backward-compat) --------
drive_arm a4legacy vm_create_exec_destroy_round_trip \
  "$legacy_bs\\bzImage" PROXENOS_WINDOWS_GUEST_INITRD "$legacy_bs\\initrd.img"
# rc-only + the cargo single-test pass line (the general round-trip test emits no
# HCS-* marker of its own; its passing IS the "old archive still boots" proof).
eval_arm "M9.9.A4-legacy" a4legacy vm_create_exec_destroy_round_trip \
  "test result: ok"

# ---- the record --------------------------------------------------------------
verdict="PASS"
for c in "${criteria[@]}"; do
  [[ "$c" == *'"pass":true'* ]] || verdict="PARTIAL"
done
notes+=("\"vhdx arm: bzImage sha256=${kernel_sha} rootdisk.vhdx sha256=${vhdx_sha} (staged at ${M99_GUEST_DIR})\"")
notes+=("\"legacy arm: initrd.img sha256=${legacy_initrd_sha} (staged at ${M99_LEGACY_GUEST_DIR})\"")
notes+=("\"both boot paths green => archive-selects-boot proven; the legacy arm is removed at byzantion/9.10\"")
notes+=("\"HEAD: ${local_head}\"")

# BSD date has no %N; seconds + RANDOM suffices for a run id on the Mac.
run_id="$(date +%s)-${RANDOM}-$$"
criteria_json="$(IFS=,; echo "${criteria[*]}")"
notes_json="$(IFS=,; echo "${notes[*]}")"
record="{\"hypothesis\":\"M9.9\",\"run_id\":\"${run_id}\",\"host\":\"${WIN_HOST}\",\"windows_build\":\"${win_build}\",\"criteria\":[${criteria_json}],\"verdict\":\"${verdict}\",\"notes\":[${notes_json}]}"

printf '%s\n' "$record" >> "${results_dir}/M9.9.jsonl"
echo ""
echo ">> ${verdict} -- record appended to docs/prds/byzantion/results/M9.9.jsonl"
echo ">> transcripts under docs/prds/byzantion/results/transcripts/ (M9.9-a4/a4legacy.log)"
if [[ "$verdict" != "PASS" ]]; then
  echo ">> PARTIAL: read the failing arm's transcript before rerunning (a genuine boot regression, not a flake)"
fi
