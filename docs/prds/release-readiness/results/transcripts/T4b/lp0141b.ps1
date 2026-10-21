param([Parameter(Mandatory)][string]$Root, [Parameter(Mandatory)][ValidateSet('preB','B')][string]$Build,
      [Parameter(Mandatory)][string]$Step)
$ErrorActionPreference = 'Continue'
$D = Join-Path $Root $Build; $Bun = "$D\bundle"; $ST = "$D\state"; $LAD = "$D\lad"; $T = "$D\t"
$M = "$LAD\proxenos-recipes\lp-pi\harness"; $F = "$LAD\proxenos-recipes\lp-pi-fresh"
$Cli = "$Bun\proxenos-test-client.exe"
function Rid($n) { (Get-Content "$T\register-$n.json" -Raw | ConvertFrom-Json).id }
# Start-Process -ArgumentList joins with spaces and does NOT quote: every argument with a space is
# wrapped in "…" here by hand. The exec strings carry no " and no \ by design.
function Run([string]$Name, [string]$A, [switch]$Background) {
  $p = Start-Process -FilePath $Cli -ArgumentList $A -NoNewWindow -PassThru `
         -RedirectStandardOutput "$T\$Name.json" -RedirectStandardError "$T\$Name.err"
  $null = $p.Handle
  if ($Background) { return $p }
  $p.WaitForExit(); "exit=$($p.ExitCode)" | Set-Content "$T\$Name.exit"; $p
}
function Acl($p) { icacls $p; Get-Item -Force $p | Format-List FullName, Attributes, LinkType }
switch ($Step) {
 'proxd'    { New-Item -ItemType Directory $ST, $LAD, $T, "$D\ws-A", "$D\ws-B", "$D\ws-C" | Out-Null
              $env:LOCALAPPDATA = $LAD      # the collection only; --state-dir is explicit
              Start-Process -FilePath "$Bun\proxd.exe" -NoNewWindow -Wait `
                -ArgumentList "--state-dir `"$ST`" --backend memory --log-level info" `
                -RedirectStandardOutput "$D\proxd.out" -RedirectStandardError "$D\proxd.log" }
 'register' { & "$Bun\proxd.exe" --version | Set-Content "$T\proxd-version.txt"
              Get-FileHash "$Bun\proxd.exe", $Cli | Format-List | Out-File "$T\sha256.txt"
              Run 'register-lp-pi'       'recipe register --name lp-pi --harness pi --tier container' | Out-Null
              Run 'register-lp-pi-fresh' 'recipe register --name lp-pi-fresh --harness pi --tier container' | Out-Null }
 'fresh'    { if (Test-Path "$LAD\proxenos-recipes") { 'collection exists already'; exit 3 }
              Run 'fresh-1' ("recipe launch $(Rid 'lp-pi-fresh') --workspace `"$D\ws-C`" --exec `"id; date -u +persist-%FT%TZ > /harness/persist.txt; ls -la /harness`"") | Out-Null
              Acl "$LAD\proxenos-recipes" > "$T\fresh-acl.txt"; Acl $F >> "$T\fresh-acl.txt"; Acl "$F\harness" >> "$T\fresh-acl.txt"
              Run 'fresh-2' ("recipe launch $(Rid 'lp-pi-fresh') --workspace `"$D\ws-C`" --exec `"cat /harness/persist.txt; ls /harness/.npm-global/bin`"") | Out-Null }
 'pair'     { if ($Build -eq 'preB') { Run 'preB-omitted' ("recipe launch $(Rid 'lp-pi') --workspace `"$D\ws-B`" --exec true") | Out-Null }
              New-Item -ItemType Directory -Force $M | Out-Null; Acl $M > "$T\pair-acl.txt"
              $a = Run 'pair-A' ("recipe launch $(Rid 'lp-pi') --workspace `"$D\ws-A`" --harness `"$M`" --exec-wall-ms 900000 " +
                    "--exec `"date -u +A-%FT%TZ > /harness/marker-P && cat /harness/marker-P`" " +
                    "--exec `"while [ ! -e /harness/release-P ]; do sleep 1; done; echo released`"") -Background
              $i = 0; while (-not (Test-Path "$M\marker-P") -and $i -lt 900) { Start-Sleep 1; $i++ }
              Run 'pair-list-A-up' 'sandbox list' | Out-Null
              Run 'pair-B' ("recipe launch $(Rid 'lp-pi') --workspace `"$D\ws-B`" --harness `"$M`" " +
                    "--exec `"cat /harness/marker-P; date -u +B-%FT%TZ > /harness/marker-P-B`"") | Out-Null
              if ($Build -eq 'B') { Run 'pair-B-omitted' ("recipe launch $(Rid 'lp-pi') --workspace `"$D\ws-B`" --exec true") | Out-Null }
              Run 'pair-list-after-B' 'sandbox list' | Out-Null
              New-Item -ItemType File "$M\release-P" | Out-Null
              $a.WaitForExit(); "exit=$($a.ExitCode)" | Set-Content "$T\pair-A.exit" }
 'after'    { Run 'after' ("recipe launch $(Rid 'lp-pi') --workspace `"$D\ws-B`" --exec `"cat /harness/marker-P /harness/marker-P-B 2>&1; ls -la /harness`"") | Out-Null }
 'stop'     { Run 'final-list' 'sandbox list' | Out-Null
              if ((Get-Content "$T\final-list.json" -Raw | ConvertFrom-Json).Count -ne 0) { 'ACTIVE SANDBOX LEFT - see CLEANUP'; exit 4 }
              Run 'audit' 'query-audit --limit 10000' | Out-Null
              Select-String -Path "$D\proxd.log" -Pattern 'harness folder' | Out-File "$T\proxd-harness-lines.txt"
              $p = Get-Process proxd -EA SilentlyContinue | Where-Object Path -eq "$Bun\proxd.exe"
              if ($p) { Stop-Process -Id $p.Id; "stopped $($p.Id)" } }
}
