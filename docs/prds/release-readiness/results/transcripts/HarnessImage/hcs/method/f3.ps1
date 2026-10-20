# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# F-3: does HCS attach an extensionless VHDX? Same bytes with and without .vhdx; the diskpart pair too.
$HI = "C:\Users\Public\proxenos-hi"; $TC = "$HI\bin\cur\proxenos-test-client.exe"; $P = "\\.\pipe\proxenos-hi-1"; $R = "$HI\runs\f3"
$L = "$HI\runs\limited.ps1"; $pi = "5049c0de-0000-4000-8000-000000000001"
New-Item -ItemType Directory -Force $R | Out-Null
$cur = "$HI\state\h\AppData\Local\proxenos-recipes\$pi\harness_image"
& $L -Wait -Cmd "mkdir $HI\img\f3 & copy /b $cur $HI\img\f3\ours.vhdx & copy /b $cur $HI\img\f3\ours_noext & copy /b $HI\pre\harness_image.vhdx $HI\img\f3\pre.vhdx & copy /b $HI\pre\harness_image $HI\img\f3\pre_noext"
foreach ($c in "ours.vhdx", "ours_noext", "pre.vhdx", "pre_noext") {
  $img = "$HI\img\f3\$c"
  Set-Content -NoNewline -Path "$HI\runs\smoke\ctl.1" -Value "mode=on`nimage=$img`ndev=/dev/sdb`ncreate=never`nformat=new`nlock=off`nace=vm`n"
  $t = Get-Date
  $out = & $TC --pipe $P recipe launch $pi --exec-wall-ms 300000 --exec 'findmnt -no SOURCE,FSTYPE,OPTIONS -T /harness; cat /run/proxenos/proxenos-disk.txt' 2>&1
  $ms = [int]((Get-Date) - $t).TotalMilliseconds
  $out | Set-Content "$R\launch-$c.json"
  $res = try { $j = ($out -join "`n") | ConvertFrom-Json; ($j.steps | ForEach-Object { "rc=$($_.exit_code) " + [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_.stdout_base64)).Trim() }) -join " | " } catch { ($out | Select -First 1) }
  $ev = Get-WinEvent -FilterHashtable @{LogName="Microsoft-Windows-Hyper-V-Worker-Admin"; StartTime=$t} -ErrorAction SilentlyContinue | Where-Object Id -eq 12140 | Select -First 1
  "F3 case=$c ms=$ms result=[$res] worker=[$(if ($ev) { $ev.Message -replace '\s+', ' ' } else { 'none' })]"
}
