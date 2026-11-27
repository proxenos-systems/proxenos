#!/usr/bin/env bash
# rr-bun-bump — mjolnir console run, ssh step BEFORE (rr-bun-bump-mjolnir-console-1). Runs on mac-dev, elevated ssh
# side. Refuses if the console folder or the before-record exists; copies the console .ps1 into the OLD folder
# (C:\Users\Public\proxenos-bun-bump, where the operator's console line reads it) and prints its hash; records
# `hcsdiag list` compute-system ids to <old folder>\hcs.console.before. Writes nothing else.
set -euo pipefail
W=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump/tools/fleet/win-pwsh
B=/Users/dustin/workspace/proxenos/.claude/bun-bump-drafts/batches
"$W" -c '
if (Test-Path "C:\Users\Public\proxenos-bun-bump-console") { Write-Output "REFUSED: the console folder already exists"; exit 1 }
if (Test-Path "C:\Users\Public\proxenos-bun-bump\hcs.console.before") { Write-Output "REFUSED: hcs.console.before already exists"; exit 1 }
if (Test-Path "C:\Users\Public\proxenos-bun-bump\mjolnir-bunbump-console-v5.ps1") { Write-Output "REFUSED: the console .ps1 is already staged"; exit 1 }
Write-Output "preconditions OK"'
scp -q "$B/mjolnir-bunbump-console-v5.ps1" "mjolnir:C:/Users/Public/proxenos-bun-bump/mjolnir-bunbump-console-v5.ps1"
"$W" -c '
$ErrorActionPreference = "Continue"
$o = "C:\Users\Public\proxenos-bun-bump"
Write-Output ("console ps1: " + (Get-FileHash -Algorithm SHA256 "$o\mjolnir-bunbump-console-v5.ps1").Hash.ToLower())
$raw = & hcsdiag.exe list 2>&1; $e = $LASTEXITCODE
if ($e -ne 0) { Write-Output "hcsdiag list failed (exit $e)"; $raw | Out-String; exit 1 }
$ids = @($raw | Out-String | Select-String -Pattern "[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}" -AllMatches | ForEach-Object { $_.Matches } | ForEach-Object { $_.Value.ToLower() } | Sort-Object -Unique)
@("# hcsdiag list compute-system ids before the console run (a marker line keeps an empty list a recorded list)") + $ids | Set-Content "$o\hcs.console.before"
Write-Output "BEFORE: $($ids.Count) compute system(s) in hcsdiag list"
$ids | ForEach-Object { Write-Output "  $_" }
Write-Output "$(Get-Date -Format o) before-step done"'
