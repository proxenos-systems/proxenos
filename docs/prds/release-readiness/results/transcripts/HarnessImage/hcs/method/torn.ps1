# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
$HI = "C:\Users\Public\proxenos-hi"; $B = "$HI\bin\018566fa"; $R = "$HI\runs\torn"; $TC = "$B\proxenos-test-client.exe"; $P = "\\.\pipe\proxenos-hi-3"
$pi = "5049c0de-0000-4000-8000-000000000001"; $src = "$HI\state\h\AppData\Local\proxenos-recipes\$pi\harness_image.vhdx"
New-Item -ItemType Directory -Force $R | Out-Null
& "$HI\runs\daemon.ps1" -D 2 -Run "$HI\runs\x1b" -Action start -Bin $B | Select-String "up="
Start-Sleep 2; & "$HI\runs\daemon.ps1" -D 2 -Run "$HI\runs\x1b" -Action stop | Out-Null
Get-Content "$HI\runs\x1b\proxd.2.log" | Select-String "reconcile complete" | Select -Last 1 | ForEach-Object { ($_.Line -replace '\x1b\[[0-9;]*m', '') }
& "$HI\runs\limited.ps1" -Wait -Cmd "mkdir $HI\img\torn & copy /b $src $HI\img\torn\t1.vhdx" | Out-Null
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action start -Bin $B | Select-String "up="
Set-Content -NoNewline -Path "$R\ctl.3" -Value "mode=on`nimage=$HI\img\torn\t1.vhdx`ndev=/dev/sdb`ncreate=never`nlock=on`nlockopen=r`nace=vm`n"
$o = & $TC --pipe $P recipe launch $pi --exec-wall-ms 60000 --exec 'echo hi' 2>&1 | Out-String
"launch: " + ($o -replace '\s+', ' ').Substring(0, [Math]::Min(300, $o.Length))
$sid = [regex]::Match($o, 'sandbox ([0-9a-f-]{36})').Groups[1].Value; "kept sandbox=$sid"
$a = & $TC --pipe $P query-audit --limit 200 2>&1 | Out-String
$a | Set-Content "$R\audit.json"
$j = $a | ConvertFrom-Json
$cap = ($j | Where-Object { ($_ | ConvertTo-Json -Depth 8 -Compress) -match 'SandboxExec' -and ($_ | ConvertTo-Json -Depth 8 -Compress) -match $sid } | Select -Last 1)
"exec cap entry: " + (($cap | ConvertTo-Json -Depth 8 -Compress) -replace '(.{400}).*', '$1')
