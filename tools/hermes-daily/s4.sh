#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# S4 guest driver: one stage per `recipe launch --exec` step, as s3.sh. Each
# stage logs to $OUT/<stage>.log, appends `STAGE <name> <PASS|FAIL> <secs>` to
# $OUT/stages.txt, and samples the guest every 5 s into $OUT/<stage>.cpu:
# epoch, the /proc/stat cpu line, loadavg, MemAvailable kB, /harness,
# /workspace and /run used kB, and the zombie count (future/0192: PID 1 never
# reaps adopted orphans, so a group kill leaves them for the sandbox's life).
# Each stage also runs s4-watchdog.py, which never forks and kills every
# process but PID 1 on a runaway (run B's fork bomb). Idempotent; nothing is
# deleted to reset.
set -u
OUT=${OUT:-/workspace/.hermes-daily/s4-out}
P=/workspace/.hermes-daily/s4-prompts
mkdir -p "$OUT"

# State `Z` is the field after the last `)` of /proc/<pid>/stat (comm may hold
# spaces or parens).
zombies() { cat /proc/[0-9]*/stat 2>/dev/null | sed 's/.*) //' | cut -c1 | grep -c Z; }

stage() {  # stage <name> <shell snippet>
  name=$1; shift; t0=$(date +%s)
  (while :; do
    echo "$(date +%s) $(head -1 /proc/stat) | $(cut -d' ' -f1-3 /proc/loadavg) | $(awk '/MemAvailable/ {print $2}' /proc/meminfo) | $(df -k /harness /workspace /run | awk 'NR>1 {printf "%s ", $3}')| z=$(zombies)"
    sleep 5
  done) >"$OUT/$name.cpu" 2>/dev/null &
  sampler=$!
  /harness/hermes-agent/venv/bin/python /workspace/.hermes-daily/s4-watchdog.py "$OUT/watchdog.log" </dev/null >/dev/null 2>&1 &
  watchdog=$!
  if sh -c "$1" >"$OUT/$name.log" 2>&1; then r=PASS; else r=FAIL; fi
  kill "$sampler" "$watchdog" 2>/dev/null
  line="STAGE $name $r $(( $(date +%s) - t0 )) $(date -u +%FT%TZ)"
  echo "$line" >>"$OUT/stages.txt"; echo "$line"; tail -n 40 "$OUT/$name.log" | cut -c1-400
  [ "$r" = PASS ]
}

# hermes -z on a prompt file; $1 is the prompt's basename, $2 (optional)
# replaces the word LIST in it (the mutants prompt names its list that way).
hz() { echo "cd /workspace && hermes -z \"\$(sed 's/LIST/${2:-LIST}/g' $P/$1)\" --yolo"; }

case "$1" in
# The recipe env this session asked for (TMPDIR on the /run tmpfs, LANG), the
# AF_UNIX bind execute_code needs, and the mutants scratch dir on virtio-fs
# (cargo-mutants builds in a copy under TMPDIR, and /run is noexec).
setup) stage 00-setup '
  echo "TMPDIR=${TMPDIR:-unset} LANG=${LANG:-unset} LC_ALL=${LC_ALL:-unset}"
  locale 2>&1 | head -3
  /harness/hermes-agent/venv/bin/python -c "
import os, socket, tempfile
d = tempfile.mkdtemp(); p = os.path.join(d, \"s\")
s = socket.socket(socket.AF_UNIX); s.bind(p); print(\"af_unix bind ok in\", d); s.close(); os.unlink(p); os.rmdir(d)"
  mkdir -p /harness/mutants-tmp && echo "mutants-tmp: $(ls -A /harness/mutants-tmp | wc -l) entries"
  cargo mutants --version; cargo nextest --version | head -1
  nproc; head -1 /proc/meminfo; df -h /run /harness | tail -2
  echo "zombies at start: $(cat /proc/[0-9]*/stat 2>/dev/null | sed "s/.*) //" | cut -c1 | grep -c Z)"
  grep -A4 "^delegation:" /harness/.hermes/config.yaml' ;;

iters-*) n=${1#iters-}; stage "03-iters-$n" "
  set -e
  hermes config set delegation.max_iterations $n
  grep -A4 '^delegation:' /harness/.hermes/config.yaml" ;;

children-*) n=${1#children-}; stage "03-children-$n" "
  set -e
  hermes config set delegation.max_concurrent_children $n
  grep -A4 '^delegation:' /harness/.hermes/config.yaml" ;;

sweep) stage 10-sweep "$(hz prompt-sweep.txt)" ;;            # repos-sweep.txt, sweep-goal.txt
openvmm) stage 30-openvmm "$(hz prompt-openvmm.txt)" ;;
mut-*) l=$1; stage "20-$l" "$(hz prompt-mutants.txt "$l")" ;;  # <list>.txt, mutants-goal.txt

# Run B's fork exhaustion, pinned without Hermes: argc's mutants in
# export_argc_variables only (both TIMEOUTs before the wedge were there), with
# the process count logged every second beside the watchdog. 15 min ceiling.
argc-repro) stage 25-argc-repro '
  (while :; do echo "$(date +%s) $(ls /proc | grep -c "^[0-9]")"; sleep 1; done) >/workspace/.hermes-daily/s4-out/argc-procs.txt 2>&1 &
  cd /workspace/targets/sigoden__argc
  TMPDIR=/harness/mutants-tmp CARGO_BUILD_JOBS=8 timeout 900 cargo mutants --test-tool=nextest --jobs 1 \
    -F export_argc_variables -o /workspace/.hermes-daily/s4-out/argc-repro -- -E "!test(misc::escape)"
  echo "cargo-mutants exit $?"' ;;

# After a restart or force-stop: does the next sandbox find the toolchain,
# CARGO_HOME, Hermes's sessions, and the run store as they were?
check) stage 85-check '
  echo "CARGO_HOME=${CARGO_HOME:-unset} RUSTUP_HOME=${RUSTUP_HOME:-unset}"
  cargo --version; cargo mutants --version; cargo nextest --version | head -1; hermes --version 2>&1 | head -1
  du -sh /harness/.cargo/registry 2>/dev/null
  hermes sessions list 2>&1 | head -8
  echo "zombies: $(cat /proc/[0-9]*/stat 2>/dev/null | sed "s/.*) //" | cut -c1 | grep -c Z)"' ;;

# Interactive hermes in the tmux session `sandbox attach <id> --tmux=hermes`
# joins, as s3.sh. tui-<p> pastes s4-prompts/prompt-<p>.txt; tui-bare starts
# hermes with no prompt (the operator types). Waits for `/exit`.
tui-*) p=${1#tui-}; stage "40-tui-$p" "
  set -e
  T='tmux -u -S /run/proxenos-tmux-hermes.sock'
  \$T new-session -d -s hermes -x 220 -y 55 'cd /workspace && PATH=/harness/.cargo/bin:/harness/bin:\$PATH hermes --yolo'
  sleep 8
  if [ '$p' != bare ]; then
    \$T load-buffer -b prompt $P/prompt-$p.txt
    \$T paste-buffer -p -d -b prompt -t hermes
    sleep 1; \$T send-keys -t hermes Enter
  fi
  while \$T has-session -t hermes 2>/dev/null; do sleep 10; done
  echo hermes-exited" ;;

# What a force-stop or restart left behind: panoptest's run store per target
# (state and verdict of the newest runs), the mutants scratch dir, zombies.
leftovers) stage 80-leftovers '
  for d in /workspace/targets/*/; do
    r=$d.panoptest/runs; [ -d "$r" ] || continue
    for run in $(ls -t "$r" | head -3); do
      printf "%s %s " "$(basename "$d")" "$run"
      cat "$r/$run"/*.json 2>/dev/null | tr -d "\n" | grep -o "\"\(state\|kind\|reason\)\": *\"[^\"]*\"" | tr "\n" " "; echo
    done
  done
  echo "mutants-tmp: $(ls -A /harness/mutants-tmp 2>/dev/null | wc -l) entries, $(du -sh /harness/mutants-tmp 2>/dev/null | cut -f1)"
  echo "zombies: $(cat /proc/[0-9]*/stat 2>/dev/null | sed "s/.*) //" | cut -c1 | grep -c Z)"' ;;

du) stage 90-du 'du -sh /workspace/targets/* /harness/mutants-tmp /harness/.cargo/registry 2>/dev/null; df -h /harness /run; echo "zombies: $(cat /proc/[0-9]*/stat 2>/dev/null | sed "s/.*) //" | cut -c1 | grep -c Z)"' ;;

*) echo "unknown stage: $1" >&2; exit 2 ;;
esac
