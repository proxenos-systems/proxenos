#!/usr/bin/env bash
# rr-bun-bump — mjolnir batch, step 1 of 2, v3: STAGE (runs on mac-dev; writes on mjolnir ONLY inside the one new
# folder C:\Users\Public\proxenos-bun-bump, which it creates and refuses to reuse). Unlike v1 it copies ONLY the
# .ps1 that runs (mjolnir-bunbump-v4.ps1).
#   mjolnir-bunbump-stage-v3.sh <head sha>
# Needs the odin batch's output (the Windows guest's bzImage and rootdisk.vhdx under
# odin-dev:~/fleet/proxenos-bun-bump/out-<short>/win/unpacked/); they pass odin -> mac-dev scratch -> mjolnir.
# Live seat untouched: never names C:\Users\dustin\proxenos-seat, never starts/stops a task, service or process,
# never touches the helper under C:\Users\Public\proxenos-rr-hcs. The single mkdir needs no deadline.
set -euo pipefail
head="${1:?usage: mjolnir-bunbump-stage-v3.sh <full head sha>}"
[[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "head must be a full 40-hex sha" >&2; exit 2; }
short="${head:0:8}"
repo=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump
cd "$repo"
test "$(git rev-parse origin/chore/bun-bump)" = "$head" || { echo "origin/chore/bun-bump is not $head" >&2; exit 1; }
scratch="$(mktemp -d /private/tmp/claude-501/bunbump-mjolnir-XXXXXX)"
scp -q "odin-dev:fleet/proxenos-bun-bump/out-$short/win/unpacked/bzImage" "odin-dev:fleet/proxenos-bun-bump/out-$short/win/unpacked/rootdisk.vhdx" "$scratch/"
git archive --format=zip -o "$scratch/src.zip" "$head"
( cd "$scratch" && shasum -a 256 bzImage rootdisk.vhdx src.zip | tee SHA256SUMS )
tools/fleet/win-pwsh -c '
$d = "C:\Users\Public\proxenos-bun-bump"
if (Test-Path $d) { throw "$d already exists; refusing" }
New-Item -ItemType Directory -Path $d, "$d\guest", "$d\tmp" | Out-Null
Write-Output "created $d"'
scp -q "$scratch/bzImage" "$scratch/rootdisk.vhdx" "mjolnir:C:/Users/Public/proxenos-bun-bump/guest/"
scp -q "$scratch/src.zip" "mjolnir:C:/Users/Public/proxenos-bun-bump/src.zip"
scp -q "$(dirname "$0")/mjolnir-bunbump-v4.ps1" "mjolnir:C:/Users/Public/proxenos-bun-bump/mjolnir-bunbump-v4.ps1"
echo "staged. After the arbiter's read and the coordinator's token, run (a Mac-side timeout, if any, must exceed 2400+120+300 s; use >= 3000 s):"
echo "  tools/fleet/win-pwsh -c 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\\Users\\Public\\proxenos-bun-bump\\mjolnir-bunbump-v4.ps1'"
echo "scratch dir on mac-dev: $scratch (hashes in SHA256SUMS; compare with odin's sha256sum lines)"
