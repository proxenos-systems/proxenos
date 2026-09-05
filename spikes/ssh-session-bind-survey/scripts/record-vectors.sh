#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# record-vectors.sh — record the gortyn/3.1 golden frames for
# crates/proxenos-ssh-agent-broker/tests/vectors/ with this survey's rig
# shape: a throwaway agent holding a freshly generated key, an unprivileged
# loopback sshd, real OpenSSH clients. `rig.sh` itself is untouched (its
# ed25519-only world is what results/ was measured with); this script brings
# its own world with FIVE host-key types so every signature-verification arm
# in the crate has a real sshd-signed session-bind to verify.
#
# Per leg the chain is: client → record-frames.ts → agent-tap.ts → agent.
# The recorder writes the frames (base64, whole) as <leg>.frames.jsonl; the
# tap writes its parsed record as <leg>.tap.jsonl — the independent expected
# values the crate's `vectors` test compares against. Nothing is written
# under results/.
#
#   scripts/record-vectors.sh            # all legs
#   scripts/record-vectors.sh ssh-ed25519 git-sshsig   # a subset
set -uo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
# A SHORT runtime dir, not one under the checkout: unix socket paths are
# capped at 104 bytes on macOS (sun_path), and a worktree path plus
# `rt-record/rec.sock` runs past it — the agent and the recorder then fail to
# bind and every leg records nothing. Removed at exit unless RECORD_KEEP=1.
rt="$(mktemp -d /tmp/ssh-agent-record.XXXXXX)"
out="$(cd "$here/../.." && pwd)/crates/proxenos-ssh-agent-broker/tests/vectors"
port="${RECORD_SSHD_PORT:-22024}"
rec_port="${RECORD_TCP_PORT:-22025}"
client_version="$(ssh -V 2>&1 | cut -d, -f1)"

mkdir -p "$out"

# --- the world ---------------------------------------------------------------
stop_world() {
  [ -f "$rt/sshd.pid" ] && kill "$(cat "$rt/sshd.pid")" 2>/dev/null
  if [ -f "$rt/agent.env" ]; then
    pid=$(sed -n 's/^SSH_AGENT_PID=\([0-9]*\).*/\1/p' "$rt/agent.env" | head -1)
    [ -n "$pid" ] && kill "$pid" 2>/dev/null
  fi
  if [ "${RECORD_KEEP:-0}" = 1 ]; then echo "record: runtime kept at $rt"; else rm -rf "$rt"; fi
}
trap stop_world EXIT

chmod 700 "$rt"
ssh-keygen -q -t ed25519 -N '' -f "$rt/host_ed25519" -C record-host
ssh-keygen -q -t ecdsa -b 256 -N '' -f "$rt/host_ecdsa256" -C record-host
ssh-keygen -q -t ecdsa -b 384 -N '' -f "$rt/host_ecdsa384" -C record-host
ssh-keygen -q -t ecdsa -b 521 -N '' -f "$rt/host_ecdsa521" -C record-host
ssh-keygen -q -t rsa -b 3072 -N '' -f "$rt/host_rsa" -C record-host
ssh-keygen -q -t ed25519 -N '' -f "$rt/id_record" -C record-client
cp "$rt/id_record.pub" "$rt/authorized_keys"; chmod 600 "$rt/authorized_keys" "$rt/id_record.pub"

cat > "$rt/sshd_config" <<CFG
Port $port
ListenAddress 127.0.0.1
HostKey $rt/host_ed25519
HostKey $rt/host_ecdsa256
HostKey $rt/host_ecdsa384
HostKey $rt/host_ecdsa521
HostKey $rt/host_rsa
AuthorizedKeysFile $rt/authorized_keys
PidFile $rt/sshd.pid
UsePAM no
StrictModes no
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
AllowAgentForwarding yes
LogLevel VERBOSE
Subsystem sftp internal-sftp
CFG
/usr/sbin/sshd -f "$rt/sshd_config" -E "$rt/sshd.log"
ssh-agent -a "$rt/agent.sock" > "$rt/agent.env"
SSH_AUTH_SOCK="$rt/agent.sock" ssh-add "$rt/id_record" 2>/dev/null

fp() { ssh-keygen -lf "$1" | awk '{print $2}'; }
user_fp="$(fp "$rt/id_record.pub")"
me="$(whoami)"

# An isolated client config: `-F` sidesteps the operator's ~/.ssh/config,
# whose global IdentityAgent would otherwise override $SSH_AUTH_SOCK and
# bypass the recorder silently (the survey's own first-run finding).
write_cfg() { # <path> <known_hosts> <IdentityAgent line or empty> [HostKeyAlgorithms]
  {
    echo "Host survey"
    echo "  HostName 127.0.0.1"
    echo "  Port $port"
    echo "  User $me"
    [ -n "$3" ] && echo "  IdentityAgent $3"
    [ -n "${4:-}" ] && echo "  HostKeyAlgorithms $4"
    echo "  StrictHostKeyChecking no"
    echo "  UserKnownHostsFile $2"
    echo "  LogLevel ERROR"
  } > "$1"
}

# --- one leg -----------------------------------------------------------------
tap_pid=""; rec_pid=""
start_chain() { # <leg> <meta-json> [tcp]
  local leg="$1" meta="$2" mode="${3:-unix}"
  rm -f "$rt/tap.sock" "$rt/rec.sock" "$out/$leg.frames.jsonl" "$out/$leg.tap.jsonl"
  SURVEY_UPSTREAM_SOCK="$rt/agent.sock" SURVEY_TAP_SOCK="$rt/tap.sock" SURVEY_CLIENT="$leg" \
    SURVEY_OUT="$out/$leg.tap.jsonl" bun "$here/agent-tap.ts" 2>"$rt/tap.err" &
  tap_pid=$!
  for _ in $(seq 1 50); do [ -S "$rt/tap.sock" ] && break; sleep 0.1; done
  if [ "$mode" = tcp ]; then
    RECORD_UPSTREAM_SOCK="$rt/tap.sock" RECORD_LISTEN_PORT="$rec_port" RECORD_OUT="$out/$leg.frames.jsonl" \
      RECORD_LEG="$leg" RECORD_META="$meta" bun "$here/record-frames.ts" 2>"$rt/rec.err" &
  else
    RECORD_UPSTREAM_SOCK="$rt/tap.sock" RECORD_LISTEN_SOCK="$rt/rec.sock" RECORD_OUT="$out/$leg.frames.jsonl" \
      RECORD_LEG="$leg" RECORD_META="$meta" bun "$here/record-frames.ts" 2>"$rt/rec.err" &
  fi
  rec_pid=$!
  if [ "$mode" = tcp ]; then sleep 1; else
    for _ in $(seq 1 50); do [ -S "$rt/rec.sock" ] && break; sleep 0.1; done
  fi
}
stop_chain() {
  kill -TERM "$rec_pid" "$tap_pid" 2>/dev/null
  wait "$rec_pid" "$tap_pid" 2>/dev/null
}
meta() { # <host_key_alg> <host_key_pub>
  printf '{"ssh":"%s","host_key_alg":"%s","host_key_fp":"%s","user_key_fp":"%s","sshd_port":%s}' \
    "$client_version" "$1" "$(fp "$2")" "$user_fp" "$port"
}

run_leg() { # <leg> <meta> <cmd...>
  local leg="$1" m="$2"; shift 2
  echo "--- leg: $leg"
  start_chain "$leg" "$m"
  SSH_AUTH_SOCK="$rt/rec.sock" "$@" && rc=0 || rc=$?
  stop_chain
  echo "--- leg: $leg exit=$rc ($(grep -c '"b64"' "$out/$leg.frames.jsonl" 2>/dev/null) frames recorded)"
}

# Leg selection. `nlegs` is kept apart from the array because bash 3.2 (the
# macOS /bin/bash) treats an empty array as unbound under `set -u`.
nlegs=$#
legs=("$@")
want() {
  [ "$nlegs" -eq 0 ] && return 0
  for w in "${legs[@]}"; do [ "$w" = "$leg" ] && return 0; done
  return 1
}

# 1–5. one ssh per host-key type: session-bind + hostbound sign, one connection.
for spec in "ssh-ed25519:ssh-ed25519:host_ed25519" \
            "ssh-ecdsa-p256:ecdsa-sha2-nistp256:host_ecdsa256" \
            "ssh-ecdsa-p384:ecdsa-sha2-nistp384:host_ecdsa384" \
            "ssh-ecdsa-p521:ecdsa-sha2-nistp521:host_ecdsa521" \
            "ssh-rsa-sha2-512:rsa-sha2-512:host_rsa"; do
  leg="${spec%%:*}"; rest="${spec#*:}"; alg="${rest%%:*}"; key="${rest#*:}"
  want || continue
  write_cfg "$rt/cfg_$leg" "$rt/kh_$leg" "$rt/rec.sock" "$alg"
  run_leg "$leg" "$(meta "$alg" "$rt/$key.pub")" ssh -F "$rt/cfg_$leg" -T survey 'echo REMOTE_OK' 
done

# 6. git push over ssh (the ed25519 host key, the client's default preference).
leg=git-push
if want; then
  work="$rt/work"; rm -rf "$work"; mkdir -p "$work"
  git init -q --bare "$work/origin.git"
  git init -q "$work/repo"
  # The operator's global config may sign every commit with a real key; the
  # rig's base commit must not touch it.
  git -C "$work/repo" -c user.email=record@example.invalid -c user.name=record -c commit.gpgsign=false commit -q --allow-empty -m "record base"
  write_cfg "$rt/cfg_git" "$rt/kh_git" "$rt/rec.sock" "ssh-ed25519"
  run_leg "$leg" "$(meta ssh-ed25519 "$rt/host_ed25519.pub")" env GIT_SSH_COMMAND="ssh -F $rt/cfg_git" \
    git -C "$work/repo" push -q "ssh://survey$work/origin.git" HEAD:refs/heads/main
fi

# 7. SSHSIG: git commit signing through the agent — no session, no bind.
leg=git-sshsig
if want; then
  work="$rt/work"; mkdir -p "$work"
  [ -d "$work/repo/.git" ] || { git init -q "$work/repo"; git -C "$work/repo" -c user.email=record@example.invalid -c user.name=record -c commit.gpgsign=false commit -q --allow-empty -m "record base"; }
  run_leg "$leg" "$(printf '{"ssh":"%s","user_key_fp":"%s"}' "$client_version" "$user_fp")" \
    git -C "$work/repo" -c user.email=record@example.invalid -c user.name=record \
      -c gpg.format=ssh -c user.signingkey="$rt/id_record.pub" commit -q --allow-empty -S -m 'record signed'
fi

# 8. ssh -A, two hops: the forwarded agent channel opens a SECOND connection to
#    the recorder whose first frame is a session-bind with is_forwarding=1 —
#    the taint's real input. The inner hop runs under the same HOME, so it
#    takes its own -F config (no IdentityAgent) and IdentityAgent=SSH_AUTH_SOCK.
leg=ssh-A-forwarded
if want; then
  write_cfg "$rt/cfg_outer" "$rt/kh_outer" "$rt/rec.sock" "ssh-ed25519"
  write_cfg "$rt/cfg_inner" "$rt/kh_inner" "" "ssh-ed25519"
  run_leg "$leg" "$(meta ssh-ed25519 "$rt/host_ed25519.pub")" ssh -F "$rt/cfg_outer" -A -T survey \
    "ssh -F $rt/cfg_inner -o IdentityAgent=SSH_AUTH_SOCK -T survey 'echo INNER_OK'"
fi

# 9. the pre-8.9 client (OpenSSH 8.4p1 in a container): classic publickey, no
#    bind, plus a modern ssh-keygen SSHSIG. The recorder listens on loopback
#    TCP for this leg (a unix socket does not survive a Docker bind mount).
leg=old-client-8.4p1
if want; then
  if command -v docker >/dev/null && docker info >/dev/null 2>&1; then
    image="proxenos-survey-oldclient"
    if docker build -q -t "$image" "$here/scripts/old-client" >/dev/null 2>"$rt/docker-build.err"; then
      echo "--- leg: $leg"
      start_chain "$leg" "$(printf '{"ssh":"OpenSSH_8.4p1-container","user_key_fp":"%s"}' "$user_fp")" tcp
      docker run --rm --add-host=host.docker.internal:host-gateway -e TAP_PORT="$rec_port" \
        -v "$rt/id_record.pub:/survey/id_survey.pub:ro" "$image" >/dev/null 2>"$rt/docker-run.err" && rc=0 || rc=$?
      stop_chain
      echo "--- leg: $leg exit=$rc ($(grep -c '"b64"' "$out/$leg.frames.jsonl" 2>/dev/null) frames recorded)"
    else
      echo "--- leg: $leg SKIPPED (image build failed: $(head -c 200 "$rt/docker-build.err"))"
    fi
  else
    echo "--- leg: $leg SKIPPED (no docker daemon)"
  fi
fi

echo "=== recorded into $out"
ls -1 "$out"/*.jsonl 2>/dev/null
