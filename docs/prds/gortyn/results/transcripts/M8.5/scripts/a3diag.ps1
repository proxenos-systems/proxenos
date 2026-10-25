"== utc $((Get-Date).ToUniversalTime().ToString('o'))"
"== config.d"; Get-Content C:\Users\Public\proxenos-8.5-L3\home\.ssh\config.d\proxenos
"== procs"; Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(ssh|proxenos-ssh|powershell)\.exe$' } | ForEach-Object { "$($_.ProcessId) $($_.Name) $($_.CommandLine)" }
"== proxd log since arm3"; $esc=[char]27; Get-Content C:\Users\dustin\proxenos-seat\proxd.log -Tail 300 | ForEach-Object { $_ -replace "$esc\[[0-9;]*m", '' } | Where-Object { $_ -match '^2026-10-22T22:(29|3[0-9])' } | Select-Object -Last 40
