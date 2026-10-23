$d = Get-CimInstance Win32_Process -Filter "ProcessId=31436"
if ($d -and $d.CommandLine -like '*proxenos-ssh.exe*dial*') { Stop-Process -Id 31436 -Force; "stopped proxenos-ssh dial 31436" }
Start-Sleep -Seconds 3
"== left"; Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(ssh|proxenos-ssh)\.exe$' -or $_.CommandLine -like '*arm3.ps1*' } | ForEach-Object { "$($_.ProcessId) $($_.Name)" }
"== arm3.log tail"; Get-Content C:\Users\Public\proxenos-8.5-L3\arm3.log -Tail 4
