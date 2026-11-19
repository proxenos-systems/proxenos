#!/usr/bin/env bash
# rr-bun-bump — mjolnir console run, ssh step AFTER (rr-bun-bump-mjolnir-console-1). Runs on mac-dev, elevated ssh
# side, after the operator's console run has ended. Read-only on mjolnir: compares `hcsdiag list` with
# hcs.console.before (a compute system not present before FAILS), lists any process naming the console folder
# (elevated view), and hashes the console folder's top-level files. The console transcript is then read with a
# separate read-only Get-Content.
set -euo pipefail
W=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump/tools/fleet/win-pwsh
"$W" -c '
$ErrorActionPreference = "Continue"
$o = "C:\Users\Public\proxenos-bun-bump"; $c = "C:\Users\Public\proxenos-bun-bump-console"
if (-not (Test-Path "$o\hcs.console.before")) { Write-Output "no hcs.console.before: the before step did not run"; exit 1 }
$before = @(Get-Content "$o\hcs.console.before" | Where-Object { $_ -match "^[0-9a-f]{8}-" })
$raw = & hcsdiag.exe list 2>&1; $e = $LASTEXITCODE
if ($e -ne 0) { Write-Output "hcsdiag list failed (exit $e)"; $raw | Out-String; exit 1 }
$now = @($raw | Out-String | Select-String -Pattern "[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}" -AllMatches | ForEach-Object { $_.Matches } | ForEach-Object { $_.Value.ToLower() } | Sort-Object -Unique)
$new = @($now | Where-Object { $before -notcontains $_ })
$ok = $true
if ($new.Count -gt 0) { $ok = $false; Write-Output "END-STATE FAIL (HCS): compute system(s) not present before the console run:"; $new | ForEach-Object { Write-Output "  $_" } }
else { Write-Output "END-STATE OK (HCS): no compute system that was not present before the console run ($($before.Count) before, $($now.Count) now)" }
$procs = @(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*proxenos-bun-bump-console*" })
if ($procs.Count -gt 0) { $ok = $false; Write-Output "END-STATE FAIL: processes naming the console folder:"; $procs | ForEach-Object { Write-Output "  PID $($_.ProcessId) $($_.Name) $($_.CommandLine)" } }
else { Write-Output "END-STATE OK: no process names $c" }
if (Test-Path $c) {
  Write-Output ("console folder owner: " + (Get-Acl $c).Owner)
  Get-ChildItem $c -File | Get-FileHash -Algorithm SHA256 | ForEach-Object { Write-Output ("{0}  {1}" -f $_.Hash.ToLower(), $_.Path) }
} else { Write-Output "console folder absent" }
Write-Output "$(Get-Date -Format o) after-step done: $(if ($ok) { "OK" } else { "FAIL" })"
if (-not $ok) { exit 1 }'
