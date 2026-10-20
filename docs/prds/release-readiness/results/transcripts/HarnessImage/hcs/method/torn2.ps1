# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
$HI = "C:\Users\Public\proxenos-hi"; $B = "$HI\bin\018566fa"; $R = "$HI\runs\torn"
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action stop | Out-Null
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action start -Bin $B | Out-Null
$o = & "$B\proxenos-test-client.exe" --pipe \\.\pipe\proxenos-hi-3 recipe launch 5049c0de-0000-4000-8000-000000000001 --exec-wall-ms 60000 --exec "echo hi" 2>&1
$s = ($o | ForEach-Object { $_.ToString() }) -join "`n"
$s | Set-Content "$R\setup-fail.txt"
$s
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action stop | Out-Null
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action start -Bin $B | Out-Null
& "$HI\runs\daemon.ps1" -D 3 -Run $R -Action stop
"vmwp=" + (Get-Process vmwp -ErrorAction SilentlyContinue | Measure-Object).Count
