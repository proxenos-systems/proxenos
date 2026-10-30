$pt = 'C:\Users\Dustin\.cargo\bin\panoptest.exe'; $src = 'C:\Users\Public\proxenos-audit-attribution\src'
foreach ($r in '20261030-053717Z-30980-000000','20261030-053743Z-22152-000000','20261030-053756Z-8620-000000') {
  "===== $r show"; & $pt show $r --root $src
  "===== $r stdout PASS/FAIL"; & $pt output $r --root $src --grep 'PASS \[|FAIL \[|panicked|assertion|left:|right:' --max-bytes 3000
  "===== $r stderr PASS/FAIL"; & $pt output $r --root $src --stream stderr --grep 'PASS \[|FAIL \[|panicked|assertion|left|right|Summary' --max-bytes 3000
}
"===== end state"; Get-Date -Format o
Get-Process proxd -ErrorAction SilentlyContinue | Select-Object Id, StartTime, Path | Format-Table -AutoSize | Out-String -Width 200
$p = (Get-Process proxd -ErrorAction SilentlyContinue).Id; if ($p) { "proxd TCP listeners:"; Get-NetTCPConnection -State Listen -OwningProcess $p -ErrorAction SilentlyContinue | Format-Table -AutoSize | Out-String }
"== leftovers naming the folder"
Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*proxenos-audit-attribution*" -and $_.ProcessId -ne $PID } | Select-Object ProcessId, Name | Format-Table -AutoSize | Out-String
