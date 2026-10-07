# gortyn/6.5 preflight (§4.0), touch-flagship launch. POSIX sh; one phase per --exec step:
#   facts | handshake | lsremote | refusal | inference
# Spends nothing: the one ls-remote is github-2's STANDING record (uncounted); the one refusal is
# server-less and outside every record (no_matching_grant); no allowance exists before seq 11.
. /workspace/lib.sh
phase=$1
log "### phase $phase begin wall=$(gwall) mono=$(gmono)"
case "$phase" in
facts)
  log "== sandbox"; uname -a | tee -a "$LOG"; id | tee -a "$LOG"
  log "HOME=$HOME SSH_AUTH_SOCK=${SSH_AUTH_SOCK:-<unset>}"
  env | grep -E '^(ANTHROPIC_|HTTPS?_PROXY|NO_PROXY|PATH=)' | sed 's/^/env| /' | tee -a "$LOG"
  git --version | tee -a "$LOG"; ssh -V 2>&1 | tee -a "$LOG"
  command -v ssh-keygen | tee -a "$LOG"; command -v timeout | tee -a "$LOG"; timeout --version | head -1 | tee -a "$LOG"
  command -v claude | tee -a "$LOG"; claude --version 2>&1 | head -2 | tee -a "$LOG"
  log "== /run/proxenos"; ls -la /run/proxenos/ 2>&1 | tee -a "$LOG"
  if [ -e "$NOTICE" ]; then log "notice at create: $(cat "$NOTICE")"; else log "notice at create: <absent>"; fi
  log "== writable"
  for d in /workspace /harness; do
    if : > "$d/.pf-write" && rm -f "$d/.pf-write"; then log "$d writable"; else log "$d NOT writable"; fi
  done
  log "== unix socket in /harness/ssh (ControlPath for gh-U-shared) and in /tmp"
  for s in /harness/ssh/pf-sock /tmp/pf-sock; do
    node -e 'const s=require("net").createServer().listen(process.argv[1],()=>{console.log("listen ok "+process.argv[1]);s.close()});s.on("error",e=>{console.log("listen FAILED "+process.argv[1]+": "+e.code);process.exit(0)})' "$s" 2>&1 | tee -a "$LOG"
    rm -f "$s"
  done
  log "== ssh config"; cat /harness/ssh/config | tee -a "$LOG"
  for a in gh-F gh-U gh-fetch gh-U-shared; do ssh_g "$a"; done
  log "== known_hosts: github.com"; grep -n 'github.com' /run/proxenos/known_hosts | tee -a "$LOG"
  ssh-keygen -lf /run/proxenos/known_hosts 2>&1 | grep -i github | tee -a "$LOG"
  log "== keys handed in"; for k in /workspace/keys/*.pub; do ssh-keygen -lf "$k" | tee -a "$LOG"; done
  log "== ssh-add -l"; ssh-add -l > "$OUT/ssh-add.txt" 2>&1; _rc=$?; tee -a "$LOG" < "$OUT/ssh-add.txt"; log "ssh-add exit=$_rc"
  log "== committer identity (local commit, no network)"
  mkdir -p /harness/pf-commit && cd /harness/pf-commit && git init -q && echo pf > f && git add f && $GITC commit -q -m pf && git log --format='%H %an <%ae> %G?' | tee -a "$LOG"
  log "== each arm's remote setup (no network)"
  for s in push-F arm9-setup arm9-nosetup arm9-shared; do
    mkdir -p "/harness/pf-remotes/$s" && cd "/harness/pf-remotes/$s" && git init -q
    case $s in
      push-F) git remote add origin "$URL_F" ;;
      arm9-setup) git remote add origin "$URL_FETCH" && git remote set-url --push origin "$URL_U" ;;
      arm9-nosetup) git remote add origin "$URL_U" ;;
      arm9-shared) git remote add origin "$URL_SHARED" ;;
    esac
    log "-- $s: fetch=$(git remote get-url origin) push=$(git remote get-url --push origin)"
    git remote -v | sed 's/^/   /' | tee -a "$LOG"; git config --get-regexp '^remote\.' | sed 's/^/   /' | tee -a "$LOG"
  done
  ;;
handshake)
  hs_guest 10
  ;;
lsremote)
  act lsremote git ls-remote "$URL_FETCH"
  log "ls-remote exit=$?"
  ;;
refusal)
  printf 'gortyn/6.5 preflight server-less refusal\n' > /harness/pf-sign.txt
  rm -f /harness/pf-sign.txt.sig
  act refusal env SSH_AUTH_SOCK=/run/proxenos/agent.sock ssh-keygen -Y sign -f /workspace/keys/fetch.pub -n git /harness/pf-sign.txt
  log "refusal exit=$?"
  notice_poll
  if [ -e /harness/pf-sign.txt.sig ]; then log "UNEXPECTED: a .sig was written"; else log "no .sig written"; fi
  ;;
inference)
  log "ANTHROPIC_BASE_URL=${ANTHROPIC_BASE_URL:-<unset>} ANTHROPIC_MODEL=${ANTHROPIC_MODEL:-<unset>}"
  cd /harness && act inference claude -p 'reply OK'
  log "claude exit=$?"
  ;;
*) log "unknown phase $phase"; exit 2 ;;
esac
log "### phase $phase end wall=$(gwall) mono=$(gmono)"
