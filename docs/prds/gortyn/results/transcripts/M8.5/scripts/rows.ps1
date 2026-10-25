# READ-ONLY: mjolnir's agent/grant rows since a sequence bookmark.   rows.ps1 -Since <seq>
param([long]$Since = 0)
$tc = 'C:\Users\dustin\proxenos-seat\bin\proxenos-test-client.exe'; $sd = 'C:\Users\dustin\proxenos-seat\state'
if ($Since -eq 0) {
  # the server caps a page at 10_000: page by --since; parens unroll PS 5.1's one-object array
  $s = 0
  do { $p = @(& $tc --state-dir $sd query-audit --since $s --limit 10000 | ConvertFrom-Json); $p = @($p | ForEach-Object { $_ }); if ($p.Count) { $s = $p[-1].sequence } } while ($p.Count -ge 10000)
  "head=$s"; exit }
foreach ($k in 'grant.allowed','grant.denied','agent.request','agent.connection_closed','ssh.admitted','ssh.denied') {
  & $tc --state-dir $sd query-audit --kind $k --since $Since --limit 100000 2>$null | ConvertFrom-Json | ForEach-Object { "$($_.sequence) $($_.timestamp) $($_.event_kind) $($_.payload | ConvertTo-Json -Compress -Depth 6)" }
}
