#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.4 P2-16 — flip a Linux seat's sshd to loopback-only, reversibly.
#
# After the mesh bridge is proven on a seat, its LAN sshd stops being a
# reachable surface: the only way in becomes `ProxyCommand proxenos-ssh dial`
# over the envelope-gated mesh, and sshd listens on 127.0.0.1 / ::1 alone.
# This script performs that flip on ONE box and can always undo it.
#
#   loopback-sshd-linux.sh arm      # write the drop-in, restart, (dead-man first!)
#   loopback-sshd-linux.sh verify   # loopback-only? claim verified + cancel the dead-man
#   loopback-sshd-linux.sh revert   # remove the drop-in, restart, unmark
#   loopback-sshd-linux.sh deadman  # arm a revert timer AND a boot-time revert
#   loopback-sshd-linux.sh cancel   # cancel both (what `verify` does on success)
#   loopback-sshd-linux.sh status   # what is installed, what is listening
#   loopback-sshd-linux.sh --self-test   # hermetic; touches no box
#
# Operator options: [--port N] [--owner service|socket]
#                   [--deadman-minutes N] [--dry-run]
# `--prefix` and command/barrier controls are hermetic self-test seams only.
#
# WHERE THE BIND LIVES. Under plain `sshd.service`, `ListenAddress` in
# sshd_config decides. Under socket activation (`sshd.socket` / `ssh.socket`)
# systemd owns the listening socket and sshd_config's ListenAddress is
# IGNORED — the drop-in must be on the socket unit's `ListenStream`. Arming
# the wrong one leaves the box wide open while every local check says
# "loopback". `arm` detects the owner and records it; `--owner` overrides.
#
# THE DEAD-MAN. `arm` refuses unless `deadman` completed first. Each flip has
# a fresh generation shared by its state, decision, timer, and boot unit, so
# a stale legacy marker cannot disarm it and a late callback cannot revert a
# newer flip. `verify` removes both paths only after the listening set is
# loopback-only and this command arrived through that listener. The latter
# excludes the held LAN session; the off-box scanner remains the mesh proof.
#
# NEVER EDIT A RUNNING SCRIPT: bash reads its input by byte offset, so an
# in-flight edit corrupts the run. This script copies itself into /run and
# re-executes from there before it touches anything.
#
# The GATE is not this script — it is `tools/fleet/scan-ssh-exposure.sh
# --expect-loopback` from OFF the box, which is the only vantage that can
# prove the port does not answer. `verify` is the local half.
set -euo pipefail

orig_args=("$@")
verb=""
port=22
owner_override=""
deadman_minutes=15
prefix=""
dry_run=0
self_test=0
listen_cmd=""
unit_state_cmd=""
unit_enabled_cmd=""
boot_id_cmd=""
process_start_cmd=""
callback_generation=""
decision_ready_file=""
decision_release_file=""
arm_ready_file=""
arm_release_file=""
arming_wait_file=""
arming_max_polls=""
deadman_ready_file=""
deadman_release_file=""
arming_nonce=""

usage() {
  sed -n '5,32p' "$0" >&2
  exit 2
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    arm|verify|revert|deadman|cancel|status)
      [[ -z "$verb" ]] || { echo "error: two verbs given ($verb, $1)" >&2; exit 2; }
      verb="$1"; shift ;;
    --port) port="${2:?}"; shift 2 ;;
    --owner) owner_override="${2:?}"; shift 2 ;;
    --deadman-minutes) deadman_minutes="${2:?}"; shift 2 ;;
    --prefix) prefix="${2:?}"; shift 2 ;;
    --dry-run) dry_run=1; shift ;;
    --listen-cmd) listen_cmd="${2:?}"; shift 2 ;;
    --unit-state-cmd) unit_state_cmd="${2:?}"; shift 2 ;;
    --unit-enabled-cmd) unit_enabled_cmd="${2:?}"; shift 2 ;;
    --boot-id-cmd) boot_id_cmd="${2:?}"; shift 2 ;;
    --process-start-cmd) process_start_cmd="${2:?}"; shift 2 ;;
    # Private to the durable dead-man copy. A generation-bound callback can
    # never roll back a later flip, even if an old timer fires late.
    --generation) callback_generation="${2:?}"; shift 2 ;;
    # Hermetic concurrency seam; accepted only with a rerouted dry-run root.
    --decision-ready-file) decision_ready_file="${2:?}"; shift 2 ;;
    --decision-release-file) decision_release_file="${2:?}"; shift 2 ;;
    --arm-ready-file) arm_ready_file="${2:?}"; shift 2 ;;
    --arm-release-file) arm_release_file="${2:?}"; shift 2 ;;
    --arming-wait-file) arming_wait_file="${2:?}"; shift 2 ;;
    --arming-max-polls) arming_max_polls="${2:?}"; shift 2 ;;
    --deadman-ready-file) deadman_ready_file="${2:?}"; shift 2 ;;
    --deadman-release-file) deadman_release_file="${2:?}"; shift 2 ;;
    --self-test) self_test=1; shift ;;
    -h|--help) usage ;;
    *) echo "error: unknown argument: $1" >&2; usage ;;
  esac
done

# `$port` is interpolated into a config file and a systemd unit: a number.
if ! [[ "$port" =~ ^[0-9]{1,5}$ ]] || ((10#$port < 1 || 10#$port > 65535)); then
  echo "error: --port must be an integer in 1..65535, got '$port'" >&2
  exit 2
fi
port=$((10#$port))
if ! [[ "$deadman_minutes" =~ ^[0-9]{1,4}$ ]] || ((10#$deadman_minutes < 1)); then
  echo "error: --deadman-minutes must be a positive integer, got '$deadman_minutes'" >&2
  exit 2
fi
deadman_minutes=$((10#$deadman_minutes))
case "${owner_override:-service}" in service|socket) ;; *) echo "error: --owner is service|socket" >&2; exit 2 ;; esac
if [[ -n "$callback_generation" && ! "$callback_generation" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "error: invalid internal dead-man generation" >&2
  exit 2
fi
if [[ -n "$callback_generation" && "$verb" != "revert" ]]; then
  echo "error: --generation is private to dead-man revert callbacks" >&2
  exit 2
fi
if [[ -n "$prefix" ]]; then
  # Fixture mode performs real writes, so an operator-controlled TMPDIR is
  # not an authority boundary. Only a dedicated child of the system /tmp is
  # accepted; its canonical form also covers macOS's /tmp -> /private/tmp.
  temp_root="$(cd /tmp && pwd -P)"
  if [[ "$dry_run" != 1 || "$prefix" != /* || ! -d "$prefix" ]]; then
    echo "error: --prefix requires --dry-run and an existing absolute test directory" >&2
    exit 2
  fi
  prefix="$(cd "$prefix" && pwd -P)"
  case "$prefix" in
    /|"$temp_root")
      echo "error: --prefix must be a dedicated child of the temporary directory" >&2
      exit 2 ;;
    "$temp_root"/*) ;;
    *)
      echo "error: --prefix must resolve beneath $temp_root" >&2
      exit 2 ;;
  esac
fi
if [[ -n "$listen_cmd" || -n "$unit_state_cmd" || -n "$unit_enabled_cmd" ||
      -n "$boot_id_cmd" || -n "$process_start_cmd" ]]; then
  if [[ "$dry_run" != 1 || -z "$prefix" ]]; then
    echo "error: command seams are private to --prefix DIR --dry-run tests" >&2
    exit 2
  fi
fi
test_path_is_safe() {
  local path="$1" parent resolved
  [[ -n "$prefix" && "$path" == "$prefix"/* && "$path" != *'/../'* &&
     "$path" != */.. && "$path" != *'/./'* && ! -L "$path" ]] || return 1
  parent="$(dirname "$path")"
  while [[ ! -d "$parent" ]]; do
    [[ "$parent" != "/" && "$parent" != "." ]] || return 1
    [[ ! -L "$parent" ]] || return 1
    parent="$(dirname "$parent")"
  done
  resolved="$(cd "$parent" && pwd -P)" || return 1
  [[ "$resolved" == "$prefix" || "$resolved" == "$prefix"/* ]]
}
if [[ -n "$decision_ready_file" || -n "$decision_release_file" ]]; then
  if [[ -z "$decision_ready_file" || -z "$decision_release_file" || "$dry_run" != 1 || -z "$prefix" ]]; then
    echo "error: decision barrier is private to --prefix DIR --dry-run tests" >&2
    exit 2
  fi
  if ! test_path_is_safe "$decision_ready_file" || ! test_path_is_safe "$decision_release_file"; then
    echo "error: decision barrier paths must stay beneath --prefix" >&2
    exit 2
  fi
fi
if [[ -n "$arm_ready_file" || -n "$arm_release_file" ]]; then
  if [[ -z "$arm_ready_file" || -z "$arm_release_file" || "$dry_run" != 1 || -z "$prefix" || "$verb" != "arm" ]]; then
    echo "error: arm barrier is private to --prefix DIR --dry-run arm tests" >&2
    exit 2
  fi
  if ! test_path_is_safe "$arm_ready_file" || ! test_path_is_safe "$arm_release_file"; then
    echo "error: arm barrier paths must stay beneath --prefix" >&2
    exit 2
  fi
fi
if [[ -n "$arming_wait_file" && ( "$dry_run" != 1 || -z "$prefix" ) ]]; then
  echo "error: arming wait seam is private to --prefix DIR --dry-run tests" >&2
  exit 2
fi
if [[ -n "$arming_wait_file" ]] && ! test_path_is_safe "$arming_wait_file"; then
  echo "error: arming wait path must stay beneath --prefix" >&2
  exit 2
fi
if [[ -n "$arming_max_polls" ]]; then
  if [[ "$dry_run" != 1 || -z "$prefix" || ! "$arming_max_polls" =~ ^[1-9][0-9]*$ ]]; then
    echo "error: arming poll limit is private to --prefix DIR --dry-run tests" >&2
    exit 2
  fi
fi
if [[ -n "$deadman_ready_file" || -n "$deadman_release_file" ]]; then
  if [[ -z "$deadman_ready_file" || -z "$deadman_release_file" || "$dry_run" != 1 ||
        -z "$prefix" || "$verb" != "deadman" ]]; then
    echo "error: dead-man barrier is private to --prefix DIR --dry-run deadman tests" >&2
    exit 2
  fi
  if ! test_path_is_safe "$deadman_ready_file" || ! test_path_is_safe "$deadman_release_file"; then
    echo "error: dead-man barrier paths must stay beneath --prefix" >&2
    exit 2
  fi
fi

# ---- self-copy: never run from a file that may be edited under us ----
if [[ "$self_test" == 0 && "$dry_run" == 0 && -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]]; then
  rundir="/run"
  [[ -w "$rundir" ]] || rundir="${TMPDIR:-/tmp}"
  copy="$(mktemp "$rundir/proxenos-loopback-sshd.XXXXXX")"
  cat "$0" >"$copy"
  chmod 0700 "$copy"
  PROXENOS_LOOPBACK_SELF_COPY="$copy" exec "$copy" "${orig_args[@]}"
fi
cleanup_self_copy() {
  [[ -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]] || rm -f -- "$PROXENOS_LOOPBACK_SELF_COPY"
}
[[ -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]] || trap cleanup_self_copy EXIT
# The trap is safe ONLY because the dead-man does not reference this copy:
# `deadman` installs its own DURABLE copy (below) and registers the units
# against that. Pointing the units at the /run copy made the whole dead-man a
# no-op — the trap deleted it the moment `deadman` returned — and /run is a
# tmpfs, so a reboot would have emptied it anyway.

# ---- paths (every one reroutable under --prefix for the self-test) ----
p() { printf '%s%s\n' "$prefix" "$1"; }
DROPIN="$(p /etc/ssh/sshd_config.d/10-proxenos-loopback.conf)"
# Legacy-only verification marker retained for rollback of the four seats
# flipped by the pre-generation scripts. New flips use DECISION_DIR.
MARKER="$(p /etc/ssh/sshd_config.d/.loopback-verified)"
STATE="$(p /etc/ssh/sshd_config.d/.loopback-state)"
DEADMAN_STATE="$(p /etc/ssh/sshd_config.d/.loopback-deadman-state)"
DEADMAN_READY="$(p /etc/ssh/sshd_config.d/.loopback-deadman-ready)"
DEADMAN_CLAIM="$(p /etc/ssh/sshd_config.d/.loopback-deadman-claim)"
DECISION_DIR="$(p /etc/ssh/sshd_config.d/.loopback-decisions)"
LEGACY_BOOT_UNIT="$(p /etc/systemd/system/proxenos-loopback-deadman-boot.service)"
# The original scripts used this shared durable path. New generations use a
# suffixed copy, so a surviving legacy timer cannot execute a newly installed
# script without a generation and roll back the wrong flip.
LEGACY_DURABLE="$(p /usr/local/sbin/proxenos-loopback-sshd)"
LEGACY_DEADMAN_UNIT="proxenos-loopback-deadman"

run() {
  if [[ "$dry_run" == 1 ]]; then printf 'WOULD RUN: %s\n' "$*"; return 0; fi
  "$@"
}
# Best-effort teardown: a unit that was never loaded, or a timer that already
# fired and removed itself, exits nonzero — and under `set -euo pipefail` that
# aborted `revert` after it had restarted sshd, and `verify` after it had
# claimed the verified decision. Cancelling something absent is success.
run_ok() { run "$@" || true; }
# A bare `--dry-run` is a TRUE preview: it writes nothing. Under `--prefix`
# (a rerouted throwaway root, which is what the self-test uses) the writes do
# happen, so the fixture can be asserted. Without this split, `--dry-run arm`
# planted a live drop-in — or a live RunAtLoad plist on the macOS twin — while
# printing "WOULD RUN" and telling the operator nothing had changed.
previewing() { [[ "$dry_run" == 1 && -z "$prefix" ]]; }
write_file() {
  local path="$1" content="$2"
  if previewing; then printf 'WOULD WRITE: %s\n' "$path"; return 0; fi
  mkdir -p "$(dirname "$path")"
  printf '%s' "$content" >"$path"
  printf 'WROTE %s\n' "$path"
}
# State which controls rollback is replaced atomically. A dead-man reading a
# half-written generation could otherwise mistake its own flip for a stale
# callback and leave a partially armed seat in place.
write_control_file() {
  local path="$1" content="$2" tmp
  if previewing; then printf 'WOULD WRITE: %s\n' "$path"; return 0; fi
  mkdir -p "$(dirname "$path")"
  tmp="$(mktemp "${path}.tmp.XXXXXX")"
  if ! printf '%s' "$content" >"$tmp"; then
    rm -f "$tmp"
    return 1
  fi
  mv "$tmp" "$path"
  printf 'WROTE %s\n' "$path"
}
remove_file() {
  if previewing; then printf 'WOULD REMOVE: %s\n' "$1"; return 0; fi
  [[ -e "$1" ]] || return 0
  rm -f "$1"
  printf 'REMOVED %s\n' "$1"
}

field_count() {
  awk -F= -v key="$2" '$1 == key { n++ } END { print n + 0 }' "$1"
}

read_field() {
  local file="$1" key="$2"
  [[ -f "$file" && "$(field_count "$file" "$key")" == 1 ]] || return 1
  awk -F= -v key="$key" '$1 == key { sub(/^[^=]*=/, ""); print }' "$file"
}

read_generation() {
  local value
  value="$(read_field "$1" generation)" || return 1
  [[ "$value" =~ ^[A-Za-z0-9._-]+$ ]] || return 1
  printf '%s\n' "$value"
}

new_generation() {
  # This is a race discriminator, not a secret. PID + Bash's per-process
  # random value distinguishes invocations within the same UTC second.
  printf '%s-%s-%s\n' "$(date -u +%Y%m%dT%H%M%SZ)" "$$" "$RANDOM"
}

deadman_unit() { printf 'proxenos-loopback-deadman-%s\n' "$1"; }
boot_unit_name() { printf 'proxenos-loopback-deadman-boot-%s.service\n' "$1"; }
boot_unit_path() { p "/etc/systemd/system/$(boot_unit_name "$1")"; }
durable_path() { p "/usr/local/sbin/proxenos-loopback-sshd-$1"; }
decision_path() { printf '%s/%s\n' "$DECISION_DIR" "$1"; }
arming_path() { printf '%s/.arming-%s\n' "$DECISION_DIR" "$1"; }
armed_path() { printf '%s/.armed-%s\n' "$DECISION_DIR" "$1"; }

identity_value() {
  local value="$1"
  [[ -n "$value" && "$value" != *$'\n'* && "$value" != *'='* ]] || return 1
  printf '%s\n' "$value"
}

boot_identity() {
  local value
  if [[ -n "$boot_id_cmd" ]]; then value="$(bash -c "$boot_id_cmd")" || return 1
  else value="$(cat /proc/sys/kernel/random/boot_id)" || return 1; fi
  identity_value "$value"
}

process_start_identity() {
  local pid="$1" value
  if [[ -n "$process_start_cmd" ]]; then
    value="$(bash -c "$process_start_cmd" -- "$pid")" || return 1
  else
    value="$(awk '{ line=$0; sub(/^.*[)] /, "", line); n=split(line, f, / +/); if (n >= 20) print f[20] }' "/proc/$pid/stat" 2>/dev/null)" || return 1
  fi
  identity_value "$value"
}

owner_is_live() {
  local file="$1" pid recorded_boot recorded_start current_boot current_start
  pid="$(read_field "$file" pid 2>/dev/null || true)"
  recorded_boot="$(read_field "$file" owner_boot 2>/dev/null || true)"
  recorded_start="$(read_field "$file" owner_start 2>/dev/null || true)"
  [[ "$pid" =~ ^[0-9]+$ && -n "$recorded_boot" && -n "$recorded_start" ]] || return 1
  kill -0 "$pid" 2>/dev/null || return 1
  current_boot="$(boot_identity 2>/dev/null || true)"
  current_start="$(process_start_identity "$pid" 2>/dev/null || true)"
  [[ -n "$current_boot" && -n "$current_start" &&
     "$current_boot" == "$recorded_boot" && "$current_start" == "$recorded_start" ]]
}

ready_generation() {
  local pending ready
  pending="$(read_generation "$DEADMAN_STATE")" || return 1
  ready="$(read_generation "$DEADMAN_READY")" || return 1
  [[ "$pending" == "$ready" ]] || return 1
  printf '%s\n' "$pending"
}

loopback_connection() {
  local client_addr client_port server_addr server_port extra
  IFS=' ' read -r client_addr client_port server_addr server_port extra <<<"${SSH_CONNECTION:-}"
  [[ -n "$client_addr" && -n "$client_port" && -n "$server_addr" && -n "$server_port" && -z "${extra:-}" ]] || return 1
  [[ "$server_port" == "$port" ]] || return 1
  [[ "$server_addr" == "::1" || "$server_addr" == 127.* || "$server_addr" == ::ffff:127.* ]]
}

decision_barrier() {
  local attempts=0
  [[ -n "$decision_ready_file" ]] || return 0
  : >"$decision_ready_file"
  while [[ ! -e "$decision_release_file" ]]; do
    attempts=$((attempts + 1))
    if ((attempts > 500)); then
      echo "error: timed out at hermetic decision barrier" >&2
      return 1
    fi
    sleep 0.01
  done
}

decision_outcome() {
  local path
  path="$(decision_path "$1")"
  read_field "$path" outcome
}

wait_for_arming() {
  local generation="$1" wanted="$2" owner complete outcome tmp polls=0
  owner="$(arming_path "$generation")"
  complete="$(armed_path "$generation")"
  while true; do
    if [[ -e "$complete" ]]; then
      [[ "$(read_generation "$complete" 2>/dev/null || true)" == "$generation" &&
         "$(read_field "$complete" outcome 2>/dev/null || true)" == "armed" &&
         "$(read_field "$complete" port 2>/dev/null || true)" == "$port" &&
         "$(read_generation "$owner" 2>/dev/null || true)" == "$generation" &&
         "$(read_field "$owner" outcome 2>/dev/null || true)" == "arming" ]] || return 1
      return 0
    fi
    if [[ ! -e "$owner" ]]; then
      [[ "$wanted" == "reverting" ]] || return 1
      mkdir -p "$DECISION_DIR"
      tmp="$(mktemp "$DECISION_DIR/.prearm-revert.XXXXXX")"
      printf 'generation=%s\noutcome=reverting\npid=%s\nat=%s\nport=%s\n' \
        "$generation" "$$" "$(date -u +%FT%TZ)" "$port" >"$tmp"
      if ln "$tmp" "$owner" 2>/dev/null; then :; fi
      rm -f "$tmp"
      continue
    fi
    [[ "$(read_generation "$owner" 2>/dev/null || true)" == "$generation" ]] || return 1
    outcome="$(read_field "$owner" outcome 2>/dev/null || true)"
    if [[ "$outcome" == "reverting" ]]; then
      [[ "$wanted" == "reverting" ]]
      return
    fi
    [[ "$outcome" == "arming" ]] || return 1
    if ! owner_is_live "$owner"; then
      # The owner died. Its immutable ownership record stays in place: a
      # callback may publish the terminal revert without ever unlinking a
      # pathname at which a verifier could have just published `verified`.
      [[ "$wanted" == "reverting" ]]
      return
    fi
    [[ -z "$arming_wait_file" ]] || : >"$arming_wait_file"
    polls=$((polls + 1))
    if [[ -n "$arming_max_polls" && "$polls" -ge "$arming_max_polls" ]]; then return 1; fi
    sleep 0.01
  done
}

claim_arming() {
  local generation="$1" path tmp nonce owner_boot owner_start
  if previewing; then return 0; fi
  path="$(arming_path "$generation")"
  mkdir -p "$DECISION_DIR"
  owner_boot="$(boot_identity)" || {
    echo "error: cannot identify the current boot; refusing an unbounded arming claim" >&2
    return 1
  }
  owner_start="$(process_start_identity "$$")" || {
    echo "error: cannot identify the arming process start; refusing an unbounded arming claim" >&2
    return 1
  }
  nonce="$(new_generation)-$RANDOM"
  tmp="$(mktemp "$DECISION_DIR/.arming.XXXXXX")"
  printf 'generation=%s\noutcome=arming\npid=%s\nowner_boot=%s\nowner_start=%s\nnonce=%s\nat=%s\nport=%s\n' \
    "$generation" "$$" "$owner_boot" "$owner_start" "$nonce" "$(date -u +%FT%TZ)" "$port" >"$tmp"
  if ! ln "$tmp" "$path" 2>/dev/null; then
    rm -f "$tmp"
    echo "error: this dead-man generation is already owned or decided" >&2
    return 1
  fi
  rm -f "$tmp"
  if [[ -e "$(decision_path "$generation")" || -e "$(armed_path "$generation")" ]]; then
    echo "error: this dead-man generation already has a terminal or completed decision" >&2
    return 1
  fi
  arming_nonce="$nonce"
}

release_arming() {
  local generation="$1" path complete tmp
  if previewing; then return 0; fi
  path="$(arming_path "$generation")"
  complete="$(armed_path "$generation")"
  if [[ "$(read_field "$path" outcome 2>/dev/null || true)" != "arming" ||
        "$(read_field "$path" pid 2>/dev/null || true)" != "$$" ||
        "$(read_field "$path" nonce 2>/dev/null || true)" != "$arming_nonce" ]]; then
    echo "error: arm lost ownership of its generation decision" >&2
    return 1
  fi
  if [[ -e "$(decision_path "$generation")" ]]; then
    echo "error: a terminal decision appeared while arm still owned the generation" >&2
    return 1
  fi
  tmp="$(mktemp "$DECISION_DIR/.armed.XXXXXX")"
  printf 'generation=%s\noutcome=armed\nat=%s\nport=%s\n' \
    "$generation" "$(date -u +%FT%TZ)" "$port" >"$tmp"
  if ! ln "$tmp" "$complete" 2>/dev/null; then
    rm -f "$tmp"
    echo "error: arm completion for this generation already exists" >&2
    return 1
  fi
  rm -f "$tmp"
  printf 'WROTE %s\n' "$complete"
}

arm_barrier() {
  local attempts=0
  [[ -n "$arm_ready_file" ]] || return 0
  : >"$arm_ready_file"
  while [[ ! -e "$arm_release_file" ]]; do
    attempts=$((attempts + 1))
    if ((attempts > 500)); then
      echo "error: timed out at hermetic arm barrier" >&2
      return 1
    fi
    sleep 0.01
  done
}

# `ln` is the compare-and-swap: verified and reverting contenders prepare
# complete files, then exactly one hard-links its value into the generation's
# absent decision path. The winner is durable across a crash; later callbacks
# resume `reverting` or honor `verified` rather than reopening the race.
claim_decision() {
  local generation="$1" wanted="$2" path tmp outcome
  path="$(decision_path "$generation")"
  wait_for_arming "$generation" "$wanted" || return 4
  if [[ ! -e "$path" ]]; then
    # The race seam sits AFTER the existence check so the self-test races
    # the hard link itself, not the check: a check-then-write here must
    # turn its contention cases red (re-review C1-3).
    decision_barrier || return 4
    mkdir -p "$DECISION_DIR"
    tmp="$(mktemp "$DECISION_DIR/.claim.XXXXXX")"
    printf 'generation=%s\noutcome=%s\nat=%s\nport=%s\n' \
      "$generation" "$wanted" "$(date -u +%FT%TZ)" "$port" >"$tmp"
    if ln "$tmp" "$path" 2>/dev/null; then :; fi
    rm -f "$tmp"
  fi
  if [[ "$(read_generation "$path" 2>/dev/null || true)" != "$generation" ]]; then return 4; fi
  outcome="$(decision_outcome "$generation" 2>/dev/null || true)"
  case "$outcome" in
    "$wanted") return 0 ;;
    verified) return 3 ;;
    reverting) return 2 ;;
    *) return 4 ;;
  esac
}

# `systemctl is-active <unit>` for each candidate, or the seam's answer.
# Only stable, named states are evidence. An empty answer, `unknown`, a
# transition, or a status/output mismatch is a control-plane failure, not an
# inactive unit that permits us to guess the bind owner.
# A unit that does not EXIST prints `inactive` and exits 4: LSB code 4 is
# "no such unit" in systemctl(1)'s table, and systemctl returns it exactly
# when the unit's LoadState is `not-found` (v255 and v259 alike). Fedora has
# no `ssh.socket`, Debian no `sshd.socket`, and a cancelled legacy dead-man
# is gone — each of them is NOT running. Reading code 4 as inconclusive
# refused every verb on the gortyn/2.4-flipped seats (gortyn/3.4 F1 finding
# D1, odin 2026-09-14). `active`/`failed`/an empty answer at 4 stay
# inconclusive; the self-test's case (8) holds this premise against a live
# systemd wherever one answers.
unit_state() {
  local unit="$1" output rc
  if [[ -n "$unit_state_cmd" ]]; then
    if output="$(bash -c "$unit_state_cmd" -- "$unit")"; then rc=0; else rc=$?; fi
  elif [[ "$dry_run" == 1 && -n "$prefix" ]]; then
    case "$unit" in proxenos-loopback-deadman-*.timer) output=active; rc=0 ;; *) output=inactive; rc=3 ;; esac
  else
    if output="$(systemctl is-active "$unit" 2>/dev/null)"; then rc=0; else rc=$?; fi
  fi
  output="$(printf '%s\n' "$output" | awk 'NF { value=$0 } END { gsub(/^[[:space:]]+|[[:space:]]+$/, "", value); print value }')"
  case "$output:$rc" in
    active:0) printf 'active\n' ;;
    inactive:0|inactive:3|inactive:4|failed:0|failed:3) printf '%s\n' "$output" ;;
    *)
      echo "error: systemd state for $unit is inconclusive (status=$rc, output='${output:-<empty>}')" >&2
      return 1 ;;
  esac
}

unit_enabled() {
  local unit="$1" output rc
  if [[ -n "$unit_enabled_cmd" ]]; then
    if output="$(bash -c "$unit_enabled_cmd" -- "$unit")"; then rc=0; else rc=$?; fi
  elif [[ "$dry_run" == 1 && -n "$prefix" ]]; then
    output=enabled; rc=0
  else
    if output="$(systemctl is-enabled "$unit" 2>/dev/null)"; then rc=0; else rc=$?; fi
  fi
  output="$(printf '%s\n' "$output" | awk 'NF { value=$0 } END { gsub(/^[[:space:]]+|[[:space:]]+$/, "", value); print value }')"
  [[ "$rc" == 0 && "$output" == enabled ]] || {
    echo "error: systemd enablement for $unit is inconclusive (status=$rc, output='${output:-<empty>}')" >&2
    return 1
  }
  printf 'enabled\n'
}

# Which unit owns the listening socket. Distros disagree on the names
# (Fedora `sshd.*`, Debian `ssh.*`), so both are probed; a socket unit that
# is active WINS, because sshd_config's ListenAddress is dead under it.
SOCKET_UNIT=""
SERVICE_UNIT=""
OWNER=""
# Sets the three globals. NOT a value-returning function on purpose: called in
# a command substitution it would detect inside a subshell and the unit names
# would never reach the caller — which left `systemctl restart` with an empty
# argument after the drop-in had already been written (caught by the self-test).
detect_owner() {
  local u state inconclusive=0
  SOCKET_UNIT=""
  SERVICE_UNIT=""
  for u in sshd.socket ssh.socket; do
    if state="$(unit_state "$u")"; then
      if [[ "$state" == "active" ]]; then SOCKET_UNIT="$u"; break; fi
    else inconclusive=1; fi
  done
  for u in sshd.service ssh.service; do
    if state="$(unit_state "$u")"; then
      if [[ "$state" == "active" ]]; then SERVICE_UNIT="$u"; break; fi
    else inconclusive=1; fi
  done
  if [[ "$inconclusive" == 1 && -z "$owner_override" ]]; then
    echo "error: cannot determine the systemd listener owner; use --owner only after inspecting it manually" >&2
    return 1
  fi
  [[ -n "$SERVICE_UNIT" ]] || SERVICE_UNIT="sshd.service"
  if [[ -n "$owner_override" ]]; then OWNER="$owner_override"
  elif [[ -n "$SOCKET_UNIT" ]]; then OWNER="socket"
  else OWNER="service"; fi
}

validate_deadman_resources() {
  local generation="$1" timer_unit boot_name boot_path self state
  timer_unit="$(deadman_unit "$generation").timer"
  boot_name="$(boot_unit_name "$generation")"
  boot_path="$(boot_unit_path "$generation")"
  self="$(durable_path "$generation")"
  [[ "$(read_generation "$DEADMAN_CLAIM" 2>/dev/null || true)" == "$generation" ]] || {
    echo "error: dead-man creation claim is missing for generation $generation" >&2
    return 1
  }
  [[ -x "$self" ]] || { echo "error: dead-man durable copy is missing for generation $generation" >&2; return 1; }
  [[ -f "$boot_path" ]] || { echo "error: dead-man boot unit is missing for generation $generation" >&2; return 1; }
  state="$(unit_state "$timer_unit")" || return 1
  [[ "$state" == active ]] || { echo "error: dead-man timer is not active for generation $generation" >&2; return 1; }
  unit_enabled "$boot_name" >/dev/null || return 1
}

deadman_barrier() {
  local attempts=0
  [[ -n "$deadman_ready_file" ]] || return 0
  : >"$deadman_ready_file"
  while [[ ! -e "$deadman_release_file" ]]; do
    attempts=$((attempts + 1))
    if ((attempts > 500)); then
      echo "error: timed out at hermetic dead-man barrier" >&2
      return 1
    fi
    sleep 0.01
  done
}

claim_deadman_creation() {
  local generation="$1" tmp
  if previewing; then return 0; fi
  mkdir -p "$(dirname "$DEADMAN_CLAIM")"
  tmp="$(mktemp "${DEADMAN_CLAIM}.tmp.XXXXXX")"
  printf 'generation=%s\npid=%s\nat=%s\n' "$generation" "$$" "$(date -u +%FT%TZ)" >"$tmp"
  if ! ln "$tmp" "$DEADMAN_CLAIM" 2>/dev/null; then
    rm -f "$tmp"
    echo "error: another dead-man creation already owns this seat" >&2
    return 1
  fi
  rm -f "$tmp"
}

# The listening set, classified BY ADDRESS — the same rule as
# tools/fleet/scan-ssh-exposure.sh, which stays the authority (this is the
# on-box half; the scanner's off-box leg is the gate).
listen_rows() {
  if [[ -n "$listen_cmd" ]]; then bash -c "$listen_cmd" -- "$port"; return; fi
  ss -ltnH "sport = :$port"
}
classify() {
  awk '
    BEGIN { rank["loopback"]=1; rank["lan"]=2; rank["wildcard"]=3; worst="" }
    function note(cls) { if (rank[cls] > rank[worst]) worst = cls }
    { addr = $4; sub(/:[0-9]+$/, "", addr); if (addr == "") next
      sub(/^\[/, "", addr); sub(/\]$/, "", addr)
      if (addr == "::1" || addr ~ /^127\./ || addr ~ /^::ffff:127\./) note("loopback")
      else if (addr == "0.0.0.0" || addr == "::" || addr == "*") note("wildcard")
      else note("lan") }
    END { print (worst == "" ? "none" : worst) }
  '
}

socket_dropin() {
  [[ -n "$SOCKET_UNIT" ]] || SOCKET_UNIT="sshd.socket"
  p "/etc/systemd/system/${SOCKET_UNIT}.d/10-proxenos-loopback.conf"
}

do_arm() {
  local generation deadman_port
  if [[ -e "$STATE" ]]; then
    echo "error: a flip state already exists; revert it before arming another generation" >&2
    return 1
  fi
  if previewing; then
    generation="dry-run-preview"
    deadman_port="$port"
  else
    generation="$(ready_generation)" || {
      echo "error: no complete dead-man generation; run deadman before arm" >&2
      return 1
    }
    deadman_port="$(read_field "$DEADMAN_STATE" port)" || {
      echo "error: dead-man state has no unique port" >&2
      return 1
    }
  fi
  if [[ "$deadman_port" != "$port" ]]; then
    echo "error: dead-man protects port $deadman_port, not requested port $port" >&2
    return 1
  fi
  if [[ -e "$MARKER" ]]; then
    echo "error: stale verified marker present; run revert before arming" >&2
    return 1
  fi
  if ! previewing; then validate_deadman_resources "$generation"; fi
  # Owner discovery is a prerequisite, not an owned mutation. Publishing an
  # arming claim before an inconclusive systemd query would poison the ready
  # generation and prevent a corrected retry.
  detect_owner
  local owner="$OWNER"
  claim_arming "$generation"
  write_control_file "$STATE" "generation=$generation
owner=$owner
socket_unit=${SOCKET_UNIT:-}
service_unit=${SERVICE_UNIT}
port=$port
armed=$(date -u +%FT%TZ)
"
  arm_barrier
  if [[ "$owner" == "socket" ]]; then
    # systemd owns the bind: ListenStream must be CLEARED before it is set,
    # or the drop-in only appends to the wildcard the vendor unit declares.
    write_file "$(socket_dropin)" "[Socket]
ListenStream=
ListenStream=127.0.0.1:${port}
ListenStream=[::1]:${port}
"
    run systemctl daemon-reload
    run systemctl restart "${SOCKET_UNIT:-sshd.socket}"
  else
    write_file "$DROPIN" "# gortyn/2.4 P2-16: this seat is reachable over the Proxenos mesh only.
# Revert with tools/gortyn-m24/loopback-sshd-linux.sh revert.
ListenAddress 127.0.0.1
ListenAddress ::1
"
    run restorecon -F "$DROPIN"
    run sshd -t
    run systemctl restart "$SERVICE_UNIT"
  fi
  release_arming "$generation"
  printf 'ARMED (%s owns the bind); now run: verify\n' "$owner"
}

do_revert() {
  local owner state_generation="" state_port cleanup_generation="" decision_rc

  if [[ -e "$STATE" ]]; then
    state_generation="$(read_generation "$STATE" 2>/dev/null || true)"
    if [[ "$(field_count "$STATE" generation)" != 0 && -z "$state_generation" ]]; then
      echo "error: malformed rollback generation; refusing to treat it as legacy state" >&2
      return 1
    fi
  fi
  if [[ -n "$callback_generation" ]]; then
    if [[ -e "$STATE" ]]; then
      if [[ -z "$state_generation" || "$state_generation" != "$callback_generation" ]]; then
        printf 'stale dead-man generation %s ignored\n' "$callback_generation"
        return 0
      fi
    elif [[ "$(read_generation "$DEADMAN_STATE" 2>/dev/null || true)" != "$callback_generation" ]]; then
      printf 'stale dead-man generation %s ignored\n' "$callback_generation"
      return 0
    fi
    if claim_decision "$callback_generation" reverting; then
      decision_rc=0
    else
      decision_rc=$?
    fi
    if [[ "$decision_rc" == 3 ]]; then
      cleanup_generation_resources "$callback_generation"
      printf 'dead-man generation %s is verified; callback cancelled\n' "$callback_generation"
      return 0
    elif [[ "$decision_rc" != 0 ]]; then
      echo "error: dead-man decision is malformed or belongs to another outcome" >&2
      return 1
    fi
    cleanup_generation="$callback_generation"
  elif [[ -n "$state_generation" ]]; then
    cleanup_generation="$state_generation"
  elif [[ -n "$(read_generation "$DEADMAN_STATE" 2>/dev/null || true)" ]]; then
    cleanup_generation="$(read_generation "$DEADMAN_STATE")"
  elif [[ -n "$(read_generation "$DEADMAN_CLAIM" 2>/dev/null || true)" ]]; then
    cleanup_generation="$(read_generation "$DEADMAN_CLAIM")"
  fi

  if [[ -z "$callback_generation" && -n "$cleanup_generation" ]]; then
    if claim_decision "$cleanup_generation" reverting; then
      decision_rc=0
    else
      decision_rc=$?
    fi
    # An explicit operator revert is allowed after verification, but no
    # malformed or cross-generation decision may be guessed through.
    if [[ "$decision_rc" != 0 && "$decision_rc" != 3 ]]; then
      echo "error: generation decision is malformed; refusing rollback without a trustworthy state" >&2
      return 1
    fi
  fi

  if [[ ! -e "$STATE" ]]; then
    if [[ ( -e "$DEADMAN_STATE" || -e "$DEADMAN_CLAIM" ) && -z "$cleanup_generation" ]]; then
      echo "error: malformed dead-man state or creation claim; its resources require manual recovery" >&2
      return 1
    fi
    if [[ -e "$DROPIN" || -e "$(p /etc/systemd/system/sshd.socket.d/10-proxenos-loopback.conf)" || -e "$(p /etc/systemd/system/ssh.socket.d/10-proxenos-loopback.conf)" ]]; then
      echo "error: loopback artifact exists without rollback state; recover it by hand" >&2
      return 1
    fi
    if [[ -n "$cleanup_generation" ]]; then cleanup_generation_resources "$cleanup_generation"
    else cleanup_legacy_resources; fi
    remove_file "$MARKER"
    printf 'REVERTED (no flip state was present)\n'
    return 0
  fi

  owner="$(read_field "$STATE" owner)" || {
    echo "error: rollback state has no unique owner; refusing to guess" >&2
    return 1
  }
  SOCKET_UNIT="$(read_field "$STATE" socket_unit)" || {
    echo "error: rollback state has no unique socket_unit; refusing to guess" >&2
    return 1
  }
  SERVICE_UNIT="$(read_field "$STATE" service_unit)" || {
    echo "error: rollback state has no unique service_unit; refusing to guess" >&2
    return 1
  }
  state_port="$(read_field "$STATE" port)" || {
    echo "error: rollback state has no unique port; refusing to guess" >&2
    return 1
  }
  if [[ "$owner" != "service" && "$owner" != "socket" ]] ||
     [[ -n "$SOCKET_UNIT" && ! "$SOCKET_UNIT" =~ ^[A-Za-z0-9_.@-]+$ ]] ||
     [[ -z "$SERVICE_UNIT" || ! "$SERVICE_UNIT" =~ ^[A-Za-z0-9_.@-]+$ ]] ||
     ! [[ "$state_port" =~ ^[0-9]{1,5}$ ]] || ((10#$state_port < 1 || 10#$state_port > 65535)) ||
     [[ "$owner" == "socket" && -z "$SOCKET_UNIT" ]]; then
    echo "error: malformed rollback state; refusing to guess how to restore sshd" >&2
    return 1
  fi
  remove_file "$DROPIN"
  remove_file "$(socket_dropin)"
  if [[ "$owner" == "socket" ]]; then
    run systemctl daemon-reload
    run systemctl restart "${SOCKET_UNIT:-sshd.socket}"
  else
    run sshd -t
    run systemctl restart "$SERVICE_UNIT"
  fi
  if [[ -n "$cleanup_generation" ]]; then cleanup_generation_resources "$cleanup_generation"
  else cleanup_legacy_resources; fi
  # The legacy marker and rollback state are also guards against an old,
  # generation-less callback authorizing a later flip. Keep both until its
  # timer and already-fired service have been proved quiescent.
  remove_file "$MARKER"
  remove_file "$STATE"
  printf 'REVERTED (the LAN listener is back)\n'
}

# Is a dead-man callback for the generation running now? 0 yes, 1 no, 2
# unknown. The timer's transient service reads `active` while it runs; the
# Type=oneshot boot unit reads `activating`. unit_state's stricter reading
# (owner detection) treats a transition as inconclusive, so this asks itself.
rollback_running() {
  local generation="$1" unit output rc
  for unit in "$(deadman_unit "$generation").service" "$(boot_unit_name "$generation")"; do
    if [[ -n "$unit_state_cmd" ]]; then
      if output="$(bash -c "$unit_state_cmd" -- "$unit")"; then rc=0; else rc=$?; fi
    elif [[ "$dry_run" == 1 && -n "$prefix" ]]; then
      output=inactive; rc=3
    else
      if output="$(systemctl is-active "$unit" 2>/dev/null)"; then rc=0; else rc=$?; fi
    fi
    output="$(printf '%s\n' "$output" | awk 'NF { value=$0 } END { gsub(/^[[:space:]]+|[[:space:]]+$/, "", value); print value }')"
    case "$output:$rc" in
      active:0|activating:*|deactivating:*|reloading:*) return 0 ;;
      inactive:0|inactive:3|inactive:4|failed:0|failed:3) ;;
      *) return 2 ;;
    esac
  done
  return 1
}

do_verify() {
  local class rows generation state_port decision_rc running_rc
  generation="$(ready_generation)" || {
    echo "error: no complete current dead-man generation; refusing to verify" >&2
    return 1
  }
  if [[ "$(read_generation "$STATE" 2>/dev/null || true)" != "$generation" ]]; then
    echo "error: flip state and dead-man generation do not match" >&2
    return 1
  fi
  state_port="$(read_field "$STATE" port)" || {
    echo "error: flip state has no unique port" >&2
    return 1
  }
  if [[ "$state_port" != "$port" ]]; then
    echo "error: flip state is for port $state_port, not requested port $port" >&2
    return 1
  fi
  rows="$(listen_rows)"
  class="$(printf '%s\n' "$rows" | classify)"
  printf 'on-node class: %s\n' "$class"
  if [[ "$class" != "loopback" ]]; then
    printf 'NOT loopback-only — leaving the dead-man armed. Fix or revert.\n' >&2
    return 1
  fi
  if ! loopback_connection; then
    printf 'Loopback bind verified, but this command did not arrive through the loopback listener; leaving the dead-man armed.\n' >&2
    printf 'Reconnect through the mesh alias (or ssh 127.0.0.1 from the console) and verify again.\n' >&2
    return 1
  fi
  if claim_decision "$generation" verified; then
    decision_rc=0
  else
    decision_rc=$?
  fi
  if [[ "$decision_rc" == 2 ]]; then
    # A callback whose every attempt failed leaves `reverting` recorded and
    # nothing running: "in control" would strand the flip until a boot.
    if rollback_running "$generation"; then running_rc=0; else running_rc=$?; fi
    case "$running_rc" in
      0) printf 'A revert callback already claimed this generation, and its rollback is running; leaving it in control.\n' >&2 ;;
      1) printf 'A revert callback already claimed this generation, and no rollback is running: run revert.\n' >&2 ;;
      *) printf 'A revert callback already claimed this generation; whether its rollback still runs is unknown (systemctl status %s.service %s): if it is not running, run revert.\n' \
           "$(deadman_unit "$generation")" "$(boot_unit_name "$generation")" >&2 ;;
    esac
    return 1
  fi
  if [[ "$decision_rc" != 0 ]]; then
    printf 'A revert callback already claimed this generation; leaving its rollback in control.\n' >&2
    return 1
  fi
  cleanup_generation_resources "$generation"
  printf 'VERIFIED loopback-only; the dead-man is cancelled.\n'
  printf 'This proves only that cancellation ran through the loopback listener, not the mesh path.\n'
  printf 'The GATE and mesh proof are off-box: tools/fleet/scan-ssh-exposure.sh --expect-loopback\n'
}

do_deadman() {
  # Two independent paths, both undone by `verify`: a timer for a lost
  # session, a boot unit for a reboot while flipped. Both are gated on the
  # generation decision, so a verified seat survives either firing.
  # Install the durable copy FIRST: both paths below execute it, and the
  # /run copy this process runs from is deleted when it exits.
  local self generation timer_unit boot_name boot_path legacy_unit legacy_state
  if [[ -e "$STATE" || -e "$DEADMAN_STATE" || -e "$DEADMAN_READY" || -e "$DEADMAN_CLAIM" || -e "$MARKER" ||
        -e "$DROPIN" || -e "$(p /etc/systemd/system/sshd.socket.d/10-proxenos-loopback.conf)" ||
        -e "$(p /etc/systemd/system/ssh.socket.d/10-proxenos-loopback.conf)" || -e "$LEGACY_BOOT_UNIT" ||
        -e "$LEGACY_DURABLE" ]]; then
    echo "error: prior flip/dead-man artifacts exist; run revert before arming a new generation" >&2
    return 1
  fi
  # A timer may already have fired into its fixed `.service`, and a partial
  # legacy cleanup may have removed every pathname while leaving either unit
  # live. Positive state for BOTH units is therefore part of admission. An
  # empty/unknown/error answer must not become permission to reuse the seat.
  if previewing; then
    printf 'WOULD CHECK: legacy dead-man timer and service are quiescent\n'
  else
    for legacy_unit in "${LEGACY_DEADMAN_UNIT}.timer" "${LEGACY_DEADMAN_UNIT}.service"; do
      legacy_state="$(unit_state "$legacy_unit")" || {
        echo "error: cannot prove legacy dead-man unit $legacy_unit is quiescent; run revert before arming a new generation" >&2
        return 1
      }
      [[ "$legacy_state" == inactive || "$legacy_state" == failed ]] || {
        echo "error: legacy dead-man unit $legacy_unit is still $legacy_state; run revert before arming a new generation" >&2
        return 1
      }
    done
  fi
  generation="$(new_generation)"
  # The absence preflight is necessarily racy. Both contenders may pass it;
  # only this hard-link claim is the mutation authority for the generation.
  deadman_barrier
  claim_deadman_creation "$generation"
  self="$(durable_path "$generation")"
  timer_unit="$(deadman_unit "$generation")"
  boot_name="$(boot_unit_name "$generation")"
  boot_path="$(boot_unit_path "$generation")"
  write_control_file "$DEADMAN_STATE" "generation=$generation
port=$port
created=$(date -u +%FT%TZ)
"
  if previewing; then
    printf 'WOULD WRITE: %s\n' "$self"
  else
    mkdir -p "$(dirname "$self")"
    cat "${PROXENOS_LOOPBACK_SELF_COPY:-$0}" >"$self"
    chmod 0700 "$self"
    printf 'WROTE %s\n' "$self"
  fi
  run systemd-run --unit "$timer_unit" --on-active "${deadman_minutes}min" \
    "$self" --port "$port" --generation "$generation" revert
  write_file "$boot_path" "[Unit]
Description=Proxenos loopback-sshd dead-man (revert an unverified flip at boot)
After=network.target

[Service]
Type=oneshot
ExecStart=$self --port $port --generation $generation revert

[Install]
WantedBy=multi-user.target
"
  run systemctl daemon-reload
  run systemctl enable "$boot_name"
  if ! previewing; then validate_deadman_resources "$generation"; fi
  write_control_file "$DEADMAN_READY" "generation=$generation
ready=$(date -u +%FT%TZ)
"
  printf 'DEAD-MAN armed: revert in %s min unless verified, and again at boot.\n' "$deadman_minutes"
  printf 'Generation %s is complete; both paths execute %s.\n' "$generation" "$self"
}

cleanup_generation_resources() {
  local generation="$1" timer_unit boot_name boot_path
  timer_unit="$(deadman_unit "$generation")"
  boot_name="$(boot_unit_name "$generation")"
  boot_path="$(boot_unit_path "$generation")"
  run_ok systemctl stop "${timer_unit}.timer"
  run_ok systemctl reset-failed "$timer_unit"
  if [[ -e "$boot_path" ]]; then
    run_ok systemctl disable "$boot_name"
    remove_file "$boot_path"
    run_ok systemctl daemon-reload
  fi
  if [[ "$(read_generation "$DEADMAN_READY" 2>/dev/null || true)" == "$generation" ]]; then remove_file "$DEADMAN_READY"; fi
  if [[ "$(read_generation "$DEADMAN_STATE" 2>/dev/null || true)" == "$generation" ]]; then
    remove_file "$DEADMAN_STATE"
  fi
  if [[ "$(read_generation "$DEADMAN_CLAIM" 2>/dev/null || true)" == "$generation" ]]; then
    remove_file "$DEADMAN_CLAIM"
  fi
  remove_file "$(durable_path "$generation")"
  printf 'dead-man cancelled\n'
}

cleanup_legacy_resources() {
  local state unit
  run_ok systemctl stop "${LEGACY_DEADMAN_UNIT}.timer" "${LEGACY_DEADMAN_UNIT}.service"
  for unit in "${LEGACY_DEADMAN_UNIT}.timer" "${LEGACY_DEADMAN_UNIT}.service"; do
    state="$(unit_state "$unit")" || {
      echo "error: cannot prove legacy dead-man unit $unit is stopped; keeping its guards" >&2
      return 1
    }
    [[ "$state" == inactive || "$state" == failed ]] || {
      echo "error: legacy dead-man unit $unit is still $state; keeping its guards" >&2
      return 1
    }
  done
  if [[ -e "$LEGACY_BOOT_UNIT" ]]; then
    run systemctl disable proxenos-loopback-deadman-boot.service
    remove_file "$LEGACY_BOOT_UNIT"
    run systemctl daemon-reload
  fi
  run_ok systemctl reset-failed "$LEGACY_DEADMAN_UNIT"
  remove_file "$LEGACY_DURABLE"
  printf 'legacy dead-man cancelled\n'
}

# A dead-man callback that fails after it recorded `reverting` is retried
# here, a bounded number of times: neither systemd path restarts it (the
# transient service has no Restart=, the boot unit is a oneshot), so a
# single failure would wait for the next boot while `verify` refuses. Each
# attempt runs in a subshell under `set -e`, exactly as one callback would;
# the decision claim and the restore are idempotent, so a retry resumes
# where the failed attempt stopped.
callback_attempts=3
callback_retry_seconds=60
[[ -z "$prefix" ]] || callback_retry_seconds=0
callback_revert() {
  local attempt=1 rc
  while true; do
    set +e
    (set -e; do_revert)
    rc=$?
    set -e
    [[ "$rc" != 0 ]] || return 0
    if ((attempt >= callback_attempts)); then
      echo "error: dead-man rollback for generation $callback_generation failed after $attempt attempts; run revert" >&2
      return "$rc"
    fi
    echo "dead-man rollback attempt $attempt failed (status $rc); retrying in ${callback_retry_seconds}s" >&2
    sleep "$callback_retry_seconds"
    attempt=$((attempt + 1))
  done
}

do_public_cancel() {
  local state_generation
  if ! loopback_connection; then
    echo "error: cancel must arrive through the loopback listener" >&2
    return 1
  fi
  state_generation="$(read_generation "$STATE" 2>/dev/null || true)"
  if [[ -n "$state_generation" ]]; then
    [[ "$(decision_outcome "$state_generation" 2>/dev/null || true)" == "verified" ]] || {
      echo "error: only a verified current generation may be cancelled" >&2
      return 1
    }
    cleanup_generation_resources "$state_generation"
  elif [[ -e "$STATE" && -e "$MARKER" ]]; then
    # The four seats flipped by the original scripts have no generation.
    cleanup_legacy_resources
  else
    echo "error: no verified flip state to cancel" >&2
    return 1
  fi
}

do_status() {
  local state_generation verified="no"
  detect_owner
  state_generation="$(read_generation "$STATE" 2>/dev/null || true)"
  if [[ -n "$state_generation" && "$(decision_outcome "$state_generation" 2>/dev/null || true)" == "verified" ]]; then
    verified="yes"
  elif [[ -z "$state_generation" && -e "$MARKER" ]]; then
    verified="yes (legacy)"
  fi
  printf 'bind owner:   %s (socket=%s service=%s)\n' "$OWNER" "${SOCKET_UNIT:-none}" "$SERVICE_UNIT"
  printf 'drop-in:      %s\n' "$([[ -e "$DROPIN" ]] && echo present || echo absent)"
  printf 'socket drop-in: %s\n' "$([[ -e "$(socket_dropin)" ]] && echo present || echo absent)"
  printf 'generation:   %s\n' "$(read_generation "$STATE" 2>/dev/null || echo legacy-or-none)"
  printf 'verified:     %s\n' "$verified"
  printf 'dead-man:     %s\n' "$([[ -e "$DEADMAN_READY" ]] && echo armed || echo absent)"
  printf 'on-node class: %s\n' "$(listen_rows | classify)"
}

# ---- self-test: every verb dry-run under a temp prefix; no box is touched ----
if [[ "$self_test" == 1 ]]; then
  fail=0
  checks=0
  # The self-test runs from mesh sessions too (odin, 2026-09-02): a
  # caller's loopback SSH_CONNECTION let the direct-local verify case pass
  # for the wrong reason. Every case sets the value it needs; none inherits.
  unset SSH_CONNECTION
  skipped=0
  chk() {
    checks=$((checks + 1))
    if [[ "$2" == "$3" ]]; then printf 'PASS  %s\n' "$1"
    else printf 'FAIL  %s: got %q, want %q\n' "$1" "$2" "$3" >&2; fail=1; fi
  }
  stage="$(mktemp -d /tmp/loopback-linux-self-test.XXXXXX)"
  stage="$(cd "$stage" && pwd -P)"
  # bash 3.2 (macOS) reports a `set -u` abort as exit 0 once an EXIT trap
  # has run, so an aborted self-test would read as passed; the summary
  # line is the sentinel and its absence is exit 70 on every bash.
  self_test_done=0
  self_test_exit() {
    rm -rf "$stage"
    if [[ $self_test_done != 1 ]]; then
      printf 'loopback-sshd-linux self-test ABORTED before its summary\n' >&2
      exit 70
    fi
  }
  trap self_test_exit EXIT
  # A private child deliberately exits after installing the sentinel. The
  # parent below proves that an early abort cannot be mistaken for success.
  if [[ "${PROXENOS_LOOPBACK_SELF_TEST_ABORT:-0}" == 1 ]]; then
    exit 71
  fi
  abort_out="$stage/abort.out"
  if PROXENOS_LOOPBACK_SELF_TEST_ABORT=1 "$0" --self-test >"$abort_out" 2>&1; then
    abort_status=0
  else
    abort_status=$?
  fi
  chk 'an aborted self-test exits through the sentinel' "$abort_status" 70
  chk 'an aborted self-test prints the sentinel line' \
    "$(grep -Fxc 'loopback-sshd-linux self-test ABORTED before its summary' "$abort_out" || true)" 1
  me="$0"
  identity_args=(--boot-id-cmd 'echo fixture-boot' --process-start-cmd 'printf "start-%s\n" "$1"')
  base=("$me" --prefix "$stage" --dry-run "${identity_args[@]}")

  # (1) the classifier, over canned `ss -ltnH` rows.
  chk 'classify loopback' "$(printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\n' | classify)" loopback
  chk 'classify loopback6' "$(printf 'LISTEN 0 128 [::1]:22 [::]:*\n' | classify)" loopback
  chk 'classify wildcard' "$(printf 'LISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n' | classify)" wildcard
  chk 'classify lan' "$(printf 'LISTEN 0 128 192.168.1.21:22 0.0.0.0:*\n' | classify)" lan
  chk 'classify v4-mapped loopback' "$(printf 'LISTEN 0 128 [::ffff:127.0.0.1]:22 [::]:*\n' | classify)" loopback
  chk 'classify worst-wins' "$(printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\nLISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n' | classify)" wildcard
  chk 'classify empty' "$(printf '' | classify)" none

  # (2) `arm` is mechanically impossible before both dead-man paths are
  # complete. This is the mistake the dead-man exists to survive.
  none_active='case "$1" in proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac'
  if "${base[@]}" --unit-state-cmd "$none_active" arm >"$stage/arm-without-deadman.out" 2>&1; then
    chk 'arm without a complete dead-man is refused' passed refused
  else
    chk 'arm without a complete dead-man is refused' ok ok
  fi
  chk 'a refused arm writes no drop-in' \
    "$([[ -e "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo yes || echo no)" no

  mkdir -p "$stage/etc/ssh/sshd_config.d"
  printf 'verified legacy marker fixture\n' >"$stage/etc/ssh/sshd_config.d/.loopback-verified"
  if "${base[@]}" deadman >"$stage/deadman-stale-marker.out" 2>&1; then
    chk 'a stale marker cannot disarm a new dead-man' passed refused
  else
    chk 'a stale marker cannot disarm a new dead-man' ok ok
  fi
  rm -f "$stage/etc/ssh/sshd_config.d/.loopback-verified"

  mkdir -p "$stage/usr/local/sbin"
  : >"$stage/usr/local/sbin/proxenos-loopback-sshd"
  if "${base[@]}" deadman >"$stage/deadman-legacy-durable.out" 2>&1; then
    chk 'a leftover legacy durable copy blocks a new generation' passed refused
  else
    chk 'a leftover legacy durable copy blocks a new generation' ok ok
  fi
  rm -f "$stage/usr/local/sbin/proxenos-loopback-sshd"
  legacy_timer_active='case "$1" in proxenos-loopback-deadman.timer|proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac'
  if "${base[@]}" --unit-state-cmd "$legacy_timer_active" deadman >"$stage/deadman-legacy-timer.out" 2>&1; then
    chk 'a surviving legacy transient timer blocks a new generation' passed refused
  else
    chk 'a surviving legacy transient timer blocks a new generation' ok ok
  fi
  legacy_service_stage="$stage/legacy-service-admission"
  mkdir -p "$legacy_service_stage"
  legacy_service_base=("$me" --prefix "$legacy_service_stage" --dry-run "${identity_args[@]}")
  legacy_service_active='case "$1" in proxenos-loopback-deadman.service|proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac'
  if "${legacy_service_base[@]}" --unit-state-cmd "$legacy_service_active" deadman >"$legacy_service_stage/deadman.out" 2>&1; then
    chk 'an already-fired legacy callback service blocks a new generation' passed refused
  else
    chk 'an already-fired legacy callback service blocks a new generation' ok ok
  fi
  for legacy_probe in timer service; do
    legacy_inconclusive_stage="$stage/legacy-${legacy_probe}-inconclusive"
    mkdir -p "$legacy_inconclusive_stage"
    legacy_inconclusive_base=("$me" --prefix "$legacy_inconclusive_stage" --dry-run "${identity_args[@]}")
    legacy_inconclusive="case \"\$1\" in proxenos-loopback-deadman.${legacy_probe}) exit 5 ;; proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac"
    if "${legacy_inconclusive_base[@]}" --unit-state-cmd "$legacy_inconclusive" deadman \
        >"$legacy_inconclusive_stage/deadman.out" 2>&1; then
      chk "an inconclusive legacy $legacy_probe query blocks a new generation" passed refused
    else
      chk "an inconclusive legacy $legacy_probe query blocks a new generation" ok ok
    fi
  done
  # A cancelled legacy dead-man no longer EXISTS on a gortyn/2.4 seat, and a
  # unit that does not exist answers `inactive` with LSB code 4, not 3 (the
  # hermetic default above answers 3). F1 finding D1: read as inconclusive,
  # code 4 left no way to open a generation on any flipped seat.
  legacy_absent_stage="$stage/legacy-absent-admission"
  mkdir -p "$legacy_absent_stage"
  legacy_absent_base=("$me" --prefix "$legacy_absent_stage" --dry-run "${identity_args[@]}")
  legacy_absent='case "$1" in proxenos-loopback-deadman.timer|proxenos-loopback-deadman.service) echo inactive; exit 4 ;; proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac'
  if "${legacy_absent_base[@]}" --unit-state-cmd "$legacy_absent" deadman >"$legacy_absent_stage/deadman.out" 2>&1; then
    chk 'a not-found legacy dead-man (inactive, LSB 4) admits a new generation' ok ok
  else
    chk 'a not-found legacy dead-man (inactive, LSB 4) admits a new generation' "refused: $(tail -1 "$legacy_absent_stage/deadman.out")" ok
  fi
  chk 'the generation admitted past a not-found legacy dead-man is complete' \
    "$([[ -e "$legacy_absent_stage/etc/ssh/sshd_config.d/.loopback-deadman-ready" ]] && echo ready || echo missing)" ready
  # Code 4 is evidence only beside the word `inactive`; any other answer at
  # 4 is still a control-plane failure.
  legacy_odd=0
  for legacy_answer in 'echo active; exit 4' 'echo failed; exit 4' 'exit 4'; do
    legacy_odd=$((legacy_odd + 1))
    legacy_odd_stage="$stage/legacy-odd-$legacy_odd"
    mkdir -p "$legacy_odd_stage"
    legacy_odd_base=("$me" --prefix "$legacy_odd_stage" --dry-run "${identity_args[@]}")
    legacy_odd_cmd="case \"\$1\" in proxenos-loopback-deadman.timer) $legacy_answer ;; proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac"
    if "${legacy_odd_base[@]}" --unit-state-cmd "$legacy_odd_cmd" deadman >"$legacy_odd_stage/deadman.out" 2>&1; then
      chk "a legacy answer of '$legacy_answer' stays inconclusive" passed refused
    else
      chk "a legacy answer of '$legacy_answer' stays inconclusive" ok ok
    fi
  done

  "${base[@]}" deadman >"$stage/deadman.out" 2>&1
  generation="$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-deadman-state")"
  ready="$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-deadman-ready")"
  boot="$stage/etc/systemd/system/$(boot_unit_name "$generation")"
  durable="$stage/usr/local/sbin/proxenos-loopback-sshd-$generation"
  chk 'deadman publishes one complete generation' "$ready" "$generation"
  chk 'deadman arms a generation-specific transient timer' \
    "$(grep -c "WOULD RUN: systemd-run --unit $(deadman_unit "$generation") --on-active 15min" "$stage/deadman.out")" 1
  chk 'deadman writes a generation-specific boot unit' "$([[ -f "$boot" ]] && echo yes || echo no)" yes
  chk 'the timer passes its generation to the durable copy' \
    "$(grep -c "$durable --port 22 --generation $generation revert" "$stage/deadman.out")" 1
  chk 'the boot unit passes its generation to the durable copy' \
    "$(grep -c "ExecStart=$durable --port 22 --generation $generation revert" "$boot")" 1
  chk 'deadman installs a durable copy' "$([[ -f "$durable" ]] && echo yes || echo no)" yes
  chk 'deadman does not reuse the legacy unscoped callback path' \
    "$([[ -e "$stage/usr/local/sbin/proxenos-loopback-sshd" ]] && echo yes || echo no)" no
  chk 'no dead-man path references the /run self-copy' \
    "$(grep -c 'proxenos-loopback-sshd\.[A-Za-z0-9]\{6\}' "$stage/deadman.out" "$boot" \
       | awk -F: '{s+=$2} END {print s}')" 0
  quoted_copy="$stage/self-copy-with-'quote"
  : >"$quoted_copy"
  mkdir -p "$stage/cleanup-probe"
  PROXENOS_LOOPBACK_SELF_COPY="$quoted_copy" "$0" --prefix "$stage/cleanup-probe" --dry-run \
    "${identity_args[@]}" --unit-state-cmd 'echo inactive' --listen-cmd 'true' status >/dev/null
  chk 'self-copy cleanup treats an apostrophe as path data' \
    "$([[ -e "$quoted_copy" ]] && echo present || echo removed)" removed

  # Test-only command strings must never be usable against the real root.
  # In particular, a canned loopback row on `verify` could otherwise cancel
  # a live dead-man while arbitrary `bash -c` runs as root.
  for seam in --listen-cmd --unit-state-cmd --unit-enabled-cmd --boot-id-cmd --process-start-cmd; do
    if "$0" --dry-run "$seam" true status >/dev/null 2>&1; then
      chk "$seam without --prefix is refused" passed refused
    else
      chk "$seam without --prefix is refused" ok ok
    fi
  done
  if "$0" --dry-run --owner service --listen-cmd true --unit-state-cmd 'echo inactive' \
      --unit-enabled-cmd 'echo enabled' --boot-id-cmd 'echo fixture-boot' \
      --process-start-cmd 'echo fixture-start' status >/dev/null 2>&1; then
    chk 'the complete command-seam surface is refused without a test prefix' passed refused
  else
    chk 'the complete command-seam surface is refused without a test prefix' ok ok
  fi
  if "$0" --prefix "$stage" status >/dev/null 2>&1; then
    chk '--prefix without --dry-run is refused' passed refused
  else
    chk '--prefix without --dry-run is refused' ok ok
  fi
  if "$0" --prefix / --dry-run status >/dev/null 2>&1; then
    chk 'root is refused as a test prefix' passed refused
  else
    chk 'root is refused as a test prefix' ok ok
  fi
  if "${base[@]}" --decision-ready-file "$stage/../outside.ready" \
      --decision-release-file "$stage/../outside.release" status >/dev/null 2>&1; then
    chk 'a barrier path cannot escape its test prefix' passed refused
  else
    chk 'a barrier path cannot escape its test prefix' ok ok
  fi
  if "${base[@]}" --arm-ready-file "$stage/../outside.arm" \
      --arm-release-file "$stage/inside.arm" arm >/dev/null 2>&1; then
    chk 'an arm barrier cannot escape its test prefix' passed refused
  else
    chk 'an arm barrier cannot escape its test prefix' ok ok
  fi
  if "${base[@]}" --deadman-ready-file "$stage/../outside.deadman" \
      --deadman-release-file "$stage/inside.deadman" deadman >/dev/null 2>&1; then
    chk 'a deadman barrier cannot escape its test prefix' passed refused
  else
    chk 'a deadman barrier cannot escape its test prefix' ok ok
  fi
  ln -s "$(dirname "$stage")" "$stage/escape-link"
  if "${base[@]}" --arming-wait-file "$stage/escape-link/outside" status >/dev/null 2>&1; then
    chk 'a barrier path cannot escape through a symlink' passed refused
  else
    chk 'a barrier path cannot escape through a symlink' ok ok
  fi
  rm -f "$stage/escape-link"

  # (3) service-owned arm writes the sshd_config drop-in, NOT a socket one,
  # and carries the completed dead-man generation into rollback state.
  "${base[@]}" --unit-state-cmd "$none_active" arm >"$stage/arm.out" 2>&1
  chk 'service arm writes the sshd_config drop-in' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo yes || echo no)" yes
  chk 'service arm binds both families' \
    "$(grep -c '^ListenAddress' "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf")" 2
  chk 'service arm writes no socket drop-in' \
    "$(find "$stage/etc/systemd" -name '10-proxenos-loopback.conf' 2>/dev/null | wc -l | tr -d ' ')" 0
  chk 'service arm restarts the service' \
    "$(grep -c 'WOULD RUN: systemctl restart sshd.service' "$stage/arm.out")" 1
  chk 'arm binds rollback state to the dead-man generation' \
    "$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-state")" "$generation"

  # A late callback from any other generation exits successfully without
  # touching the current drop-in. The success result matters: systemd must
  # not retry a callback which has correctly identified itself as stale.
  if "${base[@]}" --generation stale-generation revert >"$stage/stale-revert.out" 2>&1; then
    chk 'a stale dead-man callback is a successful no-op' ok ok
  else
    chk 'a stale dead-man callback is a successful no-op' failed ok
  fi
  chk 'a stale callback leaves the current flip installed' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo yes || echo no)" yes

  "${base[@]}" revert >"$stage/revert-service.out" 2>&1
  chk 'service revert restarts sshd' \
    "$(grep -c 'WOULD RUN: systemctl restart sshd.service' "$stage/revert-service.out")" 1

  # READY text is not enough: arm re-proves the timer, enabled boot unit,
  # and durable callback before publishing state or changing the listener.
  "${base[@]}" deadman >"$stage/deadman-missing-resource.out" 2>&1
  missing_generation="$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-deadman-state")"
  rm -f "$stage/etc/systemd/system/$(boot_unit_name "$missing_generation")"
  if "${base[@]}" --unit-state-cmd "$none_active" arm >"$stage/arm-missing-resource.out" 2>&1; then
    chk 'arm refuses a vanished boot rollback path' passed refused
  else
    chk 'arm refuses a vanished boot rollback path' ok ok
  fi
  chk 'resource refusal precedes flip-state publication' \
    "$([[ -e "$stage/etc/ssh/sshd_config.d/.loopback-state" ]] && echo wrote || echo clean)" clean
  "${base[@]}" revert >/dev/null 2>&1

  "${base[@]}" deadman >"$stage/deadman-owner-error.out" 2>&1
  owner_error='case "$1" in proxenos-loopback-deadman-*.timer) echo active ;; *) exit 5 ;; esac'
  if "${base[@]}" --unit-state-cmd "$owner_error" arm >"$stage/arm-owner-error.out" 2>&1; then
    chk 'arm refuses an inconclusive systemd owner probe' passed refused
  else
    chk 'arm refuses an inconclusive systemd owner probe' ok ok
  fi
  chk 'owner-probe refusal writes no state or drop-in' \
    "$([[ -e "$stage/etc/ssh/sshd_config.d/.loopback-state" || -e "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo wrote || echo clean)" clean
  owner_generation="$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-deadman-state")"
  chk 'owner-probe refusal leaves no arming claim' \
    "$([[ -e "$stage/etc/ssh/sshd_config.d/.loopback-decisions/.arming-$owner_generation" ]] && echo wrote || echo clean)" clean
  "${base[@]}" revert >/dev/null 2>&1

  # Fedora has no `ssh.socket`/`ssh.service` and Debian no `sshd.*`: the
  # absent alias answers `inactive` rc 4 and the owner is still decidable
  # from the units that DO exist. F1 finding D1: odin's `status` and `arm`
  # refused with "cannot determine the systemd listener owner".
  "${base[@]}" deadman >"$stage/deadman-fedora-owner.out" 2>&1
  fedora_units='case "$1" in proxenos-loopback-deadman-*.timer|sshd.service) echo active ;; sshd.socket) echo inactive; exit 3 ;; ssh.socket|ssh.service) echo inactive; exit 4 ;; *) echo inactive ;; esac'
  if "${base[@]}" --unit-state-cmd "$fedora_units" arm >"$stage/arm-fedora-owner.out" 2>&1; then
    chk 'arm decides the owner past a not-found distro alias (inactive, LSB 4)' ok ok
  else
    chk 'arm decides the owner past a not-found distro alias (inactive, LSB 4)' "refused: $(tail -1 "$stage/arm-fedora-owner.out")" ok
  fi
  chk 'a not-found alias prints no inconclusive-owner line' \
    "$(grep -c 'inconclusive' "$stage/arm-fedora-owner.out" || true)" 0
  chk 'the owner decided past a not-found alias is the service' \
    "$(read_field "$stage/etc/ssh/sshd_config.d/.loopback-state" owner)" service
  "${base[@]}" revert >/dev/null 2>&1

  "${base[@]}" deadman >/dev/null 2>&1
  disabled_boot='echo disabled; exit 1'
  if "${base[@]}" --unit-state-cmd "$none_active" --unit-enabled-cmd "$disabled_boot" arm \
      >"$stage/arm-disabled-boot.out" 2>&1; then
    chk 'arm refuses a boot rollback unit that is not enabled' passed refused
  else
    chk 'arm refuses a boot rollback unit that is not enabled' ok ok
  fi
  "${base[@]}" revert >/dev/null 2>&1

  "${base[@]}" deadman >/dev/null 2>&1
  if "${base[@]}" --unit-state-cmd 'echo inactive' arm >"$stage/arm-inactive-timer.out" 2>&1; then
    chk 'arm refuses an inactive timer rollback path' passed refused
  else
    chk 'arm refuses an inactive timer rollback path' ok ok
  fi
  "${base[@]}" revert >/dev/null 2>&1

  "${base[@]}" deadman >/dev/null 2>&1
  missing_durable_generation="$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-deadman-state")"
  rm -f "$stage/usr/local/sbin/proxenos-loopback-sshd-$missing_durable_generation"
  if "${base[@]}" --unit-state-cmd "$none_active" arm >"$stage/arm-missing-durable.out" 2>&1; then
    chk 'arm refuses a vanished durable rollback callback' passed refused
  else
    chk 'arm refuses a vanished durable rollback callback' ok ok
  fi
  "${base[@]}" revert >/dev/null 2>&1

  # (4) socket-owned arm writes the SOCKET drop-in and clears ListenStream —
  # under socket activation sshd_config's ListenAddress is dead, and a
  # drop-in that only appends leaves the wildcard bind in place.
  socket_active='case "$1" in sshd.socket|proxenos-loopback-deadman-*.timer) echo active ;; *) echo inactive ;; esac'
  "${base[@]}" deadman >"$stage/deadman-socket.out" 2>&1
  "${base[@]}" --unit-state-cmd "$socket_active" arm >"$stage/arm-socket.out" 2>&1
  sock="$stage/etc/systemd/system/sshd.socket.d/10-proxenos-loopback.conf"
  chk 'socket arm writes the socket drop-in' "$([[ -f "$sock" ]] && echo yes || echo no)" yes
  chk 'socket arm clears ListenStream first' "$(head -2 "$sock" | tail -1)" 'ListenStream='
  chk 'socket arm writes no sshd_config drop-in' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo yes || echo no)" no
  chk 'socket arm restarts the socket unit' \
    "$(grep -c 'WOULD RUN: systemctl restart sshd.socket' "$stage/arm-socket.out")" 1
  chk 'arm records the owner it detected' \
    "$(awk -F= '$1 == "owner" { print $2 }' "$stage/etc/ssh/sshd_config.d/.loopback-state")" socket

  generation="$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-state")"
  decision="$stage/etc/ssh/sshd_config.d/.loopback-decisions/$generation"
  owner_claim="$stage/etc/ssh/sshd_config.d/.loopback-decisions/.arming-$generation"
  armed_claim="$stage/etc/ssh/sshd_config.d/.loopback-decisions/.armed-$generation"
  chk 'arm retains immutable generation ownership' "$(read_field "$owner_claim" outcome)" arming
  chk 'arm publishes completion without reusing the terminal path' "$(read_field "$armed_claim" outcome)" armed

  # (5) verify: a wildcard listener is NOT marked. A loopback bind reached
  # from a direct shell is also insufficient to cancel: the command itself
  # must have arrived at this sshd through a loopback connection. A console
  # `ssh 127.0.0.1` satisfies this too, so this is deliberately not called a
  # mesh proof; that proof remains the off-box gate.
  wild='printf "LISTEN 0 128 0.0.0.0:%s 0.0.0.0:*\n" "$1"'
  lo='printf "LISTEN 0 128 127.0.0.1:%s 0.0.0.0:*\n" "$1"'
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" --listen-cmd "$wild" verify >"$stage/verify-bad.out" 2>&1; then
    chk 'verify refuses a wildcard listener' passed refused
  else
    chk 'verify refuses a wildcard listener' ok ok
  fi
  chk 'a refused verify writes no terminal decision' \
    "$([[ -f "$decision" ]] && echo yes || echo no)" no
  if "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-direct.out" 2>&1; then
    chk 'a direct-local verify cannot cancel the dead-man' passed refused
  else
    chk 'a direct-local verify cannot cancel the dead-man' ok ok
  fi
  chk 'direct-local refusal leaves the generation ready' \
    "$(read_generation "$stage/etc/ssh/sshd_config.d/.loopback-deadman-ready")" "$generation"

  # A mismatched readiness sentinel cannot verify or cancel a different
  # generation. Restore it after exercising the refusal.
  printf 'generation=other-generation\nready=fixture\n' >"$stage/etc/ssh/sshd_config.d/.loopback-deadman-ready"
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-mismatch.out" 2>&1; then
    chk 'verify refuses mismatched generation state' passed refused
  else
    chk 'verify refuses mismatched generation state' ok ok
  fi
  printf 'generation=%s\nready=fixture\n' "$generation" >"$stage/etc/ssh/sshd_config.d/.loopback-deadman-ready"

  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-ok.out" 2>&1
  chk 'verify marks a loopback listener' \
    "$([[ -f "$decision" ]] && echo yes || echo no)" yes
  chk 'the decision names the verified generation' \
    "$(read_generation "$decision")" "$generation"
  chk 'the decision records the verified outcome' "$(read_field "$decision" outcome)" verified
  chk 'verify cancels the dead-man' "$(grep -c 'dead-man cancelled' "$stage/verify-ok.out")" 1
  chk 'verify removes the ready sentinel' \
    "$([[ -e "$stage/etc/ssh/sshd_config.d/.loopback-deadman-ready" ]] && echo yes || echo no)" no
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" cancel >"$stage/cancel-verified.out" 2>&1; then
    chk 'public cancel recognizes a verified generation decision' ok ok
  else
    chk 'public cancel recognizes a verified generation decision' refused ok
  fi

  # A callback racing just after the verified decision observes the matching
  # generation and does not undo the verified flip.
  "${base[@]}" --generation "$generation" revert >"$stage/verified-callback.out" 2>&1
  chk 'a verified callback leaves the current flip installed' \
    "$([[ -f "$sock" ]] && echo yes || echo no)" yes

  # (6) explicit revert removes every artifact of the current flip.
  "${base[@]}" revert >"$stage/revert.out" 2>&1
  left="$(find "$stage/etc" \( -name '*proxenos-loopback*' -o -name '.loopback-*' \) 2>/dev/null \
    | awk '!/[.]loopback-decisions/' | wc -l | tr -d ' ')"
  chk 'revert leaves no active flip artifact behind' "$left" 0
  chk 'revert restarts sshd' "$(grep -c 'WOULD RUN: systemctl restart' "$stage/revert.out")" 1
  chk 'revert retains the immutable decision tombstone' "$(read_field "$decision" outcome)" verified

  # (6a) Deterministic same-generation races. Each contender reaches the
  # atomic hard-link decision through a test-only barrier; this exercises
  # both schedules without timing luck.
  setup_linux_race() { # root generation
    local root="$1" race_generation="$2"
    mkdir -p "$root/etc/ssh/sshd_config.d/.loopback-decisions"
    printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" \
      >"$root/etc/ssh/sshd_config.d/.loopback-deadman-state"
    printf 'generation=%s\nready=fixture\n' "$race_generation" \
      >"$root/etc/ssh/sshd_config.d/.loopback-deadman-ready"
    printf 'generation=%s\nowner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\narmed=fixture\n' "$race_generation" \
      >"$root/etc/ssh/sshd_config.d/.loopback-state"
    printf 'ListenAddress 127.0.0.1\nListenAddress ::1\n' \
      >"$root/etc/ssh/sshd_config.d/10-proxenos-loopback.conf"
    printf 'generation=%s\noutcome=arming\npid=999999999\nnonce=fixture\nat=fixture\nport=22\n' "$race_generation" \
      >"$root/etc/ssh/sshd_config.d/.loopback-decisions/.arming-$race_generation"
    printf 'generation=%s\noutcome=armed\nat=fixture\nport=22\n' "$race_generation" \
      >"$root/etc/ssh/sshd_config.d/.loopback-decisions/.armed-$race_generation"
  }
  fixture_wait() { # path
    local attempts=0
    while [[ ! -e "$1" ]]; do
      attempts=$((attempts + 1))
      ((attempts <= 500)) || return 1
      sleep 0.01
    done
  }

  # Two creators can pass the read-only absence preflight together. Their
  # hard-link creation claim admits exactly one before either writes state.
  deadman_race="$stage/race-two-deadmen"
  mkdir -p "$deadman_race"
  "$0" --prefix "$deadman_race" --dry-run "${identity_args[@]}" \
    --deadman-ready-file "$deadman_race/one.ready" --deadman-release-file "$deadman_race/one.release" \
    deadman >"$deadman_race/one.out" 2>&1 &
  deadman_one_pid=$!
  "$0" --prefix "$deadman_race" --dry-run "${identity_args[@]}" \
    --deadman-ready-file "$deadman_race/two.ready" --deadman-release-file "$deadman_race/two.release" \
    deadman >"$deadman_race/two.out" 2>&1 &
  deadman_two_pid=$!
  fixture_wait "$deadman_race/one.ready"
  fixture_wait "$deadman_race/two.ready"
  : >"$deadman_race/one.release"
  : >"$deadman_race/two.release"
  deadman_successes=0
  if wait "$deadman_one_pid"; then deadman_successes=$((deadman_successes + 1)); fi
  if wait "$deadman_two_pid"; then deadman_successes=$((deadman_successes + 1)); fi
  chk 'two concurrent deadman calls admit exactly one creator' "$deadman_successes" 1
  chk 'the deadman race leaves one durable callback' \
    "$(find "$deadman_race/usr/local/sbin" -type f 2>/dev/null | wc -l | tr -d ' ')" 1
  chk 'the deadman race leaves one boot rollback unit' \
    "$(find "$deadman_race/etc/systemd/system" -type f 2>/dev/null | wc -l | tr -d ' ')" 1

  # A live numeric PID is not ownership after reboot or PID reuse. Both the
  # boot discriminator and process-start identity must still match.
  setup_linux_identity_mismatch() { # root generation owner_boot owner_start
    local root="$1" mismatch_generation="$2" mismatch_boot="$3" mismatch_start="$4"
    mkdir -p "$root/etc/ssh/sshd_config.d/.loopback-decisions"
    printf 'generation=%s\nport=22\ncreated=fixture\n' "$mismatch_generation" >"$root/etc/ssh/sshd_config.d/.loopback-deadman-state"
    printf 'generation=%s\nready=fixture\n' "$mismatch_generation" >"$root/etc/ssh/sshd_config.d/.loopback-deadman-ready"
    printf 'generation=%s\nowner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\narmed=fixture\n' "$mismatch_generation" >"$root/etc/ssh/sshd_config.d/.loopback-state"
    printf 'fixture drop-in\n' >"$root/etc/ssh/sshd_config.d/10-proxenos-loopback.conf"
    printf 'generation=%s\noutcome=arming\npid=%s\nowner_boot=%s\nowner_start=%s\nnonce=fixture\nat=fixture\nport=22\n' \
      "$mismatch_generation" "$$" "$mismatch_boot" "$mismatch_start" \
      >"$root/etc/ssh/sshd_config.d/.loopback-decisions/.arming-$mismatch_generation"
  }
  for mismatch_kind in boot start; do
    mismatch_root="$stage/identity-mismatch-$mismatch_kind"
    mismatch_generation="identity-$mismatch_kind"
    if [[ "$mismatch_kind" == boot ]]; then mismatch_boot=previous-boot; mismatch_start="start-$$"
    else mismatch_boot=fixture-boot; mismatch_start=previous-process; fi
    setup_linux_identity_mismatch "$mismatch_root" "$mismatch_generation" "$mismatch_boot" "$mismatch_start"
    if "$0" --prefix "$mismatch_root" --dry-run "${identity_args[@]}" --arming-max-polls 1 \
        --generation "$mismatch_generation" revert >"$mismatch_root/revert.out" 2>&1; then
      chk "a live PID with mismatched $mismatch_kind identity cannot retain arming ownership" ok ok
    else
      chk "a live PID with mismatched $mismatch_kind identity cannot retain arming ownership" refused ok
    fi
    chk "$mismatch_kind identity mismatch restores the listener" \
      "$([[ -e "$mismatch_root/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo stranded || echo restored)" restored
  done

  race_callback="$stage/race-callback-wins"
  race_generation=callback-wins
  setup_linux_race "$race_callback" "$race_generation"
  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' \
    "$0" --prefix "$race_callback" --dry-run "${identity_args[@]}" --listen-cmd "$lo" \
      --decision-ready-file "$race_callback/verify.ready" \
      --decision-release-file "$race_callback/verify.release" verify \
      >"$race_callback/verify.out" 2>&1 &
  verifier_pid=$!
  fixture_wait "$race_callback/verify.ready"
  "$0" --prefix "$race_callback" --dry-run "${identity_args[@]}" --generation "$race_generation" revert \
    >"$race_callback/revert.out" 2>&1
  : >"$race_callback/verify.release"
  if wait "$verifier_pid"; then
    chk 'callback-wins race refuses the losing verify' passed refused
  else
    chk 'callback-wins race refuses the losing verify' ok ok
  fi
  race_decision="$race_callback/etc/ssh/sshd_config.d/.loopback-decisions/$race_generation"
  chk 'callback-wins race records one reverting decision' "$(read_field "$race_decision" outcome)" reverting
  chk 'callback-wins race restores the listener' \
    "$([[ -e "$race_callback/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo present || echo removed)" removed

  race_verify="$stage/race-verify-wins"
  race_generation=verify-wins
  setup_linux_race "$race_verify" "$race_generation"
  "$0" --prefix "$race_verify" --dry-run "${identity_args[@]}" --generation "$race_generation" \
    --decision-ready-file "$race_verify/revert.ready" \
    --decision-release-file "$race_verify/revert.release" revert \
    >"$race_verify/revert.out" 2>&1 &
  reverter_pid=$!
  fixture_wait "$race_verify/revert.ready"
  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' \
    "$0" --prefix "$race_verify" --dry-run "${identity_args[@]}" --listen-cmd "$lo" verify \
    >"$race_verify/verify.out" 2>&1
  : >"$race_verify/revert.release"
  if wait "$reverter_pid"; then
    chk 'verify-wins race makes the callback a successful no-op' ok ok
  else
    chk 'verify-wins race makes the callback a successful no-op' failed ok
  fi
  race_decision="$race_verify/etc/ssh/sshd_config.d/.loopback-decisions/$race_generation"
  chk 'verify-wins race records one verified decision' "$(read_field "$race_decision" outcome)" verified
  chk 'verify-wins race leaves the listener installed' \
    "$([[ -e "$race_verify/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo present || echo removed)" present

  race_arm="$stage/race-arm-callback"
  race_generation=arm-callback
  mkdir -p "$race_arm/etc/ssh/sshd_config.d" "$race_arm/etc/systemd/system" "$race_arm/usr/local/sbin"
  printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" \
    >"$race_arm/etc/ssh/sshd_config.d/.loopback-deadman-state"
  printf 'generation=%s\nready=fixture\n' "$race_generation" \
    >"$race_arm/etc/ssh/sshd_config.d/.loopback-deadman-ready"
  printf 'generation=%s\npid=%s\nat=fixture\n' "$race_generation" "$$" \
    >"$race_arm/etc/ssh/sshd_config.d/.loopback-deadman-claim"
  : >"$race_arm/usr/local/sbin/proxenos-loopback-sshd-$race_generation"
  chmod 0700 "$race_arm/usr/local/sbin/proxenos-loopback-sshd-$race_generation"
  printf '[Service]\nExecStart=%s --generation %s revert\n' \
    "$race_arm/usr/local/sbin/proxenos-loopback-sshd-$race_generation" "$race_generation" \
    >"$race_arm/etc/systemd/system/proxenos-loopback-deadman-boot-$race_generation.service"
  "$0" --prefix "$race_arm" --dry-run "${identity_args[@]}" --unit-state-cmd "$none_active" \
    --arm-ready-file "$race_arm/arm.ready" --arm-release-file "$race_arm/arm.release" arm \
    >"$race_arm/arm.out" 2>&1 &
  armer_pid=$!
  fixture_wait "$race_arm/arm.ready"
  "$0" --prefix "$race_arm" --dry-run "${identity_args[@]}" --generation "$race_generation" \
    --arming-wait-file "$race_arm/callback.waiting" revert \
    >"$race_arm/revert.out" 2>&1 &
  reverter_pid=$!
  fixture_wait "$race_arm/callback.waiting"
  chk 'callback waits while the arm owner is alive' \
    "$([[ -e "$race_arm/etc/ssh/sshd_config.d/.loopback-state" && ! -e "$race_arm/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo waiting || echo raced)" waiting
  : >"$race_arm/arm.release"
  wait "$armer_pid"
  wait "$reverter_pid"
  race_decision="$race_arm/etc/ssh/sshd_config.d/.loopback-decisions/$race_generation"
  chk 'arm-callback race finishes with the reverting decision' "$(read_field "$race_decision" outcome)" reverting
  chk 'arm-callback race cannot strand a post-revert drop-in' \
    "$([[ -e "$race_arm/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo stranded || echo restored)" restored

  # An arm process can die after publishing STATE. Its immutable nonterminal
  # ownership must not disable the dead-man: the callback leaves that claim
  # untouched, atomically claims reverting elsewhere, and resumes rollback.
  crashed_arm="$stage/crashed-arm-callback"
  race_generation=crashed-arm
  mkdir -p "$crashed_arm/etc/ssh/sshd_config.d/.loopback-decisions"
  printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" \
    >"$crashed_arm/etc/ssh/sshd_config.d/.loopback-deadman-state"
  printf 'generation=%s\nready=fixture\n' "$race_generation" \
    >"$crashed_arm/etc/ssh/sshd_config.d/.loopback-deadman-ready"
  printf 'generation=%s\nowner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\narmed=fixture\n' "$race_generation" \
    >"$crashed_arm/etc/ssh/sshd_config.d/.loopback-state"
  printf 'fixture loopback drop-in\n' \
    >"$crashed_arm/etc/ssh/sshd_config.d/10-proxenos-loopback.conf"
  race_decision="$crashed_arm/etc/ssh/sshd_config.d/.loopback-decisions/$race_generation"
  printf 'generation=%s\noutcome=arming\npid=999999999\nnonce=fixture\nat=fixture\nport=22\n' "$race_generation" \
    >"$crashed_arm/etc/ssh/sshd_config.d/.loopback-decisions/.arming-$race_generation"
  if "$0" --prefix "$crashed_arm" --dry-run "${identity_args[@]}" --generation "$race_generation" revert \
      >"$crashed_arm/revert.out" 2>&1; then
    chk 'a callback recovers a dead arm owner' ok ok
  else
    chk 'a callback recovers a dead arm owner' failed ok
  fi
  chk 'dead-owner recovery claims the reverting decision' "$(read_field "$race_decision" outcome)" reverting
  chk 'dead-owner recovery never unlinks the ownership pathname' \
    "$(read_field "$crashed_arm/etc/ssh/sshd_config.d/.loopback-decisions/.arming-$race_generation" outcome)" arming
  chk 'dead-owner recovery restores the listener' \
    "$([[ -e "$crashed_arm/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo stranded || echo restored)" restored

  # A callback that fails after it recorded `reverting` retries in-script, a
  # bounded number of times, then fails loudly. verify then says no rollback
  # is running (run revert), not "in control", and says otherwise while one
  # runs. The fault: the drop-in path is a directory, so the restore's
  # `rm -f` fails on every attempt until it is cleared.
  retry_root="$stage/retry-callback"
  race_generation=retry-callback
  retry_dir="$retry_root/etc/ssh/sshd_config.d"
  mkdir -p "$retry_dir/.loopback-decisions"
  printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" >"$retry_dir/.loopback-deadman-state"
  printf 'generation=%s\nready=fixture\n' "$race_generation" >"$retry_dir/.loopback-deadman-ready"
  printf 'generation=%s\nowner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\narmed=fixture\n' "$race_generation" \
    >"$retry_dir/.loopback-state"
  printf 'generation=%s\noutcome=arming\npid=999999999\nowner_boot=fixture\nowner_start=fixture\nnonce=fixture\nat=fixture\nport=22\n' \
    "$race_generation" >"$retry_dir/.loopback-decisions/.arming-$race_generation"
  printf 'generation=%s\noutcome=armed\nat=fixture\nport=22\n' "$race_generation" \
    >"$retry_dir/.loopback-decisions/.armed-$race_generation"
  mkdir "$retry_dir/10-proxenos-loopback.conf"
  if "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" --generation "$race_generation" revert \
      >"$retry_root/revert.out" 2>&1; then
    chk 'a callback that fails every attempt exits nonzero' passed failed
  else
    chk 'a callback that fails every attempt exits nonzero' failed failed
  fi
  chk 'the failing callback retries in-script' \
    "$(grep -c '^dead-man rollback attempt [0-9]* failed' "$retry_root/revert.out" || true)" 2
  chk 'the failing callback stops at the bound and says run revert' \
    "$(grep -c 'failed after 3 attempts; run revert' "$retry_root/revert.out" || true)" 1
  chk 'the failing callback recorded reverting' \
    "$(read_field "$retry_dir/.loopback-decisions/$race_generation" outcome)" reverting
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" \
      --listen-cmd "$lo" verify >"$retry_root/verify-idle.out" 2>&1; then
    chk 'verify after a failed rollback refuses' passed refused
  else
    chk 'verify after a failed rollback refuses' refused refused
  fi
  chk 'verify after a failed rollback says run revert' \
    "$(grep -c 'no rollback is running: run revert' "$retry_root/verify-idle.out" || true)" 1
  running='case "$1" in proxenos-loopback-deadman-*.service) echo active ;; *) echo inactive ;; esac'
  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" \
    --listen-cmd "$lo" --unit-state-cmd "$running" verify >"$retry_root/verify-running.out" 2>&1 || true
  chk 'verify while a rollback runs says it is running' \
    "$(grep -c 'its rollback is running' "$retry_root/verify-running.out" || true)" 1
  # The boot path: the Type=oneshot boot unit reads `activating` while its
  # rollback runs, the timer's service inactive.
  boot_running='case "$1" in proxenos-loopback-deadman-boot-*.service) echo activating; exit 3 ;; *) echo inactive; exit 3 ;; esac'
  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" \
    --listen-cmd "$lo" --unit-state-cmd "$boot_running" verify >"$retry_root/verify-boot.out" 2>&1 || true
  chk 'verify while the boot callback runs says it is running' \
    "$(grep -c 'its rollback is running' "$retry_root/verify-boot.out" || true)" 1
  # systemctl cannot answer for the timer's service (no output, status 1, as
  # when the bus is unreachable): unknown, naming both units, never "run
  # revert" on the boot unit's inactive alone.
  timer_unreadable='case "$1" in proxenos-loopback-deadman-boot-*.service) echo inactive; exit 3 ;; *) exit 1 ;; esac'
  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" \
    --listen-cmd "$lo" --unit-state-cmd "$timer_unreadable" verify >"$retry_root/verify-unknown.out" 2>&1 || true
  chk 'verify that cannot read the timer service says unknown and names both units' \
    "$(grep -cF "whether its rollback still runs is unknown (systemctl status $(deadman_unit "$race_generation").service $(boot_unit_name "$race_generation")):" \
      "$retry_root/verify-unknown.out" || true)" 1
  rmdir "$retry_dir/10-proxenos-loopback.conf"
  if "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" --generation "$race_generation" revert \
      >"$retry_root/revert-again.out" 2>&1; then
    chk 'the callback completes once the fault clears' ok ok
  else
    chk 'the callback completes once the fault clears' failed ok
  fi
  chk 'the completed callback removes the rollback state' \
    "$([[ -e "$retry_dir/.loopback-state" ]] && echo present || echo removed)" removed

  # Public cancel is not an escape hatch around verify.
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" cancel >"$stage/cancel-cold.out" 2>&1; then
    chk 'cancel on a never-armed box is refused' passed refused
  else
    chk 'cancel on a never-armed box is refused' ok ok
  fi

  # (6b) Exact backward-compatibility fixture: this is the state layout and
  # fixed boot-unit path written to odin/frigg by the pre-generation script.
  mkdir -p "$stage/etc/ssh/sshd_config.d" "$stage/etc/systemd/system" "$stage/usr/local/sbin"
  printf 'owner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\n' \
    >"$stage/etc/ssh/sshd_config.d/.loopback-state"
  printf 'ListenAddress 127.0.0.1\nListenAddress ::1\n' \
    >"$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf"
  printf 'verified 2026-08-30T00:00:00Z port=22\n' \
    >"$stage/etc/ssh/sshd_config.d/.loopback-verified"
  printf '[Unit]\nDescription=legacy fixture\n' \
    >"$stage/etc/systemd/system/proxenos-loopback-deadman-boot.service"
  : >"$stage/usr/local/sbin/proxenos-loopback-sshd"
  "${base[@]}" revert >"$stage/revert-legacy.out" 2>&1
  chk 'legacy state restores its recorded service' \
    "$(grep -c 'WOULD RUN: systemctl restart sshd.service' "$stage/revert-legacy.out")" 1
  chk 'legacy revert disables the fixed boot unit' \
    "$(grep -c 'WOULD RUN: systemctl disable proxenos-loopback-deadman-boot.service' "$stage/revert-legacy.out")" 1
  chk 'legacy revert removes the old durable copy' \
    "$([[ -e "$stage/usr/local/sbin/proxenos-loopback-sshd" ]] && echo yes || echo no)" no
  chk 'legacy revert removes the old unscoped marker' \
    "$([[ -e "$stage/etc/ssh/sshd_config.d/.loopback-verified" ]] && echo yes || echo no)" no

  legacy_busy="$stage/legacy-active-service"
  mkdir -p "$legacy_busy/etc/ssh/sshd_config.d" "$legacy_busy/etc/systemd/system" "$legacy_busy/usr/local/sbin"
  printf 'owner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\n' >"$legacy_busy/etc/ssh/sshd_config.d/.loopback-state"
  printf 'fixture drop-in\n' >"$legacy_busy/etc/ssh/sshd_config.d/10-proxenos-loopback.conf"
  printf 'verified fixture\n' >"$legacy_busy/etc/ssh/sshd_config.d/.loopback-verified"
  printf '[Service]\n' >"$legacy_busy/etc/systemd/system/proxenos-loopback-deadman-boot.service"
  : >"$legacy_busy/usr/local/sbin/proxenos-loopback-sshd"
  legacy_service_busy='case "$1" in proxenos-loopback-deadman.service) echo active ;; *) echo inactive ;; esac'
  if "$0" --prefix "$legacy_busy" --dry-run "${identity_args[@]}" --unit-state-cmd "$legacy_service_busy" \
      revert >"$legacy_busy/revert.out" 2>&1; then
    chk 'legacy revert refuses an already-fired callback service that remains active' passed refused
  else
    chk 'legacy revert refuses an already-fired callback service that remains active' ok ok
  fi
  chk 'failed legacy cancellation retains state and marker guards' \
    "$([[ -e "$legacy_busy/etc/ssh/sshd_config.d/.loopback-state" && -e "$legacy_busy/etc/ssh/sshd_config.d/.loopback-verified" ]] && echo kept || echo lost)" kept
  chk 'failed legacy cancellation retains callback artifacts' \
    "$([[ -e "$legacy_busy/etc/systemd/system/proxenos-loopback-deadman-boot.service" && -e "$legacy_busy/usr/local/sbin/proxenos-loopback-sshd" ]] && echo kept || echo lost)" kept

  # The cancelled legacy units no longer exist on a gortyn/2.4 seat: both
  # answer `inactive` rc 4. F1 finding D1: the legacy revert restored the
  # listener and then kept the marker and state ("keeping its guards") — a
  # half-reverted box the 1fa31ac §7 path had to finish.
  legacy_gone="$stage/legacy-not-found"
  mkdir -p "$legacy_gone/etc/ssh/sshd_config.d" "$legacy_gone/etc/systemd/system" "$legacy_gone/usr/local/sbin"
  printf 'owner=service\nsocket_unit=\nservice_unit=sshd.service\nport=22\n' >"$legacy_gone/etc/ssh/sshd_config.d/.loopback-state"
  printf 'fixture drop-in\n' >"$legacy_gone/etc/ssh/sshd_config.d/10-proxenos-loopback.conf"
  printf 'verified fixture\n' >"$legacy_gone/etc/ssh/sshd_config.d/.loopback-verified"
  printf '[Service]\n' >"$legacy_gone/etc/systemd/system/proxenos-loopback-deadman-boot.service"
  : >"$legacy_gone/usr/local/sbin/proxenos-loopback-sshd"
  legacy_units_gone='case "$1" in proxenos-loopback-deadman.timer|proxenos-loopback-deadman.service) echo inactive; exit 4 ;; *) echo inactive ;; esac'
  if "$0" --prefix "$legacy_gone" --dry-run "${identity_args[@]}" --unit-state-cmd "$legacy_units_gone" \
      revert >"$legacy_gone/revert.out" 2>&1; then
    chk 'legacy revert completes when the cancelled units are not found (inactive, LSB 4)' ok ok
  else
    chk 'legacy revert completes when the cancelled units are not found (inactive, LSB 4)' "refused: $(tail -1 "$legacy_gone/revert.out")" ok
  fi
  chk 'a completed legacy cancellation removes the marker and state guards' \
    "$([[ -e "$legacy_gone/etc/ssh/sshd_config.d/.loopback-state" || -e "$legacy_gone/etc/ssh/sshd_config.d/.loopback-verified" ]] && echo kept || echo removed)" removed
  chk 'a completed legacy cancellation removes the callback artifacts' \
    "$([[ -e "$legacy_gone/etc/systemd/system/proxenos-loopback-deadman-boot.service" || -e "$legacy_gone/usr/local/sbin/proxenos-loopback-sshd" ]] && echo kept || echo removed)" removed

  # (7) a BARE --dry-run is a true preview: it must write NOTHING. Run
  # without --prefix, unprivileged, so a broken guard cannot plant a file —
  # it can only fail loudly on /etc (EACCES), which is what this asserts.
  # The decision and the post-run check are in-process; the child runs bare
  # on purpose, so the path it would write is a parameter here rather than
  # something the child could be told to reroute.
  bare_dry_run_case() { # real_dropin
    local real_dropin="$1"
    if [[ -e "$real_dropin" ]]; then
      skipped=$((skipped + 1))
      printf 'SKIP  bare --dry-run writes nothing (this box already has %s)\n' "$real_dropin"
      return 0
    fi
    if "$0" --dry-run deadman >"$stage/preview.out" 2>&1; then
      chk 'a bare --dry-run succeeds without writing' \
        "$([[ -e "$real_dropin" ]] && echo wrote || echo clean)" clean
      chk 'a bare --dry-run says what it WOULD write' \
        "$([[ "$(grep -c '^WOULD WRITE:' "$stage/preview.out")" -gt 0 ]] && echo yes || echo no)" yes
      chk 'a bare --dry-run runs no privileged command' \
        "$(grep -c '^WROTE ' "$stage/preview.out" || true)" 0
    else
      chk 'a bare --dry-run succeeds without writing' "aborted: $(tail -1 "$stage/preview.out")" clean
    fi
  }
  bare_dry_run_case /etc/ssh/sshd_config.d/10-proxenos-loopback.conf
  # An ARMED box takes the skip branch, which no unarmed box ever reaches —
  # and which aborted under `set -u` on odin after its flip (M2.4 finding 9):
  # a planted drop-in simulates one, outside the $stage/etc that (6) counts.
  mkdir -p "$stage/armed-box" && : >"$stage/armed-box/10-proxenos-loopback.conf"
  before=$skipped
  bare_dry_run_case "$stage/armed-box/10-proxenos-loopback.conf"
  chk 'an already-armed box skips the bare dry-run, counted' "$((skipped - before))" 1

  # (7) input validation: what reaches a config file and a unit is a number.
  for bad in '22;true' 70000 0 abc; do
    if "${base[@]}" --port "$bad" status >/dev/null 2>&1; then
      chk "--port '$bad' is refused" passed refused
    else
      chk "--port '$bad' is refused" ok ok
    fi
  done
  if "${base[@]}" arm verify >/dev/null 2>&1; then
    chk 'two verbs are refused' passed refused
  else
    chk 'two verbs are refused' ok ok
  fi
  if "${base[@]}" --generation fixture cancel >/dev/null 2>&1; then
    chk 'callback generation is refused on a public verb' passed refused
  else
    chk 'callback generation is refused on a public verb' ok ok
  fi

  # (8) the premise behind `inactive:4`, held against a LIVE systemd when one
  # answers: a unit that does not exist prints `inactive` and exits 4 (LSB
  # "no such unit"), and unit_state reads it as inactive. The seam cases
  # above can only restate that assumption; this is where a systemd that
  # stops answering so turns the self-test red. odin and frigg run it; a box
  # without an answering systemd (macOS, a container) records a SKIP, never
  # a pass.
  absent_unit="proxenos-loopback-selftest-absent-$$.service"
  if command -v systemctl >/dev/null 2>&1 \
      && systemctl show -p LoadState --value "$absent_unit" >/dev/null 2>&1; then
    if live_output="$(systemctl is-active "$absent_unit" 2>/dev/null)"; then live_rc=0; else live_rc=$?; fi
    chk 'a live systemd answers a not-found unit with inactive' "$live_output" inactive
    chk 'a live systemd answers a not-found unit with LSB code 4' "$live_rc" 4
    chk 'unit_state reads a live not-found unit as inactive' \
      "$(unit_state "$absent_unit" 2>/dev/null || echo inconclusive)" inactive
  else
    skipped=$((skipped + 1))
    printf 'SKIP  the live-systemd premise (no systemd answers on this box)\n'
  fi

  printf '\nloopback-sshd-linux self-test: %d checks (%d skipped), %s\n' "$checks" "$skipped" "$([[ $fail == 0 ]] && echo OK || echo FAILED)"
  self_test_done=1
  exit "$fail"
fi

[[ -n "$verb" ]] || usage
case "$verb" in
  arm) do_arm ;;
  verify) do_verify ;;
  revert) if [[ -n "$callback_generation" ]]; then callback_revert; else do_revert; fi ;;
  deadman) do_deadman ;;
  cancel) do_public_cancel ;;
  status) do_status ;;
esac
