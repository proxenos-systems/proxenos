# gortyn/8.5 L3 fallback on mjolnir (OPERATOR-run, only if the head build will not start or misbehaves):
# put back the bin and the config l3-install.ps1 kept, then start the seat. ASCII-only.
$ErrorActionPreference = 'Stop'
$R = 'C:\Users\Public\proxenos-8.5-L3'; $base = 'C:\Users\dustin\proxenos-seat'; $log = "$R\l3-rollback.log"
function Say($m) { $m | Tee-Object -FilePath $log -Append }
$keep = (Get-Content "$R\last-bin-before.txt").Trim(); $before = (Get-Content "$R\last-config-before.txt").Trim()
Say "===== rollback utc=$((Get-Date).ToUniversalTime().ToString('o')) bin<-$keep config<-$before"
Stop-ScheduledTask -TaskName proxenos-seat
Get-CimInstance Win32_Process -Filter "Name='proxd.exe'" | Where-Object { $_.ExecutablePath -like "$base\bin\*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Start-Sleep -Seconds 2
Get-ChildItem $keep -File | ForEach-Object { Copy-Item $_.FullName "$base\bin\$($_.Name)" -Force }
[IO.File]::WriteAllBytes("$base\state\config.toml", [IO.File]::ReadAllBytes($before))
Say "restored; proxd sha256 $((Get-FileHash "$base\bin\proxd.exe").Hash.ToLower().Substring(0,16))"
Start-ScheduledTask -TaskName proxenos-seat
Start-Sleep -Seconds 15
Say ((Get-Content "$base\proxd.log" -Tail 8) -join "`n")
