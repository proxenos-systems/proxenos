param([string]$Name, [string]$Exe, [string]$ArgLine, [int]$DeadlineSec)
$root = 'C:\Users\Public\proxenos-audit-attribution'
$env:CARGO_HOME = "$root\cargo-home"
$env:PATH = "C:\Users\Dustin\.cargo\bin;$env:PATH"
Set-Location "$root\src"
$out = "$root\logs\$Name.out.txt"; $err = "$root\logs\$Name.err.txt"
$p = Start-Process -FilePath $Exe -ArgumentList $ArgLine -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
$null = $p.Handle  # cache the handle so ExitCode is readable after WaitForExit
"started pid=$($p.Id) at $(Get-Date -Format o)"
if (-not $p.WaitForExit($DeadlineSec * 1000)) {
  "DEADLINE hit; stopping the tree of pid $($p.Id)"
  & taskkill /PID $p.Id /T /F | Out-String
}
"exit=$($p.ExitCode) at $(Get-Date -Format o)"
"== leftovers naming the folder"
Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*proxenos-audit-attribution*" -and $_.ProcessId -ne $PID } | Select-Object ProcessId, Name | Format-Table -AutoSize | Out-String
