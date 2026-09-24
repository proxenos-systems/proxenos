#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 P4-56 — the held-upstream ssh-agent on K (the key-holding seat).
#
# G6's sharp end is the IN-FLIGHT ordering: a signature is past the verdict
# and the key record, held at the upstream, when the revocation installs and
# the sweep closes the connection — and no signature is released, before OR
# after the upstream is let go. To make "held" a real state the leg controls,
# the upstream is a DEDICATED ssh-agent whose leg key is `-c` (confirm), and
# whose SSH_ASKPASS (hold-askpass.sh) blocks on a fifo. The driver arms the
# hold, dials, watches the attributed close, then releases the fifo — and the
# agent signs into a cancelled task.
#
# Lifecycle (plan §G6): ONE agent from K's serve restart on, K's
# `ssh_agent_socket` pointing at it for the whole collection — so window 1's
# legs (G5, the budget, the Checkpoint, the demo) sign through it with every
# key PLAIN, and only before G6 is the leg key converted to `-c`:
#
#   hold-agent.sh start   --sock PATH --hold-dir DIR [--plain-key FILE ...]
#                         [--confirm-key FILE ...]
#       Start a dedicated `ssh-agent -D` on --sock with hold-askpass.sh forced
#       as SSH_ASKPASS, add each plain key and each confirm key (`-c`), write
#       the pid. At least one key. Refuses a live socket. Leaves the hold
#       DISARMED (no fifo): `arm` is the only step that arms it.
#   hold-agent.sh confirm --sock PATH --key FILE   # re-add FILE with -c (before G6)
#   hold-agent.sh arm     --hold-dir DIR           # fresh fifo, stamps cleared
#   hold-agent.sh release --hold-dir DIR           # let the held signature proceed
#   hold-agent.sh stop    --sock PATH --hold-dir DIR
#   hold-agent.sh validate --sock PATH --hold-dir DIR --key-pub FILE --out FILE
#                         [--enter-timeout-s 15] [--gap-s 2]
#       S7c's hold validation ON K, with the REAL leg key, before the leg:
#       arm, sign a throwaway message with the leg key through --sock (the
#       socket K's `ssh_agent_socket` names — the agent itself, or the
#       hold-proxy.mjs relay in front of it), prove the sign PARKS (a live
#       holder pid, a prompt naming the key, still pending after --gap-s),
#       release, prove a valid signature comes back. Writes --out (refuses to
#       overwrite) BEFORE asserting, naming the mechanism that held it
#       (`askpass` or `proxy`, read from the holder's command line).
#   hold-agent.sh --self-test                      # H2: block + release on a throwaway agent
#
# The agent is single-threaded, so while one confirm signature is held it
# answers nothing else — the leg is serial by construction, which is exactly
# what the in-flight assertion needs. `start` backgrounds the agent and
# returns, so run it inside tmux or under `systemd-run --user --scope` (a
# scope keeps the unit alive while the agent runs). NOT a plain transient
# service: systemd stops that unit when `start` exits and SIGTERMs the agent
# with it, and ssh-agent's cleanup unlinks the socket K's config points at.
set -euo pipefail
# Counters use `i=$((i + 1))`, never `((i++))`: a post-increment from 0
# returns 1, which `set -e` treats as fatal on bash >= 4.1 (K, Fedora) though
# macOS's bash 3.2 lets it pass — the bug a macOS self-test cannot see.

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
askpass="$here/hold-askpass.sh"

die() { printf 'hold-agent: %s\n' "$*" >&2; exit 2; }

now_iso() {
  local t
  t="$(date -u +%Y-%m-%dT%H:%M:%S.%NZ 2>/dev/null || true)"
  case "$t" in
    *N* | '') date -u +%Y-%m-%dT%H:%M:%SZ ;;
    *) printf '%s\n' "$t" ;;
  esac
}

# The hold dir with every stamp cleared and NO fifo: DISARMED. The fifo's
# existence IS the armed state to hold-proxy.mjs, so only `arm` (and
# `validate`, which arms itself) creates it.
clear_holddir() {
  local dir="$1"
  mkdir -p "$dir"
  rm -f "$dir/release.fifo" "$dir/entered.stamp" "$dir/entered.stamp.tmp" "$dir/released.stamp" \
    "$dir/release.requested.stamp" "$dir/prompt.txt" "$dir/askpass.pid"
}

arm_holddir() {
  clear_holddir "$1"
  mkfifo "$1/release.fifo"
}

add_key() { # $1 sock, $2 key file, $3 "-c" or ""
  local sock="$1" key="$2" flag="$3"
  [[ -f "$key" ]] || die "no private key file at $key"
  if [[ -n "$flag" ]]; then
    SSH_AUTH_SOCK="$sock" ssh-add -c "$key" >/dev/null 2>&1 || die "ssh-add -c $key failed"
  else
    SSH_AUTH_SOCK="$sock" ssh-add "$key" >/dev/null 2>&1 || die "ssh-add $key failed"
  fi
}

cmd_start() {
  local sock="" holddir="" plain=() confirm=()
  while (($#)); do
    case "$1" in
      --sock) sock="${2:?}"; shift 2 ;;
      --hold-dir) holddir="${2:?}"; shift 2 ;;
      --confirm-key) confirm+=("${2:?}"); shift 2 ;;
      --plain-key) plain+=("${2:?}"); shift 2 ;;
      *) die "start: unknown argument $1" ;;
    esac
  done
  [[ -n "$sock" && -n "$holddir" ]] || die "start needs --sock and --hold-dir"
  ((${#plain[@]} + ${#confirm[@]} > 0)) || die "start needs at least one --plain-key or --confirm-key"
  [[ -S "$sock" ]] && die "a socket already exists at $sock — stop the old agent first"
  [[ -x "$askpass" ]] || die "hold-askpass.sh is not executable at $askpass"
  # DISARMED (gortyn/4.6 review F-46): an armed hold here made the fallback
  # proxy park window 1's first leg-key sign (the demo warm-up) indefinitely.
  clear_holddir "$holddir"

  # The dedicated agent: -D (foreground/no-fork) so we own its lifetime, on
  # its own socket, with the blocking askpass FORCED even with no DISPLAY.
  HOLD_DIR="$holddir" SSH_ASKPASS="$askpass" SSH_ASKPASS_REQUIRE=force DISPLAY='' \
    ssh-agent -D -a "$sock" >/dev/null 2>&1 &
  local pid=$!
  echo "$pid" >"$holddir/agent.pid"
  local i=0
  while [[ ! -S "$sock" ]]; do
    i=$((i + 1)); ((i > 100)) && die "the agent did not create $sock"
    sleep 0.05
  done

  local k
  for k in ${plain[@]+"${plain[@]}"}; do add_key "$sock" "$k" ""; done
  for k in ${confirm[@]+"${confirm[@]}"}; do add_key "$sock" "$k" "-c"; done
  printf 'hold-agent: started pid %s on %s (%d plain, %d confirm)\n' "$pid" "$sock" "${#plain[@]}" "${#confirm[@]}" >&2
}

cmd_confirm() {
  local sock="" key=""
  while (($#)); do
    case "$1" in
      --sock) sock="${2:?}"; shift 2 ;;
      --key) key="${2:?}"; shift 2 ;;
      *) die "confirm: unknown argument $1" ;;
    esac
  done
  [[ -n "$sock" && -n "$key" ]] || die "confirm needs --sock and --key"
  [[ -S "$sock" ]] || die "no agent socket at $sock"
  [[ -f "$key.pub" ]] || die "no public half at $key.pub"
  # Remove the plain entry (absent is fine — a key added -c at start), then
  # re-add with -c. The agent keeps ONE entry per key, so the -c add is the
  # only one left.
  SSH_AUTH_SOCK="$sock" ssh-add -d "$key.pub" >/dev/null 2>&1 || true
  add_key "$sock" "$key" "-c"
  local fp; fp="$(ssh-keygen -lf "$key.pub" | awk '{print $2}')"
  SSH_AUTH_SOCK="$sock" ssh-add -l | grep -qF "$fp" || die "the agent does not list $fp after the -c add"
  printf 'hold-agent: %s is now confirm-only on %s\n' "$fp" "$sock" >&2
}

# A parked sign's holder (the askpass, or the proxy) is still alive: arming
# over it would unlink the fifo it blocks on and orphan it, freezing the
# single-threaded agent.
refuse_live_holder() {
  local holddir="$1"
  if [[ -f "$holddir/askpass.pid" ]] && kill -0 "$(cat "$holddir/askpass.pid")" 2>/dev/null && [[ ! -f "$holddir/released.stamp" ]]; then
    die "a hold is still parked (holder pid $(cat "$holddir/askpass.pid")) — release it first"
  fi
}

cmd_arm() {
  local holddir=""
  while (($#)); do case "$1" in --hold-dir) holddir="${2:?}"; shift 2 ;; *) die "arm: unknown argument $1" ;; esac; done
  [[ -n "$holddir" ]] || die "arm needs --hold-dir"
  refuse_live_holder "$holddir"
  arm_holddir "$holddir"
  printf 'hold-agent: armed %s (fifo fresh, stamps cleared)\n' "$holddir" >&2
}

cmd_release() {
  local holddir=""
  while (($#)); do case "$1" in --hold-dir) holddir="${2:?}"; shift 2 ;; *) die "release: unknown argument $1" ;; esac; done
  [[ -n "$holddir" ]] || die "release needs --hold-dir"
  [[ -p "$holddir/release.fifo" ]] || die "no fifo at $holddir/release.fifo (armed?)"
  now_iso >"$holddir/release.requested.stamp"
  # A single writer unblocks the askpass's `cat`.
  printf 'go\n' >"$holddir/release.fifo"
  printf 'hold-agent: released %s\n' "$holddir" >&2
}

cmd_stop() {
  local sock="" holddir=""
  while (($#)); do
    case "$1" in
      --sock) sock="${2:?}"; shift 2 ;;
      --hold-dir) holddir="${2:?}"; shift 2 ;;
      *) die "stop: unknown argument $1" ;;
    esac
  done
  [[ -n "$holddir" ]] || die "stop needs --hold-dir"
  if [[ -f "$holddir/agent.pid" ]]; then
    local pid; pid="$(cat "$holddir/agent.pid")"
    kill "$pid" 2>/dev/null || true
  fi
  [[ -n "$sock" ]] && rm -f "$sock"
  rm -f "$holddir/release.fifo"
  printf 'hold-agent: stopped\n' >&2
}

cmd_validate() {
  local sock="" holddir="" keypub="" out="" enter_s=15 gap_s=2
  while (($#)); do
    case "$1" in
      --sock) sock="${2:?}"; shift 2 ;;
      --hold-dir) holddir="${2:?}"; shift 2 ;;
      --key-pub) keypub="${2:?}"; shift 2 ;;
      --out) out="${2:?}"; shift 2 ;;
      --enter-timeout-s) enter_s="${2:?}"; shift 2 ;;
      --gap-s) gap_s="${2:?}"; shift 2 ;;
      *) die "validate: unknown argument $1" ;;
    esac
  done
  [[ -n "$sock" && -n "$holddir" && -n "$keypub" && -n "$out" ]] || die "validate needs --sock, --hold-dir, --key-pub and --out"
  [[ "$enter_s" =~ ^[0-9]+$ && "$gap_s" =~ ^[0-9]+$ ]] || die "--enter-timeout-s and --gap-s are whole seconds"
  [[ -S "$sock" ]] || die "no agent socket at $sock"
  [[ -f "$keypub" ]] || die "no public key at $keypub"
  [[ -e "$out" ]] && die "refusing to overwrite $out"
  local fp; fp="$(ssh-keygen -lf "$keypub" | awk '{print $2}')"
  SSH_AUTH_SOCK="$sock" ssh-add -l 2>/dev/null | grep -qF "$fp" || die "the agent at $sock does not list $fp"
  refuse_live_holder "$holddir"
  arm_holddir "$holddir"
  local t_armed; t_armed="$(now_iso)"
  local work; work="$(mktemp -d)"
  printf 'gortyn/4.6 hold validation\n' >"$work/msg"
  ( SSH_AUTH_SOCK="$sock" ssh-keygen -Y sign -f "$keypub" -n m46-hold-validate "$work/msg" >/dev/null 2>"$work/err"; echo $? >"$work/rc" ) &
  local signpid=$!

  local entered=0 i=0
  while ((i < enter_s * 10)); do
    [[ -f "$holddir/entered.stamp" ]] && { entered=1; break; }
    [[ -f "$work/rc" ]] && break
    sleep 0.1; i=$((i + 1))
  done
  local holder_pid="" holder_args="" mechanism="none" prompt="" pnk=0 pending=0
  if ((entered)); then
    holder_pid="$(cat "$holddir/askpass.pid" 2>/dev/null || true)"
    holder_args="$(ps -o args= -p "$holder_pid" 2>/dev/null || true)"
    case "$holder_args" in
      *hold-askpass.sh*) mechanism=askpass ;;
      *hold-proxy.mjs*) mechanism=proxy ;;
      *) mechanism=unknown ;;
    esac
    prompt="$(cat "$holddir/prompt.txt" 2>/dev/null || true)"
    grep -qF "$fp" <<<"$prompt" && pnk=1
    sleep "$gap_s"
    kill -0 "$holder_pid" 2>/dev/null && kill -0 "$signpid" 2>/dev/null && [[ ! -f "$work/rc" ]] && pending=1
  fi
  local t_release=""
  if ((entered)); then
    t_release="$(now_iso)"
    cmd_release --hold-dir "$holddir"
  fi
  i=0
  while [[ ! -f "$work/rc" ]] && ((i < enter_s * 10)); do sleep 0.1; i=$((i + 1)); done
  [[ -f "$work/rc" ]] || kill "$signpid" 2>/dev/null || true
  local rc; rc="$(cat "$work/rc" 2>/dev/null || true)"
  local sigok=0
  [[ "$rc" == 0 && -s "$work/msg.sig" ]] \
    && ssh-keygen -Y check-novalidate -n m46-hold-validate -s "$work/msg.sig" <"$work/msg" >/dev/null 2>&1 && sigok=1
  local held=0
  ((entered && pending && pnk && sigok)) && [[ "$mechanism" == askpass || "$mechanism" == proxy ]] && held=1

  V_OUT="$out" V_FP="$fp" V_SOCK="$sock" V_MECH="$mechanism" V_PID="$holder_pid" V_ARGS="$holder_args" \
    V_T_ARMED="$t_armed" V_ENTERED="$(cat "$holddir/entered.stamp" 2>/dev/null || true)" V_PROMPT="$prompt" V_PNK="$pnk" \
    V_GAP="$gap_s" V_PEND="$pending" V_T_REL="$t_release" V_RELEASED="$(cat "$holddir/released.stamp" 2>/dev/null || true)" \
    V_RC="$rc" V_ERR="$(head -c 2000 "$work/err" 2>/dev/null || true)" V_SIGOK="$sigok" V_HELD="$held" \
    V_OS="$(uname -sr)" V_SSH="$(ssh -V 2>&1)" \
    node -e '
      const e = process.env;
      const record = {
        check: "hold_validate", held: e.V_HELD === "1", mechanism: e.V_MECH, leg_key_fp: e.V_FP, sock: e.V_SOCK,
        holder_pid: e.V_PID ? Number(e.V_PID) : null, holder_args: e.V_ARGS, prompt: e.V_PROMPT,
        prompt_names_key: e.V_PNK === "1", t_armed: e.V_T_ARMED, entered_stamp: e.V_ENTERED || null,
        held_for_s: Number(e.V_GAP), pending_after_gap: e.V_PEND === "1", t_release: e.V_T_REL || null,
        released_stamp: e.V_RELEASED || null, sign_exit: e.V_RC === "" ? null : Number(e.V_RC), sign_stderr: e.V_ERR,
        signature_valid: e.V_SIGOK === "1", os: e.V_OS, ssh: e.V_SSH,
      };
      require("node:fs").writeFileSync(e.V_OUT, JSON.stringify(record, null, 2) + "\n", { flag: "wx" });
    ' || die "could not write $out"
  rm -rf "$work"
  # Disarm: a fifo left behind would make hold-proxy.mjs park the next sign
  # for this key (the G6 hold re-arms itself when the leg starts).
  rm -f "$holddir/release.fifo"

  ((entered)) || die "the leg key's sign never parked (no entered.stamp in ${enter_s} s; sign exit ${rc:-none}) — is it confirm-only (hold-agent.sh confirm), or is the proxy in front of --sock? Record: $out"
  [[ "$mechanism" == askpass || "$mechanism" == proxy ]] || die "the holder (pid ${holder_pid:-?}: ${holder_args:-gone}) is neither hold-askpass.sh nor hold-proxy.mjs. Record: $out"
  ((pnk)) || die "the hold's prompt does not name $fp. Record: $out"
  ((pending)) || die "the sign did not stay parked for ${gap_s} s. Record: $out"
  ((sigok)) || die "the released sign did not return a valid signature (exit ${rc:-none}). Record: $out"
  printf 'hold-agent: validated — %s held a %s sign for %s s and released a valid signature → %s\n' "$mechanism" "$fp" "$gap_s" "$out" >&2
}

SELFTEST_ROOT=""
self_test() {
  command -v ssh-agent >/dev/null || die "self-test needs ssh-agent"
  command -v ssh-keygen >/dev/null || die "self-test needs ssh-keygen"
  command -v ssh-add >/dev/null || die "self-test needs ssh-add"
  local root; root="$(mktemp -d)"
  SELFTEST_ROOT="$root"
  trap 'kill "$(cat "$SELFTEST_ROOT/hd/agent.pid" 2>/dev/null)" 2>/dev/null || true; rm -rf "$SELFTEST_ROOT"' EXIT
  local sock="$root/agent.sock" hd="$root/hd"
  ssh-keygen -q -t ed25519 -N "" -C leg -f "$root/leg" </dev/null
  ssh-keygen -q -t ed25519 -N "" -C control -f "$root/control" </dev/null
  local leg_fp; leg_fp="$(ssh-keygen -lf "$root/leg.pub" | awk '{print $2}')"

  # Window 1: every key PLAIN — the leg key signs immediately too.
  cmd_start --sock "$sock" --hold-dir "$hd" --plain-key "$root/leg" --plain-key "$root/control"
  [[ ! -e "$hd/release.fifo" ]] || die "start left the hold ARMED (a fifo at $hd/release.fifo)"
  printf 'plain\n' | SSH_AUTH_SOCK="$sock" ssh-keygen -Y sign -f "$root/leg.pub" -n m46-selftest >"$root/plain.sig" 2>"$root/plain.err" \
    || die "the leg key did not sign while PLAIN: $(cat "$root/plain.err")"
  [[ ! -f "$hd/entered.stamp" ]] || die "a PLAIN key reached the askpass"
  # ...and through the fallback proxy right after `start` (window 1's demo
  # warm-up sign): a start that armed the hold parks it indefinitely, so the
  # sign is bounded rather than awaited.
  if command -v node >/dev/null; then
    node "$here/hold-proxy.mjs" --listen "$root/warm.sock" --upstream "$sock" --hold-dir "$hd" --key-pub "$root/leg.pub" &
    local warmpid=$! i=0
    while [[ ! -S "$root/warm.sock" ]]; do i=$((i + 1)); ((i > 100)) && die "hold-proxy did not listen"; sleep 0.05; done
    ( printf 'warm\n' | SSH_AUTH_SOCK="$root/warm.sock" ssh-keygen -Y sign -f "$root/leg.pub" -n m46-selftest >"$root/warm.sig" 2>"$root/warm.err"; echo $? >"$root/warm.rc" ) &
    local warmsign=$!
    i=0
    while [[ ! -f "$root/warm.rc" ]] && ((i < 100)); do sleep 0.05; i=$((i + 1)); done
    kill "$warmsign" "$warmpid" 2>/dev/null || true
    wait "$warmpid" 2>/dev/null || true
    [[ ! -f "$hd/entered.stamp" ]] || die "the proxy PARKED the leg key's first sign after start (the hold was armed)"
    [[ "$(cat "$root/warm.rc" 2>/dev/null)" == 0 ]] || die "the leg key's first sign through the proxy after start did not return in 5 s"
  fi

  # Before G6: the leg key becomes confirm-only.
  cmd_confirm --sock "$sock" --key "$root/leg"

  # The control key still signs immediately (the baseline).
  local t0 t1
  t0=$(date +%s)
  printf 'baseline\n' | SSH_AUTH_SOCK="$sock" ssh-keygen -Y sign -f "$root/control.pub" -n m46-selftest >"$root/control.sig" 2>"$root/control.err" \
    || die "the control key did not sign: $(cat "$root/control.err")"
  t1=$(date +%s)
  (( t1 - t0 <= 5 )) || die "the control key took $((t1 - t0)) s — not immediate"

  # G6 arms the hold before its leg; the askpass blocks on the fifo `arm` makes.
  cmd_arm --hold-dir "$hd"

  # The confirm key BLOCKS: run the sign in the background, prove entered.stamp
  # appears with a LIVE askpass pid and a prompt naming the key, the sign still
  # pending; then release and prove it completes with a signature.
  ( printf 'held\n' | SSH_AUTH_SOCK="$sock" ssh-keygen -Y sign -f "$root/leg.pub" -n m46-selftest >"$root/leg.sig" 2>"$root/leg.err"; echo $? >"$root/leg.rc" ) &
  local signpid=$!
  local i=0
  while [[ ! -f "$hd/entered.stamp" ]]; do
    i=$((i + 1)); ((i > 100)) && die "the confirm sign never reached the askpass (entered.stamp absent) — SSH_ASKPASS_REQUIRE=force may not force headless on this OS (H2)"
    sleep 0.05
  done
  kill -0 "$(cat "$hd/askpass.pid")" 2>/dev/null || die "the askpass pid is not alive while the sign is held"
  grep -qF "$leg_fp" "$hd/prompt.txt" || die "the askpass prompt does not name the held key ($leg_fp): $(cat "$hd/prompt.txt")"
  kill -0 "$signpid" 2>/dev/null || die "the confirm sign returned WITHOUT a release — the hold did not block (H2)"
  [[ ! -f "$root/leg.rc" ]] || die "the confirm sign completed before release"
  ( cmd_arm --hold-dir "$hd" ) 2>/dev/null && die "arm re-armed over a parked hold (orphaning its askpass)"
  [[ -p "$hd/release.fifo" ]] || die "the refused arm touched the parked hold's fifo"

  cmd_release --hold-dir "$hd"
  wait "$signpid"
  [[ -f "$hd/released.stamp" ]] || die "no released.stamp after the fifo write"
  [[ "$(cat "$root/leg.rc")" == 0 ]] || die "the released confirm sign failed: $(cat "$root/leg.err")"
  [[ -s "$root/leg.sig" ]] || die "the released confirm sign produced no signature"

  # validate, askpass mechanism: a record naming it, held, signature valid.
  cmd_validate --sock "$sock" --hold-dir "$hd" --key-pub "$root/leg.pub" --out "$root/validate-askpass.json" --gap-s 1 2>/dev/null
  node -e 'const r = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8"));
    if (!(r.held && r.mechanism === "askpass" && r.signature_valid && r.pending_after_gap && r.prompt_names_key)) { console.error(JSON.stringify(r)); process.exit(1); }' \
    "$root/validate-askpass.json" || die "validate did not record an askpass hold"
  ( cmd_validate --sock "$sock" --hold-dir "$hd" --key-pub "$root/leg.pub" --out "$root/validate-askpass.json" --gap-s 1 ) 2>/dev/null \
    && die "validate overwrote an existing record"
  # validate refuses a key that does not park (the PLAIN control key) — and
  # still writes the record, saying so.
  ( cmd_validate --sock "$sock" --hold-dir "$hd" --key-pub "$root/control.pub" --out "$root/validate-plain.json" --enter-timeout-s 2 --gap-s 1 ) 2>/dev/null \
    && die "validate accepted a key that never parked"
  node -e 'const r = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8")); if (r.held || r.mechanism !== "none" || r.sign_exit !== 0) process.exit(1);' \
    "$root/validate-plain.json" || die "the refused validation's record is wrong"

  # validate, proxy mechanism: hold-proxy.mjs in front of the agent parks the
  # (plain) control key while armed.
  if command -v node >/dev/null; then
    node "$here/hold-proxy.mjs" --listen "$root/proxy.sock" --upstream "$sock" --hold-dir "$hd" --key-pub "$root/control.pub" &
    local proxypid=$!
    i=0
    while [[ ! -S "$root/proxy.sock" ]]; do i=$((i + 1)); ((i > 100)) && die "hold-proxy did not listen"; sleep 0.05; done
    cmd_validate --sock "$root/proxy.sock" --hold-dir "$hd" --key-pub "$root/control.pub" --out "$root/validate-proxy.json" --gap-s 1 2>/dev/null
    kill "$proxypid" 2>/dev/null || true
    wait "$proxypid" 2>/dev/null || true
    [[ ! -p "$hd/release.fifo" ]] || die "validate left the hold armed"
    node -e 'const r = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8")); if (!(r.held && r.mechanism === "proxy" && r.signature_valid)) { console.error(JSON.stringify(r)); process.exit(1); }' \
      "$root/validate-proxy.json" || die "validate did not record a proxy hold"
  fi

  cmd_stop --sock "$sock" --hold-dir "$hd"
  printf 'hold-agent self-test: OK (plain keys sign immediately; confirm converts the leg key; the confirm key blocks at the askpass with a live pid and a prompt naming it, and releases on the fifo with a valid signature; validate records an askpass hold, a proxy hold, and refuses a key that never parks)\n'
}

main() {
  local sub="${1:-}"
  [[ -n "$sub" ]] && shift || true
  case "$sub" in
    start) cmd_start "$@" ;;
    confirm) cmd_confirm "$@" ;;
    arm) cmd_arm "$@" ;;
    release) cmd_release "$@" ;;
    stop) cmd_stop "$@" ;;
    validate) cmd_validate "$@" ;;
    --self-test) self_test ;;
    *) die "usage: hold-agent.sh start|confirm|arm|release|stop|validate|--self-test" ;;
  esac
}

main "$@"
