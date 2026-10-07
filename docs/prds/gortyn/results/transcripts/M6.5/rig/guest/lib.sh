# gortyn/6.5 guest library (POSIX sh; sourced by /workspace/arm.sh). It records, it never judges.
# W is the workspace root (the guest's /workspace; a host path only for the rig's dry tests).
W=${W:-/workspace}
OUT=$W/out
LOG=$OUT/arm.log
NOTICE=${NOTICE:-/run/proxenos/agent-refusal}
mkdir -p "$OUT" "$W/hs"

gwall() { date +%s.%N; }
gmono() { cut -d' ' -f1 /proc/uptime; }        # 10 ms resolution, monotonic
gmono_s() { cut -d. -f1 /proc/uptime; }         # whole seconds, for deadlines
gns() { date +%s%N; }

log() { printf '%s\n' "$*" | tee -a "$LOG"; }

# Writes a file the host polls for, atomically (tmp + rename), with a guest wall/mono stamp.
put() { printf '%s %s\n' "$(gwall)" "$(gmono)" > "$1.tmp" && mv "$1.tmp" "$1"; }

# The guest-first clock handshake (§4.0, FB-Q21/26): hello once polling, then answer
# ping-<k> with pong-<k> carrying this guest's sample, polling at 10 ms.
hs_guest() {
  _r=${1:-10}
  put "$W/hs/hello"
  log "handshake: hello written (guest wall $(gwall))"
  _k=1
  while [ "$_k" -le "$_r" ]; do
    _n=0
    while [ ! -e "$W/hs/ping-$_k" ]; do
      sleep 0.01
      _n=$((_n + 1))
      if [ "$_n" -ge 3000 ]; then log "handshake: ping-$_k never seen (>= 3000 polls)"; return 1; fi
    done
    put "$W/hs/pong-$_k"
    _k=$((_k + 1))
  done
  log "handshake: $_r rounds answered (guest wall $(gwall))"
}

# Parks until the host writes the go file, polling at 10 ms; gives up at an absolute
# guest-monotonic second (the step's deadline). Returns 1 on a miss.
park() {
  _f=$1; _until=$2
  while [ ! -e "$_f" ]; do
    if [ "$(gmono_s)" -ge "$_until" ]; then log "park: $(basename "$_f") not seen by mono $_until — no client started"; return 1; fi
    sleep 0.01
  done
  log "park: $(basename "$_f") seen wall=$(gwall) mono=$(gmono)"
}

# One act: stamps around it (request start -> return), exit code, stdout/stderr to files and the log.
act() {
  _name=$1; shift
  log "act $_name start wall=$(gwall) mono=$(gmono): $*"
  "$@" > "$OUT/$_name.stdout" 2> "$OUT/$_name.stderr"
  _rc=$?
  log "act $_name return wall=$(gwall) mono=$(gmono) exit=$_rc"
  sed 's/^/  stdout| /' "$OUT/$_name.stdout" | tee -a "$LOG"
  sed 's/^/  stderr| /' "$OUT/$_name.stderr" | tee -a "$LOG"
  return "$_rc"
}

# After an AGENT refusal returns: read the notice every 100 ms for <= 1.1 s, logging each read.
notice_poll() {
  _t0=$(gns); _i=0
  while :; do
    _now=$(gns); _el=$(( (_now - _t0) / 1000000 ))
    if [ -r "$NOTICE" ]; then _c=$(cat "$NOTICE"); else _c='<absent>'; fi
    log "notice read $_i wall=$(gwall) elapsed_ms=$_el: $_c"
    _i=$((_i + 1))
    [ "$_el" -ge 1100 ] && break
    sleep 0.1
  done
}

# The ssh view of one alias (§4.0): every field the arms depend on.
ssh_g() {
  log "== ssh -F /harness/ssh/config -G $1"
  ssh -F /harness/ssh/config -G "$1" 2>&1 | grep -i -E '^(hostname|user|identityfile|identitiesonly|controlpath|controlmaster|controlpersist|identityagent|proxycommand|globalknownhostsfile|userknownhostsfile|stricthostkeychecking) ' | tee -a "$LOG"
}

export GIT_SSH_COMMAND='ssh -F /harness/ssh/config'
GITC="git -c user.name=proxenos-flagship -c user.email=flagship@proxenos.systems -c commit.gpgsign=false"
URL_F="git@gh-F:proxenos-systems/agent-door-scratch.git"
URL_U="git@gh-U:proxenos-systems/agent-door-scratch.git"
URL_FETCH="git@gh-fetch:proxenos-systems/agent-door-scratch.git"
URL_SHARED="git@gh-U-shared:proxenos-systems/agent-door-scratch.git"
