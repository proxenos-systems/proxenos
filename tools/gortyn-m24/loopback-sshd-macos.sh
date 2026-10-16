#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.4 P2-16 — flip a macOS seat's sshd to loopback-only, reversibly.
#
# The macOS twin of loopback-sshd-linux.sh. The mechanism is different, and
# the difference is the whole point: on macOS `sshd` is started by launchd
# from an inetd-style listening socket that LAUNCHD owns, so `ListenAddress`
# in /etc/ssh/sshd_config binds nothing — Remote Login is on the wildcard
# address or it is off. The flip therefore REPLACES the system service:
# Remote Login off, and a daemon-mode sshd of our own bound to loopback.
#
#   loopback-sshd-macos.sh arm      # Remote Login off + our loopback daemon
#   loopback-sshd-macos.sh verify   # loopback-only? claim verified + cancel the dead-man
#   loopback-sshd-macos.sh revert   # our daemon out, Remote Login back as it was
#   loopback-sshd-macos.sh deadman  # a detached revert timer AND a boot-time revert
#   loopback-sshd-macos.sh cancel   # cancel both (what `verify` does on success)
#   loopback-sshd-macos.sh status   # what is installed, what is listening
#   loopback-sshd-macos.sh --self-test   # hermetic; touches no box
#
# Operator options: [--port N] [--deadman-minutes N] [--dry-run]
# `--prefix` and command/barrier controls are hermetic self-test seams only.
#
# `netstat`, NOT `lsof`: an unprivileged `lsof -iTCP:22 -sTCP:LISTEN` cannot
# see the listener launchd holds for sshd — during the M2.3 collection fulla
# answered `open` from off the box while lsof printed nothing.
#
# arm RECORDS whether Remote Login was on, because revert has to put the box
# back the way it was: thor never ran sshd, fulla did. A revert that guesses
# either strands a seat or re-opens one that was always closed.
#
# THE DEAD-MAN. `arm` refuses unless `deadman` completed first. Each flip has
# a fresh generation shared by its state, decision, timer, and boot plist, so
# a stale legacy marker cannot disarm it and a late callback cannot revert a
# newer flip. `bootout` kills IN-FLIGHT sessions — LAN and mesh alike — so the flip
# is one detached run with the dead-man ready. Escalation is Screen Sharing,
# then the box's keyboard. The off-box scanner remains the mesh proof.
#
# NEVER EDIT A RUNNING SCRIPT: bash reads its input by byte offset, so an
# in-flight edit corrupts the run. This script copies itself into $TMPDIR and
# re-executes from there before it touches anything.
#
# The GATE is not this script — it is `tools/fleet/scan-ssh-exposure.sh
# --expect-loopback` from OFF the box. `verify` is the local half.
set -euo pipefail

orig_args=("$@")
verb=""
port=22
deadman_minutes=15
prefix=""
dry_run=0
self_test=0
listen_cmd=""
remote_login_cmd=""
launchctl_cmd=""
boot_id_cmd=""
process_start_cmd=""
process_list_cmd=""
callback_generation=""
callback_source=""
decision_ready_file=""
decision_release_file=""
arm_ready_file=""
arm_release_file=""
arming_wait_file=""
arming_max_polls=""
deadman_ready_file=""
deadman_release_file=""
timer_test_mode=""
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
    --deadman-minutes) deadman_minutes="${2:?}"; shift 2 ;;
    --prefix) prefix="${2:?}"; shift 2 ;;
    --dry-run) dry_run=1; shift ;;
    --listen-cmd) listen_cmd="${2:?}"; shift 2 ;;
    --remote-login-cmd) remote_login_cmd="${2:?}"; shift 2 ;;
    --launchctl-cmd) launchctl_cmd="${2:?}"; shift 2 ;;
    --boot-id-cmd) boot_id_cmd="${2:?}"; shift 2 ;;
    --process-start-cmd) process_start_cmd="${2:?}"; shift 2 ;;
    --process-list-cmd) process_list_cmd="${2:?}"; shift 2 ;;
    # Private to the durable dead-man copy. A generation-bound callback can
    # never roll back a later flip, even if an old timer fires late.
    --generation) callback_generation="${2:?}"; shift 2 ;;
    --callback-source) callback_source="${2:?}"; shift 2 ;;
    # Hermetic concurrency seam; accepted only with a rerouted dry-run root.
    --decision-ready-file) decision_ready_file="${2:?}"; shift 2 ;;
    --decision-release-file) decision_release_file="${2:?}"; shift 2 ;;
    --arm-ready-file) arm_ready_file="${2:?}"; shift 2 ;;
    --arm-release-file) arm_release_file="${2:?}"; shift 2 ;;
    --arming-wait-file) arming_wait_file="${2:?}"; shift 2 ;;
    --arming-max-polls) arming_max_polls="${2:?}"; shift 2 ;;
    --deadman-ready-file) deadman_ready_file="${2:?}"; shift 2 ;;
    --deadman-release-file) deadman_release_file="${2:?}"; shift 2 ;;
    --timer-test-mode) timer_test_mode="${2:?}"; shift 2 ;;
    --self-test) self_test=1; shift ;;
    -h|--help) usage ;;
    *) echo "error: unknown argument: $1" >&2; usage ;;
  esac
done

# `$port` is interpolated into a launchd plist argument vector: a number.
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
if [[ -n "$callback_generation" && ! "$callback_generation" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "error: invalid internal dead-man generation" >&2
  exit 2
fi
if [[ -n "$callback_generation" && "$verb" != "revert" ]]; then
  echo "error: --generation is private to dead-man revert callbacks" >&2
  exit 2
fi
if [[ -n "$callback_source" ]]; then
  if [[ -z "$callback_generation" || "$verb" != "revert" ||
        ( "$callback_source" != "timer" && "$callback_source" != "boot" ) ]]; then
    echo "error: --callback-source is private to generation-bound dead-man callbacks" >&2
    exit 2
  fi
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
if [[ -n "$listen_cmd" || -n "$remote_login_cmd" || -n "$launchctl_cmd" ||
      -n "$boot_id_cmd" || -n "$process_start_cmd" || -n "$process_list_cmd" ]]; then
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
if [[ -n "$timer_test_mode" ]]; then
  if [[ "$dry_run" != 1 || -z "$prefix" || "$verb" != "deadman" ||
        ( "$timer_test_mode" != ready && "$timer_test_mode" != missing && "$timer_test_mode" != dead ) ]]; then
    echo "error: timer test mode is private to --prefix DIR --dry-run deadman tests" >&2
    exit 2
  fi
fi

# ---- self-copy: never run from a file that may be edited under us ----
if [[ "$self_test" == 0 && "$dry_run" == 0 && -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]]; then
  copy="$(mktemp "${TMPDIR:-/tmp}/proxenos-loopback-sshd.XXXXXX")"
  cat "$0" >"$copy"
  chmod 0700 "$copy"
  PROXENOS_LOOPBACK_SELF_COPY="$copy" exec "$copy" "${orig_args[@]}"
fi
cleanup_self_copy() {
  [[ -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]] || rm -f -- "$PROXENOS_LOOPBACK_SELF_COPY"
}
[[ -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]] || trap cleanup_self_copy EXIT
# The trap is safe ONLY because the dead-man does not reference this copy:
# `deadman` installs its own DURABLE copy and registers both paths against
# that. $TMPDIR is periodically swept and does not survive a reboot, so a
# dead-man pointing there is a dead-man that silently does nothing.

p() { printf '%s%s\n' "$prefix" "$1"; }
# How long launchctl_job_absent waits for a booted-out job to leave the
# domain before it keeps the guards: 100 x 100 ms = 10 s. Measured on thor
# (macOS 26.6.2, 2026-09-15, gortyn/3.4 F1 record M3.4-f1-p325-thor-23e):
# a KeepAlive `sleep` daemon is gone 22-28 ms after `bootout` is issued,
# never printable on the next `print` (5 rounds) — but the loopback sshd,
# which logs its own shutdown, WAS still printable on the next `print`
# (the D2 refusal), so the bound is set against a daemon that takes real
# time to exit, not the launchd floor; the printed poll count on every
# real revert is the running measurement. Not a knob.
JOB_ABSENT_POLLS=100
JOB_ABSENT_POLL_SECONDS=0.1
LABEL="systems.proxenos.sshd-loopback"
LEGACY_DEADMAN_LABEL="systems.proxenos.sshd-loopback-deadman"
PLIST="$(p "/Library/LaunchDaemons/${LABEL}.plist")"
LEGACY_DEADMAN_PLIST="$(p "/Library/LaunchDaemons/${LEGACY_DEADMAN_LABEL}.plist")"
STATE_DIR="$(p /var/db/proxenos-loopback-sshd)"
STATE="$STATE_DIR/state.env"
# Legacy-only verification marker retained for rollback of the four seats
# flipped by the pre-generation scripts. New flips use DECISION_DIR.
MARKER="$STATE_DIR/.loopback-verified"
DEADMAN_STATE="$STATE_DIR/deadman-state.env"
DEADMAN_READY="$STATE_DIR/.deadman-ready"
DEADMAN_CLAIM="$STATE_DIR/.deadman-claim"
DECISION_DIR="$STATE_DIR/decisions"
LEGACY_DEADMAN_PID="$STATE_DIR/deadman.pid"
# The original scripts used this shared durable path. New generations use a
# suffixed copy, so a surviving legacy timer cannot execute a newly installed
# script without a generation and roll back the wrong flip.
LEGACY_DURABLE="$(p /usr/local/sbin/proxenos-loopback-sshd)"

run() {
  if [[ "$dry_run" == 1 ]]; then printf 'WOULD RUN: %s\n' "$*"; return 0; fi
  "$@"
}
# Best-effort teardown: a launchd job that was never bootstrapped, or a
# dead-man process that already exited, fails — and under `set -euo pipefail`
# that aborted `revert` after the plist was removed and `verify` after the
# verified decision was claimed. Cancelling something absent is success.
run_ok() { run "$@" || true; }
# A bare `--dry-run` is a TRUE preview: it writes nothing. Under `--prefix`
# (a rerouted throwaway root, which is what the self-test uses) the writes do
# happen, so the fixture can be asserted. Without this split, `--dry-run arm`
# planted a live RunAtLoad LaunchDaemon that launchd would bootstrap at the
# next boot, while printing "WOULD RUN" and telling the operator nothing had
# changed — and the old `--dry-run verify` wrote its legacy marker for real,
# permanently disarming an armed dead-man's gate.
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

deadman_label() { printf 'systems.proxenos.sshd-loopback-deadman.%s\n' "$1"; }
deadman_plist_path() { p "/Library/LaunchDaemons/$(deadman_label "$1").plist"; }
deadman_pid_path() { printf '%s/deadman-%s.pid\n' "$STATE_DIR" "$1"; }
deadman_handshake_path() { printf '%s/.deadman-%s.handshake\n' "$STATE_DIR" "$1"; }
deadman_fifo_path() { printf '%s/.deadman-%s.fifo\n' "$STATE_DIR" "$1"; }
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
  else
    value="$(sysctl -n kern.boottime 2>/dev/null | awk '{ for (i=1; i<=NF; i++) { if ($i == "sec") sec=$(i+2); if ($i == "usec") usec=$(i+2) } gsub(/,/, "", sec); gsub(/,|}/, "", usec); if (sec ~ /^[0-9]+$/ && usec ~ /^[0-9]+$/) print sec "." usec }')" || return 1
  fi
  identity_value "$value"
}

process_start_identity() {
  local pid="$1" value
  if [[ -n "$process_start_cmd" ]]; then
    value="$(bash -c "$process_start_cmd" -- "$pid")" || return 1
  else
    value="$(LC_ALL=C ps -p "$pid" -o lstart= 2>/dev/null | awk '{$1=$1; print}')" || return 1
  fi
  identity_value "$value"
}

process_rows() {
  if [[ -n "$process_list_cmd" ]]; then
    bash -c "$process_list_cmd" -- "$LEGACY_DURABLE" "$$"
  elif [[ "$dry_run" == 1 && -n "$prefix" ]]; then
    return 0
  else
    # `-ww` is required: a truncated `sh -c` row can hide the fixed durable
    # path whose unscoped callback makes a new generation unsafe.
    LC_ALL=C ps -axww -o pid=,command=
  fi
}

process_command_for_pid() {
  local wanted="$1" rows row listed_pid command
  rows="$(process_rows)" || return 1
  while IFS= read -r row; do
    [[ -n "$row" ]] || continue
    read -r listed_pid command <<<"$row"
    if [[ "$listed_pid" == "$wanted" && -n "${command:-}" ]]; then
      printf '%s\n' "$command"
      return 0
    fi
  done <<<"$rows"
  return 1
}

command_names_fixed_legacy_path() {
  local remaining="$1" next
  while [[ "$remaining" == *"$LEGACY_DURABLE"* ]]; do
    remaining="${remaining#*"$LEGACY_DURABLE"}"
    next="${remaining:0:1}"
    case "$next" in
      ""|" "|$'\t'|"'"|'"') return 0 ;;
    esac
  done
  return 1
}

command_is_legacy_callback() {
  local command="$1"
  command_names_fixed_legacy_path "$command" && return 0
  # The legacy script immediately re-execs a six-character mktemp self-copy.
  # Its plain `revert` argv distinguishes it from generation-bound callbacks,
  # which carry --generation before their verb.
  [[ "$command" =~ (^|[[:space:]])[^[:space:]]*/proxenos-loopback-sshd\.[[:alnum:]][[:alnum:]][[:alnum:]][[:alnum:]][[:alnum:]][[:alnum:]][[:space:]]+revert($|[[:space:]]) ]]
}

legacy_callback_processes_absent() {
  local rows row listed_pid command
  rows="$(process_rows)" || {
    echo "error: cannot inspect processes for an unscoped legacy dead-man callback; keeping its guards" >&2
    return 1
  }
  while IFS= read -r row; do
    [[ -n "$row" ]] || continue
    read -r listed_pid command <<<"$row"
    # A public `revert` runs this revision from the same six-character temp
    # self-copy shape as the legacy callback. Its own PID is not an older
    # callback; failing to exclude it would make real legacy rollback refuse
    # itself even after every independent legacy process had exited.
    if [[ "$listed_pid" == "$$" ]]; then continue; fi
    # The PID test is not enough: `rows` is read through a command
    # substitution, and that forked subshell is listed under its OWN pid
    # with this script's argv — the temp self-copy path followed by the
    # public verb. A real-box `revert` therefore read its own fork as a live
    # legacy callback and refused (thor, 2026-09-15, gortyn/3.4 F1 finding
    # D2). Anything that names THIS invocation's self-copy path is this
    # invocation or one of its forks; an older callback runs from a
    # different mktemp name and is still caught.
    if [[ -n "${PROXENOS_LOOPBACK_SELF_COPY:-}" && "$command" == *"$PROXENOS_LOOPBACK_SELF_COPY"* ]]; then continue; fi
    if [[ "$listed_pid" =~ ^[0-9]+$ && -n "${command:-}" ]] && command_is_legacy_callback "$command"; then
      echo "error: legacy dead-man callback process $listed_pid is still live; keeping its guards" >&2
      return 1
    fi
  done <<<"$rows"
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

# `Remote Login: On` | `Remote Login: Off` — the seam answers in self-test.
remote_login_state() {
  if [[ -n "$remote_login_cmd" ]]; then bash -c "$remote_login_cmd"; return; fi
  systemsetup -getremotelogin 2>/dev/null || echo "Remote Login: Unknown"
}

launchctl_call() {
  if [[ -n "$launchctl_cmd" ]]; then bash -c "$launchctl_cmd" -- "$@"; return; fi
  run launchctl "$@"
}

launchctl_job_loaded() {
  local label="$1"
  if [[ "$dry_run" == 1 && -z "$launchctl_cmd" ]]; then
    launchctl_call print "system/$label"
    return 0
  fi
  launchctl_call print "system/$label" >/dev/null
}

launchctl_job_absent() {
  local label="$1" output rc polls=0
  if [[ "$dry_run" == 1 && -z "$launchctl_cmd" ]]; then
    launchctl_call print "system/$label" >/dev/null
    return 0
  fi
  # `launchctl bootout` returns once the job's process has been signalled,
  # not once launchd has dropped the job: `print` keeps answering rc 0 for
  # the whole teardown. The first real-box revert on this script (thor,
  # 2026-09-15, gortyn/3.4 F1 finding D2) read the job as loaded on the
  # very next `print` and refused with the listener already gone — and a
  # dead-man callback, which then ran this once and never retried (it now
  # retries a bounded three times, callback_revert), would have left a
  # remote_login_was=on seat with no sshd at all. So a loaded answer
  # is polled, bounded, the stop_legacy_pid shape; the count is printed so
  # every real revert records how long launchd actually took.
  while :; do
    if output="$(launchctl_call print "system/$label" 2>&1)"; then rc=0; else rc=$?; fi
    [[ "$rc" == 0 ]] || break
    polls=$((polls + 1))
    if ((polls > JOB_ABSENT_POLLS)); then
      echo "error: launchd job $label is still loaded after $polls polls; keeping its guards" >&2
      return 1
    fi
    sleep "$JOB_ABSENT_POLL_SECONDS"
  done
  case "$output" in
    *"Could not find service"*|*"service not found"*)
      if ((polls > 0)); then
        printf 'launchd job %s unloaded after %s polls\n' "$label" "$polls"
      fi
      return 0 ;;
    *)
      echo "error: cannot prove launchd job $label is absent (status=$rc); keeping its guards" >&2
      return 1 ;;
  esac
}

system_sshd_persistently_enabled() {
  local output
  if [[ "$dry_run" == 1 && -z "$launchctl_cmd" ]]; then
    launchctl_call print-disabled system >/dev/null
    return 0
  fi
  output="$(launchctl_call print-disabled system)" || return 1
  # macOS 13+ prints `"com.openssh.sshd" => enabled|disabled`; 12 and
  # earlier print `=> false|true`. thor and fulla run 26: the old literal
  # alone read every Ventura-or-later map as "still disabled" (C2-1).
  case "$output" in
    *'"com.openssh.sshd" => false'*|*'"com.openssh.sshd" => enabled'*) return 0 ;;
    *) return 1 ;;
  esac
}

restore_system_sshd() {
  launchctl_call enable system/com.openssh.sshd || {
    echo "error: failed to persistently enable Remote Login; keeping rollback state and dead-man guards" >&2
    return 1
  }
  # The listener comes back BEFORE the persistence proof: by now the
  # loopback sshd is gone, so a proof that trips on launchd's wording must
  # keep the guards, never withhold the system sshd (a proof-first order
  # refused fulla's every revert path after removing the loopback listener
  # — a stranded box; re-review C2-1).
  if ! launchctl_call bootstrap system /System/Library/LaunchDaemons/ssh.plist; then
    # A loaded job makes bootstrap return EALREADY. Any other failure is
    # accepted only when the desired loaded state is independently visible.
    launchctl_job_loaded com.openssh.sshd || {
      echo "error: system sshd bootstrap failed and the job is not loaded; keeping rollback state and dead-man guards" >&2
      return 1
    }
  fi
  system_sshd_persistently_enabled || {
    echo "error: Remote Login still reads disabled after enable (the listener is bootstrapped); keeping rollback state and dead-man guards" >&2
    return 1
  }
  launchctl_job_loaded com.openssh.sshd || {
    echo "error: system sshd is not loaded after restore; keeping rollback state and dead-man guards" >&2
    return 1
  }
}

listen_rows() {
  if [[ -n "$listen_cmd" ]]; then bash -c "$listen_cmd" -- "$port"; return; fi
  netstat -an -p tcp
}
# Classified BY ADDRESS, from the port's LISTEN rows only. The port hangs off
# a DOT in netstat's output, so `::1.22` and `*.22` are the real spellings.
# tools/fleet/scan-ssh-exposure.sh holds the same rule and stays the authority.
classify() {
  awk -v p="$port" '
    BEGIN { rank["loopback"]=1; rank["lan"]=2; rank["wildcard"]=3; worst="" }
    function note(cls) { if (rank[cls] > rank[worst]) worst = cls }
    $NF == "LISTEN" && $4 ~ ("[.]" p "$") {
      addr = $4; sub(/\.[0-9]+$/, "", addr)
      sub(/^\[/, "", addr); sub(/\]$/, "", addr)
      if (addr == "::1" || addr ~ /^127\./ || addr ~ /^::ffff:127\./) note("loopback")
      else if (addr == "0.0.0.0" || addr == "::" || addr == "*") note("wildcard")
      else note("lan") }
    END { print (worst == "" ? "none" : worst) }
  '
}

loopback_plist() {
  cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>${LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/sbin/sshd</string>
    <string>-D</string>
    <string>-e</string>
    <string>-f</string><string>/etc/ssh/sshd_config</string>
    <string>-o</string><string>ListenAddress=127.0.0.1</string>
    <string>-o</string><string>ListenAddress=::1</string>
    <string>-p</string><string>${port}</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>/var/log/proxenos-sshd-loopback.log</string>
</dict>
</plist>
PLIST
}

deadman_plist() {
  local self="$1" generation="$2" label
  label="$(deadman_label "$generation")"
  cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>${label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>${self}</string>
    <string>--port</string>
    <string>${port}</string>
    <string>--generation</string>
    <string>${generation}</string>
    <string>--callback-source</string>
    <string>boot</string>
    <string>revert</string>
  </array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
PLIST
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
  mkdir -p "$STATE_DIR"
  tmp="$(mktemp "${DEADMAN_CLAIM}.tmp.XXXXXX")"
  printf 'generation=%s\npid=%s\nat=%s\n' "$generation" "$$" "$(date -u +%FT%TZ)" >"$tmp"
  if ! ln "$tmp" "$DEADMAN_CLAIM" 2>/dev/null; then
    rm -f "$tmp"
    echo "error: another dead-man creation already owns this seat" >&2
    return 1
  fi
  rm -f "$tmp"
}

timer_identity_matches() {
  local generation="$1" pid_path pid recorded_boot recorded_start current_boot current_start token
  pid_path="$(deadman_pid_path "$generation")"
  [[ "$(read_generation "$pid_path" 2>/dev/null || true)" == "$generation" ]] || return 1
  pid="$(read_field "$pid_path" pid 2>/dev/null || true)"
  token="$(read_field "$pid_path" timer_token 2>/dev/null || true)"
  recorded_boot="$(read_field "$pid_path" timer_boot 2>/dev/null || true)"
  recorded_start="$(read_field "$pid_path" timer_start 2>/dev/null || true)"
  [[ "$pid" =~ ^[0-9]+$ && -n "$token" && -n "$recorded_boot" && -n "$recorded_start" ]] || return 1
  kill -0 "$pid" 2>/dev/null || return 1
  current_boot="$(boot_identity 2>/dev/null || true)"
  current_start="$(process_start_identity "$pid" 2>/dev/null || true)"
  [[ -n "$current_boot" && -n "$current_start" &&
     "$current_boot" == "$recorded_boot" && "$current_start" == "$recorded_start" ]]
}

start_detached_timer() {
  local generation="$1" self="$2" pid_path handshake fifo token timer_pid attempts=0
  local timer_boot timer_start mode
  pid_path="$(deadman_pid_path "$generation")"
  handshake="$(deadman_handshake_path "$generation")"
  fifo="$(deadman_fifo_path "$generation")"
  token="$(new_generation)-$RANDOM"
  mode="${timer_test_mode:-real}"

  if [[ "$dry_run" == 1 && -z "$timer_test_mode" ]]; then
    # Ordinary fixture runs retain a live identity owned by the self-test
    # parent. Dedicated timer modes below exercise the real child handshake
    # without making every lifecycle fixture spawn a sleeper.
    timer_pid="$PPID"
    timer_boot="$(boot_identity)" || return 1
    timer_start="$(process_start_identity "$timer_pid")" || return 1
    write_control_file "$pid_path" "pid=$timer_pid
generation=$generation
timer_token=dry-run-fixture
timer_boot=$timer_boot
timer_start=$timer_start
"
    printf 'WOULD RUN: detached timer for generation %s via %s\n' "$generation" "$self"
    return 0
  fi

  mkdir -p "$STATE_DIR"
  if [[ "$mode" != real ]]; then mkfifo "$fifo"; fi
  nohup sh -c '
    handshake=$1; generation=$2; token=$3; fifo=$4; seconds=$5; self=$6; mode=$7; port=$8
    if [ "$mode" != missing ]; then
      tmp="${handshake}.tmp.$$"
      printf "generation=%s\npid=%s\ntimer_token=%s\n" "$generation" "$$" "$token" >"$tmp" || exit 71
      mv "$tmp" "$handshake" || exit 72
    fi
    if [ "$mode" = dead ]; then exit 0; fi
    if [ "$mode" = ready ] || [ "$mode" = missing ]; then
      read ignored <"$fifo"
      exit 73
    fi
    sleep "$seconds"
    exec "$self" --port "$port" --generation "$generation" --callback-source timer revert
  ' sh "$handshake" "$generation" "$token" "$fifo" "$((deadman_minutes * 60))" "$self" "$mode" "$port" \
    >/dev/null 2>&1 &
  timer_pid=$!
  if [[ "$mode" == dead ]]; then wait "$timer_pid" 2>/dev/null || true; fi
  while true; do
    if [[ "$(read_generation "$handshake" 2>/dev/null || true)" == "$generation" &&
          "$(read_field "$handshake" pid 2>/dev/null || true)" == "$timer_pid" &&
          "$(read_field "$handshake" timer_token 2>/dev/null || true)" == "$token" ]] &&
       kill -0 "$timer_pid" 2>/dev/null; then
      break
    fi
    attempts=$((attempts + 1))
    if [[ "$mode" == missing || "$mode" == dead || "$attempts" -ge 500 ]]; then
      kill "$timer_pid" 2>/dev/null || true
      wait "$timer_pid" 2>/dev/null || true
      echo "error: detached timer did not prove its generation and liveness; dead-man is not ready" >&2
      return 1
    fi
    sleep 0.01
  done
  timer_boot="$(boot_identity)" || {
    kill "$timer_pid" 2>/dev/null || true
    wait "$timer_pid" 2>/dev/null || true
    echo "error: cannot identify the timer boot; dead-man is not ready" >&2
    return 1
  }
  timer_start="$(process_start_identity "$timer_pid")" || {
    kill "$timer_pid" 2>/dev/null || true
    wait "$timer_pid" 2>/dev/null || true
    echo "error: cannot identify the timer process start; dead-man is not ready" >&2
    return 1
  }
  if ! write_control_file "$pid_path" "pid=$timer_pid
generation=$generation
timer_token=$token
timer_boot=$timer_boot
timer_start=$timer_start
"; then
    kill "$timer_pid" 2>/dev/null || true
    wait "$timer_pid" 2>/dev/null || true
    echo "error: cannot persist the timer identity; dead-man is not ready" >&2
    return 1
  fi
  timer_identity_matches "$generation" || {
    kill "$timer_pid" 2>/dev/null || true
    wait "$timer_pid" 2>/dev/null || true
    echo "error: detached timer identity changed before readiness; dead-man is not ready" >&2
    return 1
  }
}

validate_deadman_resources() {
  local generation="$1" self plist_path
  self="$(durable_path "$generation")"
  plist_path="$(deadman_plist_path "$generation")"
  [[ "$(read_generation "$DEADMAN_CLAIM" 2>/dev/null || true)" == "$generation" ]] || {
    echo "error: dead-man creation claim is missing for generation $generation" >&2
    return 1
  }
  [[ -x "$self" ]] || { echo "error: dead-man durable copy is missing for generation $generation" >&2; return 1; }
  [[ -f "$plist_path" ]] || { echo "error: dead-man boot plist is missing for generation $generation" >&2; return 1; }
  if ! grep -Fq "<string>$self</string>" "$plist_path" ||
     ! grep -Fq "<string>$generation</string>" "$plist_path"; then
    echo "error: dead-man boot plist does not name generation $generation and its durable copy" >&2
    return 1
  fi
  timer_identity_matches "$generation" || {
    echo "error: detached timer is absent or no longer has its recorded identity for generation $generation" >&2
    return 1
  }
}

do_arm() {
  local state generation deadman_port
  local was="off"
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
  state="$(remote_login_state)"
  case "$state" in *On*) was="on" ;; *Off*) was="off" ;; *) was="unknown" ;; esac
  if [[ "$was" == "unknown" ]]; then
    echo "error: could not read Remote Login state ('$state') — revert could not put the box back" >&2
    return 1
  fi
  # Validate every prerequisite before publishing ownership. A refusal here
  # must not strand a nonterminal decision that blocks an immediate retry.
  if ! previewing; then validate_deadman_resources "$generation"; fi
  claim_arming "$generation"
  write_control_file "$STATE" "generation=$generation
remote_login_was=$was
port=$port
armed=$(date -u +%FT%TZ)
"
  arm_barrier
  # Host keys first: a box that never ran sshd has none, and every dialer
  # then refuses pre-splice on an empty .pub set.
  run ssh-keygen -A
  if [[ "$was" == "on" ]]; then
    # This kills in-flight sessions, LAN and mesh alike — hence the detached
    # single run with the dead-man already armed.
    run launchctl bootout system/com.openssh.sshd
    run launchctl disable system/com.openssh.sshd
  fi
  write_file "$PLIST" "$(loopback_plist)"
  run launchctl bootstrap system "$PLIST"
  release_arming "$generation"
  printf 'ARMED (Remote Login was %s); now run: verify\n' "$was"
}

do_revert() {
  local was state_port state_generation="" cleanup_generation="" decision_rc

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
    if [[ -e "$PLIST" ]]; then
      echo "error: loopback plist exists without rollback state; recover it by hand" >&2
      return 1
    fi
    if [[ -n "$cleanup_generation" ]]; then cleanup_generation_resources "$cleanup_generation"
    else cleanup_legacy_resources; fi
    remove_file "$MARKER"
    printf 'REVERTED (no flip state was present)\n'
    return 0
  fi

  was="$(read_field "$STATE" remote_login_was)" || {
    echo "error: rollback state has no unique remote_login_was; refusing to guess" >&2
    return 1
  }
  state_port="$(read_field "$STATE" port)" || {
    echo "error: rollback state has no unique port; refusing to guess" >&2
    return 1
  }
  if [[ "$was" != "on" && "$was" != "off" ]] || ! [[ "$state_port" =~ ^[0-9]{1,5}$ ]] ||
     ((10#$state_port < 1 || 10#$state_port > 65535)); then
    echo "error: malformed rollback state; refusing to guess how to restore Remote Login" >&2
    return 1
  fi
  launchctl_call bootout "system/$LABEL" >/dev/null 2>&1 || true
  remove_file "$PLIST"
  launchctl_job_absent "$LABEL" || return 1
  if [[ "$was" == "on" ]]; then
    restore_system_sshd
  fi
  if [[ -n "$cleanup_generation" ]]; then cleanup_generation_resources "$cleanup_generation"
  else cleanup_legacy_resources; fi
  # A generation-less callback has no terminal decision. Its marker and
  # rollback state remain guards until its PID and launchd job are proved
  # absent, so it cannot wake later and roll back a newer flip.
  remove_file "$MARKER"
  remove_file "$STATE"
  printf 'REVERTED (Remote Login back to %s)\n' "$was"
}

# A dead-man callback that fails after it recorded `reverting` is retried
# here, a bounded number of times: neither callback path restarts it (the
# detached timer runs once, the boot plist is a RunAtLoad job with no
# KeepAlive), so a single failure would wait for the next boot while
# `verify` refuses. Each attempt runs in a subshell under `set -e`, exactly
# as one callback would; the decision claim and the restore are idempotent
# (bootout of an absent job, enable, bootstrap's EALREADY), so a retry
# resumes where the failed attempt stopped.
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

# Is a dead-man callback for the generation live now? 0 yes, 1 no, 2
# unknown. The detached timer execs the callback in place, so a live PID
# with the recorded boot and process-start identity is the timer, sleeping
# or already reverting. The boot callback is the generation's launchd job:
# absent until the next boot (it is never bootstrapped in the current one),
# `state = running` while it runs, `state = not running` once it exited.
rollback_running() {
  local generation="$1" pid_path pid recorded_boot recorded_start current_boot current_start label output rc
  pid_path="$(deadman_pid_path "$generation")"
  if [[ -e "$pid_path" ]]; then
    pid="$(read_field "$pid_path" pid 2>/dev/null || true)"
    recorded_boot="$(read_field "$pid_path" timer_boot 2>/dev/null || true)"
    recorded_start="$(read_field "$pid_path" timer_start 2>/dev/null || true)"
    [[ "$pid" =~ ^[0-9]+$ && -n "$recorded_boot" && -n "$recorded_start" ]] || return 2
    if kill -0 "$pid" 2>/dev/null; then
      current_boot="$(boot_identity 2>/dev/null || true)"
      current_start="$(process_start_identity "$pid" 2>/dev/null || true)"
      [[ -n "$current_boot" && -n "$current_start" ]] || return 2
      if [[ "$current_boot" == "$recorded_boot" && "$current_start" == "$recorded_start" ]]; then return 0; fi
    fi
  fi
  # A dry run cannot see launchd; the seam stands in for it under test.
  if [[ "$dry_run" == 1 && -z "$launchctl_cmd" ]]; then return 1; fi
  label="$(deadman_label "$generation")"
  if output="$(launchctl_call print "system/$label" 2>&1)"; then rc=0; else rc=$?; fi
  if [[ "$rc" != 0 ]]; then
    case "$output" in
      *"Could not find service"*|*"service not found"*) return 1 ;;
      *) return 2 ;;
    esac
  fi
  case "$output" in
    *"state = not running"*) return 1 ;;
    *"state = running"*|*"state = spawn scheduled"*) return 0 ;;
    *) return 2 ;;
  esac
}

do_verify() {
  local class generation state_port decision_rc running_rc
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
  class="$(listen_rows | classify)"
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
      0) printf 'A revert callback already claimed this generation, and its rollback is running (or its timer is still due); leaving it in control.\n' >&2 ;;
      1) printf 'A revert callback already claimed this generation, and no rollback is running: run revert.\n' >&2 ;;
      *) printf 'A revert callback already claimed this generation; whether its rollback still runs is unknown (launchctl print system/%s; the timer in %s): if it is not running, run revert.\n' \
           "$(deadman_label "$generation")" "$(deadman_pid_path "$generation")" >&2 ;;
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
  # Install the durable copy FIRST: both paths below execute it, and the
  # temp copy this process runs from is deleted when it exits.
  local self generation plist_path
  if [[ -e "$STATE" || -e "$DEADMAN_STATE" || -e "$DEADMAN_READY" || -e "$DEADMAN_CLAIM" || -e "$MARKER" ||
        -e "$PLIST" || -e "$LEGACY_DEADMAN_PLIST" || -e "$LEGACY_DEADMAN_PID" ||
        -e "$LEGACY_DURABLE" ]]; then
    echo "error: prior flip/dead-man artifacts exist; run revert before arming a new generation" >&2
    return 1
  fi
  # launchd can retain a loaded job after its plist has been removed. The
  # fixed legacy callback has no generation guard, so pathname absence alone
  # cannot authorize a new flip: its job must be positively absent too.
  launchctl_job_absent "$LEGACY_DEADMAN_LABEL" || {
    echo "error: cannot prove the legacy dead-man launchd job is absent; run revert before arming a new generation" >&2
    return 1
  }
  legacy_callback_processes_absent || {
    echo "error: cannot prove every unscoped legacy timer/callback has exited; run revert before arming a new generation" >&2
    return 1
  }
  generation="$(new_generation)"
  deadman_barrier
  claim_deadman_creation "$generation"
  self="$(durable_path "$generation")"
  plist_path="$(deadman_plist_path "$generation")"
  write_control_file "$DEADMAN_STATE" "generation=$generation
port=$port
created=$(date -u +%FT%TZ)
"
  if previewing; then
    printf 'WOULD WRITE: %s\n' "$self"
  else
    mkdir -p "$(dirname "$self")" "$STATE_DIR"
    cat "${PROXENOS_LOOPBACK_SELF_COPY:-$0}" >"$self"
    chmod 0700 "$self"
    printf 'WROTE %s\n' "$self"
  fi
  # The child, not the parent, publishes the generation/token handshake.
  # READY is impossible until that exact PID is still alive with the same
  # boot and process-start identity.
  if ! previewing; then start_detached_timer "$generation" "$self"
  else printf 'WOULD RUN: detached timer for generation %s via %s\n' "$generation" "$self"; fi
  write_file "$plist_path" "$(deadman_plist "$self" "$generation")"
  # Do not bootstrap a RunAtLoad rollback job in the current boot: doing so
  # fires the reboot path immediately and races this transaction before arm.
  # A plist installed in /Library/LaunchDaemons is discovered at next boot.
  if ! previewing; then validate_deadman_resources "$generation"; fi
  write_control_file "$DEADMAN_READY" "generation=$generation
ready=$(date -u +%FT%TZ)
"
  printf 'DEAD-MAN armed: revert in %s min unless verified, and again at boot.\n' "$deadman_minutes"
  printf 'Generation %s is complete; both paths execute %s.\n' "$generation" "$self"
}

cleanup_generation_resources() {
  local generation="$1" pid_path plist_path label pid
  pid_path="$(deadman_pid_path "$generation")"
  plist_path="$(deadman_plist_path "$generation")"
  label="$(deadman_label "$generation")"
  if [[ -e "$pid_path" ]]; then
    pid="$(read_field "$pid_path" pid 2>/dev/null || true)"
    if [[ "$(read_generation "$pid_path" 2>/dev/null || true)" == "$generation" ]]; then
      cancel_pid "$pid" "$generation"
    fi
    remove_file "$pid_path"
  fi
  if [[ -e "$plist_path" ]]; then
    # A boot callback is this launchd job. Booting itself out can terminate
    # the script before its state and durable copy are removed.
    if [[ "$callback_source" != "boot" || "$callback_generation" != "$generation" ]]; then
      run_ok launchctl bootout "system/$label"
    fi
    remove_file "$plist_path"
  fi
  if [[ "$(read_generation "$DEADMAN_READY" 2>/dev/null || true)" == "$generation" ]]; then remove_file "$DEADMAN_READY"; fi
  if [[ "$(read_generation "$DEADMAN_STATE" 2>/dev/null || true)" == "$generation" ]]; then
    remove_file "$DEADMAN_STATE"
  fi
  if [[ "$(read_generation "$DEADMAN_CLAIM" 2>/dev/null || true)" == "$generation" ]]; then
    remove_file "$DEADMAN_CLAIM"
  fi
  remove_file "$(deadman_handshake_path "$generation")"
  remove_file "$(deadman_fifo_path "$generation")"
  remove_file "$(durable_path "$generation")"
  printf 'dead-man cancelled\n'
}

cleanup_legacy_resources() {
  local pid
  if [[ -e "$LEGACY_DEADMAN_PID" ]]; then
    pid="$(cat "$LEGACY_DEADMAN_PID")"
    stop_legacy_pid "$pid" || return 1
  fi
  launchctl_call bootout "system/$LEGACY_DEADMAN_LABEL" >/dev/null 2>&1 || true
  launchctl_job_absent "$LEGACY_DEADMAN_LABEL" || return 1
  # The PID is the outer `sh -c`; it can already have spawned the legacy
  # script, which immediately re-execs a temp self-copy. Prove no outer,
  # durable, or self-copied callback remains before deleting any guard.
  legacy_callback_processes_absent || return 1
  # Do not remove any generation-less guard until both independent callback
  # paths are quiescent. A partial cleanup must continue to block deadman.
  remove_file "$LEGACY_DEADMAN_PID"
  remove_file "$LEGACY_DEADMAN_PLIST"
  remove_file "$LEGACY_DURABLE"
  printf 'legacy dead-man cancelled\n'
}

stop_legacy_pid() {
  local pid="$1" command attempts=0
  [[ "$pid" =~ ^[0-9]+$ ]] || {
    echo "error: malformed legacy dead-man PID; refusing to clear its guard" >&2
    return 1
  }
  if [[ "$dry_run" == 1 && -z "$process_list_cmd" ]]; then
    run kill "$pid"
    return 0
  fi
  if ! kill -0 "$pid" 2>/dev/null; then return 0; fi
  command="$(process_command_for_pid "$pid" 2>/dev/null || true)"
  if [[ -z "$command" ]] || ! command_names_fixed_legacy_path "$command"; then
    # This can be PID reuse, but it can also be the legacy callback after its
    # immediate temp self-copy. Never signal an ambiguous process, and never
    # clear the guard which keeps a new generation out.
    echo "error: live legacy dead-man PID $pid no longer has its recorded command; keeping its guards" >&2
    return 1
  fi
  kill "$pid" || return 1
  while kill -0 "$pid" 2>/dev/null; do
    attempts=$((attempts + 1))
    if ((attempts > 100)); then
      echo "error: legacy dead-man is still running; keeping its guards in place" >&2
      return 1
    fi
    sleep 0.01
  done
}

cancel_pid() {
  local pid="$1" generation="$2" command expected
  [[ "$pid" =~ ^[0-9]+$ ]] || return 0
  # The detached timer execs this script, preserving its PID. Killing that
  # PID from its own revert path aborts cleanup halfway through.
  if [[ "$pid" == "$$" ]]; then
    printf 'dead-man callback is the recorded timer; not signalling itself\n'
    return 0
  fi
  if ! kill -0 "$pid" 2>/dev/null; then return 0; fi
  command="$(ps -p "$pid" -o command= 2>/dev/null || true)"
  expected="$(durable_path "$generation")"
  if [[ "$command" != *"$expected"* ]]; then
    printf 'recorded dead-man PID no longer runs generation %s; not signalling it\n' "$generation"
    return 0
  fi
  run_ok kill "$pid"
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
    cleanup_legacy_resources
  else
    echo "error: no verified flip state to cancel" >&2
    return 1
  fi
}

do_status() {
  local state_generation verified="no"
  state_generation="$(read_generation "$STATE" 2>/dev/null || true)"
  if [[ -n "$state_generation" && "$(decision_outcome "$state_generation" 2>/dev/null || true)" == "verified" ]]; then
    verified="yes"
  elif [[ -z "$state_generation" && -e "$MARKER" ]]; then
    verified="yes (legacy)"
  fi
  printf 'remote login:  %s\n' "$(remote_login_state)"
  printf 'loopback plist: %s\n' "$([[ -e "$PLIST" ]] && echo present || echo absent)"
  printf 'generation:    %s\n' "$(read_generation "$STATE" 2>/dev/null || echo legacy-or-none)"
  printf 'verified:      %s\n' "$verified"
  printf 'dead-man:      %s\n' "$([[ -e "$DEADMAN_READY" ]] && echo armed || echo absent)"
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
  stage="$(mktemp -d /tmp/loopback-macos-self-test.XXXXXX)"
  stage="$(cd "$stage" && pwd -P)"
  # bash 3.2 (macOS) reports a `set -u` abort as exit 0 once an EXIT trap
  # has run, so an aborted self-test would read as passed; the summary
  # line is the sentinel and its absence is exit 70 on every bash.
  self_test_done=0
  self_test_exit() {
    rm -rf "$stage"
    if [[ $self_test_done != 1 ]]; then
      printf 'loopback-sshd-macos self-test ABORTED before its summary\n' >&2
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
    "$(grep -Fxc 'loopback-sshd-macos self-test ABORTED before its summary' "$abort_out" || true)" 1
  identity_args=(--boot-id-cmd 'echo fixture-boot' --process-start-cmd 'printf "start-%s\n" "$1"')
  base=("$0" --prefix "$stage" --dry-run "${identity_args[@]}")
  on='echo "Remote Login: On"'
  off='echo "Remote Login: Off"'

  # (1) the classifier over canned `netstat -an -p tcp` output, header and a
  # non-LISTEN row included — and the port filter, so :2222 is not :22.
  netstat_lo='Active Internet connections (including servers)
Proto Recv-Q Send-Q  Local Address          Foreign Address        (state)
tcp4       0      0  127.0.0.1.22           *.*                    LISTEN
tcp6       0      0  ::1.22                 *.*                    LISTEN'
  netstat_wild='tcp4       0      0  *.22                   *.*                    LISTEN'
  netstat_lan='tcp4       0      0  192.168.1.25.22        *.*                    LISTEN'
  netstat_est='tcp4       0      0  192.168.1.25.22        192.168.1.88.51234     ESTABLISHED'
  netstat_other='tcp4       0      0  *.2222                 *.*                    LISTEN'
  chk 'classify loopback (v4+v6)' "$(printf '%s\n' "$netstat_lo" | classify)" loopback
  chk 'classify wildcard' "$(printf '%s\n' "$netstat_wild" | classify)" wildcard
  chk 'classify lan' "$(printf '%s\n' "$netstat_lan" | classify)" lan
  netstat_mapped='tcp6       0      0  ::ffff:127.0.0.1.22    *.*                    LISTEN'
  chk 'classify v4-mapped loopback' "$(printf '%s\n' "$netstat_mapped" | classify)" loopback
  chk 'classify ignores non-LISTEN rows' "$(printf '%s\n' "$netstat_est" | classify)" none
  chk 'classify ignores another port' "$(printf '%s\n' "$netstat_other" | classify)" none
  chk 'classify worst-wins' "$(printf '%s\n%s\n' "$netstat_lo" "$netstat_wild" | classify)" wildcard

  # (2) `arm` cannot run before both generation-bound dead-man paths are
  # complete.
  if "${base[@]}" --remote-login-cmd "$on" arm >"$stage/arm-without-deadman.out" 2>&1; then
    chk 'arm without a complete dead-man is refused' passed refused
  else
    chk 'arm without a complete dead-man is refused' ok ok
  fi
  chk 'a refused arm writes no loopback plist' \
    "$([[ -e "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" no

  mkdir -p "$stage/var/db/proxenos-loopback-sshd"
  printf 'verified legacy marker fixture\n' >"$stage/var/db/proxenos-loopback-sshd/.loopback-verified"
  if "${base[@]}" deadman >"$stage/deadman-stale-marker.out" 2>&1; then
    chk 'a stale marker cannot disarm a new dead-man' passed refused
  else
    chk 'a stale marker cannot disarm a new dead-man' ok ok
  fi
  rm -f "$stage/var/db/proxenos-loopback-sshd/.loopback-verified"

  mkdir -p "$stage/usr/local/sbin"
  : >"$stage/usr/local/sbin/proxenos-loopback-sshd"
  if "${base[@]}" deadman >"$stage/deadman-legacy-durable.out" 2>&1; then
    chk 'a leftover legacy durable copy blocks a new generation' passed refused
  else
    chk 'a leftover legacy durable copy blocks a new generation' ok ok
  fi
  rm -f "$stage/usr/local/sbin/proxenos-loopback-sshd"
  printf '4242\n' >"$stage/var/db/proxenos-loopback-sshd/deadman.pid"
  if "${base[@]}" deadman >"$stage/deadman-legacy-pid.out" 2>&1; then
    chk 'a surviving legacy timer PID blocks a new generation' passed refused
  else
    chk 'a surviving legacy timer PID blocks a new generation' ok ok
  fi
  rm -f "$stage/var/db/proxenos-loopback-sshd/deadman.pid"
  legacy_loaded_stage="$stage/legacy-loaded-admission"
  mkdir -p "$legacy_loaded_stage"
  legacy_loaded_base=("$0" --prefix "$legacy_loaded_stage" --dry-run "${identity_args[@]}")
  legacy_loaded='case "$1 $2" in "print system/systems.proxenos.sshd-loopback-deadman") echo loaded; exit 0 ;; *) exit 1 ;; esac'
  if "${legacy_loaded_base[@]}" --launchctl-cmd "$legacy_loaded" deadman >"$legacy_loaded_stage/deadman.out" 2>&1; then
    chk 'a loaded legacy launchd job blocks a new generation after its files disappeared' passed refused
  else
    chk 'a loaded legacy launchd job blocks a new generation after its files disappeared' ok ok
  fi
  legacy_inconclusive_stage="$stage/legacy-inconclusive-admission"
  mkdir -p "$legacy_inconclusive_stage"
  legacy_inconclusive_base=("$0" --prefix "$legacy_inconclusive_stage" --dry-run "${identity_args[@]}")
  legacy_inconclusive='case "$1 $2" in "print system/systems.proxenos.sshd-loopback-deadman") echo inconclusive >&2; exit 5 ;; *) exit 1 ;; esac'
  if "${legacy_inconclusive_base[@]}" --launchctl-cmd "$legacy_inconclusive" deadman >"$legacy_inconclusive_stage/deadman.out" 2>&1; then
    chk 'an inconclusive legacy launchd query blocks a new generation' passed refused
  else
    chk 'an inconclusive legacy launchd query blocks a new generation' ok ok
  fi
  legacy_process_stage="$stage/legacy-process-admission"
  mkdir -p "$legacy_process_stage"
  legacy_process_base=("$0" --prefix "$legacy_process_stage" --dry-run "${identity_args[@]}")
  legacy_process_live='printf "4241 sh -c sleep 900; [ -e marker ] || %s revert\n4242 /private/tmp/proxenos-loopback-sshd.A1b2C3 revert\n" "$1"'
  if "${legacy_process_base[@]}" --process-list-cmd "$legacy_process_live" deadman >"$legacy_process_stage/deadman.out" 2>&1; then
    chk 'a live unscoped legacy timer or self-copied callback blocks a new generation' passed refused
  else
    chk 'a live unscoped legacy timer or self-copied callback blocks a new generation' ok ok
  fi
  legacy_process_error_stage="$stage/legacy-process-inconclusive"
  mkdir -p "$legacy_process_error_stage"
  legacy_process_error_base=("$0" --prefix "$legacy_process_error_stage" --dry-run "${identity_args[@]}")
  if "${legacy_process_error_base[@]}" --process-list-cmd 'exit 5' deadman >"$legacy_process_error_stage/deadman.out" 2>&1; then
    chk 'an inconclusive legacy process query blocks a new generation' passed refused
  else
    chk 'an inconclusive legacy process query blocks a new generation' ok ok
  fi
  generation_process_stage="$stage/generation-process-admission"
  mkdir -p "$generation_process_stage"
  generation_process_base=("$0" --prefix "$generation_process_stage" --dry-run "${identity_args[@]}")
  generation_process='printf "4243 %s-old --port 22 --generation old revert\n" "$1"'
  if "${generation_process_base[@]}" --process-list-cmd "$generation_process" deadman \
      >"$generation_process_stage/deadman.out" 2>&1; then
    chk 'a suffixed generation callback is not mistaken for an unscoped legacy callback' ok ok
  else
    chk 'a suffixed generation callback is not mistaken for an unscoped legacy callback' refused ok
  fi
  self_process_stage="$stage/self-process-admission"
  mkdir -p "$self_process_stage"
  self_process_base=("$0" --prefix "$self_process_stage" --dry-run "${identity_args[@]}")
  self_process='printf "%s /private/tmp/proxenos-loopback-sshd.A1b2C3 revert\n" "$2"'
  if "${self_process_base[@]}" --process-list-cmd "$self_process" deadman \
      >"$self_process_stage/deadman.out" 2>&1; then
    chk 'the current self-copy is not mistaken for a surviving legacy callback' ok ok
  else
    chk 'the current self-copy is not mistaken for a surviving legacy callback' refused ok
  fi

  # (D2) The process table is read through a command substitution: that
  # forked subshell carries this script's argv under a DIFFERENT pid, so
  # excluding $$ alone reads the script's own fork as a live legacy callback
  # (thor, 2026-09-15 — every real-box legacy `revert` refused here). A row
  # naming this invocation's own self-copy path is this invocation; a row
  # naming any OTHER six-character self-copy is still a surviving callback.
  # The self-copy must be a real file: `deadman` takes its durable copy from
  # it (the cleanup-probe case below does the same).
  own_fork_stage="$stage/own-fork-admission"
  mkdir -p "$own_fork_stage"
  own_fork_copy="$own_fork_stage/proxenos-loopback-sshd.A1b2C3"
  cp "$0" "$own_fork_copy"
  own_fork_base=("$0" --prefix "$own_fork_stage" --dry-run "${identity_args[@]}")
  own_fork="printf '4243 /bin/bash %s revert\\n' '$own_fork_copy'"
  if PROXENOS_LOOPBACK_SELF_COPY="$own_fork_copy" "${own_fork_base[@]}" --process-list-cmd "$own_fork" deadman \
      >"$own_fork_stage/deadman.out" 2>&1; then
    chk 'a forked subshell of the current self-copy is not mistaken for a surviving legacy callback' ok ok
  else
    chk 'a forked subshell of the current self-copy is not mistaken for a surviving legacy callback' refused ok
  fi
  other_copy_stage="$stage/other-copy-admission"
  mkdir -p "$other_copy_stage"
  other_copy="$other_copy_stage/proxenos-loopback-sshd.Zz9Zz9"
  cp "$0" "$other_copy"
  other_copy_base=("$0" --prefix "$other_copy_stage" --dry-run "${identity_args[@]}")
  if PROXENOS_LOOPBACK_SELF_COPY="$other_copy" "${other_copy_base[@]}" --process-list-cmd "$own_fork" deadman \
      >"$other_copy_stage/deadman.out" 2>&1; then
    chk 'a different self-copy under another pid still blocks a new generation' passed refused
  else
    chk 'a different self-copy under another pid still blocks a new generation' ok ok
  fi

  "${base[@]}" deadman >"$stage/deadman.out" 2>&1
  generation="$(read_generation "$stage/var/db/proxenos-loopback-sshd/deadman-state.env")"
  ready="$(read_generation "$stage/var/db/proxenos-loopback-sshd/.deadman-ready")"
  deadman_plist_file="$stage/Library/LaunchDaemons/$(deadman_label "$generation").plist"
  durable="$stage/usr/local/sbin/proxenos-loopback-sshd-$generation"
  chk 'deadman publishes one complete generation' "$ready" "$generation"
  chk 'deadman arms a generation-specific detached timer' \
    "$(grep -c "WOULD RUN: detached timer for generation $generation via $durable" "$stage/deadman.out")" 1
  chk 'deadman writes a generation-specific boot plist' \
    "$([[ -f "$deadman_plist_file" ]] && echo yes || echo no)" yes
  chk 'deadman does not fire the RunAtLoad boot rollback in the current boot' \
    "$(grep -c 'launchctl bootstrap system.*ssh[d]-loopback-deadman' "$stage/deadman.out" || true)" 0
  chk 'the boot plist identifies its callback source' \
    "$(grep -c '<string>--callback-source</string>' "$deadman_plist_file")" 1
  chk 'the boot plist passes its generation to the durable copy' \
    "$(grep -c "<string>$generation</string>" "$deadman_plist_file")" 1
  chk 'the boot plist passes its protected port to the durable copy' \
    "$(grep -c '<string>22</string>' "$deadman_plist_file")" 1
  chk 'deadman installs a durable copy' "$([[ -f "$durable" ]] && echo yes || echo no)" yes
  chk 'deadman does not reuse the legacy unscoped callback path' \
    "$([[ -e "$stage/usr/local/sbin/proxenos-loopback-sshd" ]] && echo yes || echo no)" no
  chk 'an expired timer callback does not signal its own PID' \
    "$(cancel_pid "$$" "$generation")" 'dead-man callback is the recorded timer; not signalling itself'
  sleep 30 &
  reused_pid=$!
  chk 'dead-man cancellation refuses a reused PID' \
    "$(cancel_pid "$reused_pid" "$generation")" \
    "recorded dead-man PID no longer runs generation $generation; not signalling it"
  kill "$reused_pid"
  wait "$reused_pid" 2>/dev/null || true
  chk 'no dead-man path references the temp self-copy' \
    "$(grep -c 'proxenos-loopback-sshd\.[A-Za-z0-9]\{6\}' "$stage/deadman.out" "$deadman_plist_file" \
       | awk -F: '{s+=$2} END {print s}')" 0
  quoted_copy="$stage/self-copy-with-'quote"
  : >"$quoted_copy"
  mkdir -p "$stage/cleanup-probe"
  PROXENOS_LOOPBACK_SELF_COPY="$quoted_copy" "$0" --prefix "$stage/cleanup-probe" --dry-run \
    "${identity_args[@]}" --remote-login-cmd "$off" --listen-cmd 'true' status >/dev/null
  chk 'self-copy cleanup treats an apostrophe as path data' \
    "$([[ -e "$quoted_copy" ]] && echo present || echo removed)" removed

  for seam in --listen-cmd --remote-login-cmd --launchctl-cmd --boot-id-cmd --process-start-cmd --process-list-cmd; do
    if "$0" --dry-run "$seam" true status >/dev/null 2>&1; then
      chk "$seam without --prefix is refused" passed refused
    else
      chk "$seam without --prefix is refused" ok ok
    fi
  done
  if "$0" --dry-run --listen-cmd true --remote-login-cmd 'echo "Remote Login: Off"' \
      --launchctl-cmd true --boot-id-cmd 'echo fixture-boot' \
      --process-start-cmd 'echo fixture-start' --process-list-cmd true status >/dev/null 2>&1; then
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

  timer_ready_root="$stage/timer-handshake-ready"
  mkdir -p "$timer_ready_root"
  if "$0" --prefix "$timer_ready_root" --dry-run "${identity_args[@]}" --timer-test-mode ready \
      deadman >"$timer_ready_root/deadman.out" 2>&1; then
    chk 'a generation-handshaking live timer permits READY' ok ok
  else
    chk 'a generation-handshaking live timer permits READY' failed ok
  fi
  timer_generation="$(read_generation "$timer_ready_root/var/db/proxenos-loopback-sshd/.deadman-ready" 2>/dev/null || true)"
  timer_pid_file="$timer_ready_root/var/db/proxenos-loopback-sshd/deadman-$timer_generation.pid"
  timer_pid="$(read_field "$timer_pid_file" pid 2>/dev/null || true)"
  chk 'READY names the child-handshaken timer generation' \
    "$(read_generation "$timer_pid_file" 2>/dev/null || true)" "$timer_generation"
  chk 'the handshaken timer is live when READY returns' \
    "$([[ "$timer_pid" =~ ^[0-9]+$ ]] && kill -0 "$timer_pid" 2>/dev/null && echo live || echo dead)" live
  if [[ "$timer_pid" =~ ^[0-9]+$ ]]; then kill "$timer_pid" 2>/dev/null || true; fi

  for timer_failure in missing dead; do
    timer_failure_root="$stage/timer-handshake-$timer_failure"
    mkdir -p "$timer_failure_root"
    if "$0" --prefix "$timer_failure_root" --dry-run "${identity_args[@]}" \
        --timer-test-mode "$timer_failure" deadman >"$timer_failure_root/deadman.out" 2>&1; then
      chk "a $timer_failure detached timer cannot publish READY" passed refused
    else
      chk "a $timer_failure detached timer cannot publish READY" ok ok
    fi
    chk "$timer_failure timer failure leaves READY absent" \
      "$([[ -e "$timer_failure_root/var/db/proxenos-loopback-sshd/.deadman-ready" ]] && echo wrote || echo absent)" absent
  done

  # (3) arm on a box whose Remote Login is ON: the system service goes out
  # and its prior state and generation are recorded for rollback.
  "${base[@]}" --remote-login-cmd "$on" arm >"$stage/arm-on.out" 2>&1
  chk 'arm writes the loopback plist' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" yes
  chk 'the plist binds both loopback families' \
    "$(grep -c 'ListenAddress=127.0.0.1\|ListenAddress=::1' "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist")" 2
  chk 'the plist does NOT rely on sshd_config for the bind' \
    "$(grep -c '\-o' "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist")" 2
  chk 'arm creates host keys first' "$(grep -c 'WOULD RUN: ssh-keygen -A' "$stage/arm-on.out")" 1
  chk 'arm boots out the system sshd when Remote Login was on' \
    "$(grep -c 'WOULD RUN: launchctl bootout system/com.openssh.sshd' "$stage/arm-on.out")" 1
  chk 'arm records the prior Remote Login state' \
    "$(awk -F= '$1 == "remote_login_was" { print $2 }' "$stage/var/db/proxenos-loopback-sshd/state.env")" on
  chk 'arm binds rollback state to the dead-man generation' \
    "$(read_generation "$stage/var/db/proxenos-loopback-sshd/state.env")" "$generation"

  if "${base[@]}" --generation stale-generation revert >"$stage/stale-revert.out" 2>&1; then
    chk 'a stale dead-man callback is a successful no-op' ok ok
  else
    chk 'a stale dead-man callback is a successful no-op' failed ok
  fi
  chk 'a stale callback leaves the current plist installed' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" yes

  # (4) revert restores what arm recorded — ON goes back on…
  "${base[@]}" revert >"$stage/revert-on.out" 2>&1
  chk 'revert re-enables the system sshd it disabled' \
    "$(grep -c 'WOULD RUN: launchctl enable system/com.openssh.sshd' "$stage/revert-on.out")" 1
  chk 'revert proves the restored system sshd is loaded before clearing state' \
    "$(grep -c 'WOULD RUN: launchctl print system/com.openssh.sshd' "$stage/revert-on.out")" 1
  chk 'revert removes the loopback plist' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" no

  "${base[@]}" deadman >/dev/null 2>&1
  missing_generation="$(read_generation "$stage/var/db/proxenos-loopback-sshd/deadman-state.env")"
  rm -f "$stage/Library/LaunchDaemons/$(deadman_label "$missing_generation").plist"
  if "${base[@]}" --remote-login-cmd "$off" arm >"$stage/arm-missing-boot.out" 2>&1; then
    chk 'arm refuses a vanished boot rollback plist' passed refused
  else
    chk 'arm refuses a vanished boot rollback plist' ok ok
  fi
  chk 'resource refusal precedes loopback plist and state publication' \
    "$([[ -e "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" || -e "$stage/var/db/proxenos-loopback-sshd/state.env" ]] && echo wrote || echo clean)" clean
  "${base[@]}" revert >/dev/null 2>&1

  "${base[@]}" deadman >/dev/null 2>&1
  stale_timer_generation="$(read_generation "$stage/var/db/proxenos-loopback-sshd/deadman-state.env")"
  stale_timer_file="$stage/var/db/proxenos-loopback-sshd/deadman-$stale_timer_generation.pid"
  stale_timer_pid="$(read_field "$stale_timer_file" pid)"
  printf 'pid=%s\ngeneration=%s\ntimer_token=fixture\ntimer_boot=fixture-boot\ntimer_start=previous-process\n' \
    "$stale_timer_pid" "$stale_timer_generation" >"$stale_timer_file"
  if "${base[@]}" --remote-login-cmd "$off" arm >"$stage/arm-stale-timer.out" 2>&1; then
    chk 'arm refuses a live PID whose timer process identity changed' passed refused
  else
    chk 'arm refuses a live PID whose timer process identity changed' ok ok
  fi
  "${base[@]}" revert >/dev/null 2>&1

  "${base[@]}" deadman >/dev/null 2>&1
  missing_durable_generation="$(read_generation "$stage/var/db/proxenos-loopback-sshd/deadman-state.env")"
  rm -f "$stage/usr/local/sbin/proxenos-loopback-sshd-$missing_durable_generation"
  if "${base[@]}" --remote-login-cmd "$off" arm >"$stage/arm-missing-durable.out" 2>&1; then
    chk 'arm refuses a vanished durable rollback callback' passed refused
  else
    chk 'arm refuses a vanished durable rollback callback' ok ok
  fi
  "${base[@]}" revert >/dev/null 2>&1

  # …and OFF stays off: a box that never ran sshd (thor) must not have its
  # system sshd touched by arm, nor be OPENED by the revert.
  "${base[@]}" deadman >"$stage/deadman-off.out" 2>&1
  "${base[@]}" --remote-login-cmd "$off" arm >"$stage/arm-off.out" 2>&1
  chk 'arm leaves an already-off Remote Login alone' \
    "$(grep -c 'com.openssh.sshd' "$stage/arm-off.out" || true)" 0
  chk 'arm still installs the loopback daemon when Remote Login was off' \
    "$(grep -c 'WOULD RUN: launchctl bootstrap system' "$stage/arm-off.out")" 1
  generation="$(read_generation "$stage/var/db/proxenos-loopback-sshd/state.env")"
  decision="$stage/var/db/proxenos-loopback-sshd/decisions/$generation"
  owner_claim="$stage/var/db/proxenos-loopback-sshd/decisions/.arming-$generation"
  armed_claim="$stage/var/db/proxenos-loopback-sshd/decisions/.armed-$generation"
  chk 'arm retains immutable generation ownership' "$(read_field "$owner_claim" outcome)" arming
  chk 'arm publishes completion without reusing the terminal path' "$(read_field "$armed_claim" outcome)" armed

  # (5) verify refuses wildcard binds and direct-shell cancellation. A
  # console `ssh 127.0.0.1` also satisfies SSH_CONNECTION, so this is not a
  # mesh proof; the separate off-box gate remains authoritative.
  wild='printf "tcp4 0 0 *.%s *.* LISTEN\n" "$1"'
  lo='printf "tcp4 0 0 127.0.0.1.%s *.* LISTEN\n" "$1"'
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" --listen-cmd "$wild" verify >/dev/null 2>&1; then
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
    "$(read_generation "$stage/var/db/proxenos-loopback-sshd/.deadman-ready")" "$generation"

  printf 'generation=other-generation\nready=fixture\n' >"$stage/var/db/proxenos-loopback-sshd/.deadman-ready"
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-mismatch.out" 2>&1; then
    chk 'verify refuses mismatched generation state' passed refused
  else
    chk 'verify refuses mismatched generation state' ok ok
  fi
  printf 'generation=%s\nready=fixture\n' "$generation" >"$stage/var/db/proxenos-loopback-sshd/.deadman-ready"

  SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-ok.out" 2>&1
  chk 'verify marks a loopback listener' \
    "$([[ -f "$decision" ]] && echo yes || echo no)" yes
  chk 'the decision names the verified generation' \
    "$(read_generation "$decision")" "$generation"
  chk 'the decision records the verified outcome' "$(read_field "$decision" outcome)" verified
  chk 'verify cancels the dead-man' "$(grep -c 'dead-man cancelled' "$stage/verify-ok.out")" 1
  chk 'verify removes the ready sentinel' \
    "$([[ -e "$stage/var/db/proxenos-loopback-sshd/.deadman-ready" ]] && echo yes || echo no)" no
  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" cancel >"$stage/cancel-verified.out" 2>&1; then
    chk 'public cancel recognizes a verified generation decision' ok ok
  else
    chk 'public cancel recognizes a verified generation decision' refused ok
  fi

  "${base[@]}" --generation "$generation" revert >"$stage/verified-callback.out" 2>&1
  chk 'a verified callback leaves the current plist installed' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" yes

  "${base[@]}" revert >"$stage/revert-off.out" 2>&1
  chk 'revert does not enable an sshd that was never on' \
    "$(grep -c 'launchctl enable system/com.openssh.sshd' "$stage/revert-off.out" || true)" 0
  chk 'revert retains the immutable decision tombstone' "$(read_field "$decision" outcome)" verified

  # Deterministic same-generation races. Each contender reaches the atomic
  # hard-link decision through a test-only barrier, so both schedules are
  # exercised without timing luck.
  setup_macos_race() { # root generation
    local root="$1" race_generation="$2"
    mkdir -p "$root/var/db/proxenos-loopback-sshd/decisions" "$root/Library/LaunchDaemons"
    printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" \
      >"$root/var/db/proxenos-loopback-sshd/deadman-state.env"
    printf 'generation=%s\nready=fixture\n' "$race_generation" \
      >"$root/var/db/proxenos-loopback-sshd/.deadman-ready"
    printf 'generation=%s\nremote_login_was=off\nport=22\narmed=fixture\n' "$race_generation" \
      >"$root/var/db/proxenos-loopback-sshd/state.env"
    printf '<plist>loopback fixture</plist>\n' \
      >"$root/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
    printf 'generation=%s\noutcome=arming\npid=999999999\nnonce=fixture\nat=fixture\nport=22\n' "$race_generation" \
      >"$root/var/db/proxenos-loopback-sshd/decisions/.arming-$race_generation"
    printf 'generation=%s\noutcome=armed\nat=fixture\nport=22\n' "$race_generation" \
      >"$root/var/db/proxenos-loopback-sshd/decisions/.armed-$race_generation"
  }
  fixture_wait() { # path
    local attempts=0
    while [[ ! -e "$1" ]]; do
      attempts=$((attempts + 1))
      ((attempts <= 500)) || return 1
      sleep 0.01
    done
  }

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
  chk 'the deadman race leaves one boot rollback plist' \
    "$(find "$deadman_race/Library/LaunchDaemons" -type f 2>/dev/null | wc -l | tr -d ' ')" 1

  setup_macos_identity_mismatch() { # root generation owner_boot owner_start
    local root="$1" mismatch_generation="$2" mismatch_boot="$3" mismatch_start="$4"
    mkdir -p "$root/var/db/proxenos-loopback-sshd/decisions" "$root/Library/LaunchDaemons"
    printf 'generation=%s\nport=22\ncreated=fixture\n' "$mismatch_generation" >"$root/var/db/proxenos-loopback-sshd/deadman-state.env"
    printf 'generation=%s\nready=fixture\n' "$mismatch_generation" >"$root/var/db/proxenos-loopback-sshd/.deadman-ready"
    printf 'generation=%s\nremote_login_was=off\nport=22\narmed=fixture\n' "$mismatch_generation" >"$root/var/db/proxenos-loopback-sshd/state.env"
    printf 'fixture plist\n' >"$root/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
    printf 'generation=%s\noutcome=arming\npid=%s\nowner_boot=%s\nowner_start=%s\nnonce=fixture\nat=fixture\nport=22\n' \
      "$mismatch_generation" "$$" "$mismatch_boot" "$mismatch_start" \
      >"$root/var/db/proxenos-loopback-sshd/decisions/.arming-$mismatch_generation"
  }
  for mismatch_kind in boot start; do
    mismatch_root="$stage/identity-mismatch-$mismatch_kind"
    mismatch_generation="identity-$mismatch_kind"
    if [[ "$mismatch_kind" == boot ]]; then mismatch_boot=previous-boot; mismatch_start="start-$$"
    else mismatch_boot=fixture-boot; mismatch_start=previous-process; fi
    setup_macos_identity_mismatch "$mismatch_root" "$mismatch_generation" "$mismatch_boot" "$mismatch_start"
    if "$0" --prefix "$mismatch_root" --dry-run "${identity_args[@]}" --arming-max-polls 1 \
        --generation "$mismatch_generation" revert >"$mismatch_root/revert.out" 2>&1; then
      chk "a live PID with mismatched $mismatch_kind identity cannot retain arming ownership" ok ok
    else
      chk "a live PID with mismatched $mismatch_kind identity cannot retain arming ownership" refused ok
    fi
    chk "$mismatch_kind identity mismatch restores the listener" \
      "$([[ -e "$mismatch_root/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo stranded || echo restored)" restored
  done

  race_callback="$stage/race-callback-wins"
  race_generation=callback-wins
  setup_macos_race "$race_callback" "$race_generation"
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
  race_decision="$race_callback/var/db/proxenos-loopback-sshd/decisions/$race_generation"
  chk 'callback-wins race records one reverting decision' "$(read_field "$race_decision" outcome)" reverting
  chk 'callback-wins race restores the listener' \
    "$([[ -e "$race_callback/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo present || echo removed)" removed

  race_verify="$stage/race-verify-wins"
  race_generation=verify-wins
  setup_macos_race "$race_verify" "$race_generation"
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
  race_decision="$race_verify/var/db/proxenos-loopback-sshd/decisions/$race_generation"
  chk 'verify-wins race records one verified decision' "$(read_field "$race_decision" outcome)" verified
  chk 'verify-wins race leaves the listener installed' \
    "$([[ -e "$race_verify/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo present || echo removed)" present

  race_arm="$stage/race-arm-callback"
  race_generation=arm-callback
  mkdir -p "$race_arm/var/db/proxenos-loopback-sshd" "$race_arm/Library/LaunchDaemons" "$race_arm/usr/local/sbin"
  printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" \
    >"$race_arm/var/db/proxenos-loopback-sshd/deadman-state.env"
  printf 'generation=%s\nready=fixture\n' "$race_generation" \
    >"$race_arm/var/db/proxenos-loopback-sshd/.deadman-ready"
  printf 'generation=%s\npid=%s\nat=fixture\n' "$race_generation" "$$" \
    >"$race_arm/var/db/proxenos-loopback-sshd/.deadman-claim"
  race_durable="$race_arm/usr/local/sbin/proxenos-loopback-sshd-$race_generation"
  : >"$race_durable"
  chmod 0700 "$race_durable"
  printf '<plist><string>%s</string><string>%s</string></plist>\n' "$race_durable" "$race_generation" \
    >"$race_arm/Library/LaunchDaemons/$(deadman_label "$race_generation").plist"
  printf 'pid=%s\ngeneration=%s\ntimer_token=fixture\ntimer_boot=fixture-boot\ntimer_start=start-%s\n' \
    "$$" "$race_generation" "$$" >"$race_arm/var/db/proxenos-loopback-sshd/deadman-$race_generation.pid"
  "$0" --prefix "$race_arm" --dry-run "${identity_args[@]}" --remote-login-cmd "$off" \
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
    "$([[ -e "$race_arm/var/db/proxenos-loopback-sshd/state.env" && ! -e "$race_arm/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo waiting || echo raced)" waiting
  : >"$race_arm/arm.release"
  wait "$armer_pid"
  wait "$reverter_pid"
  race_decision="$race_arm/var/db/proxenos-loopback-sshd/decisions/$race_generation"
  chk 'arm-callback race finishes with the reverting decision' "$(read_field "$race_decision" outcome)" reverting
  chk 'arm-callback race cannot strand a post-revert plist' \
    "$([[ -e "$race_arm/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo stranded || echo restored)" restored

  # An arm process can die after publishing STATE. Its immutable nonterminal
  # ownership must not disable the dead-man: the callback leaves that claim
  # untouched, atomically claims reverting elsewhere, and resumes rollback.
  crashed_arm="$stage/crashed-arm-callback"
  race_generation=crashed-arm
  mkdir -p "$crashed_arm/var/db/proxenos-loopback-sshd/decisions" \
    "$crashed_arm/Library/LaunchDaemons"
  printf 'generation=%s\nport=22\ncreated=fixture\n' "$race_generation" \
    >"$crashed_arm/var/db/proxenos-loopback-sshd/deadman-state.env"
  printf 'generation=%s\nready=fixture\n' "$race_generation" \
    >"$crashed_arm/var/db/proxenos-loopback-sshd/.deadman-ready"
  printf 'generation=%s\nremote_login_was=off\nport=22\narmed=fixture\n' "$race_generation" \
    >"$crashed_arm/var/db/proxenos-loopback-sshd/state.env"
  printf 'fixture loopback plist\n' \
    >"$crashed_arm/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  printf 'fixture boot dead-man plist\n' \
    >"$crashed_arm/Library/LaunchDaemons/$(deadman_label "$race_generation").plist"
  race_decision="$crashed_arm/var/db/proxenos-loopback-sshd/decisions/$race_generation"
  printf 'generation=%s\noutcome=arming\npid=999999999\nnonce=fixture\nat=fixture\nport=22\n' "$race_generation" \
    >"$crashed_arm/var/db/proxenos-loopback-sshd/decisions/.arming-$race_generation"
  if "$0" --prefix "$crashed_arm" --dry-run "${identity_args[@]}" --generation "$race_generation" --callback-source boot revert \
      >"$crashed_arm/revert.out" 2>&1; then
    chk 'a callback recovers a dead arm owner' ok ok
  else
    chk 'a callback recovers a dead arm owner' failed ok
  fi
  chk 'dead-owner recovery claims the reverting decision' "$(read_field "$race_decision" outcome)" reverting
  chk 'dead-owner recovery never unlinks the ownership pathname' \
    "$(read_field "$crashed_arm/var/db/proxenos-loopback-sshd/decisions/.arming-$race_generation" outcome)" arming
  chk 'a boot callback does not terminate itself with launchctl bootout' \
    "$(grep -c "WOULD RUN: launchctl bootout system/$(deadman_label "$race_generation")" "$crashed_arm/revert.out" || true)" 0
  chk 'dead-owner recovery restores the listener' \
    "$([[ -e "$crashed_arm/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo stranded || echo restored)" restored

  if SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "${base[@]}" cancel >"$stage/cancel-cold.out" 2>&1; then
    chk 'cancel on a never-armed box is refused' passed refused
  else
    chk 'cancel on a never-armed box is refused' ok ok
  fi

  # (6) Exact backward-compatibility fixture: fulla/thor carry this state,
  # the fixed dead-man plist label, and the old unstructured PID path.
  mkdir -p "$stage/var/db/proxenos-loopback-sshd" "$stage/Library/LaunchDaemons" "$stage/usr/local/sbin"
  printf 'remote_login_was=on\nport=22\narmed=2026-08-30T00:00:00Z\n' \
    >"$stage/var/db/proxenos-loopback-sshd/state.env"
  printf '<plist>legacy loopback fixture</plist>\n' \
    >"$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  printf 'verified 2026-08-30T00:00:00Z port=22\n' \
    >"$stage/var/db/proxenos-loopback-sshd/.loopback-verified"
  printf '<plist>legacy deadman fixture</plist>\n' \
    >"$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist"
  printf '4242\n' >"$stage/var/db/proxenos-loopback-sshd/deadman.pid"
  : >"$stage/usr/local/sbin/proxenos-loopback-sshd"
  "${base[@]}" revert >"$stage/revert-legacy.out" 2>&1
  chk 'legacy state restores Remote Login when it was on' \
    "$(grep -c 'WOULD RUN: launchctl enable system/com.openssh.sshd' "$stage/revert-legacy.out")" 1
  chk 'legacy revert cancels the old PID path' \
    "$(grep -c 'WOULD RUN: kill 4242' "$stage/revert-legacy.out")" 1
  chk 'legacy revert removes the fixed boot plist' \
    "$([[ -e "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist" ]] && echo yes || echo no)" no
  chk 'legacy revert removes the old durable copy' \
    "$([[ -e "$stage/usr/local/sbin/proxenos-loopback-sshd" ]] && echo yes || echo no)" no
  chk 'legacy revert removes the old unscoped marker' \
    "$([[ -e "$stage/var/db/proxenos-loopback-sshd/.loopback-verified" ]] && echo yes || echo no)" no

  legacy_bad="$stage/legacy-cleanup-failure"
  mkdir -p "$legacy_bad/var/db/proxenos-loopback-sshd" "$legacy_bad/Library/LaunchDaemons" "$legacy_bad/usr/local/sbin"
  printf 'remote_login_was=on\nport=22\narmed=fixture\n' >"$legacy_bad/var/db/proxenos-loopback-sshd/state.env"
  printf '<plist>legacy loopback fixture</plist>\n' >"$legacy_bad/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  printf 'not-a-pid\n' >"$legacy_bad/var/db/proxenos-loopback-sshd/deadman.pid"
  : >"$legacy_bad/usr/local/sbin/proxenos-loopback-sshd"
  if "$0" --prefix "$legacy_bad" --dry-run "${identity_args[@]}" revert >"$legacy_bad/revert.out" 2>&1; then
    chk 'malformed legacy timer state makes cleanup fail closed' passed refused
  else
    chk 'malformed legacy timer state makes cleanup fail closed' ok ok
  fi
  chk 'failed legacy cleanup keeps the PID guard' \
    "$([[ -e "$legacy_bad/var/db/proxenos-loopback-sshd/deadman.pid" ]] && echo kept || echo removed)" kept
  chk 'failed legacy cleanup keeps the unscoped durable guard' \
    "$([[ -e "$legacy_bad/usr/local/sbin/proxenos-loopback-sshd" ]] && echo kept || echo removed)" kept

  legacy_mismatch="$stage/legacy-live-mismatched-pid"
  mkdir -p "$legacy_mismatch/var/db/proxenos-loopback-sshd" "$legacy_mismatch/Library/LaunchDaemons" \
    "$legacy_mismatch/usr/local/sbin"
  printf 'remote_login_was=off\nport=22\narmed=fixture\n' >"$legacy_mismatch/var/db/proxenos-loopback-sshd/state.env"
  printf 'verified fixture\n' >"$legacy_mismatch/var/db/proxenos-loopback-sshd/.loopback-verified"
  printf '<plist>legacy loopback fixture</plist>\n' >"$legacy_mismatch/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  printf '<plist>legacy deadman fixture</plist>\n' >"$legacy_mismatch/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist"
  : >"$legacy_mismatch/usr/local/sbin/proxenos-loopback-sshd"
  sleep 30 &
  mismatch_pid=$!
  printf '%s\n' "$mismatch_pid" >"$legacy_mismatch/var/db/proxenos-loopback-sshd/deadman.pid"
  mismatch_processes="printf '%s unrelated-process\\n' '$mismatch_pid'"
  if "$0" --prefix "$legacy_mismatch" --dry-run "${identity_args[@]}" --process-list-cmd "$mismatch_processes" \
      revert >"$legacy_mismatch/revert.out" 2>&1; then
    chk 'a live PID with an ambiguous legacy command keeps rollback guards' passed refused
  else
    chk 'a live PID with an ambiguous legacy command keeps rollback guards' ok ok
  fi
  chk 'ambiguous live PID cleanup retains its PID guard' \
    "$([[ -e "$legacy_mismatch/var/db/proxenos-loopback-sshd/deadman.pid" ]] && echo kept || echo removed)" kept
  chk 'ambiguous live PID cleanup retains its durable guard' \
    "$([[ -e "$legacy_mismatch/usr/local/sbin/proxenos-loopback-sshd" ]] && echo kept || echo removed)" kept
  kill "$mismatch_pid"
  wait "$mismatch_pid" 2>/dev/null || true

  setup_restore_failure() { # root
    local root="$1"
    mkdir -p "$root/var/db/proxenos-loopback-sshd" "$root/Library/LaunchDaemons"
    printf 'remote_login_was=on\nport=22\narmed=fixture\n' >"$root/var/db/proxenos-loopback-sshd/state.env"
    printf 'verified fixture\n' >"$root/var/db/proxenos-loopback-sshd/.loopback-verified"
    printf '<plist>loopback fixture</plist>\n' >"$root/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  }
  restore_enable_bad="$stage/restore-enable-failure"
  setup_restore_failure "$restore_enable_bad"
  # Every seam below answers the legacy dead-man job as absent — otherwise
  # revert refuses on that guard and never reaches the restore it is meant
  # to exercise (re-review C2-3) — and logs each launchctl call.
  seam_log() { printf "printf '%%s\\n' \"\$*\" >>'%s/launchctl.log'; " "$1"; }
  enable_fails="$(seam_log "$restore_enable_bad")"'case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman"*) printf "Could not find service\n" >&2; exit 113 ;; "enable system/com.openssh.sshd") exit 9 ;; *) exit 0 ;; esac'
  if "$0" --prefix "$restore_enable_bad" --dry-run "${identity_args[@]}" --launchctl-cmd "$enable_fails" \
      revert >"$restore_enable_bad/revert.out" 2>&1; then
    chk 'Remote Login enable failure refuses rollback completion' passed refused
  else
    chk 'Remote Login enable failure refuses rollback completion' ok ok
  fi
  chk 'enable failure retains rollback state and marker guards' \
    "$([[ -e "$restore_enable_bad/var/db/proxenos-loopback-sshd/state.env" && -e "$restore_enable_bad/var/db/proxenos-loopback-sshd/.loopback-verified" ]] && echo kept || echo lost)" kept

  restore_disabled="$stage/restore-still-disabled"
  setup_restore_failure "$restore_disabled"
  stays_disabled="$(seam_log "$restore_disabled")"'case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman"*) printf "Could not find service\n" >&2; exit 113 ;; "print-disabled system") printf "\"com.openssh.sshd\" => true\n" ;; *) exit 0 ;; esac'
  if "$0" --prefix "$restore_disabled" --dry-run "${identity_args[@]}" --launchctl-cmd "$stays_disabled" \
      revert >"$restore_disabled/revert.out" 2>&1; then
    chk 'a successful enable with disabled persistent state is refused' passed refused
  else
    chk 'a successful enable with disabled persistent state is refused' ok ok
  fi
  chk 'persistent-state failure retains rollback state' \
    "$([[ -e "$restore_disabled/var/db/proxenos-loopback-sshd/state.env" ]] && echo kept || echo lost)" kept
  chk 'the listener is bootstrapped before the persistence proof can refuse' \
    "$(grep -c '^bootstrap system /System/Library/LaunchDaemons/ssh.plist$' "$restore_disabled/launchctl.log")" 1

  # macOS 13+ spells the map `=> disabled` / `=> enabled`; the refusal and
  # the success must both read that spelling (thor and fulla run 26).
  restore_ventura_disabled="$stage/restore-ventura-disabled"
  setup_restore_failure "$restore_ventura_disabled"
  ventura_disabled="$(seam_log "$restore_ventura_disabled")"'case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman"*) printf "Could not find service\n" >&2; exit 113 ;; "print-disabled system") printf "\"com.openssh.sshd\" => disabled\n" ;; *) exit 0 ;; esac'
  if "$0" --prefix "$restore_ventura_disabled" --dry-run "${identity_args[@]}" --launchctl-cmd "$ventura_disabled" \
      revert >"$restore_ventura_disabled/revert.out" 2>&1; then
    chk 'a Ventura-spelled disabled map is refused' passed refused
  else
    chk 'a Ventura-spelled disabled map is refused' ok ok
  fi
  restore_ventura_enabled="$stage/restore-ventura-enabled"
  setup_restore_failure "$restore_ventura_enabled"
  ventura_enabled="$(seam_log "$restore_ventura_enabled")"'case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman"*) printf "Could not find service\n" >&2; exit 113 ;; "print-disabled system") printf "\"com.openssh.sshd\" => enabled\n" ;; *) exit 0 ;; esac'
  if "$0" --prefix "$restore_ventura_enabled" --dry-run "${identity_args[@]}" --launchctl-cmd "$ventura_enabled" \
      revert >"$restore_ventura_enabled/revert.out" 2>&1; then
    chk 'a Ventura-spelled enabled map completes the revert' ok ok
  else
    chk 'a Ventura-spelled enabled map completes the revert' refused completed
  fi
  chk 'the completed Ventura revert clears the rollback state' \
    "$([[ -e "$restore_ventura_enabled/var/db/proxenos-loopback-sshd/state.env" ]] && echo kept || echo cleared)" cleared

  restore_unloaded="$stage/restore-unloaded"
  setup_restore_failure "$restore_unloaded"
  bootstrap_unloaded="$(seam_log "$restore_unloaded")"'case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman"*) printf "Could not find service\n" >&2; exit 113 ;; "print-disabled system") printf "\"com.openssh.sshd\" => false\n" ;; "bootstrap system") exit 5 ;; "print system/com.openssh.sshd") printf "Could not find service\n" >&2; exit 113 ;; *) exit 0 ;; esac'
  if "$0" --prefix "$restore_unloaded" --dry-run "${identity_args[@]}" --launchctl-cmd "$bootstrap_unloaded" \
      revert >"$restore_unloaded/revert.out" 2>&1; then
    chk 'bootstrap failure without a loaded system sshd is refused' passed refused
  else
    chk 'bootstrap failure without a loaded system sshd is refused' ok ok
  fi
  chk 'unloaded-job failure retains rollback state' \
    "$([[ -e "$restore_unloaded/var/db/proxenos-loopback-sshd/state.env" ]] && echo kept || echo lost)" kept

  # A callback that fails after it recorded `reverting` retries in-script, a
  # bounded number of times, then fails loudly. verify then says no rollback
  # is running (run revert), not "in control", and says otherwise while the
  # timer or the boot job is live. The fault: `launchctl enable` of the
  # system sshd fails on every attempt until its file is cleared.
  retry_root="$stage/retry-callback"
  retry_generation=retry-callback
  retry_state="$retry_root/var/db/proxenos-loopback-sshd"
  mkdir -p "$retry_state/decisions" "$retry_root/Library/LaunchDaemons"
  printf 'generation=%s\nport=22\ncreated=fixture\n' "$retry_generation" >"$retry_state/deadman-state.env"
  printf 'generation=%s\nready=fixture\n' "$retry_generation" >"$retry_state/.deadman-ready"
  printf 'generation=%s\nremote_login_was=on\nport=22\narmed=fixture\n' "$retry_generation" >"$retry_state/state.env"
  printf '<plist>loopback fixture</plist>\n' >"$retry_root/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  printf '<plist>boot dead-man fixture</plist>\n' \
    >"$retry_root/Library/LaunchDaemons/$(deadman_label "$retry_generation").plist"
  printf 'generation=%s\noutcome=arming\npid=999999999\nnonce=fixture\nat=fixture\nport=22\n' "$retry_generation" \
    >"$retry_state/decisions/.arming-$retry_generation"
  printf 'generation=%s\noutcome=armed\nat=fixture\nport=22\n' "$retry_generation" \
    >"$retry_state/decisions/.armed-$retry_generation"
  retry_fault="$retry_root/enable.fails"
  : >"$retry_fault"
  retry_seam() { # the dead-man job's `print` answer
    printf '%s' "$(seam_log "$retry_root")"'case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman"*) '"$1"' ;; "enable system/com.openssh.sshd") [ ! -e "'"$retry_fault"'" ] || exit 9 ;; "print-disabled system") printf "\"com.openssh.sshd\" => enabled\n" ;; *) exit 0 ;; esac'
  }
  job_absent='printf "Could not find service\n" >&2; exit 113'
  retry_verify() { # out-file seam
    SSH_CONNECTION='127.0.0.1 40000 127.0.0.1 22' "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" \
      --listen-cmd "$lo" --launchctl-cmd "$2" verify >"$retry_root/$1" 2>&1
  }
  if "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" --launchctl-cmd "$(retry_seam "$job_absent")" \
      --generation "$retry_generation" --callback-source timer revert >"$retry_root/revert.out" 2>&1; then
    chk 'a callback that fails every attempt exits nonzero' passed failed
  else
    chk 'a callback that fails every attempt exits nonzero' failed failed
  fi
  chk 'the failing callback retries in-script' \
    "$(grep -c '^dead-man rollback attempt [0-9]* failed' "$retry_root/revert.out" || true)" 2
  chk 'each retry re-runs the restore' \
    "$(grep -c '^enable system/com.openssh.sshd$' "$retry_root/launchctl.log" || true)" 3
  chk 'the failing callback stops at the bound and says run revert' \
    "$(grep -c 'failed after 3 attempts; run revert' "$retry_root/revert.out" || true)" 1
  chk 'the failing callback recorded reverting' \
    "$(read_field "$retry_state/decisions/$retry_generation" outcome)" reverting
  if retry_verify verify-idle.out "$(retry_seam "$job_absent")"; then
    chk 'verify after a failed rollback refuses' passed refused
  else
    chk 'verify after a failed rollback refuses' refused refused
  fi
  chk 'verify after a failed rollback says run revert' \
    "$(grep -c 'no rollback is running: run revert' "$retry_root/verify-idle.out" || true)" 1
  retry_verify verify-boot.out "$(retry_seam 'printf "state = running\n"')" || true
  chk 'verify while the boot callback runs says it is running' \
    "$(grep -c 'its rollback is running' "$retry_root/verify-boot.out" || true)" 1
  retry_verify verify-exited.out "$(retry_seam 'printf "state = not running\n"')" || true
  chk 'verify after the boot callback exited says run revert' \
    "$(grep -c 'no rollback is running: run revert' "$retry_root/verify-exited.out" || true)" 1
  retry_verify verify-garbled.out "$(retry_seam 'printf "unexpected\n"')" || true
  chk 'verify that cannot read the boot job says so' \
    "$(grep -c 'whether its rollback still runs is unknown' "$retry_root/verify-garbled.out" || true)" 1
  # `print` fails some other way than "Could not find service": unknown,
  # naming the job, never "run revert".
  retry_verify verify-print-error.out "$(retry_seam 'printf "Bad request.\n" >&2; exit 5')" || true
  chk 'verify whose launchctl print fails otherwise says unknown and names the job' \
    "$(grep -cF "whether its rollback still runs is unknown (launchctl print system/$(deadman_label "$retry_generation");" \
      "$retry_root/verify-print-error.out" || true)" 1
  # A malformed timer record (pid not a number) is unknown, naming the file,
  # even with the boot job absent.
  printf 'pid=not-a-pid\ngeneration=%s\ntimer_token=fixture\ntimer_boot=fixture-boot\ntimer_start=start-1\n' \
    "$retry_generation" >"$retry_state/deadman-$retry_generation.pid"
  retry_verify verify-bad-pid.out "$(retry_seam "$job_absent")" || true
  chk 'verify with a malformed timer pid file says unknown and names it' \
    "$(grep -cF "the timer in $retry_state/deadman-$retry_generation.pid): if it is not running, run revert" \
      "$retry_root/verify-bad-pid.out" || true)" 1
  printf 'pid=%s\ngeneration=%s\ntimer_token=fixture\ntimer_boot=fixture-boot\ntimer_start=start-%s\n' \
    "$$" "$retry_generation" "$$" >"$retry_state/deadman-$retry_generation.pid"
  retry_verify verify-timer.out "$(retry_seam "$job_absent")" || true
  chk 'verify while the timer is live says it is running' \
    "$(grep -c 'its rollback is running' "$retry_root/verify-timer.out" || true)" 1
  sleep 0 &
  retry_dead_pid=$!
  wait "$retry_dead_pid" 2>/dev/null || true
  printf 'pid=%s\ngeneration=%s\ntimer_token=fixture\ntimer_boot=fixture-boot\ntimer_start=start-%s\n' \
    "$retry_dead_pid" "$retry_generation" "$retry_dead_pid" >"$retry_state/deadman-$retry_generation.pid"
  retry_verify verify-dead-timer.out "$(retry_seam "$job_absent")" || true
  chk 'verify after the timer exited says run revert' \
    "$(grep -c 'no rollback is running: run revert' "$retry_root/verify-dead-timer.out" || true)" 1
  rm -f "$retry_state/deadman-$retry_generation.pid" "$retry_fault"
  if "$0" --prefix "$retry_root" --dry-run "${identity_args[@]}" --launchctl-cmd "$(retry_seam "$job_absent")" \
      --generation "$retry_generation" --callback-source timer revert >"$retry_root/revert-again.out" 2>&1; then
    chk 'the callback completes once the fault clears' ok ok
  else
    chk 'the callback completes once the fault clears' failed ok
  fi
  chk 'the completed callback removes the rollback state' \
    "$([[ -e "$retry_state/state.env" ]] && echo present || echo removed)" removed

  legacy_job_busy="$stage/legacy-launchd-active"
  mkdir -p "$legacy_job_busy/var/db/proxenos-loopback-sshd" "$legacy_job_busy/Library/LaunchDaemons" "$legacy_job_busy/usr/local/sbin"
  printf 'remote_login_was=off\nport=22\narmed=fixture\n' >"$legacy_job_busy/var/db/proxenos-loopback-sshd/state.env"
  printf 'verified fixture\n' >"$legacy_job_busy/var/db/proxenos-loopback-sshd/.loopback-verified"
  printf '<plist>loopback fixture</plist>\n' >"$legacy_job_busy/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  printf '<plist>deadman fixture</plist>\n' >"$legacy_job_busy/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist"
  : >"$legacy_job_busy/usr/local/sbin/proxenos-loopback-sshd"
  legacy_job_active='case "$1 $2" in "print system/systems.proxenos.sshd-loopback") printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman") printf "loaded\n"; exit 0 ;; *) exit 1 ;; esac'
  if "$0" --prefix "$legacy_job_busy" --dry-run "${identity_args[@]}" --launchctl-cmd "$legacy_job_active" \
      revert >"$legacy_job_busy/revert.out" 2>&1; then
    chk 'legacy revert refuses a launchd callback job that remains loaded' passed refused
  else
    chk 'legacy revert refuses a launchd callback job that remains loaded' ok ok
  fi
  chk 'failed launchd cancellation retains state and marker guards' \
    "$([[ -e "$legacy_job_busy/var/db/proxenos-loopback-sshd/state.env" && -e "$legacy_job_busy/var/db/proxenos-loopback-sshd/.loopback-verified" ]] && echo kept || echo lost)" kept
  chk 'failed launchd cancellation retains callback artifacts' \
    "$([[ -e "$legacy_job_busy/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist" && -e "$legacy_job_busy/usr/local/sbin/proxenos-loopback-sshd" ]] && echo kept || echo lost)" kept

  # (D2) `launchctl bootout` returns BEFORE launchd has removed the job. The
  # first real-box revert on this script (thor, 2026-09-15) read the loopback
  # job as loaded on the very next `print` and refused with the listener
  # already gone. The seam answers loaded three times, then not-found: revert
  # must wait, record the wait, and clear the guards.
  legacy_settle="$stage/legacy-launchd-settles"
  mkdir -p "$legacy_settle/var/db/proxenos-loopback-sshd" "$legacy_settle/Library/LaunchDaemons" "$legacy_settle/usr/local/sbin"
  printf 'remote_login_was=off\nport=22\narmed=fixture\n' >"$legacy_settle/var/db/proxenos-loopback-sshd/state.env"
  printf 'verified fixture\n' >"$legacy_settle/var/db/proxenos-loopback-sshd/.loopback-verified"
  printf '<plist>loopback fixture</plist>\n' >"$legacy_settle/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist"
  legacy_job_settles='case "$1 $2" in "print system/systems.proxenos.sshd-loopback") n=$(( $(cat "'"$legacy_settle"'/polls" 2>/dev/null || echo 0) + 1 )); echo "$n" >"'"$legacy_settle"'/polls"; if [ "$n" -le 3 ]; then echo loaded; exit 0; fi; printf "Could not find service\n" >&2; exit 113 ;; "print system/systems.proxenos.sshd-loopback-deadman") printf "Could not find service\n" >&2; exit 113 ;; *) exit 0 ;; esac'
  if "$0" --prefix "$legacy_settle" --dry-run "${identity_args[@]}" --launchctl-cmd "$legacy_job_settles" \
      revert >"$legacy_settle/revert.out" 2>&1; then
    chk 'legacy revert waits for launchd to finish the bootout' ok ok
  else
    chk 'legacy revert waits for launchd to finish the bootout' passed refused
  fi
  chk 'the settling bootout was polled until not-found, not read once' "$(cat "$legacy_settle/polls" 2>/dev/null)" 4
  chk 'the settled revert records how many polls launchd took' \
    "$(grep -c 'launchd job systems.proxenos.sshd-loopback unloaded after 3 polls' "$legacy_settle/revert.out")" 1
  chk 'the settled revert clears state and marker guards' \
    "$([[ -e "$legacy_settle/var/db/proxenos-loopback-sshd/state.env" || -e "$legacy_settle/var/db/proxenos-loopback-sshd/.loopback-verified" ]] && echo kept || echo cleared)" cleared
  chk 'the settled revert completes' "$(grep -c 'REVERTED (Remote Login back to off)' "$legacy_settle/revert.out")" 1

  # An unreadable Remote Login state is refused before anything is touched.
  "${base[@]}" deadman >"$stage/deadman-unknown.out" 2>&1
  unknown_generation="$(read_generation "$stage/var/db/proxenos-loopback-sshd/deadman-state.env")"
  if "${base[@]}" --remote-login-cmd 'echo "Remote Login: Unknown"' arm >/dev/null 2>&1; then
    chk 'arm refuses an unreadable Remote Login state' passed refused
  else
    chk 'arm refuses an unreadable Remote Login state' ok ok
  fi
  chk 'the refused arm wrote no loopback plist' \
    "$([[ -e "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" no
  chk 'the refused arm leaves no nonterminal decision' \
    "$([[ -e "$stage/var/db/proxenos-loopback-sshd/decisions/$unknown_generation" ]] && echo yes || echo no)" no
  "${base[@]}" revert >/dev/null 2>&1

  # A BARE --dry-run is a true preview: it must write NOTHING. Run without
  # --prefix, unprivileged, so a broken guard cannot plant a live RunAtLoad
  # plist — it can only fail loudly on /Library/LaunchDaemons (EACCES).
  real_plist=/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist
  if [[ -e "$real_plist" ]]; then
    skipped=$((skipped + 1))
    printf 'SKIP  bare --dry-run writes nothing (this box already has %s)\n' "$real_plist"
  else
    if "$0" --dry-run deadman >"$stage/preview.out" 2>&1; then
      chk 'a bare --dry-run succeeds without writing' \
        "$([[ -e "$real_plist" ]] && echo wrote || echo clean)" clean
      chk 'a bare --dry-run says what it WOULD write' \
        "$([[ "$(grep -c '^WOULD WRITE:' "$stage/preview.out")" -gt 0 ]] && echo yes || echo no)" yes
      chk 'a bare --dry-run runs no privileged command' \
        "$(grep -c '^WROTE ' "$stage/preview.out" || true)" 0
    else
      chk 'a bare --dry-run succeeds without writing' "aborted: $(tail -1 "$stage/preview.out")" clean
    fi
  fi

  # (6) input validation.
  for bad in '22;true' 70000 0 abc; do
    if "${base[@]}" --port "$bad" status >/dev/null 2>&1; then
      chk "--port '$bad' is refused" passed refused
    else
      chk "--port '$bad' is refused" ok ok
    fi
  done
  if "${base[@]}" arm revert >/dev/null 2>&1; then
    chk 'two verbs are refused' passed refused
  else
    chk 'two verbs are refused' ok ok
  fi
  if "${base[@]}" --generation fixture cancel >/dev/null 2>&1; then
    chk 'callback generation is refused on a public verb' passed refused
  else
    chk 'callback generation is refused on a public verb' ok ok
  fi
  if "${base[@]}" --callback-source boot revert >/dev/null 2>&1; then
    chk 'callback source without a generation is refused' passed refused
  else
    chk 'callback source without a generation is refused' ok ok
  fi

  printf '\nloopback-sshd-macos self-test: %d checks (%d skipped), %s\n' "$checks" "$skipped" "$([[ $fail == 0 ]] && echo OK || echo FAILED)"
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
