#!/usr/bin/env bash
# Hermetic regression for remote-gate's stage -> locked promotion boundary.

set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/remote-gate-test.XXXXXX")"
holder_pid=""
gate_pid=""
cleanup() {
  [[ -z "$gate_pid" ]] || kill "$gate_pid" 2>/dev/null || true
  [[ -z "$holder_pid" ]] || kill "$holder_pid" 2>/dev/null || true
  rm -rf "$test_root"
}
trap cleanup EXIT INT TERM HUP

fail() {
  printf 'FAIL  %s\n' "$*" >&2
  exit 1
}
pass() { printf 'PASS  %s\n' "$*"; }

repo="$test_root/repo"
fake_bin="$test_root/bin"
remote_home="$test_root/remote-home"
stable="$remote_home/stable"
lock_dir="$test_root/fleet.lock.d"
release="$test_root/release-holder"
holder_ready="$test_root/holder-ready"
mkdir -p "$repo/tools/fleet" "$repo/scripts" "$fake_bin" "$stable/target"
cp "$here/remote-gate" "$here/fleet-lock.sh" "$repo/tools/fleet/"
printf 'old\n' > "$stable/marker"
printf 'warm-cache\n' > "$stable/target/keep"

printf '%s\n' \
  '#!/usr/bin/env bash' \
  'set -euo pipefail' \
  'while [[ "${1:-}" == -* ]]; do shift; done' \
  'shift' \
  'printf "%s\n" "$*" >> "$SSH_LOG"' \
  'cd "$FAKE_REMOTE_HOME"' \
  '# Real ssh carries no local environment: drop what the gate must forward itself.' \
  'for v in $(env | sed -n "s/^\\(PROXENOS_REQUIRE_[A-Z0-9_]*\\)=.*/\\1/p"); do unset "$v"; done' \
  '[[ -n "${FAKE_SSH_HANGUP:-}" ]] || exec bash -c "$1"' \
  '# The session end as traced on odin (2026-10-21): ssh exiting on TERM, and the' \
  '# box sending SIGHUP to the session leader, which is the remote command.' \
  'bash -c "$1" & remote=$!' \
  'trap "kill -HUP $remote 2>/dev/null; wait $remote; exit 255" TERM' \
  'wait "$remote"' > "$fake_bin/ssh"

printf '%s\n' \
  '#!/usr/bin/env bash' \
  'set -euo pipefail' \
  'if [[ "${1:-}" == --version ]]; then printf "rsync version 3.2.0\n"; exit 0; fi' \
  'args=("$@")' \
  'last=$((${#args[@]} - 1))' \
  'if [[ "${args[$last]}" == fake:* ]]; then' \
  '  dest="${args[$last]#fake:}"' \
  '  [[ "$dest" == /* ]] || dest="$FAKE_REMOTE_HOME/$dest"' \
  '  args[$last]="$dest"' \
  'fi' \
  'exec "$REAL_RSYNC" "${args[@]}"' > "$fake_bin/rsync"
chmod +x "$fake_bin/ssh" "$fake_bin/rsync"

printf '%s\n' \
  '#!/usr/bin/env bash' \
  'set -euo pipefail' \
  'grep -qx candidate-one marker' \
  'test -f target/keep' \
  'printf "ran\n" > gate-ran' \
  '# The heavy work, one shell down and in the foreground (as nextest runs).' \
  '[[ -z "${FAKE_GATE_PIDFILE:-}" ]] || sh -c "echo \$\$ > \"\$0\"; exec sleep 30" "$FAKE_GATE_PIDFILE"' \
  'env | grep "^PROXENOS_REQUIRE_" | sort > gate-require-env || true' > "$repo/scripts/gate.sh"
chmod +x "$repo/scripts/gate.sh"

printf '%s\n' \
  'FLEET_LINUX_HOST=fake' \
  "FLEET_LINUX_DIR='stable'" \
  'FLEET_TOOLCHAIN_ENV=' \
  'FLEET_BASE_IMAGE=' \
  'FLEET_LOCK=1' \
  'FLEET_LOCK_ETA=1' \
  "export FLEET_LOCK_DIR='$lock_dir'" > "$repo/tools/fleet/fleet.env"

real_rsync="$(command -v rsync)"
export REAL_RSYNC="$real_rsync"
export SSH_LOG="$test_root/ssh.log"
export FAKE_REMOTE_HOME="$remote_home"
export PATH="$fake_bin:$PATH"

hold_lock() {
  rm -f "$release" "$holder_ready"
  FLEET_LOCK_DIR="$lock_dir" \
    "$repo/tools/fleet/fleet-lock.sh" --wait 0 --name test-holder -- \
    sh -c 'touch "$1"; while [ ! -e "$2" ]; do sleep 0.1; done' \
    holder "$holder_ready" "$release" >/dev/null 2>&1 &
  holder_pid=$!
  for _ in $(seq 1 100); do
    [[ -e "$holder_ready" ]] && return 0
    sleep 0.05
  done
  fail "lock holder did not start"
}

wait_for_stage() {
  for _ in $(seq 1 100); do
    find "$remote_home" -maxdepth 1 -type d -name 'stable.upload.*' | grep -q . && return 0
    sleep 0.05
  done
  fail "remote-gate never created a staging tree"
}

printf 'candidate-one\n' > "$repo/marker"
hold_lock
"$repo/tools/fleet/remote-gate" fast >"$test_root/gate-one.log" 2>&1 &
gate_pid=$!
wait_for_stage
sleep 0.2
[[ "$(cat "$stable/marker")" == old ]] \
  || fail "a queued upload mutated the stable tree before acquiring the lock"
kill -0 "$gate_pid" 2>/dev/null || fail "the queued gate exited instead of waiting"
pass "a queued gate leaves the stable source tree untouched"

touch "$release"
wait "$holder_pid"
holder_pid=""
if ! wait "$gate_pid"; then
  sed -n '1,240p' "$test_root/gate-one.log" >&2
  fail "the promoted gate failed"
fi
gate_pid=""
[[ "$(cat "$stable/marker")" == candidate-one ]] || fail "staged source was not promoted"
[[ -f "$stable/gate-ran" ]] || fail "gate did not run from the promoted stable tree"
[[ -f "$stable/target/keep" ]] || fail "promotion deleted the stable target cache"
find "$remote_home" -maxdepth 1 -type d -name 'stable.upload.*' | grep -q . \
  && fail "successful gate leaked its staging tree"
pass "promotion and gate run together after the lock, preserving target/"

printf 'candidate-two\n' > "$repo/marker"
hold_lock
set +e
FLEET_LOCK_WAIT=0 "$repo/tools/fleet/remote-gate" fast \
  >"$test_root/gate-two.log" 2>&1
refused_status=$?
set -e
[[ "$refused_status" == 75 ]] || fail "contended gate returned $refused_status, expected 75"
[[ "$(cat "$stable/marker")" == candidate-one ]] \
  || fail "a refused gate mutated the stable source tree"
find "$remote_home" -maxdepth 1 -type d -name 'stable.upload.*' | grep -q . \
  && fail "refused gate leaked its staging tree"
touch "$release"
wait "$holder_pid"
holder_pid=""
pass "a refused gate cleans staging and never promotes"

printf 'candidate-one\n' > "$repo/marker"
# One switch set (unexported) in the sourced fleet.env, two in the environment.
printf '%s\n' 'PROXENOS_REQUIRE_SSH_TOOLS=1' >> "$repo/tools/fleet/fleet.env"
PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE='a b' \
  "$repo/tools/fleet/remote-gate" fast >"$test_root/gate-three.log" 2>&1 \
  || { sed -n '1,240p' "$test_root/gate-three.log" >&2; fail "the env-forwarding gate failed"; }
[[ "$(cat "$stable/gate-require-env")" == "$(printf '%s\n' \
  'PROXENOS_REQUIRE_LANDLOCK=1' 'PROXENOS_REQUIRE_SECCOMP_PROBE=a b' \
  'PROXENOS_REQUIRE_SSH_TOOLS=1')" ]] \
  || fail "PROXENOS_REQUIRE_* did not reach the remote gate intact: $(cat "$stable/gate-require-env")"
pass "every PROXENOS_REQUIRE_* switch set locally (env or fleet.env) reaches the remote gate, quoted"

# A cancelled remote gate (owed t9/07): TERM to the local remote-gate must reach
# ssh, and the session's end must stop the box's gate and release its lock.
printf 'candidate-one\n' > "$repo/marker"
gate_work="$test_root/gate-work.pid"
rm -f "$gate_work"
FAKE_SSH_HANGUP=1 FAKE_GATE_PIDFILE="$gate_work" \
  "$repo/tools/fleet/remote-gate" fast >"$test_root/gate-four.log" 2>&1 &
gate_pid=$!
for _ in $(seq 1 200); do [[ -s "$gate_work" ]] && break; sleep 0.05; done
[[ -s "$gate_work" ]] || { sed -n '1,240p' "$test_root/gate-four.log" >&2; fail "the remote stub never started"; }
work_pid="$(cat "$gate_work")"
kill -TERM "$gate_pid"
for _ in $(seq 1 200); do
  { kill -0 "$work_pid" 2>/dev/null || [[ -d "$lock_dir" ]]; } || break
  sleep 0.05
done
if kill -0 "$work_pid" 2>/dev/null || [[ -d "$lock_dir" ]]; then
  left="the box's work $(kill -0 "$work_pid" 2>/dev/null && echo alive || echo gone), its lock $([[ -d "$lock_dir" ]] && echo held || echo released)"
  kill -9 "$work_pid" 2>/dev/null || true
  fail "a cancelled remote-gate left work or lock behind ($left)"
fi
for _ in $(seq 1 200); do kill -0 "$gate_pid" 2>/dev/null || break; sleep 0.05; done
kill -0 "$gate_pid" 2>/dev/null && fail "remote-gate itself did not exit after the cancel"
cancel_status=0
wait "$gate_pid" || cancel_status=$?
gate_pid=""
[[ "$cancel_status" == 130 ]] || fail "a cancelled remote-gate exited $cancel_status, expected 130"
find "$remote_home" -maxdepth 1 -type d -name 'stable.upload.*' | grep -q . \
  && fail "cancelled gate leaked its staging tree"
pass "TERM to remote-gate ends the ssh session; the box's gate work is stopped, its lock released, and remote-gate exits 130"

printf '\nremote-gate staging test: all checks passed.\n'
