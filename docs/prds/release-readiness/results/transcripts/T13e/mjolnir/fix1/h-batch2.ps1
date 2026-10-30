# rr-audit-attribution: future/0155 HCS splice batch (H1, H2, control) at 07e22049.
# Patches authored by the independent verifier (.claude/splices/BATCH.md); this script is mechanical.
$ErrorActionPreference = 'Stop'
$root = 'C:\Users\Public\proxenos-audit-attribution'
$src = "$root\src"
$env:CARGO_HOME = "$root\cargo-home"
$env:PATH = "C:\Users\Dustin\.cargo\bin;$env:PATH"
$pt = 'C:\Users\Dustin\.cargo\bin\panoptest.exe'
$file = "$src\crates\proxenos-sandbox\src\backend\native_windows_vm.rs"
$unspliced = '3412676995ABECD42363BC05F54BF7371D22024CC79FAEA5CCA2ADE7830B5E05'
$rows = @(
  @{ id='H1'; patch="$root\splices2\H1-hcs-rollback-drops-close-uvm.patch"; spliced='606B8DCCA0697B852E2F681E51CADC037586051D05D6CD407C18D7CC32D20B83'; filter='test(/(^|::)a_confirmed_create_rollback_closes_the_row_and_releases_egress$/)' },
  @{ id='H2'; patch="$root\splices2\H2-hcs-rollback-drops-the-forfeit.patch"; spliced='88B3424238D69EA7B37982A79F34A6F5C1BCF7E5968DD62FE7BFF13335E1EC50'; filter='test(/(^|::)an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown$/)' }
)
$control = 'test(/(^|::)(a_confirmed_create_rollback_closes_the_row_and_releases_egress|an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown)$/)'
function T($m) { "$(Get-Date -Format o) $m" }
function Hash { (Get-FileHash $file -Algorithm SHA256).Hash }
function Run-Pt($name, $filter) {
  $out = "$root\logs\$name.pt.out.txt"; $err = "$root\logs\$name.pt.err.txt"
  $args = @('run','discriminate-package','--root',$src,'--param','package=proxenos-sandbox','--param','features=','--param',"filter=$filter")
  $p = Start-Process -FilePath $pt -ArgumentList $args -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  $null = $p.Handle
  if (-not $p.WaitForExit(1800 * 1000)) { T "DEADLINE $name; stopping pid $($p.Id)"; & taskkill /PID $p.Id /T /F | Out-String }
  T "$name exit=$($p.ExitCode)"
  Get-Content $out; Get-Content $err -Tail 15
}
T 'start'
if ((Hash) -ne $unspliced) { throw "unspliced hash mismatch before the batch: $(Hash)" }
foreach ($r in $rows) {
  T "$($r.id) apply"
  Push-Location $src; & git apply $r.patch; $rc = $LASTEXITCODE; Pop-Location
  if ($rc -ne 0) { throw "$($r.id): git apply failed" }
  $h = Hash
  if ($h -ne $r.spliced) { Push-Location $src; & git apply -R $r.patch; Pop-Location; throw "$($r.id): spliced hash $h != $($r.spliced)..." }
  T "$($r.id) spliced sha256 $h"
  try { Run-Pt $r.id $r.filter }
  finally { Push-Location $src; & git apply -R $r.patch; Pop-Location }
  $h = Hash
  if ($h -ne $unspliced) { throw "$($r.id): not reversed, hash $h" }
  T "$($r.id) reversed sha256 $h"
}
T 'control'
Run-Pt 'control' $control
T 'end'
"== leftovers naming the folder"
Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*proxenos-audit-attribution*" -and $_.ProcessId -ne $PID } | Select-Object ProcessId, Name | Format-Table -AutoSize | Out-String
