#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# S3 guest driver: one stage per `recipe launch --exec` step, as s2.sh. Each
# stage logs to $OUT/<stage>.log, appends `STAGE <name> <PASS|FAIL> <secs>` to
# $OUT/stages.txt, and samples the guest every 5 s into $OUT/<stage>.cpu
# (epoch, the /proc/stat cpu line, loadavg, MemAvailable kB, /harness and
# /workspace used kB) so CPU and disk growth are read per stage. Idempotent;
# nothing is deleted to reset.
set -u
OUT=${OUT:-/workspace/.hermes-daily/s3-out}
P=/workspace/.hermes-daily/s3-prompts
mkdir -p "$OUT"

stage() {  # stage <name> <shell snippet>
  name=$1; shift; t0=$(date +%s)
  (while :; do
    echo "$(date +%s) $(head -1 /proc/stat) | $(cut -d' ' -f1-3 /proc/loadavg) | $(awk '/MemAvailable/ {print $2}' /proc/meminfo) | $(df -k /harness /workspace | awk 'NR>1 {printf "%s ", $3}')"
    sleep 5
  done) >"$OUT/$name.cpu" 2>/dev/null &
  sampler=$!
  if sh -c "$1" >"$OUT/$name.log" 2>&1; then r=PASS; else r=FAIL; fi
  kill "$sampler" 2>/dev/null
  line="STAGE $name $r $(( $(date +%s) - t0 )) $(date -u +%FT%TZ)"
  echo "$line" >>"$OUT/stages.txt"; echo "$line"; tail -n 40 "$OUT/$name.log" | cut -c1-400
  [ "$r" = PASS ]
}

# hermes -z with a prompt file; $1 is the prompt's basename.
hz() { echo "cd /workspace && hermes -z \"\$(cat $P/$1)\" --yolo"; }

case "$1" in
ddgs) stage 01-ddgs '
  set -e
  uv=/harness/.hermes/bin/uv
  $uv pip install --python /harness/hermes-agent/venv/bin/python ddgs
  /harness/hermes-agent/venv/bin/python -c "import ddgs; print(\"ddgs\", ddgs.__version__)"
  curl -sS -m 15 https://api.github.com/rate_limit | head -c 600; echo' ;;

# One query per ddgs text engine, outside Hermes: which engines this egress
# list lets through. Hermes itself uses backend="auto" (all of them, shuffled).
ddgs-engines) stage 02-ddgs-engines '
  /harness/hermes-agent/venv/bin/python - <<"EOF"
import time
from ddgs import DDGS
for b in ["duckduckgo", "bing", "brave", "google", "mojeek", "yahoo", "yandex", "wikipedia", "auto"]:
    t = time.time()
    try:
        r = DDGS(timeout=10).text("rust command line tool crate github", max_results=5, backend=b)
        hrefs = [h.get("href") for h in r][:2]
        print(f"{b:11} ok   {len(r)} hits {time.time()-t:5.1f}s {hrefs}")
    except Exception as e:
        print(f"{b:11} FAIL {time.time()-t:5.1f}s {type(e).__name__}: {str(e)[:160]}")
EOF' ;;

# backend="auto" (Hermes's call) five times, with ddgs's per-engine log: does
# it fall through the denied engines to the one this egress list allows?
ddgs-auto) stage 02b-ddgs-auto '
  /harness/hermes-agent/venv/bin/python - <<"EOF"
import logging, time
logging.basicConfig(level=logging.INFO, format="%(name)s %(message)s")
for n in ("httpx", "primp", "httpcore"): logging.getLogger(n).setLevel(logging.WARNING)
from ddgs import DDGS
for i in range(5):
    t = time.time()
    try:
        r = DDGS(timeout=10).text("rust parsing library github tests", max_results=5)
        print(f"auto#{i} ok {len(r)} hits {time.time()-t:5.1f}s")
    except Exception as e:
        print(f"auto#{i} FAIL {time.time()-t:5.1f}s {type(e).__name__}: {str(e)[:200]}")
EOF' ;;

children-*) n=${1#children-}; stage "03-children-$n" "
  set -e
  hermes config set delegation.max_concurrent_children $n
  grep -A4 '^delegation:' /harness/.hermes/config.yaml" ;;

worktree-*) v=${1#worktree-}; stage "03-worktree-$v" "
  set -e
  hermes config set delegation.worktree_isolation $v
  grep -A5 '^delegation:' /harness/.hermes/config.yaml" ;;

# Hermes's web tools on Exa's keyless tier: one egress host (mcp.exa.ai), and
# unlike ddgs it extracts as well as searches. The probe line re-checks limits
# after the recipe save.
web-exa) stage 04-web-exa '
  set -e
  nproc; head -1 /proc/meminfo
  hermes config set web.backend exa
  grep -A3 "^web:" /harness/.hermes/config.yaml' ;;
web-check) stage 05-web-check "$(hz prompt-web-check.txt)" ;;

# The same prompts in Hermes's interactive CLI, in a tmux session the operator
# joins with `sandbox attach <id> --tmux=hermes` (the AVF socket path attach
# uses). The prompt goes in as one bracketed paste, so its newlines don't
# submit early. The step then waits for Hermes to exit (`/exit`), which keeps
# the launching session, and with it the sandbox's egress, alive. PATH gains
# the userland toolchain: S3's TUI terminal lacked it where `-z`'s had it.
tui-*) p=${1#tui-}; stage "40-tui-$p" "
  set -e
  T='tmux -u -S /run/proxenos-tmux-hermes.sock'
  \$T new-session -d -s hermes -x 220 -y 55 'cd /workspace && PATH=/harness/.cargo/bin:/harness/bin:\$PATH hermes --yolo'
  sleep 8
  \$T load-buffer -b prompt $P/prompt-$p.txt
  \$T paste-buffer -p -d -b prompt -t hermes
  sleep 1; \$T send-keys -t hermes Enter
  while \$T has-session -t hermes 2>/dev/null; do sleep 10; done
  echo hermes-exited" ;;

research) stage 10-research "$(hz prompt-research.txt)" ;;
fanout-a) stage 20-fanout-a "$(hz prompt-fanout-a.txt)" ;;  # repos-a.txt, child-goal.txt
fanout-b) stage 21-fanout-b "$(hz prompt-fanout-b.txt)" ;;
serial) stage 22-serial "$(hz prompt-serial.txt)" ;;
coding) stage 30-coding "$(hz prompt-coding.txt)" ;;

du) stage 90-du 'du -sh /workspace/targets/* /workspace/panoptest/target /harness/.cargo/registry 2>/dev/null; df -h /harness; ls -d /harness/panoptest-prov-* 2>/dev/null | wc -l' ;;

*) echo "unknown stage: $1" >&2; exit 2 ;;
esac
