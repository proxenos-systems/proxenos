# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Lock shape vs vmwp: which proxd hold admits vmwp's open of the image.
$HI = "C:\Users\Public\proxenos-hi"; $TC = "$HI\bin\ab591ddd\proxenos-test-client.exe"; $P = "\\.\pipe\proxenos-hi-1"; $R = "$HI\runs\lockshape"
$L = "$HI\runs\limited.ps1"; $pi = "5049c0de-0000-4000-8000-000000000001"
$img = "$HI\state\h\AppData\Local\proxenos-recipes\$pi\harness_image.vhdx"
foreach ($v in @("lock=on`nlockopen=rw", "lock=on`nlockopen=r", "lock=sidecar", "lock=off")) {
  $tag = ($v -replace "`n", "_") -replace "=", "-"
  if (Test-Path $img) { & $L -Wait -Cmd "move $img $HI\img-archive\ls-$tag-pre.vhdx" | Out-Null }
  Set-Content -NoNewline -Path "$R\ctl.1" -Value "mode=on`nimage=$img`ndev=/dev/sdb`nlazy=1`nace=vm`n$v`n"
  $t = Get-Date
  $out = & $TC --pipe $P recipe launch $pi --exec-wall-ms 300000 --exec 'findmnt -no SOURCE,FSTYPE,OPTIONS -T /harness; cat /run/proxenos/proxenos-disk.txt; echo rc=$?' 2>&1
  $ms = [int]((Get-Date) - $t).TotalMilliseconds
  $out | Set-Content "$R\launch-$tag.json"
  $res = try { $j = ($out -join "`n") | ConvertFrom-Json; ($j.steps | ForEach-Object { "rc=$($_.exit_code) " + ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_.stdout_base64)).Trim() -replace '\s+', ' ') + " ERR " + ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_.stderr_base64)).Trim() -replace '\s+', ' ') }) -join " | " } catch { ($out | Select -First 1) }
  $ev = Get-WinEvent -FilterHashtable @{LogName="Microsoft-Windows-Hyper-V-Worker-Admin"; StartTime=$t; Id=12140} -ErrorAction SilentlyContinue | Select -First 1
  "LS variant=$tag ms=$ms result=[$res] worker=[$(if ($ev) { $ev.Message -replace '\s+', ' ' } else { 'none' })]"
}
