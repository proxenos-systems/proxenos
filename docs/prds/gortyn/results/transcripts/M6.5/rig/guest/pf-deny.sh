# gortyn/6.5 preflight (§4.0), touch-flagship-deny launch: reads only, zero SIGNs.
. /workspace/lib.sh
log "### phase facts begin wall=$(gwall) mono=$(gmono)"
uname -a | tee -a "$LOG"; id | tee -a "$LOG"; log "HOME=$HOME SSH_AUTH_SOCK=${SSH_AUTH_SOCK:-<unset>}"
log "== /run/proxenos"; ls -la /run/proxenos/ 2>&1 | tee -a "$LOG"
if [ -e "$NOTICE" ]; then log "notice at create: $(cat "$NOTICE")"; else log "notice at create: <absent>"; fi
for a in gh-F gh-fetch; do ssh_g "$a"; done
log "== ssh-add -l"; ssh-add -l > "$OUT/ssh-add.txt" 2>&1; _rc=$?; tee -a "$LOG" < "$OUT/ssh-add.txt"; log "ssh-add exit=$_rc"
log "### phase facts end wall=$(gwall) mono=$(gmono)"
