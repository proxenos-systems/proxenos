#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# F-7 chain (Mac side): wait for each detached F-7 run, switch the helper identity (elevated), repeat; ALWAYS restore LocalSystem.
cd /Users/dustin/workspace/proxenos/.claude/worktrees/rr-harness-image-measure
W=tools/fleet/win-pwsh
waitrun() { until ssh -o ConnectTimeout=10 mjolnir "powershell -NoProfile -Command \"Select-String -Path C:\\Users\\Public\\proxenos-hi\\runs\\$1.out -Pattern ^EXIT -Quiet\"" 2>/dev/null | grep -q True; do sleep 10; done
  ssh mjolnir "powershell -NoProfile -Command \"Get-Content C:\\Users\\Public\\proxenos-hi\\runs\\$1.out\"" 2>/dev/null | LC_ALL=C tr -d '\r' | LC_ALL=C grep -E '^F7|LAUNCH|w5_unixsock|HH_FS |helper create|helper start|internal sandbox|EXIT' | LC_ALL=C sed 's/\x1b\[[0-9;]*m//g' | LC_ALL=C cut -c1-330; }
restore() { $W -c '& C:\Users\Public\proxenos-hi\runs\f7.ps1 -Phase restore' 2>&1 | LC_ALL=C sed 's/^/RESTORE /'; }
trap restore EXIT TERM INT HUP
$W -c '& C:\Users\Public\proxenos-hi\runs\f7.ps1 -Phase va' 2>&1 | LC_ALL=C sed 's/^/VA /'
$W -c '& C:\Users\Public\proxenos-hi\runs\start.ps1 -Name f7b-va -Script "C:/Users/Public/proxenos-hi/runs/m/phase-f7.sh va"'
waitrun f7b-va
$W -c '& C:\Users\Public\proxenos-hi\runs\f7.ps1 -Phase vag' 2>&1 | LC_ALL=C sed 's/^/VAG /'
$W -c '& C:\Users\Public\proxenos-hi\runs\start.ps1 -Name f7b-vag -Script "C:/Users/Public/proxenos-hi/runs/m/phase-f7.sh vag"'
waitrun f7b-vag
echo F7_CHAIN_DONE
