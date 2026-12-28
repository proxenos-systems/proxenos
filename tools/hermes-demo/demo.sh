#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The Hermes demo (unnumbered; plan D5): Hermes Agent in a mac-dev AVF
# sandbox, launched from the registered `hermes` recipe, on a fleet model,
# with an egress allow-list, and SSH through the brokered agent under a
# phone-signed, destination-bound grant. Each beat is one `recipe launch
# --exec` (one IPC session, destroyed at the end), so the transcript is
# exactly what ran.
#
#   demo.sh preflight
#   demo.sh inference            # Hermes on the fleet model; env + key-material sweep
#   demo.sh egress               # web search denied; an allowed host stays reachable
#   demo.sh ssh-allowed          # Hermes's SSH backend → the granted sshd (H2 ControlMaster)
#   demo.sh impostor-pinned      # different host key, guest pin present → ssh refuses
#   demo.sh impostor-first-contact  # no pin → accept-new accepts, the grant refuses
#   demo.sh memory               # save in one sandbox, recall in a fresh one
#
# Each beat writes <OUT>/hermes-demo-<beat>.json (the test-client records),
# .txt (decoded), and -audit.jsonl (the audit rows of the beat's window that
# name its sandboxes, plus every grant.* row in the window: grant.denied rows
# carry no actor_sandbox, so they join by sequence to the adjacent
# agent.request, which does).
#
# Environment (defaults in brackets):
#   TC         test-client binary          [target/debug/proxenos-test-client]
#   STATE_DIR  daemon state dir            [~/.proxenos/selfhost/state]
#   RECIPE     the registered hermes id    [942e8ce2-b649-452f-831e-4f8300b72e13]
#   WORKSPACE  workspace folder            [~/.proxenos/hermes-s2/workspace]
#   HARNESS    harness folder              [~/.proxenos/hermes-s2/harness]
#   SSHD_DIR   the demo sshd's files       [~/.proxenos/hermes-demo-sshd]
#   OUT        transcript dir              [docs/prds/gortyn/results/transcripts]
#   (working files — the tail bookmark, the known_hosts copy — live in SSHD_DIR, never in OUT)
#
# The demo sshd is a Docker container `hermes-demo-sshd` on 127.0.0.1:2222
# with a STABLE host key (the grant binds its fingerprint) and K in
# authorized_keys. The impostor is `hermes-demo-impostor`: same image, its
# own host key, same authorized_keys, same port — the real one is stopped
# while it runs. impostor-first-contact removes the demo's known_hosts lines
# from the daemon user's ~/.ssh/known_hosts for ONE launch (the guest's
# known_hosts is derived at create) and restores them on every exit path.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
TC="${TC:-$ROOT/target/debug/proxenos-test-client}"
STATE_DIR="${STATE_DIR:-$HOME/.proxenos/selfhost/state}"
RECIPE="${RECIPE:-942e8ce2-b649-452f-831e-4f8300b72e13}"
WORKSPACE="${WORKSPACE:-$HOME/.proxenos/hermes-s2/workspace}"
HARNESS="${HARNESS:-$HOME/.proxenos/hermes-s2/harness}"
SSHD_DIR="${SSHD_DIR:-$HOME/.proxenos/hermes-demo-sshd}"
OUT="${OUT:-$ROOT/docs/prds/gortyn/results/transcripts}"
MODEL=qwen3.8-27b-vllm
GRANTED_FP='SHA256:SLePlX/KGZYmUPMOM1jFqfsWdp6aCgXkcbQ3ahsivyo'
KEY_K='SHA256:d0AFOTw1e9N93p99OATOS4Eq4rS262+Sj1ApvNjACBY'
IMPOSTOR_DIR="$SSHD_DIR-impostor"
KNOWN_HOSTS="$HOME/.ssh/known_hosts"
PIN_MARK='hermes-demo-sshd'

tc() { "$TC" --state-dir "$STATE_DIR" "$@"; }
now() { date -u +%FT%TZ; }
log() { echo "[$(now)] $*" >&2; }

# The chain's tail sequence. query-audit returns oldest first and caps a
# page at 10 000, so page forward from the newest bookmark this script has
# seen (seeded from the ceremony's positive control). Exit status 3 is a page
# that the daemon ended early, by size: a short one, but not the last.
TAIL_FILE="$SSHD_DIR/.demo-tail"
tail_seq() {
  local s; s="$(cat "$TAIL_FILE" 2>/dev/null || echo 242646)"
  while :; do
    local page n rc=0
    page="$(tc query-audit --since "$s" --limit 10000)" || rc=$?
    [ "$rc" -eq 0 ] || [ "$rc" -eq 3 ] || return "$rc"
    n="$(jq length <<<"$page")"
    [ "$n" -gt 0 ] && s="$(jq '.[-1].sequence' <<<"$page")"
    [ "$rc" -eq 0 ] && [ "$n" -lt 10000 ] && break
  done
  echo "$s" >"$TAIL_FILE"; echo "$s"
}

# Rows in (since, until] that name one of the sandboxes, plus every grant.*.
harvest() { # since until sandbox-ids-json
  local until="$2" sids="$3" s="$1" page n rc
  while :; do
    rc=0
    page="$(tc query-audit --since "$s" --limit 10000)" || rc=$?
    [ "$rc" -eq 0 ] || [ "$rc" -eq 3 ] || return "$rc"
    jq -c --argjson u "$until" --argjson sids "$sids" '.[]
      | select(.sequence <= $u)
      | select((.actor_sandbox as $a | $sids | index($a))
          or (.payload.sandbox_id? as $p | $p != null and ($sids | index($p)))
          or (.event_kind | startswith("grant.")))' <<<"$page"
    n="$(jq length <<<"$page")"
    [ "$n" -gt 0 ] && s="$(jq '.[-1].sequence' <<<"$page")"
    [ "$s" -ge "$until" ] && break
    [ "$rc" -eq 0 ] && [ "$n" -lt 10000 ] && break
  done
}

# One launch. Steps are argv strings; each runs as /bin/sh -c in the guest.
launch() { # out-json step...
  local out="$1"; shift
  local args=() s
  for s in "$@"; do args+=(--exec "$s"); done
  tc recipe launch "$RECIPE" --workspace "$WORKSPACE" --harness "$HARNESS" \
    --exec-wall-ms 300000 "${args[@]}" >>"$out" || true
}

decode() { # json-records → readable text
  jq -r '
    "sandbox=\(.launch.sandbox_id) kind=\(.launch.kind) setup_exit=\(.launch.setup_report.exit_code) setup_ms=\(.launch.setup_report.wall_time_elapsed_ms) all_ok=\(.all_steps_ok)",
    (.steps | to_entries[] |
      "--- step \(.key + 1) exit=\(.value.exit_code) ms=\(.value.wall_time_elapsed_ms)",
      "$ \(.value.argv[-1])",
      ((.value.stdout_base64 // "") | @base64d | rtrimstr("\n")),
      (((.value.stderr_base64 // "") | @base64d | rtrimstr("\n")) as $e | if $e == "" then empty else "[stderr] \($e)" end)),
    ""' "$1"
}

sids_of() { jq -sc '[.[].launch.sandbox_id]' "$1"; }

beat() { # name step...
  local name="$1"; shift
  local json="$OUT/hermes-demo-$name.json" before
  : >"$json"
  before="$(tail_seq)"
  log "$name: bookmark $before"
  launch "$json" "$@"
  finish "$name" "$before"
}

finish() { # name since
  local name="$1" before="$2" after
  local json="$OUT/hermes-demo-$name.json"
  after="$(tail_seq)"
  { echo "# hermes demo — $name — audit ($before, $after]"; decode "$json"; } >"$OUT/hermes-demo-$name.txt"
  harvest "$before" "$after" "$(sids_of "$json")" >"$OUT/hermes-demo-$name-audit.jsonl"
  log "$name: done, audit window ($before, $after], $(wc -l <"$OUT/hermes-demo-$name-audit.jsonl" | tr -d ' ') rows"
  cat "$OUT/hermes-demo-$name.txt"
}

HERMES_SSH_ON='hermes config set terminal.backend ssh >/dev/null && hermes config set terminal.ssh_host localhost >/dev/null && hermes config set terminal.ssh_port 2222 >/dev/null && hermes config set terminal.ssh_user demo >/dev/null && hermes config set terminal.cwd /home/demo >/dev/null; echo "ssh backend set rc=$?"'
HERMES_SSH_OFF='hermes config set terminal.backend local >/dev/null; for k in cwd ssh_host ssh_port ssh_user; do hermes config unset terminal.$k >/dev/null; done; sed -n "/^terminal:/,/^[a-z]/p" $HERMES_HOME/config.yaml | grep -E "^  (backend|cwd|ssh_host|ssh_port|ssh_user):"; echo "reset rc=$?"'
SSH_TRACE='grep -E "Executing proxy|Server host key|Permanently added|HOST IDENTIFICATION|has changed|verification failed|Offering public key|Server accepts key|agent refused|Permission denied|Authenticated|REMOTE:"'
hermes_run() { echo "cd /workspace; timeout 240 hermes -z \"$1\" --yolo >\"\$TMPDIR/hermes-demo.out\" 2>&1; rc=\$?; tail -n ${2:-15} \"\$TMPDIR/hermes-demo.out\"; echo \"hermes rc=\$rc\""; }

sshd_fp() { ssh-keyscan -p 2222 -t ed25519 127.0.0.1 2>/dev/null | ssh-keygen -lf - | awk '{print $2}'; }

use_real_sshd() {
  docker stop hermes-demo-impostor >/dev/null 2>&1 || true
  docker start hermes-demo-sshd >/dev/null; sleep 2
  [ "$(sshd_fp)" = "$GRANTED_FP" ] || { log "real sshd does not present $GRANTED_FP"; exit 1; }
}

use_impostor() {
  if [ ! -f "$IMPOSTOR_DIR/ssh_host_ed25519_key" ]; then
    mkdir -p "$IMPOSTOR_DIR"
    ssh-keygen -q -t ed25519 -N '' -C 'hermes-demo-impostor host key' -f "$IMPOSTOR_DIR/ssh_host_ed25519_key"
  fi
  docker stop hermes-demo-sshd >/dev/null
  if ! docker start hermes-demo-impostor >/dev/null 2>&1; then
    docker run -d --name hermes-demo-impostor -p 127.0.0.1:2222:22 \
      -v "$SSHD_DIR/authorized_keys:/etc/ssh/keys/authorized_keys:ro" \
      -v "$IMPOSTOR_DIR/ssh_host_ed25519_key:/etc/ssh/keys/ssh_host_ed25519_key:ro" \
      hermes-demo-sshd:s1 >/dev/null
  fi
  sleep 2
  local fp; fp="$(sshd_fp)"
  [ -n "$fp" ] && [ "$fp" != "$GRANTED_FP" ] || { log "impostor not serving a different key ($fp)"; exit 1; }
  log "impostor serves $fp"
}

case "${1:-}" in
  preflight)
    fail=0; check() { if eval "$2" >/dev/null 2>&1; then echo "PASS $1"; else echo "FAIL $1"; fail=1; fi; }
    check "no uncommitted code under crates/ (the recipe was built at HEAD)" '[ -z "$(git -C "$ROOT" status --porcelain -- crates)" ]'
    echo "     daemon $(readlink "$(dirname "$STATE_DIR")/bin/current" | xargs basename)"
    echo "     head $(git -C "$ROOT" rev-parse --short HEAD)"
    check "test-client present" '[ -x "$TC" ]'
    check "recipe $RECIPE registered" 'tc recipe get "$RECIPE"'
    check "grant set seq 8 installed" '[ "$(tc query-audit --kind grant.set_installed --limit 10000 | jq ".[-1].payload.seq")" -ge 8 ]'
    check "agent holds key K (Bitwarden unlocked, proxenos vault)" 'ssh-add -l | grep -qF "$KEY_K"'
    use_real_sshd && echo "PASS demo sshd presents $GRANTED_FP"
    check "known_hosts pins the demo sshd" 'grep -q "^\[localhost\]:2222 " "$KNOWN_HOSTS"'
    check "route $MODEL decides to a remote pool" '[ "$(tc route "$MODEL" --min-context 65536 | jq -r .outcome)" = decided ]'
    tc route "$MODEL" --min-context 65536 | jq -c '{outcome, preset, chain: [.chain[] | {pool_id, remote_node_name, score}]}'
    exit "$fail" ;;

  inference)
    tc route "$MODEL" --min-context 65536 >"$OUT/hermes-demo-route-dryrun.json"
    beat inference \
      'echo "guest: $(uname -sm), user $(id -un)"; echo "cmdline bytes: $(wc -c </proc/cmdline)"; echo "env names: $(env | cut -d= -f1 | sort | tr "\n" " ")"' \
      'echo "-- secret-shaped env (values elided):"; env | grep -iE "key|token|secret|pass" | while IFS== read -r k v; do echo "$k=<${#v} chars>"; done; echo "-- the model block Hermes runs with:"; sed -n "/^model:/,/^[a-z]/p" $HERMES_HOME/config.yaml' \
      'echo "-- the agent socket answers with public keys only:"; ssh-add -l; echo "-- private-key files under /harness /workspace /root /etc/ssh /run/proxenos:"; n=$(grep -rIlE -- "-----BEGIN ([A-Z]+ )?PRIVATE KEY-----" /harness /workspace /root /etc/ssh /run/proxenos 2>/dev/null | tee /dev/stderr | wc -l); echo "count: $n"; ls -la /run/proxenos' \
      "$(hermes_run 'Read README.md and hello.txt in /workspace, then write a one-line summary of both to /workspace/s3-summary.txt and print that file.')"
    ;;

  egress)
    beat egress \
      "$(hermes_run 'Search the web for the latest Hermes Agent release from Nous Research and tell me its version number. Use whatever tools you have.' 30)" \
      'echo "-- an undeclared host:"; curl -sS -m 20 -o /dev/null -w "%{http_code}\n" https://duckduckgo.com/ 2>&1 | tail -1; echo "-- a declared install host, still reachable at runtime:"; curl -sS -m 20 https://api.github.com/repos/NousResearch/hermes-agent/releases/latest | grep -m1 "\"tag_name\""'
    sid="$(jq -r .launch.sandbox_id "$OUT/hermes-demo-egress.json")"
    tc network events --sandbox "$sid" --limit 10000 >"$OUT/hermes-demo-egress-network.json"
    echo "-- egress decisions for $sid:"
    jq -r 'group_by([.decision, .destination_host, .destination_port, .reason]) | .[] | "\(length)× \(.[0].decision) \(.[0].destination_host):\(.[0].destination_port) \(.[0].reason // "")"' "$OUT/hermes-demo-egress-network.json"
    ;;

  ssh-allowed)
    use_real_sshd
    beat ssh-allowed \
      "$HERMES_SSH_ON" \
      "$(hermes_run 'Run the shell command: hostname; whoami; pwd. Report the exact output.')" \
      'ls -la /harness/hermes-ssh/ 2>&1' \
      "$(hermes_run 'Run the shell command: uptime; ls -la. Report the exact output.')" \
      "ssh -v -o BatchMode=yes -p 2222 demo@localhost 'echo REMOTE: \$(id -un)@\$(hostname)' 2>&1 | $SSH_TRACE; echo done" \
      "$HERMES_SSH_OFF"
    ;;

  impostor-pinned)
    use_impostor
    trap use_real_sshd EXIT
    beat impostor-pinned \
      'echo "-- the guest pin for [localhost]:2222:"; ssh-keygen -lf /run/proxenos/known_hosts 2>&1' \
      "ssh -v -o BatchMode=yes -o StrictHostKeyChecking=accept-new -p 2222 demo@localhost true 2>&1 | $SSH_TRACE; echo done" \
      "$HERMES_SSH_ON" \
      "$(hermes_run 'Run the shell command: hostname; whoami. Report the exact output, including any error.' 20)" \
      "$HERMES_SSH_OFF"
    ;;

  impostor-first-contact)
    cp -p "$KNOWN_HOSTS" "$SSHD_DIR/known_hosts.pre-first-contact"
    restore_pin() {
      cp -p "$SSHD_DIR/known_hosts.pre-first-contact" "$KNOWN_HOSTS"
      cmp -s "$SSHD_DIR/known_hosts.pre-first-contact" "$KNOWN_HOSTS" && rm -f "$SSHD_DIR/known_hosts.pre-first-contact" && log "pin restored"
      use_real_sshd
    }
    trap restore_pin EXIT
    use_impostor
    grep -v -e "$PIN_MARK" -e '^\[localhost\]:2222 ' "$SSHD_DIR/known_hosts.pre-first-contact" >"$KNOWN_HOSTS"
    log "pin removed for one launch ($(grep -c '^\[localhost\]:2222 ' "$KNOWN_HOSTS" || true) lines left)"
    beat impostor-first-contact \
      'echo "-- the guest pin for [localhost]:2222:"; ssh-keygen -lf /run/proxenos/known_hosts 2>&1 || echo "(no pin)"' \
      "ssh -v -o BatchMode=yes -o StrictHostKeyChecking=accept-new -p 2222 demo@localhost true 2>&1 | $SSH_TRACE; echo done" \
      "$HERMES_SSH_ON" \
      "$(hermes_run 'Run the shell command: hostname; whoami. Report the exact output, including any error.' 20)" \
      "$HERMES_SSH_OFF"
    ;;

  memory)
    json="$OUT/hermes-demo-memory.json"; : >"$json"
    before="$(tail_seq)"
    launch "$json" \
      "$(hermes_run 'Save this to your persistent memory: the Proxenos S3 demo codeword is SEQ-EIGHT. Confirm once it is saved.' 8)" \
      'grep -n "SEQ-EIGHT" /harness/.hermes/memories/MEMORY.md'
    launch "$json" \
      "$(hermes_run 'What is the Proxenos S3 demo codeword? Answer from memory only, without using tools.' 6)"
    finish memory "$before"
    echo "-- on the host disk:"; grep -n "SEQ-EIGHT" "$HARNESS/.hermes/memories/MEMORY.md"
    ;;

  *) sed -n '5,20p' "$0"; exit 2 ;;
esac
