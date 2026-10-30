$ProgressPreference='SilentlyContinue'
"=== run-seat.ps1"; Get-Content C:\Users\dustin\proxenos-seat\run-seat.ps1
"=== proxd.log tail"; Get-Content C:\Users\dustin\proxenos-seat\proxd.log -Tail 15
foreach ($i in 1..4) {
  $t=[DateTime]::UtcNow.ToString('HH:mm:ss')
  $k = Get-CimInstance Win32_Process | Where-Object { $_.ParentProcessId -in 11660,28776 -or $_.ProcessId -in 11660,28776 }
  "=== $t children of runners: " + (($k | ForEach-Object { "$($_.ProcessId)/$($_.ParentProcessId)/$($_.Name)" }) -join ' ')
  Start-Sleep 5
}
