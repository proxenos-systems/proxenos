# Review round (#785): read-only. proxd.log around M8.5 L3's restart, and seat-starts.log whole.
$ProgressPreference='SilentlyContinue'
$deadline = (Get-Date).AddSeconds(90)
"remote pid=$PID host=$(hostname)"
"=== proxd.log 2026-10-22T22:15:40..22:16:30Z (ANSI stripped)"
$n = 0
foreach ($l in [IO.File]::ReadLines('C:\Users\dustin\proxenos-seat\proxd.log')) {
  if ((Get-Date) -gt $deadline) { "deadline hit"; break }
  $c = $l -replace "$([char]27)\[[0-9;]*m", ''
  if ($c -match '^2026-10-22T22:1(5:[45]\d|6:[0-2]\d|6:30)') { $c.Substring(0, [Math]::Min(220, $c.Length)); $n++ }
  elseif ($c -notmatch '^\d{4}-\d\d-\d\dT' -and $n -gt 0 -and $n -lt 400) { "  (non-timestamped) " + $c.Substring(0, [Math]::Min(220, $c.Length)) }
}
"=== proxd.log lines in window: $n"
"=== seat-starts.log (whole)"
Get-Content C:\Users\dustin\proxenos-seat\seat-starts.log
"=== end"
