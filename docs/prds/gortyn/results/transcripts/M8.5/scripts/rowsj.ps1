# READ-ONLY: this seat's L3-window rows as JSON lines (one row per line). rowsj.ps1 -Since <seq>
param([long]$Since)
$tc = 'C:\Users\dustin\proxenos-seat\bin\proxenos-test-client.exe'; $sd = 'C:\Users\dustin\proxenos-seat\state'
$all = foreach ($k in 'grant.allowed','grant.denied','agent.request','agent.connection_closed','capability.issued','capability.revoked','capability.denied') {
  @(& $tc --state-dir $sd query-audit --kind $k --since $Since --limit 10000 2>$null | ConvertFrom-Json) | ForEach-Object { $_ } }
$all | Sort-Object sequence | ForEach-Object { $_ | Select-Object sequence,timestamp,event_kind,payload | ConvertTo-Json -Compress -Depth 8 }
