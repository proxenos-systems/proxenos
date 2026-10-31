#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# rr-t8-b3: stage the FINAL head on odin and start the 3 × 2 h fuzz runs under
# odin's fleet lock, detached. Run from the worktree, on a clean tree at FINAL.
set -euo pipefail
HOST=odin-dev
TREE=fleet/proxenos-rr-t8-b3
OUT=fleet/rr-t8-b3-fuzz-out
HERE="$(cd "$(dirname "$0")" && pwd)"
FINAL="${1:?usage: odin-fuzz-launch.sh <FINAL sha>}"
[ "$(git rev-parse HEAD)" = "$(git rev-parse "$FINAL")" ] || { echo "HEAD is not $FINAL"; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "tree not clean"; exit 1; }
RSYNC=/opt/homebrew/bin/rsync; [ -x "$RSYNC" ] || RSYNC=rsync
# A throwaway OUT dir per launch: never reuse an earlier run's corpus.
ssh "$HOST" "mkdir -p $TREE && test ! -e $OUT" || { echo "$OUT exists on odin: move it aside first"; exit 1; }
"$RSYNC" -az --delete --checksum --filter=':- .gitignore' \
  --exclude '.git' --exclude 'target/' --exclude 'third_party/*/target/' --exclude 'app/src-tauri/gen' \
  ./ "$HOST:$TREE/"
ssh "$HOST" "mkdir -p $OUT && echo $(git rev-parse --short=8 HEAD) > $OUT/HEAD && cd $TREE && find . -name target -type d -prune -o -type f -print0 | xargs -0 touch"
scp -q "$HERE/odin-fuzz.sh" "$HOST:fleet/rr-t8-b3-fuzz.sh"
ssh "$HOST" "(cd $TREE && nohup tools/fleet/fleet-lock.sh --wait 0 --eta 150 --name 'rr-t8-b3 #789 fuzz 3x2h' -- bash \$HOME/fleet/rr-t8-b3-fuzz.sh > \$HOME/$OUT/run.log 2>&1 </dev/null &); echo started"
