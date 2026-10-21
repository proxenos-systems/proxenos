# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
$ErrorActionPreference = "Stop"
$HI = "C:\Users\Public\proxenos-hi"; $SVC = "$HI\svc"
$SID = "S-1-5-21-720390108-2935705586-3133287330-1000"
if (Get-Service proxenos-hcs-helper -ErrorAction SilentlyContinue) { throw "a proxenos-hcs-helper service already exists" }
New-Item -ItemType Directory -Force $SVC | Out-Null
icacls $SVC /inheritance:r /grant:r "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F" "*${SID}:(OI)(CI)RX" | Out-Null
icacls $SVC
Copy-Item "$HI\target\release\proxenos-hcs-helper.exe" "$SVC\proxenos-hcs-helper.exe"
icacls "$SVC\proxenos-hcs-helper.exe"
(Get-FileHash "$SVC\proxenos-hcs-helper.exe").Hash
& "$SVC\proxenos-hcs-helper.exe" install-service --allow-sid $SID --pipe '\\.\pipe\proxenos-hi-helper' 2>&1
"install rc=$LASTEXITCODE"
sc.exe qc proxenos-hcs-helper
sc.exe start proxenos-hcs-helper
Start-Sleep 3
Get-Service proxenos-hcs-helper | Select Name,Status,StartType | Out-String
Get-ChildItem \\.\pipe\ | Where-Object Name -like 'proxenos*' | Select Name | Out-String
Get-Service vmcompute | Select Status,StartType | Out-String
