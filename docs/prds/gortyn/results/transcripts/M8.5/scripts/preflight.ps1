# gortyn/8.5 L3 pre-flight on mjolnir — READ-ONLY.
"== utc $((Get-Date).ToUniversalTime().ToString('o')) whoami $(whoami)"
"== proxd processes"; Get-Process proxd -ErrorAction SilentlyContinue | Format-Table Id,SessionId,StartTime,Path -AutoSize | Out-String -Width 200
"== seat task"; Get-ScheduledTask proxenos-seat | Format-Table TaskName,State -AutoSize | Out-String
"== seat dir"; Get-ChildItem C:\Users\dustin\proxenos-seat | Format-Table Name,LastWriteTime -AutoSize | Out-String
"== bin"; Get-ChildItem C:\Users\dustin\proxenos-seat\bin | Format-Table Name,Length,LastWriteTime -AutoSize | Out-String
"== proxd --version"; & C:\Users\dustin\proxenos-seat\bin\proxd.exe --version 2>&1
"== state dir ACL (W44)"; icacls C:\Users\dustin\proxenos-seat\state
"== .pub read grant (future/0271)"; Get-ChildItem C:\ProgramData\ssh\ssh_host_*_key.pub | ForEach-Object { icacls $_.FullName }
"== OpenSSH agent service + keys"; Get-Service ssh-agent | Format-Table Name,Status,StartType -AutoSize | Out-String; & ssh-add.exe -l 2>&1
"== sshd"; Get-Service sshd | Format-Table Name,Status -AutoSize | Out-String
"== Public"; Get-ChildItem C:\Users\Public | Format-Table Name -AutoSize | Out-String
"== run-seat"; Get-ChildItem C:\Users\dustin\proxenos-seat\*.ps1 | ForEach-Object { "--- $($_.Name)"; Get-Content $_.FullName }
