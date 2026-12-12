# Shared: the seat's process tree + proxd listeners. Read-only.
function Get-SeatTree([string]$label) {
  $t = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
  $all = Get-CimInstance Win32_Process
  $byPid = @{}; foreach ($p in $all) { $byPid[[int]$p.ProcessId] = $p }
  $seed = $all | Where-Object { $_.Name -eq 'proxd.exe' -or "$($_.CommandLine)$($_.ExecutablePath)" -match 'proxenos-seat|run-seat' }
  $set = @{}
  foreach ($s in $seed) {
    $c = $s; $n = 0
    while ($c -and $n -lt 6) { $set[[int]$c.ProcessId] = $c; $c = $byPid[[int]$c.ParentProcessId]; $n++ }
  }
  foreach ($p in $all) { if ($set.ContainsKey([int]$p.ParentProcessId) -and $p.Name -in 'conhost.exe','cmd.exe','powershell.exe','pwsh.exe','proxd.exe') { $set[[int]$p.ProcessId] = $p } }
  $task = Get-ScheduledTask -TaskName proxenos-seat
  "=== $label @ $t  task.State=$($task.State)"
  foreach ($p in ($set.Values | Sort-Object CreationDate)) {
    if ($p.CommandLine -match 'EncodedCommand') { continue }
    "  pid=$($p.ProcessId) ppid=$($p.ParentProcessId) name=$($p.Name) created=$($p.CreationDate.ToUniversalTime().ToString('HH:mm:ss'))Z exe=$($p.ExecutablePath)"
    "      cmd=$($p.CommandLine)"
  }
  $px = @($all | Where-Object Name -eq 'proxd.exe' | ForEach-Object { [int]$_.ProcessId })
  if ($px.Count) {
    Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $px -contains $_.OwningProcess } | ForEach-Object { "  listen tcp $($_.LocalAddress):$($_.LocalPort) pid=$($_.OwningProcess)" }
    Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $px -contains $_.OwningProcess } | ForEach-Object { "  bound  udp $($_.LocalAddress):$($_.LocalPort) pid=$($_.OwningProcess)" }
  } else { "  (no proxd.exe)" }
}
$ProgressPreference='SilentlyContinue'
$deadline = (Get-Date).AddSeconds(90)
"remote pid=$PID host=$(hostname)"
Get-SeatTree 'C0 before cleanup'
$r = Get-CimInstance Win32_Process -Filter 'ProcessId=28776'
if (-not $r -or $r.CommandLine -notmatch 'proxenos-seat\\run-seat\.ps1') { "ABORT: 28776 is not the seat runner"; exit 3 }
$p = Get-CimInstance Win32_Process -Filter 'ProcessId=22104'
if (-not $p -or $p.ExecutablePath -ne 'C:\Users\dustin\proxenos-seat\bin\proxd.exe') { "ABORT: 22104 is not the seat proxd"; exit 3 }
Stop-Process -Id 28776 -Force; "=== stopped 28776 @ $([DateTime]::UtcNow.ToString('HH:mm:ss.fff'))Z"
Stop-Process -Id 22104 -Force; "=== stopped 22104 @ $([DateTime]::UtcNow.ToString('HH:mm:ss.fff'))Z"
$t0 = Get-Date
foreach ($at in 5,15,25) {
  while (((Get-Date) - $t0).TotalSeconds -lt $at) { Start-Sleep -Milliseconds 250 }
  if ((Get-Date) -gt $deadline) { "deadline hit"; break }
  Get-SeatTree "C+${at}s"
}
"=== seat-starts tail"; Get-Content C:\Users\dustin\proxenos-seat\seat-starts.log -Tail 4
"=== end"
