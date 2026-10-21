# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
$ErrorActionPreference = "Stop"
$HI = "C:\Users\Public\proxenos-hi"; $SVC = "$HI\svc"; $SID = "S-1-5-21-720390108-2935705586-3133287330-1000"
Add-MpPreference -ExclusionPath $SVC
"exclusions: " + ((Get-MpPreference).ExclusionPath -join "; ")
if (Get-Service proxenos-hcs-helper -ErrorAction SilentlyContinue) { throw "service already exists" }
Copy-Item "$HI\target\release\proxenos-hcs-helper.exe" "$SVC\proxenos-hcs-helper.exe"
"hash " + (Get-FileHash "$SVC\proxenos-hcs-helper.exe").Hash
& "$SVC\proxenos-hcs-helper.exe" install-service --allow-sid $SID --pipe '\\.\pipe\proxenos-hi-helper' 2>&1 | Out-String
sc.exe start proxenos-hcs-helper | Select-String STATE,PID
Start-Sleep 3
(Get-Service proxenos-hcs-helper).Status
Get-ChildItem \\.\pipe\ | Where-Object Name -like 'proxenos*' | ForEach-Object Name
