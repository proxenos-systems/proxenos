# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# F-4 control (elevated orchestration; the daemon is the restricted-token D=3): a dustin-only DACL VHDX.
$HI = "C:\Users\Public\proxenos-hi"; $B = "$HI\bin\018566fa"; $R = "$HI\runs\f4c"; $M = "$HI\img\m5"; $L = "$HI\runs\limited.ps1"
$pi = "5049c0de-0000-4000-8000-000000000001"
New-Item -ItemType Directory -Force $R | Out-Null
foreach ($c in "uonly-noace", "uonly-vm") {
  & $L -Wait -Cmd "copy /b $HI\pre\harness_image.vhdx $M\$c.vhdx & icacls $M\$c.vhdx /inheritance:r /grant:r MJOLNIR\Dustin:F" | Out-Null
}
icacls "$M\uonly-noace.vhdx"; (Get-Acl "$M\uonly-noace.vhdx").Owner
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action start -Bin $B
foreach ($c in @(@("uonly-noace","none"), @("uonly-vm","vm"))) {
  Set-Content -NoNewline -Path "$R\ctl.3" -Value "mode=on`nimage=$M\$($c[0]).vhdx`ndev=/dev/sdb`ncreate=never`nformat=new`nlock=on`nlockopen=r`nace=$($c[1])`n"
  $t = Get-Date
  $o = & "$B\proxenos-test-client.exe" --pipe \\.\pipe\proxenos-hi-3 recipe launch $pi --exec-wall-ms 120000 --exec 'findmnt -no SOURCE,FSTYPE -T /harness' 2>&1
  $o | Set-Content "$R\launch-$($c[0]).json"
  $res = try { $j = ($o -join "`n") | ConvertFrom-Json; ($j.steps | ForEach-Object { "rc=$($_.exit_code) " + ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_.stdout_base64)).Trim()) }) -join ' | ' } catch { ($o | Select -First 1) }
  $ev = Get-WinEvent -FilterHashtable @{LogName="Microsoft-Windows-Hyper-V-Worker-Admin"; StartTime=$t} -ErrorAction SilentlyContinue | Where-Object { $_.Id -in 12140,12010 } | Select -First 1
  "F4C case=$($c[0]) ace=$($c[1]) result=[$res] worker=[$(if ($ev) { "id=$($ev.Id) " + ($ev.Message -replace '\s+', ' ') } else { 'none' })]"
}
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action stop
$s = (Get-Date).AddMinutes(-20)
"--- M5 (F4-m5) worker events:"
Get-WinEvent -FilterHashtable @{LogName="Microsoft-Windows-Hyper-V-Worker-Admin"; StartTime=$s} -ErrorAction SilentlyContinue | Where-Object { $_.Message -like "*sysonly*" } | ForEach-Object { "$($_.TimeCreated.ToString('HH:mm:ss')) id=$($_.Id) $($_.Message -replace '\s+', ' ')" }
Get-WinEvent -FilterHashtable @{LogName="Microsoft-Windows-Hyper-V-Compute-Admin"; StartTime=$s} -ErrorAction SilentlyContinue | Select -First 4 | ForEach-Object { "compute $($_.TimeCreated.ToString('HH:mm:ss')) id=$($_.Id) $($_.Message -replace '\s+', ' ')" }
