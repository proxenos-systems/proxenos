# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# f7.ps1 -Phase va|vag|restore  (elevated; operator-authorized 2026-10-20)
#   va      : the helper service runs as its virtual account NT SERVICE\proxenos-hcs-helper (NOT in the group)
#   vag     : + that account in Hyper-V Administrators (S-1-5-32-578)
#   restore : back to LocalSystem for the timing rounds (the group membership is LEFT for the operator)
param([Parameter(Mandatory)][string]$Phase)
$SVC = "C:\Users\Public\proxenos-hi\svc"; $N = "proxenos-hcs-helper"; $VA = "NT SERVICE\proxenos-hcs-helper"
function Restart-Helper {
  sc.exe stop $N | Out-Null
  for ($i = 0; $i -lt 15 -and (Get-Service $N).Status -ne 'Stopped'; $i++) { Start-Sleep 1 }
  if ((Get-Service $N).Status -ne 'Stopped') {
    $p = (Get-CimInstance Win32_Service -Filter "Name='$N'").ProcessId
    "helper did not stop in 15 s; terminating its process $p"; Stop-Process -Id $p -Force; Start-Sleep 2
  }
  sc.exe start $N | Out-Null
  for ($i = 0; $i -lt 15 -and (Get-Service $N).Status -ne 'Running'; $i++) { Start-Sleep 1 }
  $s = Get-CimInstance Win32_Service -Filter "Name='$N'"
  "helper state=$($s.State) account=$($s.StartName) pid=$($s.ProcessId) pipe=$(Test-Path '\\.\pipe\proxenos-hi-helper')"
}
switch ($Phase) {
  "va" {
    # A re-run of F-7c after F-7b: take the account out of the group again (F-7b re-adds it; the end state keeps it).
    if (Get-LocalGroupMember -SID S-1-5-32-578 | Where-Object Name -eq $VA) { Remove-LocalGroupMember -SID S-1-5-32-578 -Member $VA; "removed from 578 for the F-7c re-run" }
    icacls $SVC /grant "${VA}:(OI)(CI)RX" | Out-Null
    icacls $SVC | Select-String "proxenos-hcs-helper"
    sc.exe config $N obj= $VA | Select-String SUCCESS,FAILED
    Restart-Helper
    "group 578 members: " + ((Get-LocalGroupMember -SID S-1-5-32-578 -ErrorAction SilentlyContinue | ForEach-Object Name) -join ", ")
  }
  "vag" {
    Add-LocalGroupMember -SID S-1-5-32-578 -Member $VA
    "group 578 members: " + ((Get-LocalGroupMember -SID S-1-5-32-578 | ForEach-Object Name) -join ", ")
    Restart-Helper
  }
  "restore" {
    sc.exe config $N obj= LocalSystem | Select-String SUCCESS,FAILED
    Restart-Helper
    "group 578 members (left for the operator): " + ((Get-LocalGroupMember -SID S-1-5-32-578 | ForEach-Object Name) -join ", ")
  }
}
