"== utc $((Get-Date).ToUniversalTime().ToString('o'))"
"== before"; Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(ssh|proxenos-ssh)\.exe$' } | ForEach-Object { "$($_.ProcessId) $($_.Name) parent=$($_.ParentProcessId) started=$($_.CreationDate)" }
$s = Get-CimInstance Win32_Process -Filter "Name='ssh.exe'" | Where-Object { $_.CommandLine -like '*proxenos-8.5-L3\home*' }
foreach ($p in $s) { Stop-Process -Id $p.ProcessId -Force; "stopped ssh.exe $($p.ProcessId)" }
Start-Sleep -Seconds 5
"== after 5 s"; Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(ssh|proxenos-ssh)\.exe$' } | ForEach-Object { "$($_.ProcessId) $($_.Name) parent=$($_.ParentProcessId)" }
"== arm3.log tail"; Get-Content C:\Users\Public\proxenos-8.5-L3\arm3.log -Tail 8
