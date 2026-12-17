# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The re-root kit for a Windows seat (mjolnir) -- the PowerShell twin of
# kit-capture.sh / references.sh / seat-switch.sh / seat-restore.sh, with
# the SAME kit format (MANIFEST.tsv, files/<role>, displaced-*), so the
# runbook reads one procedure. Windows PowerShell 5.1 or pwsh 7.
#
#   reroot-kit.ps1 -Mode Capture -StateDir <dir> -KitRoot <dir> [-Ref <file>...] [-DryRun]
#   reroot-kit.ps1 -Mode Stage   -Map <identity-map.tsv> -StageDir <dir> -File <file>...
#   reroot-kit.ps1 -Mode Switch  -StateDir <dir> -Kit <kit> -RootPub <f> -Snapshot <f>
#                                (-GrantSet <f> | -NoGrantSet) [-Staged <dir>] [-DryRun]
#   reroot-kit.ps1 -Mode Restore -StateDir <dir> -Kit <kit> [-DryRun]
#
# What each mode does, and why, is the bash scripts' header text. The
# Windows differences:
#  - "stopped" is proven by daemon.lock alone: proxd holds it with an
#    exclusive share-mode-0 open for its whole life (proxenos-store
#    StateLock), so a sharing violation on open = a live daemon. The kit
#    NEVER finds, stops or kills a process: stopping the seat (the task stop,
#    then any surviving runner or proxd.exe) is the operator's step in the
#    runbook, done before Switch or Restore.
#  - proxd refuses keys it does not own; files written here are owned by the
#    user running the kit. Run it AS the seat's user at the console, or fix
#    ownership afterwards (the test mesh's `icacls ... /setowner` line).
#    Capture restricts the kit to that user, SYSTEM and Administrators.
#  - the state-lock handle is released when the kit returns or fails, so
#    running it in a console never leaves daemon.lock held afterwards.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][ValidateSet('Capture', 'Stage', 'Switch', 'Restore')][string]$Mode,
    [string]$StateDir,
    [string]$KitRoot,
    [string]$Kit,
    [string[]]$Ref = @(),
    [string]$RootPub,
    [string]$Snapshot,
    [string]$GrantSet,
    [switch]$NoGrantSet,
    [string]$Staged,
    [string]$Map,
    [string]$StageDir,
    [string[]]$File = @(),
    [switch]$DryRun
)
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

# The state-lock handle (Switch, Restore). The kit usually runs IN the
# operator's console, so "until the process exits" would be the console's
# life: every exit path disposes it (Fail here, the rest in the finally
# around the mode switch), or proxd could not start afterwards.
$script:stateLock = $null
function ReleaseStateLock { if ($script:stateLock) { $script:stateLock.Dispose(); $script:stateLock = $null } }
function Fail([string]$msg) { ReleaseStateLock; [Console]::Error.WriteLine("reroot-kit: $msg"); exit 1 }
function Act([string]$what, [scriptblock]$do) {
    if ($DryRun) { Write-Output "dry-run: $what" } else { & $do }
}
function Sha256([string]$path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }
function TreeSha256([string]$dir) {
    $root = (Resolve-Path -LiteralPath $dir).Path
    $lines = Get-ChildItem -LiteralPath $root -Recurse -File |
        ForEach-Object { '{0} {1}' -f (Sha256 $_.FullName), $_.FullName.Substring($root.Length).Replace('\', '/') } |
        Sort-Object -CaseSensitive
    $bytes = [Text.Encoding]::UTF8.GetBytes((($lines | ForEach-Object { "$_`n" }) -join ''))
    $sha = [Security.Cryptography.SHA256]::Create()
    (($sha.ComputeHash($bytes) | ForEach-Object { $_.ToString('x2') }) -join '')
}
function RootFp([string]$path) { (Sha256 $path).Substring(0, 16) }
function Hex([byte[]]$bytes) { ($bytes | ForEach-Object { $_.ToString('x2') }) -join '' }

# One protobuf message's length-delimited fields by tag (a repeated
# singular field: the last wins); $null when the bytes do not decode.
function ProtoFields([byte[]]$b) {
    $out = @{}; $i = 0
    while ($i -lt $b.Length) {
        $key = [long]0; $shift = 0
        do {
            if ($i -ge $b.Length) { return $null }
            $c = $b[$i]; $i++; $key = $key -bor ([long]($c -band 0x7F) -shl $shift); $shift += 7
        } while ($c -ge 0x80)
        $tag = [int]($key -shr 3); $wire = [int]($key -band 7)
        if ($wire -eq 0) {
            do { if ($i -ge $b.Length) { return $null }; $c = $b[$i]; $i++ } while ($c -ge 0x80)
        } elseif ($wire -eq 2) {
            $n = [long]0; $shift = 0
            do {
                if ($i -ge $b.Length) { return $null }
                $c = $b[$i]; $i++; $n = $n -bor ([long]($c -band 0x7F) -shl $shift); $shift += 7
            } while ($c -ge 0x80)
            if ($i + $n -gt $b.Length) { return $null }
            $seg = New-Object byte[] $n
            [Array]::Copy($b, $i, $seg, 0, $n)
            $out[$tag] = $seg; $i += $n
        } elseif ($wire -eq 1) { $i += 8 } elseif ($wire -eq 5) { $i += 4 } else { return $null }
    }
    if ($i -ne $b.Length) { return $null }
    return $out
}

# The root a signed snapshot or grant set CLAIMS: field 3
# (`authority_key_sec1`) of the payload in field 1 -- the claim proxd matches
# byte-equal against its pinned root before any signature check. A
# structural ROOT-BINDING read, not a verification (the signatures are
# checked offline in the runbook's sections 6/7 and by proxd at install).
function AuthorityClaim([string]$file) {
    $outer = ProtoFields ([IO.File]::ReadAllBytes($file))
    if (-not $outer -or -not $outer.ContainsKey(1)) { return $null }
    $inner = ProtoFields $outer[1]
    if (-not $inner -or -not $inner.ContainsKey(3)) { return $null }
    $sha = [Security.Cryptography.SHA256]::Create()
    [pscustomobject]@{ Hex = (Hex $inner[3]); Fp = (Hex $sha.ComputeHash($inner[3])).Substring(0, 16) }
}
function Stamp { (Get-Date).ToUniversalTime().ToString("yyyyMMdd'T'HHmmss'Z'") }
# Resolve against the PowerShell location, never the .NET process directory:
# Set-Location does not move the latter, so GetFullPath on a relative path
# would name a different file than Test-Path and Join-Path do.
function Abs([string]$path) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($path) }

# One `key = "..."` / `key = '...'` from a TOML table. Basic strings may use
# `\\` for a backslash (the Windows path spelling); any other escape refuses.
function TomlString([string]$file, [string]$table, [string]$key) {
    if (-not (Test-Path -LiteralPath $file)) { return $null }
    # Any other valid TOML spelling of the key (dotted, inline table, quoted
    # key or header) is refused rather than read as absent: an enforcing
    # seat must never read as off, nor a path override as the default.
    $current = ''
    $mentioned = $false
    $named = "(^|[^A-Za-z0-9_-])[`"']?$([regex]::Escape($key))[`"']?\s*="
    foreach ($line in Get-Content -LiteralPath $file) {
        if (($line -replace '#.*$', '') -match $named) { $mentioned = $true }
        if ($line -match '^\s*\[') { $current = ($line -replace '\s*#.*$', '') -replace '\s', ''; continue }
        if ($current -ne "[$table]") { continue }
        if ($line -match "^\s*$([regex]::Escape($key))\s*=\s*(.*?)\s*(#.*)?$") {
            $v = $Matches[1]
            if ($v -match "^'([^']*)'$") { return $Matches[1] }
            if ($v -match '^"((?:[^"\\]|\\\\)*)"$') { return $Matches[1].Replace('\\', '\') }
            Fail "$file`: [$table] $key is not a plain quoted string; resolve it by hand"
        }
    }
    if ($mentioned) { Fail "$file`: [$table] $key is not a plain quoted string; resolve it by hand" }
    return $null
}

function SeatPaths([string]$state) {
    $config = Join-Path $state 'config.toml'
    $mesh = Join-Path $state 'mesh'
    $p = [ordered]@{ State = $state; Config = $config; Mesh = $mesh }
    $v = TomlString $config 'mesh' 'root_pub_path'; $p.RootPub = if ($v) { $v } else { Join-Path $mesh 'root-pub.sec1' }
    $v = TomlString $config 'mesh' 'snapshot_path'; $p.Snapshot = if ($v) { $v } else { Join-Path $mesh 'snapshot.bin' }
    $v = TomlString $config 'grants' 'set_path'; $p.GrantSet = if ($v) { $v } else { Join-Path $mesh 'grant-set.bin' }
    foreach ($k in 'RootPub', 'Snapshot', 'GrantSet') {
        if (-not [IO.Path]::IsPathRooted($p[$k])) { Fail "$config`: $k path $($p[$k]) is relative" }
    }
    $p.Voucher = Join-Path $mesh 'voucher.b64'
    $p.HostPins = Join-Path (Join-Path $state 'ssh') 'host-pins'
    $p.Factors = Join-Path (Join-Path $state 'approval') 'factors'
    return $p
}

# Hold proxd's state lock for the REST of this run: an exclusive
# (share-mode-0) handle on daemon.lock, created if absent, kept open until
# the kit returns or fails (ReleaseStateLock) -- so a task that relaunches
# proxd mid-run cannot boot it on half-switched files (its own open fails
# with a sharing violation). A dry run only checks and writes nothing.
function HoldStateLock([string]$state) {
    if ($DryRun) { RequireStopped $state; return }
    $lock = Join-Path $state 'daemon.lock'
    try {
        $script:stateLock = [IO.File]::Open($lock, [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    } catch [IO.IOException] {
        Fail "$state is held by a running proxd (daemon.lock is open): stop the seat (task stop, then any surviving runner or proxd.exe) first"
    }
}
function RequireStopped([string]$state) {
    $lock = Join-Path $state 'daemon.lock'
    if (-not (Test-Path -LiteralPath $lock)) { return }
    try {
        $h = [IO.File]::Open($lock, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
        $h.Dispose()
    } catch [IO.IOException] {
        Fail "$state is held by a running proxd (daemon.lock is open): stop the seat (task stop, then any surviving runner or proxd.exe) first"
    }
}

function InstallAtomic([string]$src, [string]$dst) {
    Act "copy $src -> $dst (beside, then rename)" {
        $dir = Split-Path -Parent $dst
        if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }
        Copy-Item -LiteralPath $src -Destination "$dst.reroot-new" -Force
        Move-Item -LiteralPath "$dst.reroot-new" -Destination $dst -Force
    }
}
function Displace([string]$live, [string]$aside, [string]$name) {
    if (-not (Test-Path -LiteralPath $live)) { return }
    if (Test-Path -LiteralPath (Join-Path $aside $name)) { Fail "$aside\$name exists; refusing to overwrite a displaced file" }
    Act "move $live -> $aside\$name" {
        if (-not (Test-Path -LiteralPath $aside)) { New-Item -ItemType Directory -Path $aside | Out-Null }
        Move-Item -LiteralPath $live -Destination (Join-Path $aside $name)
    }
}
# A displaced-* directory name no earlier run used: `<prefix>-<UTC ts>-NNN`,
# the first free NNN (a same-second second run gets its own directory; the
# zero padding keeps name order newest-last for restore's voucher pick).
function FreshDir([string]$prefix) {
    $ts = Stamp; $n = 1
    while (Test-Path -LiteralPath ('{0}-{1}-{2:D3}' -f $prefix, $ts, $n)) { $n++ }
    '{0}-{1}-{2:D3}' -f $prefix, $ts, $n
}
function ReadManifest([string]$kit) {
    $m = Join-Path $kit 'MANIFEST.tsv'
    if (-not (Test-Path -LiteralPath $m)) { Fail "$kit`: no MANIFEST.tsv (capture first)" }
    Get-Content -LiteralPath $m | Where-Object { $_ } | ForEach-Object {
        $f = $_ -split "`t"
        [pscustomobject]@{ Role = $f[0]; Live = $f[1]; Dest = $f[2]; Digest = $f[3] }
    }
}
function CheckKitSeat([string]$kit, [string]$state) {
    $recorded = (Get-Content -LiteralPath (Join-Path $kit 'state-dir') -TotalCount 1)
    if ($recorded -ne $state) { Fail "$kit was captured for $recorded, not $state" }
}

# Every path parameter resolved ONCE against the PowerShell location: the
# .NET file APIs below would otherwise resolve a relative path against the
# process directory, which `cd` does not move.
foreach ($name in 'StateDir', 'KitRoot', 'Kit', 'RootPub', 'Snapshot', 'GrantSet', 'Staged', 'Map', 'StageDir') {
    $v = Get-Variable -Name $name -ValueOnly
    if ($v) { Set-Variable -Name $name -Value (Abs $v) }
}
$Ref = @($Ref | ForEach-Object { Abs $_ })
$File = @($File | ForEach-Object { Abs $_ })

try {
switch ($Mode) {
    'Capture' {
        if (-not $StateDir -or -not $KitRoot) { Fail '-StateDir and -KitRoot are required' }
        if (-not (Test-Path -LiteralPath (Join-Path $StateDir 'mesh'))) { Fail "$StateDir\mesh: not a seat state dir" }
        $state = Abs $StateDir
        $p = SeatPaths $state
        if (-not (Test-Path -LiteralPath $p.RootPub)) { Fail "$($p.RootPub): no pinned root to capture" }
        $fp = RootFp $p.RootPub
        $kit = Join-Path (Abs $KitRoot) "mesh.$fp-$(Stamp)"
        if (Test-Path -LiteralPath $kit) { Fail "$kit exists" }
        Write-Output "seat $state`: root $fp -> kit $kit"
        # The mesh copy leaves out the private keys (*.key): no switch or
        # restore touches them, and the seat's secrets stay where they are.
        # The kit holds the voucher, config, pins and enrollments: restricted
        # like the bash kit's 0700 -- inheritance off, full control for the
        # user running the capture (run it AS the seat's user), SYSTEM and
        # BUILTIN\Administrators (as root reads a 0700 dir on unix; an admin
        # account running a later Switch or Restore can then read the kit),
        # nobody else. Set before any file lands, so every file inherits it.
        Act "create $kit (restricted ACL) and copy $($p.Mesh) without *.key" {
            New-Item -ItemType Directory -Path $kit -Force | Out-Null
            $me = [Security.Principal.WindowsIdentity]::GetCurrent().User
            $acl = New-Object Security.AccessControl.DirectorySecurity
            $acl.SetAccessRuleProtection($true, $false)
            foreach ($sid in @($me, (New-Object Security.Principal.SecurityIdentifier 'S-1-5-18'), (New-Object Security.Principal.SecurityIdentifier 'S-1-5-32-544'))) {
                $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule($sid, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
            }
            Set-Acl -LiteralPath $kit -AclObject $acl
            New-Item -ItemType Directory -Path (Join-Path $kit 'files') -Force | Out-Null
            $meshRoot = (Resolve-Path -LiteralPath $p.Mesh).Path
            Get-ChildItem -LiteralPath $meshRoot -Recurse -File | Where-Object { $_.Name -notlike '*.key' } | ForEach-Object {
                $dest = Join-Path (Join-Path $kit 'mesh') $_.FullName.Substring($meshRoot.Length).TrimStart('\', '/')
                New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
                Copy-Item -LiteralPath $_.FullName -Destination $dest
            }
        }
        $rows = New-Object System.Collections.Generic.List[string]
        $roles = [ordered]@{
            'config' = $p.Config; 'root-pub' = $p.RootPub; 'snapshot' = $p.Snapshot; 'grant-set' = $p.GrantSet
            'voucher' = $p.Voucher; 'host-pins' = $p.HostPins; 'approval-factors' = $p.Factors
        }
        $i = 0
        foreach ($r in $Ref) {
            $i++
            if (-not (Test-Path -LiteralPath $r -PathType Leaf)) { Fail "-Ref $r`: not a file" }
            $roles["ref-$i"] = Abs $r
        }
        foreach ($role in $roles.Keys) {
            $live = $roles[$role]; $dest = "files/$role"
            # The digest is taken from the kit's COPY: a running daemon can
            # rewrite a file between a read and the copy, and the manifest
            # must describe the bytes the kit holds.
            $held = if ($DryRun) { $live } else { Join-Path $kit $dest }
            if (Test-Path -LiteralPath $live -PathType Container) {
                Act "copy $live" { Copy-Item -LiteralPath $live -Destination (Join-Path $kit $dest) -Recurse }
                $digest = "DIR:$(TreeSha256 $held)"
            } elseif (Test-Path -LiteralPath $live -PathType Leaf) {
                Act "copy $live" { Copy-Item -LiteralPath $live -Destination (Join-Path $kit $dest) }
                $digest = Sha256 $held
            } else { $digest = 'ABSENT'; $dest = '-' }
            Write-Output "  $role  $live  $digest"
            $rows.Add("$role`t$live`t$dest`t$digest")
        }
        Act "write $kit\MANIFEST.tsv" {
            [IO.File]::WriteAllText((Join-Path $kit 'MANIFEST.tsv'), (($rows | ForEach-Object { "$_`n" }) -join ''))
            [IO.File]::WriteAllText((Join-Path $kit 'old-root.fp'), "$fp`n")
            [IO.File]::WriteAllText((Join-Path $kit 'state-dir'), "$state`n")
        }
        Write-Output "kit: $kit"
    }
    'Stage' {
        if (-not $Map -or -not $StageDir -or $File.Count -eq 0) { Fail '-Map, -StageDir and -File are required' }
        if (Test-Path -LiteralPath $StageDir) { Fail "$StageDir exists; stage into a fresh directory" }
        # @(): with a one-row map the pipeline's single array would unwrap
        # into two strings, and the rewrite would replace characters.
        $pairs = @(Get-Content -LiteralPath $Map | Where-Object { $_ } | ForEach-Object {
            $f = $_ -split "`t"
            foreach ($u in $f[0], $f[1]) {
                if ($u -cnotmatch '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$') { Fail "$Map`: $u is not a canonical uuid" }
            }
            , @($f[0], $f[1])
        })
        # Chained replacements would rewrite a new uuid that is also an old
        # one (old_i -> new_i -> new_j): the two sets must be disjoint.
        $olds = @($pairs | ForEach-Object { $_[0] })
        $overlap = @($pairs | ForEach-Object { $_[1] } | Where-Object { $olds -ccontains $_ })
        if ($overlap.Count -gt 0) { Fail "$Map`: $($overlap[0]) is both an old and a new uuid; the old and new sets must be disjoint" }
        New-Item -ItemType Directory -Path $StageDir | Out-Null
        $targets = New-Object System.Collections.Generic.List[string]
        $n = 0; $total = 0
        foreach ($f in $File) {
            $abs = Abs $f
            $text = [IO.File]::ReadAllText($abs)
            # Case-sensitive, like the rewrite below (String.Replace); an
            # upper-case spelling is reported, not rewritten (the bash twin).
            $hits = @(Select-String -LiteralPath $abs -SimpleMatch -CaseSensitive -Pattern $olds)
            if (Select-String -LiteralPath $abs -SimpleMatch -CaseSensitive -Pattern ($olds | ForEach-Object { $_.ToUpperInvariant() }) -Quiet) {
                Write-Output "    WARNING: $abs has an upper-case old uuid; it is not rewritten -- edit it by hand"
            }
            if ($hits.Count -eq 0) { Write-Output "$abs`: no old uuid"; continue }
            $total += $hits.Count
            Write-Output "$abs`: $($hits.Count) line(s)"
            $hits | ForEach-Object { Write-Output "    $($_.LineNumber):$($_.Line)" }
            $n++
            foreach ($pair in $pairs) { $text = $text.Replace($pair[0], $pair[1]) }
            [IO.File]::WriteAllText((Join-Path $StageDir "$n.staged"), $text)
            $targets.Add("$n`t$abs`t$(Sha256 $abs)")
        }
        [IO.File]::WriteAllText((Join-Path $StageDir 'targets.tsv'), (($targets | ForEach-Object { "$_`n" }) -join ''))
        Write-Output "$total line(s) name an old uuid; staged $n file(s) in $StageDir"
    }
    'Switch' {
        if (-not $StateDir -or -not $Kit -or -not $RootPub -or -not $Snapshot) { Fail '-StateDir, -Kit, -RootPub and -Snapshot are required' }
        if ([bool]$GrantSet -eq [bool]$NoGrantSet) { Fail 'state the grant plane: exactly one of -GrantSet <file> or -NoGrantSet' }
        foreach ($f in @($RootPub, $Snapshot) + @($GrantSet | Where-Object { $_ })) {
            if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { Fail "$f`: not a file" }
        }
        $state = Abs $StateDir
        $p = SeatPaths $state
        HoldStateLock $state
        # No grantless window on an enforcing seat: under `enforce = "on"` a
        # seat with no set refuses every admission.
        if ($NoGrantSet -and (TomlString $p.Config 'grants' 'enforce') -eq 'on') {
            Fail '-NoGrantSet on a seat with [grants] enforce = "on" would leave it with no grants; install the new root''s grant set'
        }
        CheckKitSeat $Kit $state
        $manifest = @(ReadManifest $Kit)
        foreach ($row in $manifest | Where-Object { $_.Role -in 'config', 'root-pub', 'snapshot', 'grant-set' }) {
            if ($row.Digest -eq 'ABSENT') {
                if (Test-Path -LiteralPath $row.Live) { Fail "$($row.Role) $($row.Live) appeared since capture; re-capture the kit" }
            } elseif (-not (Test-Path -LiteralPath $row.Live -PathType Leaf) -or (Sha256 $row.Live) -ne $row.Digest) {
                Fail "$($row.Role) $($row.Live) changed since capture; re-capture the kit"
            }
        }
        $oldFp = (Get-Content -LiteralPath (Join-Path $Kit 'old-root.fp') -TotalCount 1)
        $newFp = RootFp $RootPub
        if ($newFp -eq $oldFp) { Fail "-RootPub is the root this seat already pins ($newFp)" }
        # Root BINDING, not verification: the snapshot and the grant set must
        # each claim -RootPub as their authority.
        $want = Hex ([IO.File]::ReadAllBytes((Abs $RootPub)))
        foreach ($art in @($Snapshot) + @($GrantSet | Where-Object { $_ })) {
            $claim = AuthorityClaim (Abs $art)
            if (-not $claim) { Fail "root-binding check: $art does not decode as a signed snapshot or grant set; nothing was installed" }
            if ($claim.Hex -ne $want) { Fail "root-binding check: $art claims root $($claim.Fp), -RootPub is $newFp; nothing was installed" }
        }
        $stagedRows = @()
        if ($Staged) {
            $tsv = Join-Path $Staged 'targets.tsv'
            if (-not (Test-Path -LiteralPath $tsv)) { Fail "$Staged`: no targets.tsv (stage first)" }
            $stagedRows = @(Get-Content -LiteralPath $tsv | Where-Object { $_ } | ForEach-Object { , ($_ -split "`t") })
            # Each target must be unchanged since CAPTURE (else the switch
            # overwrites bytes no rollback can bring back) and since staging.
            foreach ($s in $stagedRows) {
                $captured = $manifest | Where-Object { $_.Live -eq $s[1] } | Select-Object -First 1
                if (-not $captured) { Fail "staged target $($s[1]) is not in the kit; capture it with -Ref so a rollback restores it" }
                $now = Sha256 $s[1]
                if ($now -ne $captured.Digest) { Fail "staged target $($s[1]) changed since capture; re-capture the kit, then re-stage" }
                if ($now -ne $s[2]) { Fail "staged target $($s[1]) changed since staging; re-stage" }
                if (-not (Test-Path -LiteralPath (Join-Path $Staged "$($s[0]).staged") -PathType Leaf)) { Fail "$Staged\$($s[0]).staged missing" }
            }
        }
        $aside = FreshDir (Join-Path $Kit 'displaced-switch')
        Write-Output "seat $state`: root $oldFp -> $newFp"
        InstallAtomic $RootPub $p.RootPub
        InstallAtomic $Snapshot $p.Snapshot
        if ($GrantSet) { InstallAtomic $GrantSet $p.GrantSet } else { Displace $p.GrantSet $aside 'grant-set' }
        Displace $p.Voucher $aside 'voucher'
        foreach ($s in $stagedRows) { InstallAtomic (Join-Path $Staged "$($s[0]).staged") $s[1] }
        Act 'log' { Add-Content -LiteralPath (Join-Path $Kit 'LOG.tsv') -Value "$(Stamp)`tswitch`t$newFp" }
        Write-Output 'switched; the cached voucher is cleared. Start the seat (Start-ScheduledTask) yourself.'
    }
    'Restore' {
        if (-not $StateDir -or -not $Kit) { Fail '-StateDir and -Kit are required' }
        $state = Abs $StateDir
        CheckKitSeat $Kit $state
        HoldStateLock $state
        $manifest = @(ReadManifest $Kit)
        $switchVoucher = Get-ChildItem -LiteralPath $Kit -Directory -Filter 'displaced-switch-*' |
            Sort-Object Name | ForEach-Object { Join-Path $_.FullName 'voucher' } |
            Where-Object { Test-Path -LiteralPath $_ } | Select-Object -Last 1
        # Verify the WHOLE kit before the first write: a missing or damaged
        # kit file found halfway would leave a mixed old/new seat. The
        # captured voucher is not read when the switch moved a newer one
        # aside, so it is not required then.
        foreach ($row in $manifest | Where-Object { $_.Digest -ne 'ABSENT' -and -not ($_.Role -eq 'voucher' -and $switchVoucher) }) {
            $src = Join-Path $Kit $row.Dest
            $ok = if ($row.Digest.StartsWith('DIR:')) {
                (Test-Path -LiteralPath $src -PathType Container) -and "DIR:$(TreeSha256 $src)" -eq $row.Digest
            } else {
                (Test-Path -LiteralPath $src -PathType Leaf) -and (Sha256 $src) -eq $row.Digest
            }
            if (-not $ok) { Fail "kit file $src ($($row.Role)) is missing or does not match its captured digest; nothing was restored" }
        }
        $aside = FreshDir (Join-Path $Kit 'displaced-restore')
        Write-Output "seat $state`: restoring root $(Get-Content -LiteralPath (Join-Path $Kit 'old-root.fp') -TotalCount 1)"
        foreach ($row in $manifest) {
            if ($row.Role -eq 'voucher' -and $switchVoucher) {
                Displace $row.Live $aside $row.Role
                InstallAtomic $switchVoucher $row.Live
                Write-Output "  voucher  $($row.Live)  <- $switchVoucher"
                continue
            }
            if ($row.Digest -eq 'ABSENT') {
                if (Test-Path -LiteralPath $row.Live) { Displace $row.Live $aside $row.Role; Write-Output "  $($row.Role) moved aside" }
                continue
            }
            $src = Join-Path $Kit $row.Dest
            if ($row.Digest.StartsWith('DIR:')) {
                if ((Test-Path -LiteralPath $row.Live -PathType Container) -and "DIR:$(TreeSha256 $row.Live)" -eq $row.Digest) { Write-Output "  $($row.Role) unchanged"; continue }
                Displace $row.Live $aside $row.Role
                Act "copy $src -> $($row.Live)" { Copy-Item -LiteralPath $src -Destination $row.Live -Recurse }
            } else {
                if ((Test-Path -LiteralPath $row.Live -PathType Leaf) -and (Sha256 $row.Live) -eq $row.Digest) { Write-Output "  $($row.Role) unchanged"; continue }
                Displace $row.Live $aside $row.Role
                InstallAtomic $src $row.Live
            }
            Write-Output "  $($row.Role) restored"
        }
        Act 'log' { Add-Content -LiteralPath (Join-Path $Kit 'LOG.tsv') -Value "$(Stamp)`trestore`t$(Get-Content -LiteralPath (Join-Path $Kit 'old-root.fp') -TotalCount 1)" }
        Write-Output 'restored; start the seat (Start-ScheduledTask) yourself, then verify the old-root paths.'
    }
}
} finally {
    ReleaseStateLock
}
