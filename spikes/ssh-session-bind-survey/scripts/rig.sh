#!/usr/bin/env bash
# rig.sh — the survey's throwaway world: a dedicated ssh-agent holding a
# freshly generated key, and an unprivileged loopback sshd that accepts it.
#
# Nothing here touches the operator's real agent, real keys, or real hosts:
# the survey measures CLIENT behaviour (does this client bind its signature to
# a destination?), which is independent of whose key signs and which server
# answers. A dedicated world means no real key fingerprint can reach results/.
#
#   scripts/rig.sh start    generate the world, start agent + sshd, write rt/env.sh
#   scripts/rig.sh stop     kill both and remove the runtime dir
#   scripts/rig.sh status   report what is running
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
rt="$here/rt"
port="${SURVEY_SSHD_PORT:-22022}"

start() {
  stop >/dev/null 2>&1 || true
  mkdir -p "$rt"
  chmod 700 "$rt"

  ssh-keygen -q -t ed25519 -N '' -f "$rt/host_ed25519" -C survey-host
  ssh-keygen -q -t ed25519 -N '' -f "$rt/id_survey" -C survey-client
  cp "$rt/id_survey.pub" "$rt/authorized_keys"
  chmod 600 "$rt/authorized_keys"
  # The legs pass the PUBLIC half to `ssh -i` to pin which agent key is
  # offered; ssh applies its private-key permission check to that path too.
  chmod 600 "$rt/id_survey.pub"

  cat > "$rt/sshd_config" <<EOF
Port $port
ListenAddress 127.0.0.1
HostKey $rt/host_ed25519
AuthorizedKeysFile $rt/authorized_keys
PidFile $rt/sshd.pid
UsePAM no
StrictModes no
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
LogLevel VERBOSE
Subsystem sftp internal-sftp
EOF

  # An unprivileged sshd cannot change uid, so it can only serve the user
  # running it — which is exactly the login the legs perform.
  /usr/sbin/sshd -f "$rt/sshd_config" -E "$rt/sshd.log"

  # The upstream agent under test-ownership. ssh-agent prints a sourceable
  # environment; we only want its socket and pid.
  rm -f "$rt/agent.sock"
  ssh-agent -a "$rt/agent.sock" > "$rt/agent.env"
  # shellcheck disable=SC1091
  SSH_AUTH_SOCK="$rt/agent.sock" ssh-add "$rt/id_survey" 2>/dev/null

  cat > "$rt/env.sh" <<EOF
export SURVEY_RT="$rt"
export SURVEY_UPSTREAM_SOCK="$rt/agent.sock"
export SURVEY_SSHD_PORT="$port"
export SURVEY_TARGET="$(whoami)@127.0.0.1"
EOF

  echo "rig: sshd on 127.0.0.1:$port, agent at $rt/agent.sock"
  echo "rig: env written to $rt/env.sh"
}

stop() {
  if [ -f "$rt/sshd.pid" ]; then kill "$(cat "$rt/sshd.pid")" 2>/dev/null || true; fi
  if [ -f "$rt/agent.env" ]; then
    pid=$(sed -n 's/^SSH_AGENT_PID=\([0-9]*\).*/\1/p' "$rt/agent.env" | head -1)
    [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
  fi
  rm -rf "$rt"
  echo "rig: stopped"
}

status() {
  if [ -f "$rt/sshd.pid" ] && kill -0 "$(cat "$rt/sshd.pid")" 2>/dev/null; then
    echo "rig: sshd running (pid $(cat "$rt/sshd.pid"), port $port)"
  else
    echo "rig: sshd not running"
  fi
  if [ -S "$rt/agent.sock" ]; then
    echo "rig: agent socket present, $(SSH_AUTH_SOCK="$rt/agent.sock" ssh-add -l 2>&1 | wc -l | tr -d ' ') identity line(s)"
  else
    echo "rig: agent not running"
  fi
}

case "${1:-}" in
  start) start ;;
  stop) stop ;;
  status) status ;;
  *) echo "usage: $0 {start|stop|status}" >&2; exit 2 ;;
esac
