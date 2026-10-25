$B = 'C:\Users\Public\proxenos-8.5-L3\bundle'
Get-Content "$B\SHA256SUMS" | Where-Object { $_ -match '\S' } | ForEach-Object {
  $h, $n = ($_ -split '\s+\*?', 2); $n = $n.TrimStart('*').Trim()
  $got = (Get-FileHash "$B\$n").Hash.ToLower(); "$(if ($got -eq $h.ToLower()) {'ok '} else {'BAD'}) $n" }
"manifest: " + (Get-Content "$B\manifest.json" -Raw | ConvertFrom-Json).git_sha_full
& "$B\proxd.exe" --version
foreach ($f in 'l3-install.ps1','l3-rollback.ps1','arm3.ps1','rows.ps1','defender-exclude.ps1') {
  $e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile("C:\Users\Public\proxenos-8.5-L3\$f", [ref]$null, [ref]$e)
  "parse $f errors=$($e.Count)"; $e | ForEach-Object { "  $($_.Extent.StartLineNumber): $($_.Message)" } }
