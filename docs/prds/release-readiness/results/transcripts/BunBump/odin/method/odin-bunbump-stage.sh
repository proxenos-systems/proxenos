#!/usr/bin/env bash
# rr-bun-bump — odin batch, step 1 of 2: STAGE (runs on mac-dev, light; no odin lock needed).
#   odin-bunbump-stage.sh <head sha>      # the PUSHED head of chore/bun-bump that CI accepted
# Writes on odin ONLY under ~/fleet/proxenos-bun-bump/ (a new dir; refuses if the tree dir exists).
# Reads nothing outside the repo on mac-dev. Touches no shared odin file.
set -euo pipefail
head="${1:?usage: odin-bunbump-stage.sh <full head sha>}"
[[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "head must be a full 40-hex sha" >&2; exit 2; }
short="${head:0:8}"
repo=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump
host=odin-dev           # the ssh alias the earlier odin legs used (EmudhraGuest/odin/method)
cd "$repo"
# The head must be exactly what is pushed and what CI accepted.
test "$(git rev-parse "$head")" = "$head"
test "$(git rev-parse origin/chore/bun-bump)" = "$head" || { echo "origin/chore/bun-bump is not $head" >&2; exit 1; }
dir='fleet/proxenos-bun-bump'
ssh "$host" "mkdir -p \$HOME/$dir && test ! -e \$HOME/$dir/tree-$short && mkdir \$HOME/$dir/tree-$short"
git archive "$head" | ssh "$host" "tar -x -C \$HOME/$dir/tree-$short"
scp -q "$(dirname "$0")/odin-bunbump-legs.sh" "$host:$dir/odin-bunbump-legs.sh"
ssh "$host" "cd \$HOME/$dir && sha256sum odin-bunbump-legs.sh && ls tree-$short | head -5 && cat tree-$short/.bun-version"
echo "staged $short on $host:~/$dir (tree-$short). Next, under the coordinator's token:"
echo "  ssh $host bash ~/$dir/odin-bunbump-legs.sh $head"
