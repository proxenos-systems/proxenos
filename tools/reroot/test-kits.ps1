# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Self-test of reroot-kit.ps1 on a SYNTHETIC seat in a fresh temp directory
# (never a real state dir; it starts, stops and inspects no process -- the
# lock is held by this test's own file handle). The Windows twin of
# test-kits.sh; prints one line per check and exits 0 iff all pass:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\reroot\test-kits.ps1
$ErrorActionPreference = 'Continue'
Set-StrictMode -Version 2
$kitScript = Join-Path $PSScriptRoot 'reroot-kit.ps1'
$ps = (Get-Process -Id $PID).Path
$T = Join-Path ([IO.Path]::GetTempPath()) ("reroot-kits-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $T | Out-Null
Set-Location -LiteralPath $T
$script:fails = 0
function Pass($n) { Write-Output "PASS  $n" }
function Bad($n) { Write-Output "FAIL  $n"; $script:fails++ }
# Run the kit in a child process (its refusals `exit 1`) through a one-line
# wrapper script: `powershell -File kit.ps1 -File a, b` would split the array,
# and a child `-EncodedCommand` makes the parent parse stderr as CLIXML.
# stderr comes back as ErrorRecords, read by their message so 5.1's console
# line-wrapping cannot split a refusal.
function Quote($a) { "'" + "$a".Replace("'", "''") + "'" }
$script:calls = 0
function Kit {
    $parts = foreach ($a in $args) {
        if ($a -is [array]) { ($a | ForEach-Object { Quote $_ }) -join ', ' }
        elseif ($a -is [string] -and $a -match '^-[A-Za-z]+$') { $a }
        else { Quote $a }
    }
    $script:calls++
    $wrapper = Join-Path $T "call-$script:calls.ps1"
    # The child's PowerShell location is $T while its .NET process directory
    # is elsewhere -- the state an interactive `cd` leaves -- so a relative
    # path tests the kit's own resolution.
    [IO.File]::WriteAllText($wrapper, "[Environment]::CurrentDirectory = [IO.Path]::GetTempPath()`nSet-Location -LiteralPath $(Quote $T)`n$script:prelude`n& $(Quote $kitScript) $($parts -join ' ')`nexit `$LASTEXITCODE`n")
    $out = & $ps -NoProfile -ExecutionPolicy Bypass -File $wrapper 2>&1 | ForEach-Object {
        if ($_ -is [Management.Automation.ErrorRecord]) { $_.Exception.Message } else { "$_" }
    }
    @{ Code = $LASTEXITCODE; Out = ($out -join "`n") }
}
# Code run in the kit's process before it starts (empty unless a test sets
# it): the lock probe below defines a Copy-Item proxy there, which resolves
# ahead of the cmdlet for every copy the kit makes.
$script:prelude = ''
function LockProbe([string]$probes) {
    "function Copy-Item { [CmdletBinding()] param([string]`$LiteralPath, [string]`$Destination, [switch]`$Recurse, [switch]`$Force)`n" +
    "  try { `$h = [IO.File]::Open($(Quote (Join-Path $T 'seat\daemon.lock')), 'Open', 'ReadWrite', 'None'); `$h.Dispose(); Add-Content -LiteralPath $(Quote $probes) 'free' }`n" +
    "  catch [IO.IOException] { Add-Content -LiteralPath $(Quote $probes) 'held' }`n" +
    "  Microsoft.PowerShell.Management\Copy-Item @PSBoundParameters }"
}
function AllHeld([string]$probes) {
    (Test-Path -LiteralPath $probes) -and -not ((Get-Content -LiteralPath $probes) -contains 'free')
}
function Check($name, [bool]$ok) { if ($ok) { Pass $name } else { Bad $name } }
function ExpectRefusal($name, $want) {
    $r = Kit @args
    if ($r.Code -eq 0) { Bad "$name (exited 0)" }
    elseif ($r.Out.Contains($want)) { Pass $name }
    else { Bad "$name (wrong refusal: $($r.Out.Trim()))" }
}
function Put($path, $text) { [IO.File]::WriteAllText((Join-Path $T $path), $text) }
function Read($path) { [IO.File]::ReadAllText((Join-Path $T $path)) }

$oldA = '00000000-0000-4000-8000-736561742d61'; $oldB = '00000000-0000-4000-8000-736561742d62'
$newA = '11111111-1111-4111-8111-111111111111'; $newB = '22222222-2222-4222-8222-222222222222'
foreach ($d in 'seat\mesh', 'seat\ssh', 'seat\approval\factors', 'outside', 'new') { New-Item -ItemType Directory -Path $d -Force | Out-Null }
Put 'seat\mesh\root-pub.sec1' 'old-root'; Put 'seat\mesh\snapshot.bin' 'old-snapshot'; Put 'seat\mesh\voucher.b64' 'old-voucher'
Put 'outside\grants.bin' 'old-grants'; Put 'seat\approval\factors\u1.json' 'enrolled'
Put 'seat\mesh\transport.key' 'SECRET-transport'; Put 'seat\mesh\capability.key' 'SECRET-capability'
$grantsToml = (Join-Path $T 'outside\grants.bin').Replace('\', '\\')
Put 'seat\config.toml' "[mesh]`nverifier_policy = `"production`"`n`n[grants]`nenforce = `"on`"`nset_path = `"$grantsToml`"  # off the default`n"
Put 'seat\ssh\host-pins' "$oldA.mesh ssh-ed25519 AAAAPIN`n"
Put 'ssh_config' "Host $oldB.mesh`n  User op`n"
Put 'seat\daemon.lock' ''
# The new root's artifacts are REAL signed fixtures (the mesh-cert vectors:
# one root, its snapshot, its grant set): the switch's root-binding check
# decodes them. From the repo, or a `vectors\` dir beside this script.
$V = Join-Path $PSScriptRoot '..\..\crates\proxenos-mesh-cert\tests\vectors'
if (-not (Test-Path -LiteralPath $V)) { $V = Join-Path $PSScriptRoot 'vectors' }
Copy-Item -LiteralPath (Join-Path $V 'root-pub.sec1') -Destination 'new\root-pub.sec1'
Copy-Item -LiteralPath (Join-Path $V 'snapshot-v3-1.bin') -Destination 'new\snapshot.bin'
Copy-Item -LiteralPath (Join-Path $V 'grant-set-v1.bin') -Destination 'new\grant-set.bin'
function Same($a, $b) { (Get-FileHash -LiteralPath (Join-Path $T $a)).Hash -eq (Get-FileHash -LiteralPath (Join-Path $T $b)).Hash }
# Another root and a grant set claiming it: the swapped-root pair.
$other = [byte[]](@(4) + (1..64))
[IO.File]::WriteAllBytes((Join-Path $T 'other-root.sec1'), $other)
$payload = [byte[]](@(0x08, 0x01, 0x10, 0x01, 0x1a, $other.Length) + $other)
[IO.File]::WriteAllBytes((Join-Path $T 'other-grants.bin'), [byte[]](@(0x0a, $payload.Length) + $payload))
Put 'map.tsv' "$oldA`t$newA`n$oldB`t$newB`n"
$seat = Join-Path $T 'seat'

# --- capture
$r = Kit -Mode Capture -StateDir $seat -KitRoot (Join-Path $T 'kits') -Ref (Join-Path $T 'ssh_config')
$K = (Get-ChildItem -LiteralPath (Join-Path $T 'kits') -Directory | Select-Object -First 1).FullName
$oldFp = (Get-FileHash -Algorithm SHA256 -LiteralPath 'seat\mesh\root-pub.sec1').Hash.ToLowerInvariant().Substring(0, 16)
Check 'capture names the kit by the old root fingerprint' ($r.Code -eq 0 -and (Split-Path -Leaf $K).StartsWith("mesh.$oldFp-"))
$kitAcl = Get-Acl -LiteralPath $K
$kitSids = @($kitAcl.Access | ForEach-Object { $_.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value } | Sort-Object -Unique)
$wantSids = @([Security.Principal.WindowsIdentity]::GetCurrent().User.Value, 'S-1-5-18', 'S-1-5-32-544') | Sort-Object -Unique
Check 'capture restricts the kit (no inheritance; the user, SYSTEM, Administrators)' ($kitAcl.AreAccessRulesProtected -and (($kitSids -join ',') -eq ($wantSids -join ',')))
Check 'capture resolves the grant set outside state\mesh' ((Get-Content -LiteralPath "$K\MANIFEST.tsv" -Raw).Contains((Join-Path $T 'outside\grants.bin')))
Check 'capture copies the voucher' ((Get-Content -LiteralPath "$K\files\voucher" -Raw) -eq 'old-voucher')
Check 'capture leaves the private keys out of the kit' (-not (Get-ChildItem -LiteralPath $K -Recurse -File | Select-String -SimpleMatch 'SECRET' -List))
Check 'capture keeps the rest of state\mesh' (Test-Path -LiteralPath "$K\mesh\snapshot.bin")
Check 'capture records the approval enrollment as a directory' ((Get-Content -LiteralPath "$K\MANIFEST.tsv" -Raw) -match 'approval-factors.*DIR:')
ExpectRefusal 'capture refuses a non-seat dir' 'not a seat state dir' -Mode Capture -StateDir (Join-Path $T 'outside') -KitRoot (Join-Path $T 'kits')

# --- stage
$r = Kit -Mode Stage -Map (Join-Path $T 'map.tsv') -StageDir (Join-Path $T 'staged') -File (Join-Path $T 'seat\ssh\host-pins'), (Join-Path $T 'ssh_config')
Check 'stage finds both old uuids' ($r.Out.Contains('2 line(s) name an old uuid; staged 2 file(s)'))
Check 'stage writes the new uuid into the pin' ((Read 'staged\1.staged').Contains("$newA.mesh ssh-ed25519 AAAAPIN"))
Check 'stage never edits in place' ((Read 'seat\ssh\host-pins').Contains("$oldA.mesh"))
# A one-row map must stay one pair (no character-level replacement).
Put 'map1.tsv' "$oldA`t$newA`n"
$r = Kit -Mode Stage -Map 'map1.tsv' -StageDir 'staged-one' -File 'seat\ssh\host-pins'
Check 'stage with a one-row map rewrites the uuid and nothing else' ($r.Code -eq 0 -and (Read 'staged-one\1.staged') -eq "$newA.mesh ssh-ed25519 AAAAPIN`n")
# Case: the rewrite is case-sensitive, so the match is too, and an
# upper-case spelling is reported, never silently left behind.
Put 'upper.conf' "Host $($oldA.ToUpperInvariant()).mesh`nHost $oldA.mesh`n"
$r = Kit -Mode Stage -Map 'map1.tsv' -StageDir 'staged-upper' -File 'upper.conf'
Check 'stage counts only the case it rewrites, and warns on an upper-case spelling' ($r.Code -eq 0 -and $r.Out.Contains('1 line(s)') -and $r.Out.Contains('WARNING') -and (Read 'staged-upper\1.staged') -eq "Host $($oldA.ToUpperInvariant()).mesh`nHost $newA.mesh`n")
# A chained map (a new uuid that is also an old one) would rewrite twice.
Put 'chained.tsv' "$oldA`t$newA`n$newA`t$newB`n"
ExpectRefusal 'stage refuses a map whose old and new sets overlap' 'must be disjoint' -Mode Stage -Map 'chained.tsv' -StageDir 'staged-chained' -File 'ssh_config'
# Relative paths resolve against the PowerShell location, not the process's.
$r = Kit -Mode Capture -StateDir 'seat' -KitRoot 'kits-rel' -DryRun
Check 'capture resolves relative paths against the PowerShell location' ($r.Code -eq 0 -and $r.Out.Contains((Join-Path $T 'seat')))

# --- switch refusals
# A staged file gone missing must refuse before the first write.
$null = Kit -Mode Stage -Map (Join-Path $T 'map.tsv') -StageDir (Join-Path $T 'staged-gap') -File (Join-Path $T 'seat\ssh\host-pins')
Remove-Item -LiteralPath (Join-Path $T 'staged-gap\1.staged')
ExpectRefusal 'switch refuses a missing staged file' '1.staged missing' -Mode Switch -StateDir $seat -Kit $K -RootPub (Join-Path $T 'new\root-pub.sec1') -Snapshot (Join-Path $T 'new\snapshot.bin') -GrantSet (Join-Path $T 'new\grant-set.bin') -Staged (Join-Path $T 'staged-gap')
Check 'the refused switch wrote nothing' ((Read 'seat\mesh\root-pub.sec1') -eq 'old-root')
$sw = @('-Mode', 'Switch', '-StateDir', $seat, '-Kit', $K, '-RootPub', (Join-Path $T 'new\root-pub.sec1'), '-Snapshot', (Join-Path $T 'new\snapshot.bin'))
ExpectRefusal 'switch demands a stated grant plane' 'exactly one of -GrantSet' @sw
$held = [IO.File]::Open((Join-Path $T 'seat\daemon.lock'), 'Open', 'ReadWrite', 'None')
ExpectRefusal 'switch refuses a held state lock' 'held by a running proxd' @sw -GrantSet (Join-Path $T 'new\grant-set.bin')
$held.Dispose()
ExpectRefusal 'switch refuses the same root' 'already pins' -Mode Switch -StateDir $seat -Kit $K -RootPub (Join-Path $T 'seat\mesh\root-pub.sec1') -Snapshot (Join-Path $T 'new\snapshot.bin') -GrantSet (Join-Path $T 'new\grant-set.bin')
Put 'uncaptured.conf' "Host $oldA.mesh`n"
$null = Kit -Mode Stage -Map (Join-Path $T 'map.tsv') -StageDir (Join-Path $T 'uncaptured') -File (Join-Path $T 'uncaptured.conf')
ExpectRefusal 'switch refuses a staged target the kit lacks' 'is not in the kit' @sw -GrantSet (Join-Path $T 'new\grant-set.bin') -Staged (Join-Path $T 'uncaptured')
Put 'outside\grants.bin' 'old-grantsx'
ExpectRefusal 'switch refuses a kit older than the seat' 'changed since capture' @sw -GrantSet (Join-Path $T 'new\grant-set.bin')
Put 'outside\grants.bin' 'old-grants'
ExpectRefusal 'switch refuses a snapshot of another root' 'claims root' -Mode Switch -StateDir $seat -Kit $K -RootPub (Join-Path $T 'other-root.sec1') -Snapshot (Join-Path $T 'new\snapshot.bin') -GrantSet (Join-Path $T 'new\grant-set.bin')
ExpectRefusal 'switch refuses a grant set of another root' 'other-grants.bin claims root' @sw -GrantSet (Join-Path $T 'other-grants.bin')
ExpectRefusal 'switch refuses an artifact that does not decode' 'does not decode as a signed snapshot' -Mode Switch -StateDir $seat -Kit $K -RootPub (Join-Path $T 'new\root-pub.sec1') -Snapshot (Join-Path $T 'ssh_config') -GrantSet (Join-Path $T 'new\grant-set.bin')
ExpectRefusal 'switch refuses -NoGrantSet on an enforcing seat' 'enforce = "on"' @sw -NoGrantSet
# Valid TOML spellings the kit's reader does not parse must refuse, never
# read as "off": a dotted key, an inline table, a quoted key.
New-Item -ItemType Directory -Path 'oddseat\mesh' -Force | Out-Null
$i = 0
foreach ($spelling in @('grants.enforce = "on"', 'grants = { enforce = "on" }', "[grants]`n`"enforce`" = `"on`"")) {
    $i++
    Put 'oddseat\config.toml' "$spelling`n"
    ExpectRefusal "switch refuses an enforce spelling it cannot read ($i)" 'not a plain quoted string' -Mode Switch -StateDir (Join-Path $T 'oddseat') -Kit $K -RootPub (Join-Path $T 'new\root-pub.sec1') -Snapshot (Join-Path $T 'new\snapshot.bin') -NoGrantSet
}
Put 'oddseat\config.toml' "[grants]`n# enforce = `"on`" is the default elsewhere`nenforce = `"off`"`n"
ExpectRefusal 'a commented mention of enforce still reads the real value' 'was captured for' -Mode Switch -StateDir (Join-Path $T 'oddseat') -Kit $K -RootPub (Join-Path $T 'new\root-pub.sec1') -Snapshot (Join-Path $T 'new\snapshot.bin') -NoGrantSet
# A pin written after the kit was captured, then staged: the switch must
# refuse, or it overwrites bytes no rollback holds.
$pins = Read 'seat\ssh\host-pins'
Put 'seat\ssh\host-pins' ($pins + "$oldB.mesh ssh-ed25519 AAAANEWER`n")
$null = Kit -Mode Stage -Map (Join-Path $T 'map.tsv') -StageDir (Join-Path $T 'drifted') -File (Join-Path $T 'seat\ssh\host-pins')
ExpectRefusal 'switch refuses a staged target changed since capture' 'changed since capture; re-capture the kit, then re-stage' @sw -GrantSet (Join-Path $T 'new\grant-set.bin') -Staged (Join-Path $T 'drifted')
Put 'seat\ssh\host-pins' $pins
Check 'no refusal wrote anything' ((Read 'seat\mesh\root-pub.sec1') + (Read 'seat\mesh\voucher.b64') -eq 'old-rootold-voucher')

# --- switch
$r = Kit @sw -GrantSet (Join-Path $T 'new\grant-set.bin') -Staged (Join-Path $T 'staged') -DryRun
Check 'dry run writes nothing' ($r.Code -eq 0 -and (Read 'seat\mesh\root-pub.sec1') -eq 'old-root')
# A same-second earlier run's displaced dirs (this second and the next
# nine): the switch must take a fresh name and leave theirs untouched.
$t0 = [DateTime]::UtcNow
foreach ($i in 0..9) {
    $d = Join-Path $K ('displaced-switch-{0}-001' -f $t0.AddSeconds($i).ToString("yyyyMMdd'T'HHmmss'Z'"))
    New-Item -ItemType Directory -Path $d -Force | Out-Null
    [IO.File]::WriteAllText((Join-Path $d 'voucher'), 'sentinel')
}
$script:prelude = LockProbe (Join-Path $T 'lock-probes')
$r = Kit @sw -GrantSet (Join-Path $T 'new\grant-set.bin') -Staged (Join-Path $T 'staged')
$script:prelude = ''
Check 'the switch held the state lock through every copy' (AllHeld (Join-Path $T 'lock-probes'))
Check 'earlier same-second displaced dirs are untouched' (-not (Get-ChildItem -Path "$K\displaced-switch-*-001\voucher" | Where-Object { [IO.File]::ReadAllText($_.FullName) -ne 'sentinel' }))
New-Item -ItemType Directory -Path (Join-Path $T 'sentinels') | Out-Null
Get-ChildItem -Path "$K\displaced-switch-*-001" -Directory | Where-Object { [IO.File]::ReadAllText((Join-Path $_.FullName 'voucher')) -eq 'sentinel' } | Move-Item -Destination (Join-Path $T 'sentinels')
Check 'switch installs the new root and snapshot' ($r.Code -eq 0 -and (Same 'seat\mesh\root-pub.sec1' 'new\root-pub.sec1') -and (Same 'seat\mesh\snapshot.bin' 'new\snapshot.bin'))
Check 'switch installs the grant set at its resolved path' (Same 'outside\grants.bin' 'new\grant-set.bin')
Check 'switch clears the cached voucher' (-not (Test-Path -LiteralPath 'seat\mesh\voucher.b64'))
Check 'switch keeps the cleared voucher in the kit' ((Get-Content -Raw -Path "$K\displaced-switch-*\voucher") -eq 'old-voucher')
Check 'switch applies the staged pin and alias' ((Read 'seat\ssh\host-pins').Contains("$newA.mesh") -and (Read 'ssh_config').Contains("$newB.mesh"))

# --- restore
Put 'seat\mesh\voucher.b64' 'new-voucher'; Put 'seat\approval\factors\u1.json' 'reenrolled'
[IO.File]::AppendAllText("$K\files\grant-set", 'x') # the kit damaged in transit
ExpectRefusal 'restore refuses a damaged kit' 'does not match its captured digest' -Mode Restore -StateDir $seat -Kit $K
Check 'the refused restore wrote nothing' ((Same 'seat\mesh\root-pub.sec1' 'new\root-pub.sec1') -and (Same 'outside\grants.bin' 'new\grant-set.bin'))
[IO.File]::WriteAllText("$K\files\grant-set", 'old-grants')
# A captured voucher that no longer matches (the daemon rewrote it during
# capture) does not block a rollback that takes the switch's newer one.
[IO.File]::WriteAllText("$K\files\voucher", 'torn')
$script:prelude = LockProbe (Join-Path $T 'lock-probes-restore')
$r = Kit -Mode Restore -StateDir $seat -Kit $K
$script:prelude = ''
Check 'the restore held the state lock through every copy' (AllHeld (Join-Path $T 'lock-probes-restore'))
Check 'restore returns the old root and snapshot' ($r.Code -eq 0 -and (Read 'seat\mesh\root-pub.sec1') + (Read 'seat\mesh\snapshot.bin') -eq 'old-rootold-snapshot')
Check 'restore returns the old grant set at its recorded path' ((Read 'outside\grants.bin') -eq 'old-grants')
Check 'restore returns the old-root voucher' ((Read 'seat\mesh\voucher.b64') -eq 'old-voucher')
Check 'restore returns the old pin and alias' ((Read 'seat\ssh\host-pins').Contains("$oldA.mesh") -and (Read 'ssh_config').Contains("$oldB.mesh"))
Check 'restore returns the old enrollment' ((Read 'seat\approval\factors\u1.json') -eq 'enrolled')
Check 'restore keeps what it displaced' ((Get-Content -Raw -Path "$K\displaced-restore-*\voucher") -eq 'new-voucher')
Check 'the kit logged both moves' (((Get-Content -LiteralPath "$K\LOG.tsv") | ForEach-Object { ($_ -split "`t")[1] }) -join ' ' -eq 'switch restore')

# IN-PROCESS, as the runbook runs it in a console: the lock handle must be
# released when the kit returns AND when it fails, or proxd (and a retry in
# the same console) would find daemon.lock held.
function LockFree {
    try { $h = [IO.File]::Open((Join-Path $T 'seat\daemon.lock'), 'OpenOrCreate', 'ReadWrite', 'None'); $h.Dispose(); $true }
    catch [IO.IOException] { $false }
}
$null = & $kitScript -Mode Restore -StateDir $seat -Kit $K 2>&1
Check 'an in-console restore releases the state lock when it returns' ($LASTEXITCODE -eq 0 -and (LockFree))
$null = & $kitScript -Mode Switch -StateDir $seat -Kit $K -RootPub (Join-Path $T 'new\root-pub.sec1') -Snapshot (Join-Path $T 'new\snapshot.bin') -NoGrantSet 2>&1
Check 'an in-console switch that fails releases the state lock' ($LASTEXITCODE -eq 1 -and (LockFree))

Write-Output "$script:fails check(s) failed; scratch: $T"
if ($script:fails -ne 0) { exit 1 }
