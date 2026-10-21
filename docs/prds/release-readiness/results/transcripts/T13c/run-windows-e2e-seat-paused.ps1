# Pause the live seat, run the t13/03 Windows end to end, restart the seat.
# Run from mjolnir's CONSOLE (normal PowerShell):
#   powershell -ExecutionPolicy Bypass -File C:\Users\Public\proxenos-rr-exec\run-windows-e2e-seat-paused.ps1
# Uses the seat's own stop-seat.ps1; always restarts the proxenos-seat task at the end.
$ErrorActionPreference = 'Stop'
$r = 'C:\Users\Public\proxenos-rr-exec'
$seat = 'C:\Users\dustin\proxenos-seat'
function Test-SeatPipe { [bool]([System.IO.Directory]::GetFiles('\\.\pipe\') | Where-Object { $_ -eq '\\.\pipe\proxenos' }) }
"paused-run started $(Get-Date -Format o)" | Set-Content "$r\seat-pause.log"
try {
  & powershell -NoProfile -ExecutionPolicy Bypass -File "$seat\stop-seat.ps1" | Add-Content "$r\seat-pause.log"
  $deadline = (Get-Date).AddSeconds(20)
  while ((Test-SeatPipe) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
  if (Test-SeatPipe) {
    Write-Host 'ABORT: \\.\pipe\proxenos is still served; the seat did not stop. Nothing was run.' -ForegroundColor Red
    'abort: pipe still served' | Add-Content "$r\seat-pause.log"
  } else {
    'seat pipe free' | Add-Content "$r\seat-pause.log"
    & powershell -NoProfile -ExecutionPolicy Bypass -File "$r\run-windows-e2e.ps1"
  }
} finally {
  Start-ScheduledTask -TaskName 'proxenos-seat'
  $deadline = (Get-Date).AddSeconds(60)
  while (-not (Test-SeatPipe) -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 1 }
  if (Test-SeatPipe) {
    Write-Host 'Seat restarted (\\.\pipe\proxenos is served again).' -ForegroundColor Green
    'seat restarted' | Add-Content "$r\seat-pause.log"
  } else {
    Write-Host 'WARNING: the seat has not come back within 60 s. Check: Get-ScheduledTask proxenos-seat' -ForegroundColor Yellow
    'seat NOT back within 60 s' | Add-Content "$r\seat-pause.log"
  }
}
