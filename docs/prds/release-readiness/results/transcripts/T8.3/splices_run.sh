#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Usage: run.sh BASE|S1|S2...  (each splice applied, run, restored from saved copies)
set -u
W=/Users/dustin/workspace/proxenos/.claude/worktrees/rr-t8-b2-splice2
D=/private/tmp/claude-501/-Users-dustin-workspace-proxenos/e29a0b2e-7112-45a6-b135-a91d0bb33a77/scratchpad/splice2
cd "$W"
FILES="crates/proxenos-mesh-cert/src/lib.rs crates/proxenos-mesh/src/supervisor.rs crates/proxenos-kernel/src/grant_plane.rs"
run_cmd() {
  case "$1" in
    A) cargo nextest run -p proxenos-mesh-cert --no-fail-fast ;;
    B) cargo nextest run -p proxenos-mesh --features mesh --no-fail-fast -E 'test(/heal|ceiling_drop|non_ceiling|mesh_status_renders/)' ;;
    C) cargo nextest run -p proxenos-daemon --no-fail-fast -E 'test(/an_aging_set_records_one_advisory_row/)' ;;
  esac
}
for s in "$@"; do
  test -z "$(git status --short)" || { echo "DIRTY before $s"; git status --short; exit 1; }
  mkdir -p "$D/orig.$s"
  for f in $FILES; do cp "$f" "$D/orig.$s/$(basename "$f")"; done
  restore() {
    cp "$D/orig.$s/lib.rs" crates/proxenos-mesh-cert/src/lib.rs
    cp "$D/orig.$s/supervisor.rs" crates/proxenos-mesh/src/supervisor.rs
    cp "$D/orig.$s/grant_plane.rs" crates/proxenos-kernel/src/grant_plane.rs
  }
  trap restore EXIT
  case "$s" in
    BASE) cmds="A B C" ;;
    S1|S2|S3|S4|S5|S6|S7|S8|S9|S10) cmds="A" ;;
    S18|S18L) cmds="C" ;;
    *) cmds="B" ;;
  esac
  if [ "$s" != BASE ]; then
    python3 -I "$D/apply.py" "$s" || { restore; exit 1; }
    git diff > "$D/$s.diff"
  fi
  for c in $cmds; do
    run_cmd "$c" > "$D/$s.$c.log" 2>&1; echo "$s $c exit=$?"
    grep -E "^\s+(FAIL|TIMEOUT|SIGSEGV|SIGABRT)|Summary|^error(\[|:)" "$D/$s.$c.log" | sort -u | head -40
  done
  restore
  trap - EXIT
  for f in $(git ls-files --others --exclude-standard); do mkdir -p "$D/moved.$s"; mv "$f" "$D/moved.$s/$(basename "$f")"; echo "moved untracked $f"; done
  if [ -z "$(git status --short)" ]; then echo "$s reverted clean"; else echo "$s NOT CLEAN"; git status --short; exit 1; fi
done
