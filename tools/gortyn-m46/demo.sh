#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 P4-58 — the joint demo (the gortyn capstone, shared with phases
# 2 and 3). From R (mac-dev), a live `ssh <T>.mesh` session to T (frigg)
# whose userauth signature is brokered across the mesh to K (odin-dev)'s
# upstream agent through `proxenos/agent/1`, judged by K against
# `requester = R`; the network flip (Wi-Fi → tether, mechanism A) is on R and
# BOTH connections (the bridge to T and the tenant connection to K) survive.
#
#   demo.sh preflight ...     every check PASS|FAIL; `record` refuses any FAIL
#   demo.sh record    ...     asciinema rec of the session + the rendered
#                             typescript + the rtt-probe series (mechanism A)
#   demo.sh extract   ...     harvest R/K/T over the bookmarks and judge
#                             (delegates to demo-extract.mjs) — BEFORE any restart
#   demo.sh --self-test       hermetic: arg parse + the option-reason banner
#
# Shared flags (preflight/record/extract):
#   --r-uuid U --k-uuid U --t-uuid U --k-hex H --t-hex H
#   --demo-key PUB --demo-key-fp SHA256:… --demo-grant-id ID
#   --test-client PATH --state-dir DIR --out-dir DIR
#   [--ssh-config FILE] [--uses-spent N] [--uses-cap 46] [--interval 100]
#   [--duration 180] [--flip-at 60] [--restore-at 120] [--wifi-if en0]
#
# The door path is read from `ssh -G <T>.mesh` (never assumed); the literal
# `<uuid>.mesh` name is used (the alias limit, P4-52). No key material ever
# enters the recording — only the three PUBLIC fingerprints and exit codes.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
rtt_probe="$repo_root/tools/gortyn-m23/rtt-probe.mjs"
demo_extract="$here/demo-extract.mjs"
default_out="$repo_root/docs/prds/gortyn/results/transcripts"

die() { printf 'demo: %s\n' "$*" >&2; exit 2; }
now_iso() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# --- shared option parsing ---------------------------------------------------
R_UUID="" K_UUID="" T_UUID="" K_HEX="" T_HEX="" DEMO_KEY="" DEMO_KEY_FP="" DEMO_GRANT_ID=""
TEST_CLIENT="" STATE_DIR="" OUT="$default_out" SSH_CONFIG="" USES_SPENT="" USES_CAP=46
INTERVAL=100 DURATION=180 FLIP_AT=60 RESTORE_AT=120 WIFI_IF=en0
parse_common() {
  while (($#)); do
    case "$1" in
      --r-uuid) R_UUID="${2:?}"; shift 2 ;;
      --k-uuid) K_UUID="${2:?}"; shift 2 ;;
      --t-uuid) T_UUID="${2:?}"; shift 2 ;;
      --k-hex) K_HEX="${2:?}"; shift 2 ;;
      --t-hex) T_HEX="${2:?}"; shift 2 ;;
      --demo-key) DEMO_KEY="${2:?}"; shift 2 ;;
      --demo-key-fp) DEMO_KEY_FP="${2:?}"; shift 2 ;;
      --demo-grant-id) DEMO_GRANT_ID="${2:?}"; shift 2 ;;
      --test-client) TEST_CLIENT="${2:?}"; shift 2 ;;
      --state-dir) STATE_DIR="${2:?}"; shift 2 ;;
      --out-dir) OUT="${2:?}"; shift 2 ;;
      --ssh-config) SSH_CONFIG="${2:?}"; shift 2 ;;
      --uses-spent) USES_SPENT="${2:?}"; shift 2 ;;
      --uses-cap) USES_CAP="${2:?}"; shift 2 ;;
      --interval) INTERVAL="${2:?}"; shift 2 ;;
      --duration) DURATION="${2:?}"; shift 2 ;;
      --flip-at) FLIP_AT="${2:?}"; shift 2 ;;
      --restore-at) RESTORE_AT="${2:?}"; shift 2 ;;
      --wifi-if) WIFI_IF="${2:?}"; shift 2 ;;
      *) die "unknown argument $1" ;;
    esac
  done
}

require_common() {
  : "${R_UUID:?--r-uuid}" "${K_UUID:?--k-uuid}" "${T_UUID:?--t-uuid}" "${T_HEX:?--t-hex}" \
    "${DEMO_KEY_FP:?--demo-key-fp}" "${DEMO_GRANT_ID:?--demo-grant-id}"
}

# The ssh option set, with each option's REASON — printed in the banner and
# used on every demo ssh. IdentityAgent is the door from `ssh -G`.
ssh_opts() { # $1 = door path
  printf -- '-o IdentityAgent=%s -o IdentitiesOnly=yes -i %s -o ControlMaster=no -o ControlPath=none -o BatchMode=yes' \
    "$1" "$DEMO_KEY"
}

banner() {
  local door="$1"
  cat <<EOF
== gortyn/4.6 joint demo — $(now_iso) ==
R (roams)      = $R_UUID    the host door forwards to K
K (holds keys) = $K_UUID    serves proxenos/agent/1, signs with the demo key
T (.mesh)      = $T_UUID    the bridge target, reached as core@$T_UUID.mesh
demo key       = $DEMO_KEY_FP  (public fingerprint; no private half ever recorded)
door           = $door  (read from ssh -G $T_UUID.mesh)
ssh options and why:
  IdentityAgent=<door>   route signing to the host door → K, not R's own agent
  IdentitiesOnly=yes     offer ONLY the demo key (no agent walk)
  -i <demo.pub>          the public half; the private stays on K
  ControlMaster=no       one stream per sign (the join needs it)
  ControlPath=none       no shared master to add stray rows
  BatchMode=yes          never prompt (non-interactive)
  target = the LITERAL $T_UUID.mesh   (the alias limit, P4-52)
EOF
}

# --- door discovery ----------------------------------------------------------
discover_door() {
  local g
  g="$(ssh ${SSH_CONFIG:+-F "$SSH_CONFIG"} -G "$T_UUID.mesh" 2>/dev/null | awk 'tolower($1)=="identityagent"{print $2; exit}')"
  [[ -n "$g" ]] || die "ssh -G $T_UUID.mesh named no IdentityAgent — run 'proxenos-ssh enable --force --identity-agent' after R's last restart (future/0129)"
  printf '%s\n' "$g"
}

# --- preflight ---------------------------------------------------------------
cmd_preflight() {
  parse_common "$@"; require_common
  local fails=0
  check() { # $1 = label, $2 = 0/1 result
    if [[ "$2" == 0 ]]; then printf 'PASS  %s\n' "$1"; else printf 'FAIL  %s\n' "$1"; fails=$((fails + 1)); fi
  }
  local door; door="$(discover_door || true)"
  [[ -n "$door" ]] && check "ssh -G names the IdentityAgent door" 0 || check "ssh -G names the IdentityAgent door" 1

  # wg show empty (the tunnel-down rule).
  if command -v wg >/dev/null 2>&1; then
    [[ -z "$(wg show 2>/dev/null)" ]] && check "wg show is empty (tunnel down)" 0 || check "wg show is empty (tunnel down)" 1
  else
    check "wg absent (no WireGuard tunnel possible)" 0
  fi
  # No held ControlMaster to T.
  if ssh ${SSH_CONFIG:+-F "$SSH_CONFIG"} -O check -o ControlPath=none "core@$T_UUID.mesh" >/dev/null 2>&1; then
    check "no ssh ControlMaster to T" 1
  else
    check "no ssh ControlMaster to T" 0
  fi
  # The door lists three keys (demo + control + counted); the demo key present.
  if [[ -n "$door" ]] && SSH_AUTH_SOCK="$door" ssh-add -l 2>/dev/null | grep -q "$DEMO_KEY_FP"; then
    check "the door lists the demo key" 0
  else
    check "the door lists the demo key" 1
  fi
  # rtt-probe self-test.
  if node "$rtt_probe" --self-test >/dev/null 2>&1; then check "rtt-probe --self-test" 0; else check "rtt-probe --self-test" 1; fi
  # uses spent within cap.
  if [[ -n "$USES_SPENT" ]]; then
    [[ "$USES_SPENT" =~ ^[0-9]+$ && "$USES_SPENT" -le "$USES_CAP" ]] && check "demo uses spent ($USES_SPENT) ≤ cap ($USES_CAP)" 0 || check "demo uses spent ($USES_SPENT) ≤ cap ($USES_CAP)" 1
  fi
  # A warm-up ssh true (the door → K → sign).
  if [[ -n "$door" ]] && ssh $(ssh_opts "$door") "core@$T_UUID.mesh" true >/dev/null 2>&1; then
    check "warm-up ssh core@T.mesh true" 0
  else
    check "warm-up ssh core@T.mesh true" 1
  fi

  printf -- '-- %d check(s) failed --\n' "$fails" >&2
  return $((fails > 0 ? 1 : 0))
}

# --- the recorded session ----------------------------------------------------
cmd_session() {
  parse_common "$@"; require_common
  local door; door="$(discover_door)"
  banner "$door"
  printf '\n-- the door serves these keys --\n'
  SSH_AUTH_SOCK="$door" ssh-add -l || true
  local opts; opts="$(ssh_opts "$door")"

  printf '\n-- sign 1 (before the flip) --\n'
  ssh $opts "core@$T_UUID.mesh" true && echo "sign1 OK"

  printf '\n-- the rtt-probe drives the live session across the flip (mechanism A) --\n'
  node "$rtt_probe" \
    --cmd "ssh $opts core@$T_UUID.mesh cat" \
    --interval "$INTERVAL" --duration "$DURATION" \
    --out "$OUT/M4.6-demo-samples.jsonl" --phases "$OUT/M4.6-demo-phases.jsonl" \
    --flip-cmd "networksetup -setairportpower $WIFI_IF off && until ! ifconfig $WIFI_IF | grep -q 'status: active'; do sleep 0.1; done" --flip-at "$FLIP_AT" \
    --restore-cmd "networksetup -setairportpower $WIFI_IF on && until ifconfig $WIFI_IF | grep -q 'status: active'; do sleep 0.1; done" --restore-at "$RESTORE_AT" \
    --relay managed > "$OUT/M4.6-demo-probe.json" &
  local probe_pid=$!

  sleep "$((FLIP_AT + 30))"
  printf '\n-- sign 2 (on the tether) --\n'
  ssh $opts "core@$T_UUID.mesh" true && echo "sign2 OK"

  wait "$probe_pid" || true
  printf '\n-- sign 3 (after the restore) --\n'
  ssh $opts "core@$T_UUID.mesh" true && echo "sign3 OK"

  printf '\n-- the tenant connection is still up --\n'
  ssh ${SSH_CONFIG:+-F "$SSH_CONFIG"} -O check -o ControlPath=none "core@$T_UUID.mesh" 2>&1 || true
  printf '\n== demo session complete — %s ==\n' "$(now_iso)"
}

# --- record ------------------------------------------------------------------
cmd_record() {
  parse_common "$@"; require_common
  mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd -P)"
  cmd_preflight "$@" || die "preflight FAILED — refusing to record (see the checks above)"
  command -v asciinema >/dev/null 2>&1 || die "asciinema is not installed (brew install asciinema)"
  local cast="$OUT/M4.6-demo.cast" ts="$OUT/M4.6-demo-typescript.txt"
  # Re-invoke this script's `_session` inside the recording.
  asciinema rec -c "$0 _session $*" "$cast"
  # OQ1: render the typescript from the cast. Newer asciinema (3.x, Rust) may
  # lack `cat`; fall back to a plain replay capture.
  if asciinema cat "$cast" > "$ts" 2>/dev/null; then
    printf 'demo: typescript rendered via asciinema cat → %s\n' "$ts" >&2
  else
    printf 'demo: this asciinema lacks `cat`; capture the typescript with `script` inside the next take (OQ1)\n' >&2
    : > "$ts"
  fi
  printf 'demo: recorded %s (+ samples/phases/probe alongside)\n' "$cast" >&2
}

# --- extract -----------------------------------------------------------------
cmd_extract() {
  parse_common "$@"; require_common
  : "${K_HEX:?--k-hex}" "${TEST_CLIENT:?--test-client}" "${STATE_DIR:?--state-dir}"
  # The operator harvests the three seats into M4.6-demo-audit-*.jsonl and the
  # marks into M4.6-demo-marks.jsonl before this runs (the demo's bookmarks).
  node "$demo_extract" --demo-dir "$OUT" \
    --r-uuid "$R_UUID" --k-uuid "$K_UUID" --t-uuid "$T_UUID" \
    --k-hex "$K_HEX" --t-hex "$T_HEX" --demo-grant-id "$DEMO_GRANT_ID"
}

self_test() {
  # bash syntax + the banner renders with every option reason, no fleet needed.
  bash -n "$0" || die "self-test: syntax error"
  R_UUID=47a22b92-ecae-4dfc-8e0b-028ea98c47c9
  K_UUID=c41d6486-5f89-4b3e-9e51-357baef8e1da
  T_UUID=6060a0f4-f377-446e-bf5f-0258acbb48f4
  DEMO_KEY=/tmp/demo.pub DEMO_KEY_FP=SHA256:yJtSN3eJeF6t3F1r6lKWXba6y1JcK4G098mugvmwBdU
  local out; out="$(banner /run/user/501/door.sock)"
  for needle in "IdentityAgent" "IdentitiesOnly=yes" "ControlMaster=no" "BatchMode=yes" "alias limit" "$T_UUID.mesh"; do
    grep -q "$needle" <<<"$out" || die "self-test: the banner is missing '$needle'"
  done
  # ssh_opts carries the door + the demo key.
  grep -q "IdentityAgent=/run/user/501/door.sock" <<<"$(ssh_opts /run/user/501/door.sock)" || die "self-test: ssh_opts lost the door"
  grep -q -- "-i /tmp/demo.pub" <<<"$(ssh_opts /run/user/501/door.sock)" || die "self-test: ssh_opts lost the key"
  echo "demo self-test: OK (syntax; the banner renders every option reason and the literal <uuid>.mesh)"
}

sub="${1:-}"
[[ -n "$sub" ]] && shift || true
case "$sub" in
  preflight) cmd_preflight "$@" ;;
  record) cmd_record "$@" ;;
  extract) cmd_extract "$@" ;;
  _session) cmd_session "$@" ;;
  --self-test) self_test ;;
  *) die "usage: demo.sh preflight|record|extract ... | --self-test" ;;
esac
