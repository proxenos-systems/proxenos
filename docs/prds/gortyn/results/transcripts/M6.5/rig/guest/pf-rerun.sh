# gortyn/6.5 preflight re-run (§4.0): the standing ls-remote (github-2, uncounted) after the first
# attempt's unanswered Bitwarden prompt, and claude -p with an explicit --effort after odin's
# qwen3.8-flash-next-vllm refused Claude Code 2.1.290's default effort "high". No refusal in this
# launch; spends nothing.
. /workspace/lib.sh
phase=$1
log "### phase $phase begin wall=$(gwall) mono=$(gmono)"
case "$phase" in
lsremote)
  log "== ssh-add -l"; ssh-add -l > "$OUT/ssh-add.txt" 2>&1; _rc=$?; tee -a "$LOG" < "$OUT/ssh-add.txt"; log "ssh-add exit=$_rc"
  act lsremote git ls-remote "$URL_FETCH"
  log "ls-remote exit=$?"
  ;;
inference)
  log "ANTHROPIC_BASE_URL=${ANTHROPIC_BASE_URL:-<unset>} ANTHROPIC_MODEL=${ANTHROPIC_MODEL:-<unset>}"
  claude --version 2>&1 | tee -a "$LOG"
  cd /harness && act inference claude -p --effort medium 'reply OK'
  log "claude exit=$?"
  ;;
*) log "unknown phase $phase"; exit 2 ;;
esac
log "### phase $phase end wall=$(gwall) mono=$(gmono)"
