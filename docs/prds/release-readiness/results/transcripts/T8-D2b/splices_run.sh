#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Usage: splices_run.sh BASE|S1|R1|...  (each splice applied, run, restored from saved copies)
set -u
W=/Users/dustin/workspace/proxenos/.claude/worktrees/rr-t8-d2b-splice
D=$W/.claude/run2/logs
OUT=$W/.claude/run2/splices-5f8ebe69.jsonl
APPLY=$W/.claude/run2/splices_apply.py
cd "$W"
HEAD=$(git rev-parse HEAD)
FILES="crates/proxenos-mesh/src/supervisor.rs crates/proxenos-agora/src/store.rs crates/proxenos-agora/src/slots.rs crates/proxenos-agora/src/lib.rs"
CMD_A="cargo nextest run -p proxenos-mesh --features mesh --no-fail-fast"
CMD_B="cargo nextest run -p proxenos-agora --no-fail-fast"
for s in "$@"; do
  git diff --quiet || { echo "DIRTY before $s"; git status --short; exit 1; }
  mkdir -p "$D/orig.$s"
  for f in $FILES; do cp "$f" "$D/orig.$s/$(basename "$f")"; done
  restore() {
    cp "$D/orig.$s/supervisor.rs" crates/proxenos-mesh/src/supervisor.rs
    cp "$D/orig.$s/store.rs" crates/proxenos-agora/src/store.rs
    cp "$D/orig.$s/slots.rs" crates/proxenos-agora/src/slots.rs
    cp "$D/orig.$s/lib.rs" crates/proxenos-agora/src/lib.rs
  }
  trap restore EXIT
  case "$s" in
    BASE) cmds="A B" ;;
    S*) cmds="A" ;;
    *) cmds="B" ;;
  esac
  if [ "$s" != BASE ]; then
    python3 -I "$APPLY" "$s" || { restore; exit 1; }
    git diff > "$D/$s.diff"
  fi
  for c in $cmds; do
    if [ "$c" = A ]; then cmd=$CMD_A; else cmd=$CMD_B; fi
    $cmd > "$D/$s.$c.log" 2>&1; rc=$?
    echo "$s $c exit=$rc"
    id=$s; [ "$s" = BASE ] && id=BASE
    if [ "$s" = BASE ]; then
      python3 -I "$W/.claude/run2/splices_record.py" "BASE" "$D/$s.$c.log" "$cmd" "$rc" "$HEAD" "$W/.claude/run2/baseline-5f8ebe69.jsonl" "$APPLY"
    else
      python3 -I "$W/.claude/run2/splices_record.py" "$s" "$D/$s.$c.log" "$cmd" "$rc" "$HEAD" "$OUT" "$APPLY"
    fi
  done
  restore
  trap - EXIT
  # A killed proptest writes a regression seed file; move it out (never rm).
  for f in $(git ls-files --others --exclude-standard); do mkdir -p "$D/moved.$s"; mv "$f" "$D/moved.$s/"; echo "moved untracked $f"; done
  if git diff --quiet && [ -z "$(git status --short)" ]; then echo "$s reverted clean"; else echo "$s NOT CLEAN"; git status --short; exit 1; fi
done
