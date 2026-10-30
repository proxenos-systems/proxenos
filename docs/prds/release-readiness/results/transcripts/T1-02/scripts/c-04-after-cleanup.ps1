# Two inline (-c) commands whose output is appended to 04-cleanup.txt after a-cleanup.ps1's "=== end".
# 1: the new proxd's first log lines and the seat's processes
Get-Content C:\Users\dustin\proxenos-seat\proxd.log -Tail 400 | Select-String -Pattern "2026-10-30T03:1[2-9]" | Select-String -Pattern "WARN|ERROR|conn_registered|listening|ready|epoch" | Select-Object -First 8 | ForEach-Object { ($_.Line -replace "\x1b\[[0-9;]*m","").Substring(0,[Math]::Min(200,$_.Line.Length)) }; "procs: " + ((Get-CimInstance Win32_Process | Where-Object CommandLine -match "run-seat|proxenos-seat\\bin" | ForEach-Object { "$($_.ProcessId)/$($_.Name)" }) -join " ")
# 2: the new proxd's mesh connections
$l = Get-Content C:\Users\dustin\proxenos-seat\proxd.log -Tail 300 | Where-Object { $_ -match "2026-10-30T03:1[2-9]" -and $_ -match "conn_registered|ERROR" }; "matches: $($l.Count)"; $l | Select-Object -Last 2 | ForEach-Object { ($_ -replace "\x1b\[[0-9;]*m","").Substring(0,140) }
