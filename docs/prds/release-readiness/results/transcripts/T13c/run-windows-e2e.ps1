# owed/release-readiness/t13/03, the Windows killed-CLI end to end (PR #699: 19898b24 + the round-2 review fixes).
# Run from mjolnir's CONSOLE (proxd's startup doctor needs a DPAPI-capable logon):
#   powershell -ExecutionPolicy Bypass -File C:\Users\Public\proxenos-rr-exec\run-windows-e2e.ps1
# Uses the installed proxenos-hcs-helper service; writes only in this folder.
$ErrorActionPreference = 'Stop'
$r = 'C:\Users\Public\proxenos-rr-exec'
$log = "$r\windows-e2e.log"
# The same env as the build, so cargo does not rebuild with an empty guest.
$env:CARGO_TARGET_DIR = "$r\target"
$env:PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE = "$r\guest\proxenos-windows-guest.tar.zst"
$env:PROXENOS_RUN_WINDOWS_DAEMON_E2E = '1'
$env:PROXENOS_E2E_USE_INSTALLED_HELPER = '1'
"started $(Get-Date -Format o) user=$env:USERNAME session=$((Get-Process -Id $PID).SessionId)" | Set-Content $log
Set-Location "$r\src-19898b24"
cmd /c "cargo test -p proxenos-daemon --test integration windows_daemon_killed_cli_closes_its_session -- --nocapture >> $log 2>&1"
$rc = $LASTEXITCODE
"exit=$rc finished $(Get-Date -Format o)" | Add-Content $log
Write-Host ''
Select-String -Path $log -Pattern 'HCS-E2E-DEAD-CLI|test result|skipping|panicked|Error' | ForEach-Object { Write-Host $_.Line }
if ($rc -eq 0 -and (Select-String -Path $log -Pattern 'HCS-E2E-DEAD-CLI' -Quiet)) {
  Write-Host "PASS (log: $log)" -ForegroundColor Green
} else {
  Write-Host "FAIL rc=$rc (log: $log)" -ForegroundColor Red
}
