# rr-audit-attribution: future/0155 HCS splice batch (H1, H2, control) at 3b263c78.
# Patches authored by the independent verifier (.claude/splices/BATCH.md); this script is mechanical.
$ErrorActionPreference = 'Stop'
$root = 'C:\Users\Public\proxenos-audit-attribution'
$src = "$root\src"
$env:CARGO_HOME = "$root\cargo-home"
$env:PATH = "C:\Users\Dustin\.cargo\bin;$env:PATH"
$pt = 'C:\Users\Dustin\.cargo\bin\panoptest.exe'
$file = "$src\crates\proxenos-sandbox\src\backend\native_windows_vm.rs"
$unspliced = 'C495C274328F232D2E1EA8E711F0E67E28441F42AEA034097D9DDD7D96702510'
$rows = @(
  @{ id='H1'; patch="$root\splices\H1-hcs-rollback-drops-close-uvm.patch"; spliced='CD42808EFA183829'; filter='test(/(^|::)a_confirmed_create_rollback_closes_the_row_and_releases_egress$/)' },
  @{ id='H2'; patch="$root\splices\H2-hcs-rollback-drops-the-forfeit.patch"; spliced='C67A76BCA570684C'; filter='test(/(^|::)an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown$/)' }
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
  if (-not $h.StartsWith($r.spliced)) { Push-Location $src; & git apply -R $r.patch; Pop-Location; throw "$($r.id): spliced hash $h != $($r.spliced)..." }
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
