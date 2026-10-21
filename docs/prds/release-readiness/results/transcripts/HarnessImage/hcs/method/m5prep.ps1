# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
$HI = "C:\Users\Public\proxenos-hi"; $M = "$HI\img\m5"
& "$HI\runs\limited.ps1" -Wait -Cmd "mkdir $M & copy /b $HI\pre\harness_image.vhdx $M\user-noace.vhdx & copy /b $HI\pre\harness_image.vhdx $M\user-group.vhdx"
Copy-Item "$HI\pre\harness_image.vhdx" "$M\sysonly.vhdx"
icacls "$M\sysonly.vhdx" /setowner "*S-1-5-18" | Out-Null
icacls "$M\sysonly.vhdx" /inheritance:r /grant:r "*S-1-5-18:F" | Out-Null
icacls "$M\sysonly.vhdx"; icacls "$M\user-noace.vhdx"
(Get-Acl "$M\sysonly.vhdx").Owner; (Get-Acl "$M\user-noace.vhdx").Owner
& "$HI\runs\limited.ps1" -Wait -Cmd "type $M\sysonly.vhdx > nul"
