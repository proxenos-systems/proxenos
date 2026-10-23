$env:SSH_AUTH_SOCK = '\\.\pipe\proxenos-agent'
"== utc $((Get-Date).ToUniversalTime().ToString('o'))"; & ssh-add.exe -l 2>&1; "ssh-add rc=$LASTEXITCODE"
Start-Sleep -Seconds 1
$esc=[char]27; Get-Content C:\Users\dustin\proxenos-seat\proxd.log -Tail 60 | ForEach-Object { $_ -replace "$esc\[[0-9;]*m", '' } | Where-Object { $_ -match '^2026-10-22T23:4' -and $_ -match 'agent|capability|door' } | Select-Object -Last 5
"== leftovers"; Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(ssh|proxenos-ssh)\.exe$' } | ForEach-Object { "$($_.ProcessId) $($_.Name) $($_.CommandLine)" }
