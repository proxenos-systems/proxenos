$ProgressPreference='SilentlyContinue'
$log = Get-Content C:\Users\dustin\proxenos-seat\seat-starts.log
"lines total: $($log.Count)"
$hits = @(); for ($i=0; $i -lt $log.Count; $i++) { if ($log[$i] -match '2026-10-22T2[12]:') { $hits += $i } }
"lines on 10-22 21-22h: $($hits.Count)"
if ($hits.Count) { $a=[Math]::Max(0,$hits[0]-4); $b=[Math]::Min($log.Count-1,$hits[-1]+4); "--- lines $a..$b"; $log[$a..$b] | Select-Object -First 60 }
"--- every line 2026-10-22T22:15 .. 2026-10-30T03:09 (count of exit-1 pairs)"
$mid = $log | Where-Object { $_ -match ' (2026-10-2[2-9]|2026-10-30T0[0-2])' }
"  in range: $($mid.Count); exit 1 lines: $(@($mid | Where-Object { $_ -like 'exit 1 *' }).Count)"
$mid | Where-Object { $_ -notmatch '2026-10-22T22:1' } | Select-Object -First 10
"--- creation"
Get-CimInstance Win32_Process -Filter 'ProcessId=11660 or ProcessId=7804 or ProcessId=33260' | ForEach-Object { "  $($_.ProcessId) $($_.Name) $($_.CreationDate.ToUniversalTime().ToString('o'))" }
"  boot: $((Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToUniversalTime().ToString('o'))"
