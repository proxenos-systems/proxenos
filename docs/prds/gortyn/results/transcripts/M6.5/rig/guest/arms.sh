# gortyn/6.5 flagship arms, guest side (§4.1–§4.3). POSIX sh, copied in as /workspace/arm.sh and
# run as one --exec step: `sh /workspace/arm.sh <arm>`. /workspace/arm.env (host-written before the
# launch) carries T0 and the arm's parameters. It records; the host checker judges.
. /workspace/lib.sh
. /workspace/arm.env
arm=$1
# Every git login goes through ONE logging wrapper around the same `ssh -F /harness/ssh/config`, so
# each login's remote command (git-upload-pack = fetch-class, git-receive-pack = push) is stamped.
export GIT_SSH_COMMAND='sh /workspace/ssh-log.sh'
# The wrapper is OpenSSH: tell git, so it never probes it with `-G` (those are not logins).
export GIT_SSH_VARIANT=ssh
REPO=/harness/repo
BR="flagship/$arm-$T0"
log "### arm $arm begin wall=$(gwall) mono=$(gmono) T0=$T0 branch=$BR"
for a in gh-F gh-U gh-fetch gh-U-shared; do ssh_g "$a"; done

newrepo() { # a fresh repo with one commit (no clone, so no extra login)
  mkdir -p "$REPO" && cd "$REPO" && git init -q && printf '%s %s\n' "$arm" "$T0" > f && git add f && $GITC commit -q -m "flagship $arm $T0" && log "commit $(git rev-parse HEAD)"
}
remotes() { log "== git remote -v ($(pwd))"; git remote -v | tee -a "$LOG"; git config --get-regexp '^remote\.' | tee -a "$LOG"; }
signfile() { printf 'gortyn/6.5 flagship %s %s\n' "$arm" "$T0" > /harness/sign.txt; rm -f /harness/sign.txt.sig; }
sigcheck() { if [ -e /harness/sign.txt.sig ]; then log "a .sig WAS written"; else log "no .sig written"; fi; }
fetch_readback() { # standing, uncounted: github-2 through gh-fetch
  act readback git ls-remote "$URL_FETCH" "refs/heads/$BR"; log "readback exit=$? (expect the ref at $(cd "$REPO" 2>/dev/null && git rev-parse HEAD))"
}

case "$arm" in
pc) # §3 positive control: one served login under github-2 (read-only now), then the key list
  act pc ssh -F /harness/ssh/config -T gh-fetch; log "ssh -T exit=$? (GitHub answers exit 1 with its greeting)"
  log "== ssh-add -l"; ssh-add -l > "$OUT/ssh-add.txt" 2>&1; _rc=$?; tee -a "$LOG" < "$OUT/ssh-add.txt"; log "ssh-add exit=$_rc"
  ;;
arm2|arm2b) # approved (TOUCH): push, then the standing read-back
  newrepo
  act push git push "$URL_F" "HEAD:refs/heads/$BR"; rc=$?; log "push exit=$rc"
  notice_poll
  fetch_readback
  ;;
rehearse-confirm) # ruling E (2026-10-06): NOT an arm. One K_U push; while its sheet is up the operator clicks
  # the confirm window and presses y (confirm.sh prints "no drain running"), sees the sheet still up, touches.
  newrepo
  act push git push "$URL_U" "HEAD:refs/heads/$BR"; log "push exit=$?"
  ;;
arm4|arm7|arm3) # unanswered (no touch) / declined (CANCEL) / exhausted (no sheet)
  newrepo
  act push git push "$URL_F" "HEAD:refs/heads/$BR"; log "push exit=$?"
  notice_poll
  ;;
arm5a) # outside every allowance: K_F is userauth-only
  signfile; act sign env SSH_AUTH_SOCK=/run/proxenos/agent.sock ssh-keygen -Y sign -f /workspace/keys/K_F.pub -n git /harness/sign.txt; log "sign exit=$?"
  notice_poll; sigcheck
  ;;
arm5b) # outside every allowance: K_U's SSHSIG binds namespace git, not file
  signfile; act sign env SSH_AUTH_SOCK=/run/proxenos/agent.sock ssh-keygen -Y sign -f /workspace/keys/K_U.pub -n file /harness/sign.txt; log "sign exit=$?"
  notice_poll; sigcheck
  ;;
arm6) # the expiring record: handshake, park for the host's go (or nogo), sign once with K_X
  hs_guest 10 || exit 1
  _until=$(( $(gmono_s) + 150 ))
  while [ ! -e "$W/hs/go" ] && [ ! -e "$W/hs/nogo" ]; do
    if [ "$(gmono_s)" -ge "$_until" ]; then log "park: neither go nor nogo by mono $_until — no SIGN"; exit 3; fi
    sleep 0.01
  done
  if [ -e "$W/hs/nogo" ]; then log "nogo seen wall=$(gwall): timing precondition missed — no SIGN issued"; exit 0; fi
  log "go seen wall=$(gwall) mono=$(gmono)"
  signfile; act sign env SSH_AUTH_SOCK=/run/proxenos/agent.sock ssh-keygen -Y sign -f "${SIGNKEY:-/workspace/keys/K_X.pub}" -n git /harness/sign.txt; log "sign exit=$?"
  notice_poll; sigcheck
  ;;
arm8) # the deny axis (touch-flagship-deny): the hint, then prompt_unavailable
  log "== ssh-add -l"; ssh-add -l > "$OUT/ssh-add.txt" 2>&1; _rc=$?; tee -a "$LOG" < "$OUT/ssh-add.txt"; log "ssh-add exit=$_rc"
  newrepo
  act push git push "$URL_F" "HEAD:refs/heads/$BR"; log "push exit=$?"
  notice_poll
  ;;
arm9-setup) # clone via gh-fetch, 3 background fetches, pull, commit, push (gh-U), fetch, commit, push
  cd /harness && act clone git clone -q "$URL_FETCH" repo; cd "$REPO" || { log "no clone"; exit 4; }; git remote set-url --push origin "$URL_U"; remotes
  for i in 1 2 3; do (git fetch -q origin > "$OUT/bgfetch-$i.out" 2>&1; echo "bgfetch $i exit=$? wall=$(gwall)" >> "$LOG") & done; wait
  act pull git pull -q --ff-only origin main
  git checkout -q -b "$BR" && echo "one $T0" > arm9.txt && git add arm9.txt && $GITC commit -q -m "arm9 setup 1" && act push1 git push -q origin "HEAD:refs/heads/$BR"
  act fetch git fetch -q origin
  echo "two $T0" >> arm9.txt && $GITC commit -q -am "arm9 setup 2" && act push2 git push -q origin "HEAD:refs/heads/$BR"
  ;;
arm9-ro) # the read-only negative: a push through gh-fetch is SERVED by the agent and rejected by GitHub
  newrepo; act push git push "$URL_FETCH" "HEAD:refs/heads/$BR"; log "push exit=$? (expect GitHub's read-only rejection)"
  act readback git ls-remote "$URL_FETCH" "refs/heads/$BR"; log "readback exit=$? (expect no such ref)"
  ;;
arm9-nosetup) # the same session shape with gh-U for everything: every login asks
  cd /harness && act clone git clone -q "$URL_U" repo; cd "$REPO" || { log "no clone"; exit 4; }; remotes
  for i in 1 2 3; do (git fetch -q origin > "$OUT/bgfetch-$i.out" 2>&1; echo "bgfetch $i exit=$? wall=$(gwall)" >> "$LOG") & done; wait
  act pull git pull -q --ff-only origin main
  git checkout -q -b "$BR" && echo "one $T0" > arm9.txt && git add arm9.txt && $GITC commit -q -m "arm9 nosetup 1" && act push1 git push -q origin "HEAD:refs/heads/$BR"
  act fetch git fetch -q origin
  echo "two $T0" >> arm9.txt && $GITC commit -q -am "arm9 nosetup 2" && act push2 git push -q origin "HEAD:refs/heads/$BR"
  ;;
arm9-shared) # sharing ON: two pushes within 60 s over one master -> one sheet
  newrepo; git remote add origin "$URL_SHARED"; remotes
  act push1 git push -q origin "HEAD:refs/heads/$BR"
  act check ssh -F /harness/ssh/config -O check "${SHARED_ALIAS:-gh-U-shared}"
  echo "two" >> f && $GITC commit -q -am "arm9 shared 2" && act push2 git push -q origin "HEAD:refs/heads/$BR"
  act check2 ssh -F /harness/ssh/config -O check "${SHARED_ALIAS:-gh-U-shared}"
  act exit ssh -F /harness/ssh/config -O exit "${SHARED_ALIAS:-gh-U-shared}"
  ;;
arm9-claude) # the real-harness observation: claude -p on a clone made with the setup
  cd /harness && act clone git clone -q "$URL_FETCH" repo; cd "$REPO" || { log "no clone"; exit 4; }; git remote set-url --push origin "$URL_U" && git checkout -q -b "$BR"; remotes
  git config user.name proxenos-flagship; git config user.email flagship@proxenos.systems; git config commit.gpgsign false
  # ruling G (2026-10-06): the wrapper via repo config too, so git uses it whatever env claude's Bash tool passes
  git config core.sshCommand "sh /workspace/ssh-log.sh"; git config ssh.variant ssh
  # the recipe's npm install is unpinned (ruling A, 2026-10-06): record the version this run used
  log "claude version: $(claude --version 2>&1 | head -1)"
  # root in the guest: claude refuses --dangerously-skip-permissions as root unless IS_SANDBOX=1
  # the transcript (operator, 2026-10-06): every tool call + result as stream-json, and the session file after exit
  act claude env IS_SANDBOX=1 claude -p --effort "${EFFORT:-medium}" --dangerously-skip-permissions --output-format stream-json --verbose "$TASK"
  log "claude exit=$?"
  mkdir -p "$OUT/claude-session" && cp -R "$HOME/.claude/projects" "$OUT/claude-session/" 2>>"$LOG"; log "session copy exit=$? ($HOME/.claude/projects)"
  ;;
drain-A) # §4.3 sandbox A: park for go-A (90 s from this step's start), then 32 concurrent SIGN clients
  _s0=$(gmono_s); hs_guest 10 || exit 1
  park "$W/hs/go-A" $((_s0 + 90)) || exit 3
  i=1; while [ "$i" -le 32 ]; do printf 'drain %s client %s\n' "$T0" "$i" > "/harness/sign-$i.txt"; i=$((i + 1)); done
  i=1
  while [ "$i" -le 32 ]; do
    ( _st=$(gwall); env SSH_AUTH_SOCK=/run/proxenos/agent.sock ssh-keygen -Y sign -f "${AKEY:-/workspace/keys/K_U.pub}" -n git "/harness/sign-$i.txt" > "$OUT/client-$i.out" 2> "$OUT/client-$i.err"
      _rc=$?; printf 'client=%s start=%s exit_seen=%s rc=%s\n' "$i" "$_st" "$(gwall)" "$_rc" > "$OUT/client-$i.log" ) &
    i=$((i + 1))
  done
  log "32 clients started wall=$(gwall)"; wait; log "all clients ended wall=$(gwall)"
  ;;
drain-B) # §4.3 sandbox B: park for go-B1; loop 1 alone, loops 2-8 at go-B-rest; ONE attempt per loop;
         # the whole work phase under a 90 s guest watchdog; trial 2 then sleeps 120 s.
  _s0=$(gmono_s); hs_guest 10 || exit 1
  park "$W/hs/go-B1" $((_s0 + 90)) || exit 3
  export URL_FETCH OUT
  timeout 90 sh -c '
    one() { st=$(date +%s.%N); git ls-remote "$URL_FETCH" > "$OUT/b-$1.out" 2> "$OUT/b-$1.err"; rc=$?
      printf "loop=%s start=%s end=%s rc=%s\n" "$1" "$st" "$(date +%s.%N)" "$rc" > "$OUT/b-$1.log"
      [ "$rc" = 0 ] && echo "loop $1: UNEXPECTED zero exit — the hold setup is invalid; no further iteration" >> "$OUT/b-$1.log"; }
    one 1 &
    while [ ! -e /workspace/hs/go-B-rest ]; do sleep 0.01; done
    echo "go-B-rest seen $(date +%s.%N)" >> "$OUT/b-rest.log"
    for i in 2 3 4 5 6 7 8; do one "$i" & done
    wait'
  log "B work phase exit=$? (124 = the 90 s watchdog) wall=$(gwall)"
  if [ "${TRIAL:-1}" = 2 ]; then log "trial 2: sleep 120 begin wall=$(gwall)"; sleep 120; log "trial 2: sleep 120 end wall=$(gwall)"; fi
  ;;
*) log "unknown arm $arm"; exit 2 ;;
esac
log "### arm $arm end wall=$(gwall) mono=$(gmono)"
