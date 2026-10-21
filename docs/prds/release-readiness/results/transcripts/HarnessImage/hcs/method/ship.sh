#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# ship.sh <sha>: git archive the splice at <sha> -> mjolnir src\<sha>, build with the guest, stage bin\<sha>.
set -eu
sha=$1; S=/private/tmp/claude-501/-Users-dustin-workspace-proxenos--claude-worktrees-rr-harness-image-measure/0b7be21e-94f6-4c95-8d07-550b6d70844c/scratchpad
W=/Users/dustin/workspace/proxenos/.claude/worktrees/rr-harness-image-measure
git -C /Users/dustin/workspace/proxenos/.claude/worktrees/rr-harness-image-hcs-splice archive --format=tar -o "$S/src-$sha.tar" "$sha"
scp -q "$S/src-$sha.tar" "mjolnir:C:/Users/Public/proxenos-hi/src-$sha.tar"
"$W/tools/fleet/win-pwsh" -c "New-Item -ItemType Directory -Force C:\Users\Public\proxenos-hi\src\\$sha | Out-Null; tar -xf C:\Users\Public\proxenos-hi\src-$sha.tar -C C:\Users\Public\proxenos-hi\src\\$sha"
ssh mjolnir "powershell -NoProfile -ExecutionPolicy Bypass -File C:\Users\Public\proxenos-hi\runs\build.ps1 -Src $sha -Guest C:\Users\Public\proxenos-hi\guest\proxenos-windows-guest-${GUEST:-72d611a7}.tar.zst" 2>&1 | grep -E '^error|-->|BUILD rc|Finished' | tail -4
"$W/tools/fleet/win-pwsh" -c "\$b='C:\Users\Public\proxenos-hi\bin\\$sha'; New-Item -ItemType Directory -Force \$b | Out-Null; Copy-Item C:\Users\Public\proxenos-hi\target\release\proxd.exe,C:\Users\Public\proxenos-hi\target\release\proxenos-test-client.exe \$b; Get-ChildItem \$b | ForEach-Object { \$_.Name + ' ' + (Get-FileHash \$_.FullName).Hash.Substring(0,16) }"
