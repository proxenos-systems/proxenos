# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Refuses a set of Windows programs unless all four are ours, signed, whole and
# timestamped. It reads files and changes nothing. Tests:
# scripts/test-check-windows-signatures.ps1.
#
#   & scripts\check-windows-signatures.ps1 -Folder <dir> -Mode ship `
#       -Subject <the certificate's whole subject> -ProfileNumber <our number> `
#       -Unsigned @{ 'proxd.exe' = <sha256>; ... } -SignTool <signtool.exe>
#
# -Mode test is for the signing service's test certificates: the same checks,
# but Windows must NOT trust the file, and the one flag on its chain must be the
# unknown root. So Windows must find that root, in the file or by itself: a chain
# that ends before one is refused. Whether the certificate was revoked is not
# looked at there. A root that stands in neither place can be given:
#
#       -TestRoot <file with that one certificate> -TestRootSha256 <the file's hash>
#
# It helps to find the way up and is not trusted: the unknown root must still be
# the one flag. With -Mode ship it is refused.
#
# It does not show which of our programs, or which build, stands under a name:
# -Unsigned is only compared for "differs". Take those hashes from the build's
# own output, right before signing.
#
# Every check looks at every file, so one run shows the whole damage, and what
# was found is printed before the verdict. The last line is `FAULTS: none`
# (exit 0) or `FAULTS: ` and the words of the checks that refused (exit 1);
# `FAULTS: stopped` means that an error ended it early, a refusal too. Only
# `FAULTS: none` WITH exit 0 is a pass: a value of the wrong type, or a parameter
# that does not exist, is refused by PowerShell itself, and then there is neither.
#
# It reads properties and exit codes and compares whole values. signtool's
# text goes to the log and is never read.
[CmdletBinding()]
param(
    [string]$Folder,
    [string]$Mode,
    [string]$Subject,
    [string]$ProfileNumber,
    [hashtable]$Unsigned,
    [string]$SignTool,
    [string]$TestRoot,
    [string]$TestRootSha256
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
trap {
    Write-Output "STOPPED: $_"
    Write-Output 'FAULTS: stopped'
    exit 1
}

$Programs = 'proxd.exe', 'proxenos-hcs-helper.exe', 'proxenos-ssh.exe', 'proxenos-test-client.exe'
$CodeSigning = '1.3.6.1.5.5.7.3.3'
# The second one stands in every customer's Public Trust certificate, the third
# (lifetime signing) in test certificates. None says whose certificate it is.
$GeneralNumbers = $CodeSigning, '1.3.6.1.4.1.311.97.1.0', '1.3.6.1.4.1.311.10.3.13'

$faults = @{}
function Fault([string]$check, [string]$what) {
    $faults[$check] = $true
    Write-Output "FAULT $check`: $what"
}

# Character by character. -ceq and -ccontains compare by the rules of language
# and skip invisible characters, so a fifth file could pass for one of ours.
function Has([string[]]$list, [string]$value) { [Array]::IndexOf($list, $value) -ge 0 }

# The certificate's list of uses, as numbers.
function Get-Uses($certificate) {
    foreach ($extension in $certificate.Extensions) {
        if ($extension -is [Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]) {
            foreach ($use in $extension.EnhancedKeyUsages) { $use.Value }
        }
    }
}

# SHA-256 of some bytes, as Get-FileHash writes it.
function Get-Sha256([byte[]]$bytes) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try { [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '') } finally { $hash.Dispose() }
}

# Why Windows does not trust the certificate: the chain's own flags. A
# Signature's `Status` has one value for several reasons. $inside: what the file
# itself carries. Windows may search these, and the root given, for the way up to
# a root; that trusts none of them. `Last` is where that way ends.
function Read-Chain($certificate, $inside) {
    $chain = New-Object Security.Cryptography.X509Certificates.X509Chain
    try {
        # signtool looks up revocation as Windows is set to; here an unreachable
        # server would only add a flag that hides the one looked for.
        $chain.ChainPolicy.RevocationMode = [Security.Cryptography.X509Certificates.X509RevocationMode]::NoCheck
        $null = $chain.ChainPolicy.ApplicationPolicy.Add((New-Object Security.Cryptography.Oid $CodeSigning))
        $chain.ChainPolicy.ExtraStore.AddRange($inside)
        $chain.ChainPolicy.ExtraStore.AddRange($givenRoot)
        $null = $chain.Build($certificate)
        $last = $chain.ChainElements[$chain.ChainElements.Count - 1].Certificate
        @{
            Flags = @(foreach ($status in $chain.ChainStatus) { $status.Status })
            Last = "$($last.Subject), sha256 $(Get-Sha256 $last.RawData)"
        }
    } finally { $chain.Dispose() }
}

# --- what was given ----------------------------------------------------------
# Here and not by Mandatory or ValidateSet: those refuse before the trap stands,
# without a last line and without an exit code.
foreach ($name in 'Folder', 'Subject', 'ProfileNumber', 'SignTool') {
    if (-not (Get-Variable -Name $name -ValueOnly)) { throw "-$name is empty" }
}
if ($null -eq $Unsigned -or $Unsigned.Count -eq 0) { throw '-Unsigned is empty' }
if (-not (Has ('test', 'ship') $Mode)) { throw "-Mode is '$Mode', not test or ship" }

$givenRoot = New-Object Security.Cryptography.X509Certificates.X509Certificate2Collection
# Given at all, an empty value too: a caller whose value got lost must hear of it.
if ($PSBoundParameters.ContainsKey('TestRoot') -or $PSBoundParameters.ContainsKey('TestRootSha256')) {
    if ($Mode -cne 'test') { throw '-TestRoot is for -Mode test only' }
    if (-not $TestRoot -or -not $TestRootSha256) { throw '-TestRoot and -TestRootSha256 are given together' }
    # Read once, so that what was compared is what is used.
    $rootBytes = [IO.File]::ReadAllBytes((Convert-Path -LiteralPath $TestRoot))
    $rootSha256 = Get-Sha256 $rootBytes
    if (-not [string]::Equals($rootSha256, $TestRootSha256, [StringComparison]::OrdinalIgnoreCase)) {
        throw "-TestRoot is another file: sha256 $rootSha256"
    }
    $givenRoot.Import($rootBytes)
}

# --- files -------------------------------------------------------------------
$there = @(Get-ChildItem -Force -LiteralPath $Folder | ForEach-Object { $_.Name })
foreach ($name in $there) {
    if (-not (Has $Programs $name)) { Fault 'files' "$name does not belong here" }
}
foreach ($name in $Unsigned.Keys) {
    if (-not (Has $Programs $name)) { Fault 'files' "an unsigned hash is given for $name" }
}
if (Has $GeneralNumbers $ProfileNumber) {
    Fault 'number' "$ProfileNumber stands in other customers' certificates too"
}

foreach ($name in $Programs) {
    if (-not (Has $there $name)) { Fault 'files' "$name is missing"; continue }
    $path = Join-Path $Folder $name
    $sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash
    $before = [string]$Unsigned[$name]
    if ($before.Length -ne 64) { Fault 'files' "$name`: no unsigned hash to compare with" }
    elseif ($sha256 -eq $before) { Fault 'files' "$name is still the unsigned file" }

    # --- what is there -------------------------------------------------------
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    $signer = $signature.SignerCertificate
    $foundSubject = ''; $uses = @(); $flags = @(); $last = ''
    $inside = New-Object Security.Cryptography.X509Certificates.X509Certificate2Collection
    if ($null -ne $signer) {
        $foundSubject = $signer.Subject
        $uses = @(Get-Uses $signer)
        # Only for a test: with -Mode ship the flags decide nothing, and an error here
        # would end the check of a good release.
        if ($Mode -eq 'test') {
            # A program signed by a catalog holds none, and Import refuses it.
            # Convert-Path: .NET does not know PowerShell's current folder.
            if ([string]$signature.SignatureType -ceq 'Authenticode') {
                $inside.Import((Convert-Path -LiteralPath $path))
            }
            $chainRead = Read-Chain $signer $inside
            $flags = $chainRead.Flags
            $last = $chainRead.Last
        }
    }
    # Reset: what sets no exit code would leave an earlier command's 0 standing.
    $global:LASTEXITCODE = -1
    # Not Stop for this line, or signtool's refusal ends the check before it names
    # a fault: in PowerShell 7 if the caller has $PSNativeCommandUseErrorActionPreference
    # on, in Windows PowerShell if the caller captures the error stream. A signtool
    # that cannot start still ends it.
    $ErrorActionPreference = 'Continue'
    & $SignTool verify /pa /all /tw /v $path
    $ErrorActionPreference = 'Stop'
    $signToolExit = $global:LASTEXITCODE
    Write-Output "FOUND $name"
    Write-Output "  sha256:    $sha256"
    Write-Output "  status:    $($signature.Status), $($signature.SignatureType)"
    Write-Output "  signtool:  exit $signToolExit"
    if ($Mode -eq 'test') {
        Write-Output "  chain:     $flags"
        # A test signature under another root than the one expected shows here.
        Write-Output "  ends at:   $last"
        Write-Output "  inside:    $(@($inside | ForEach-Object { $_.Subject }) -join ' | ')"
    }
    Write-Output "  subject:   $foundSubject"
    Write-Output "  uses:      $uses"
    Write-Output "  timestamp: $(if ($null -ne $signature.TimeStamperCertificate) { $signature.TimeStamperCertificate.Subject })"

    # --- signature -----------------------------------------------------------
    # Embedded in the file: a catalog signature stays behind on the machine
    # that holds the catalog.
    if ('Valid', 'UnknownError', 'NotTrusted' -cnotcontains [string]$signature.Status) {
        Fault 'signature' "$name`: $($signature.Status)"
    } elseif ([string]$signature.SignatureType -cne 'Authenticode') {
        Fault 'signature' "$name`: the signature is not in the file"
    }

    # --- trust ---------------------------------------------------------------
    if ($Mode -eq 'ship') {
        # signtool's 2 is "with warnings", a missing timestamp among them.
        if ($signToolExit -ne 0 -or [string]$signature.Status -cne 'Valid') {
            Fault 'trust' "$name`: Windows does not trust it"
        }
    } elseif ($signToolExit -ne 1 -or [string]$signature.Status -cne 'UnknownError' -or
        $flags.Count -ne 1 -or [string]$flags[0] -cne 'UntrustedRoot') {
        if ($signToolExit -eq 1 -and [string]$signature.Status -ceq 'UnknownError' -and
            $flags.Count -eq 1 -and [string]$flags[0] -ceq 'PartialChain') {
            Fault 'trust' "$name`: no way up to a root: the root, or a certificate below it, is not in the file, and Windows does not find it"
        } else {
            Fault 'trust' "$name`: the unknown root must be the only reason against a test certificate; found: signtool exit $signToolExit, status $($signature.Status), chain $flags"
        }
    }

    # --- name, number, timestamp ---------------------------------------------
    if (-not [string]::Equals($foundSubject, $Subject, [StringComparison]::Ordinal)) { Fault 'name' "$name`: another subject" }
    if (-not (Has $uses $ProfileNumber)) { Fault 'number' "$name`: not from our profile" }
    if ($null -eq $signature.TimeStamperCertificate) { Fault 'timestamp' "$name`: none" }
}

$refused = @('files', 'signature', 'trust', 'name', 'number', 'timestamp' | Where-Object { $faults.ContainsKey($_) })
# The faults decide, not the list above: a word that it does not know is a refusal too.
if ($faults.Count -eq 0) {
    Write-Output 'FAULTS: none'
    exit 0
}
Write-Output "FAULTS: $($refused -join ', ')"
exit 1
