# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table for check-windows-signatures.ps1. Each row names the WHOLE set of
# checks that must refuse, so a check that is missing and one that fires too
# often both turn a row red. It needs no server of ours and no certificate of
# ours (Windows itself may ask Microsoft whether a Microsoft one was revoked):
#
#   powershell -NoProfile -ExecutionPolicy Bypass `
#       -File scripts\test-check-windows-signatures.ps1 -SignTool <signtool.exe>
#
# It makes five certificates in the account's own store (CurrentUser\My),
# trusts none of them, removes them with their keys at the end, also after a
# failed row, and then counts what is left. The fifth stands under a root and an
# authority whose keys are never saved. These two are in CurrentUser\CA, the store
# for intermediates, while two sets are signed, and never in a store for roots.
# One line per row; exit 0 only if every row passed and nothing is left. A run
# that is killed cannot do that: then look for CN=Rig- in both stores.
#
# Not shown here: a green run with -Mode test. It needs a timestamp on an
# untrusted signature, so a server.
param(
    [Parameter(Mandatory = $true)][string]$SignTool,
    [string]$Check = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
# Not a default above: Windows PowerShell has no $PSScriptRoot there yet.
if (-not $Check) { $Check = Join-Path $PSScriptRoot 'check-windows-signatures.ps1' }
# One row runs from another folder.
$Check = Convert-Path -LiteralPath $Check
$SignTool = Convert-Path -LiteralPath $SignTool

$Programs = 'proxd.exe', 'proxenos-hcs-helper.exe', 'proxenos-ssh.exe', 'proxenos-test-client.exe'
$CodeSigning = '1.3.6.1.5.5.7.3.3'
$General = '1.3.6.1.4.1.311.97.1.0'
$Lifetime = '1.3.6.1.4.1.311.10.3.13'
# Made up; the check compares them and gives them no meaning.
$Ours = '1.3.6.1.4.1.311.97.1111.2222.3333'
$Theirs = '1.3.6.1.4.1.311.97.1111.2222.3334'

$id = [Guid]::NewGuid().ToString('N')
$marker = "Rig-$id"
$Subject = "CN=$marker, O=$marker"
$work = Join-Path ([IO.Path]::GetTempPath()) "signature-check-$id"
$keyNames = New-Object Collections.ArrayList
$script:failed = 0

function Bad([string]$what) { Write-Output "FAIL  $what"; $script:failed++ }

function New-Rig([string[]]$uses, [DateTime]$end = (Get-Date).AddDays(1)) {
    $made = New-SelfSignedCertificate -Type Custom -Subject $Subject -KeyUsage DigitalSignature `
        -CertStoreLocation 'Cert:\CurrentUser\My' -NotAfter $end `
        -TextExtension @("2.5.29.37={text}$($uses -join ',')")
    # Read back from the store: PowerShell 7 may hand over a copy without a key.
    $certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$($made.Thumbprint)"
    $key = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($certificate)
    $null = $keyNames.Add($key.Key.KeyName)
    $certificate
}

# A certificate for the row with a chain. Without an issuer it signs itself.
function New-Link([string]$name, $key, $issuer, $uses, [int]$hours) {
    $request = New-Object Security.Cryptography.X509Certificates.CertificateRequest -ArgumentList @(
        $name, $key, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $isAuthority = $null -eq $uses
    $usage = [Security.Cryptography.X509Certificates.X509KeyUsageFlags]$(if ($isAuthority) { 'KeyCertSign' } else { 'DigitalSignature' })
    $request.CertificateExtensions.Add((New-Object Security.Cryptography.X509Certificates.X509BasicConstraintsExtension -ArgumentList $isAuthority, $false, 0, $true))
    $request.CertificateExtensions.Add((New-Object Security.Cryptography.X509Certificates.X509KeyUsageExtension -ArgumentList $usage, $true))
    if (-not $isAuthority) {
        $numbers = New-Object Security.Cryptography.OidCollection
        foreach ($use in $uses) { $null = $numbers.Add((New-Object Security.Cryptography.Oid $use)) }
        $request.CertificateExtensions.Add((New-Object Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension -ArgumentList $numbers, $false))
    }
    # Shorter for each step down: none may outlive the one above it.
    $from = [DateTimeOffset]::UtcNow.AddMinutes(-$hours); $to = [DateTimeOffset]::UtcNow.AddHours($hours)
    if ($null -eq $issuer) { return $request.CreateSelfSigned($from, $to) }
    $serial = [Guid]::NewGuid().ToByteArray(); $serial[0] = 1
    $bare = $request.Create($issuer, $from, $to, $serial)
    [Security.Cryptography.X509Certificates.RSACertificateExtensions]::CopyWithPrivateKey($bare, $key)
}

# Signs one set with the whole chain in the file and one without its root. Windows
# takes the chain from its stores, so root and authority, without keys, stand in the
# store for intermediates for that long. It runs in a process of its own: this one
# must not have seen them when the check looks.
$SignWithChain = {
    param([string]$Work, [string]$Thumbprint, [string]$Whole, [string]$NoRoot)
    $ErrorActionPreference = 'Stop'
    trap { Write-Output "$_"; exit 1 }
    $above = @(foreach ($name in 'root', 'authority') {
        New-Object Security.Cryptography.X509Certificates.X509Certificate2 -ArgumentList (Join-Path $Work "$name.cer")
    })
    $leaf = Get-Item -LiteralPath "Cert:\CurrentUser\My\$Thumbprint"
    $store = New-Object Security.Cryptography.X509Certificates.X509Store -ArgumentList 'CA', 'CurrentUser'
    $store.Open('ReadWrite')
    try {
        foreach ($one in $above) { $store.Add($one) }
        $chain = New-Object Security.Cryptography.X509Certificates.X509Chain
        $chain.ChainPolicy.RevocationMode = [Security.Cryptography.X509Certificates.X509RevocationMode]::NoCheck
        if ($chain.Build($leaf)) { throw 'Windows trusts a root in the store for intermediates' }
        foreach ($set in @(@($Whole, 'All'), @($NoRoot, 'NotRoot'))) {
            foreach ($file in Get-ChildItem -LiteralPath $set[0]) {
                $null = Set-AuthenticodeSignature -LiteralPath $file.FullName -Certificate $leaf -IncludeChain $set[1] -HashAlgorithm SHA256
            }
        }
    } finally {
        foreach ($one in $above) { $store.Remove($one) }
        $store.Close()
    }
    $left = @(Get-ChildItem -LiteralPath 'Cert:\CurrentUser\CA' | Where-Object { @($above | ForEach-Object { $_.Thumbprint }) -ccontains $_.Thumbprint }).Count
    if ($left -ne 0) { throw "$left left in the store for intermediates" }
    exit 0
}

# Our certificates in one store, or in every store of the account and the machine.
function Get-Left([string]$path) {
    Get-ChildItem -Recurse -LiteralPath $path |
        Where-Object { $_ -is [Security.Cryptography.X509Certificates.X509Certificate2] -and $_.Subject.Contains($marker) }
}

# A folder with our four names, each a copy of the given program(s).
function New-Set([string]$name, [string[]]$sources) {
    $folder = Join-Path $work $name
    $null = New-Item -ItemType Directory -Path $folder
    for ($i = 0; $i -lt $Programs.Count; $i++) {
        Copy-Item -LiteralPath $sources[$i % $sources.Count] -Destination (Join-Path $folder $Programs[$i])
    }
    $folder
}

function Set-Signed([string]$folder, $certificate) {
    foreach ($name in $Programs) {
        $null = Set-AuthenticodeSignature -LiteralPath (Join-Path $folder $name) -Certificate $certificate -HashAlgorithm SHA256
    }
}

# One byte in each of the four; a negative place counts from the end.
function Set-OneByte([string]$folder, [int]$place) {
    foreach ($name in $Programs) {
        $path = Join-Path $folder $name
        $bytes = [IO.File]::ReadAllBytes($path)
        $bytes[$place] = $bytes[$place] -bxor 1
        [IO.File]::WriteAllBytes($path, $bytes)
    }
}

# One row: `want` is the check's whole last line, `says` a line that must stand above it,
# `never` the beginning of a line that must not be there.
# -Captured: the caller takes the error stream too.
function Row([string]$name, [string]$want, [string]$folder, [hashtable]$change, [string]$says, [string]$never, [switch]$Captured) {
    $given = @{ Folder = $folder; Mode = 'test'; Subject = $Subject; ProfileNumber = $Ours; Unsigned = $unsigned; SignTool = $SignTool }
    foreach ($key in $change.Keys) { $given[$key] = $change[$key] }
    $wantExit = if ($want -ceq 'FAULTS: none') { 0 } else { 1 }
    try {
        $out = @(if ($Captured) { & $Check @given 2>&1 } else { & $Check @given })
        $code = $LASTEXITCODE
    } catch {
        $out = @("stopped: $($_.Exception.Message)")
        $code = -1
    }
    $said = -not $says -or $out -ccontains $says
    $silent = -not $never -or @($out | Where-Object { ([string]$_).StartsWith($never, [StringComparison]::Ordinal) }).Count -eq 0
    if ($out[-1] -ceq $want -and $code -eq $wantExit -and $said -and $silent) { Write-Output "PASS  $name ($want)"; return }
    Bad "$name`: want '$want', exit $wantExit; got '$($out[-1])', exit $code$(if (-not $said) { ", without '$says'" })$(if (-not $silent) { ", with '$never'" })"
    $out | ForEach-Object { Write-Output "      $_" }
}

try {
    $null = New-Item -ItemType Directory -Path $work

    # A program that nobody signed, from the compiler that is part of Windows.
    $source = Join-Path $work 'rig.cs'
    $plain = Join-Path $work 'rig.exe'
    [IO.File]::WriteAllText($source, 'static class Rig { static void Main() { } }')
    $csc = Join-Path ([Environment]::GetFolderPath('Windows')) 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $csc /nologo "/out:$plain" $source
    if ($LASTEXITCODE -ne 0) { throw "csc ended with $LASTEXITCODE" }
    $plainHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $plain).Hash
    $unsigned = @{}
    foreach ($name in $Programs) { $unsigned[$name] = $plainHash }
    # For the sets that were never this program.
    $other = @{}
    foreach ($name in $Programs) { $other[$name] = '0' * 64 }

    $ourCertificate = New-Rig @($CodeSigning, $General, $Lifetime, $Ours)
    $generalOnly = New-Rig @($CodeSigning, $General)
    $theirCertificate = New-Rig @($CodeSigning, $General, $Theirs)
    # Windows does not sign with a certificate that has ended. So this one signs at
    # once, and its row waits for the end.
    $shortCertificate = New-Rig @($CodeSigning, $General, $Lifetime, $Ours) (Get-Date).AddSeconds(20)
    $endedProgram = Join-Path $work 'ended.exe'
    Copy-Item -LiteralPath $plain -Destination $endedProgram
    $null = Set-AuthenticodeSignature -LiteralPath $endedProgram -Certificate $shortCertificate -HashAlgorithm SHA256

    # A root, an authority under it, and our certificate under that. Only the last
    # one's key is saved, under a name that the clean-up knows before it exists.
    $rootKey = New-Object Security.Cryptography.RSACng 2048
    $authorityKey = New-Object Security.Cryptography.RSACng 2048
    $root = New-Link "CN=$marker-root" $rootKey $null $null 6
    $authority = New-Link "CN=$marker-authority" $authorityKey $root $null 4
    $null = $keyNames.Add("$marker-chain")
    $wish = New-Object Security.Cryptography.CngKeyCreationParameters
    $wish.Provider = [Security.Cryptography.CngProvider]::MicrosoftSoftwareKeyStorageProvider
    $wish.Parameters.Add((New-Object Security.Cryptography.CngProperty -ArgumentList 'Length', ([BitConverter]::GetBytes(2048)), ([Security.Cryptography.CngPropertyOptions]::None)))
    $chainKey = New-Object Security.Cryptography.RSACng -ArgumentList ([Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::Rsa, "$marker-chain", $wish))
    $chainCertificate = New-Link $Subject $chainKey $authority @($CodeSigning, $General, $Lifetime, $Ours) 2
    $public = [Security.Cryptography.X509Certificates.X509ContentType]::Cert
    [IO.File]::WriteAllBytes((Join-Path $work 'root.cer'), $root.Export($public))
    [IO.File]::WriteAllBytes((Join-Path $work 'authority.cer'), $authority.Export($public))
    # A root that stands above nothing here.
    $strangerRoot = New-Link "CN=$marker-stranger" (New-Object Security.Cryptography.RSACng 2048) $null $null 6
    [IO.File]::WriteAllBytes((Join-Path $work 'stranger.cer'), $strangerRoot.Export($public))
    $rootFile = Join-Path $work 'root.cer'
    $rootHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $rootFile).Hash
    $strangerFile = Join-Path $work 'stranger.cer'
    $strangerHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $strangerFile).Hash
    $authorityHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $work 'authority.cer')).Hash
    $store = New-Object Security.Cryptography.X509Certificates.X509Store -ArgumentList 'My', 'CurrentUser'
    $store.Open('ReadWrite')
    try { $store.Add($chainCertificate) } finally { $store.Close() }

    $wholeSet = New-Set 'whole' $plain
    $noRootSet = New-Set 'no-root' $plain
    $signer = Join-Path $work 'sign-with-chain.ps1'
    [IO.File]::WriteAllText($signer, $SignWithChain.ToString())
    $said = & (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File $signer -Work $work -Thumbprint $chainCertificate.Thumbprint -Whole $wholeSet -NoRoot $noRootSet
    if ($LASTEXITCODE -ne 0) { throw "signing with a chain ended with $LASTEXITCODE`: $said" }

    $unsignedSet = New-Set 'unsigned' $plain
    $endedSet = New-Set 'ended' $endedProgram
    $signedSet = New-Set 'signed' $plain; Set-Signed $signedSet $ourCertificate
    $generalSet = New-Set 'general' $plain; Set-Signed $generalSet $generalOnly
    $theirSet = New-Set 'theirs' $plain; Set-Signed $theirSet $theirCertificate

    # In the text of the old DOS header, which a signature covers.
    $changedSet = New-Set 'changed' $plain; Set-Signed $changedSet $ourCertificate
    Set-OneByte $changedSet 80
    $changedNoRootSet = New-Set 'changed-no-root' (Join-Path $noRootSet $Programs[0])
    Set-OneByte $changedNoRootSet 80
    # A signature stands at the end of the file. Without a timestamp it ends with
    # the 256 bytes of the signature value and at most 7 zero bytes.
    $damagedSet = New-Set 'damaged' $plain; Set-Signed $damagedSet $ourCertificate
    Set-OneByte $damagedSet -64
    # A timestamp is added behind the signature value, so in signtool.exe that
    # place belongs to the timestamp. The file of another SDK may end otherwise:
    # then the row turns red. Find the place again, do not leave the row out.
    $stampSet = New-Set 'stamp' $SignTool
    Set-OneByte $stampSet -64

    $threeSet = New-Set 'three' $plain; Set-Signed $threeSet $ourCertificate
    Remove-Item -LiteralPath (Join-Path $threeSet $Programs[3])
    $fiveSet = New-Set 'five' $plain; Set-Signed $fiveSet $ourCertificate
    Copy-Item -LiteralPath (Join-Path $fiveSet $Programs[0]) -Destination (Join-Path $fiveSet 'extra.exe')
    # A soft hyphen: it shows nowhere, and a comparison by language skips it.
    $invisible = [string][char]0x00AD
    $invisibleSet = New-Set 'invisible' $plain; Set-Signed $invisibleSet $ourCertificate
    Copy-Item -LiteralPath $plain -Destination (Join-Path $invisibleSet "proxd$invisible.exe")
    $hiddenSet = New-Set 'hidden' $plain; Set-Signed $hiddenSet $ourCertificate
    Copy-Item -LiteralPath $plain -Destination (Join-Path $hiddenSet 'extra.exe')
    (Get-Item -LiteralPath (Join-Path $hiddenSet 'extra.exe')).Attributes = 'Hidden'
    $lastSet = New-Set 'last' $plain; Set-Signed $lastSet $ourCertificate
    Copy-Item -LiteralPath $plain -Destination (Join-Path $lastSet $Programs[3])
    $folderSet = New-Set 'folder' $plain; Set-Signed $folderSet $ourCertificate
    Remove-Item -LiteralPath (Join-Path $folderSet $Programs[0])
    $null = New-Item -ItemType Directory -Path (Join-Path $folderSet $Programs[0])
    $renamedSet = New-Set 'renamed' $plain; Set-Signed $renamedSet $ourCertificate
    Rename-Item -LiteralPath (Join-Path $renamedSet $Programs[0]) -NewName 'proxd2.exe'
    $signedHashes = @{}
    foreach ($name in $Programs) { $signedHashes[$name] = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $signedSet $name)).Hash }
    $oneEmpty = $unsigned.Clone(); $oneEmpty[$Programs[1]] = ''
    $oneAbsent = $unsigned.Clone(); $oneAbsent.Remove($Programs[1])
    $oneMore = $unsigned.Clone(); $oneMore['extra.exe'] = $plainHash

    # In the place of signtool: it starts, and sets no exit code.
    $noCode = Join-Path $work 'no-code.ps1'
    [IO.File]::WriteAllText($noCode, '# nothing')
    # And one that finds everything good.
    $saysGood = Join-Path $work 'says-good.ps1'
    [IO.File]::WriteAllText($saysGood, 'exit 0')

    # Programs that Microsoft signed in the file, with a timestamp.
    $kit = Split-Path -Parent $SignTool
    $theirTools = foreach ($tool in 'signtool.exe', 'makecat.exe', 'makeappx.exe', 'certmgr.exe') { Join-Path $kit $tool }
    $microsoftSet = New-Set 'microsoft' $theirTools
    $microsoft = (Get-AuthenticodeSignature -LiteralPath $SignTool).SignerCertificate
    $microsoftNumber = $null
    foreach ($extension in $microsoft.Extensions) {
        if ($extension -is [Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]) {
            foreach ($use in $extension.EnhancedKeyUsages) {
                if ($use.Value -cne $CodeSigning -and $null -eq $microsoftNumber) { $microsoftNumber = $use.Value }
            }
        }
    }
    if ($null -eq $microsoftNumber) { throw 'signtool.exe has no number of its own for the green row' }

    # A program that Windows vouches for in a catalog, not in the file.
    # Which ones differs between versions of Windows, and a session without
    # admin rights may be shown none.
    $catalogSet = $null
    foreach ($name in 'where.exe', 'notepad.exe', 'whoami.exe', 'cmd.exe') {
        $systemProgram = Join-Path ([Environment]::SystemDirectory) $name
        if ($null -ne $catalogSet -or -not (Test-Path -LiteralPath $systemProgram)) { continue }
        if ([string](Get-AuthenticodeSignature -LiteralPath $systemProgram).SignatureType -ceq 'Catalog') {
            $catalogSet = New-Set 'catalog' $systemProgram
            # Read from the copy, which is what the check will see.
            $copy = Get-AuthenticodeSignature -LiteralPath (Join-Path $catalogSet $Programs[0])
            $catalogFound = "$($copy.Status), $($copy.SignatureType)"
            $catalogName = $name
        }
    }

    # --- rows ----------------------------------------------------------------
    Row 'unsigned programs' 'FAULTS: signature, trust, name, number, timestamp' $unsignedSet @{ Unsigned = $other }
    Row 'only the last of the four is unsigned' 'FAULTS: signature, trust, name, number, timestamp' $lastSet @{ Unsigned = $other }
    Row 'our certificate, no timestamp' 'FAULTS: timestamp' $signedSet @{}
    Row 'a chain of ours, whole in the file' 'FAULTS: timestamp' $wholeSet @{}
    Row 'a chain of ours, its root not in the file' 'FAULTS: trust, timestamp' $noRootSet @{} `
        "FAULT trust: proxd.exe: no way up to a root: the root, or a certificate below it, is not in the file, and Windows does not find it"
    Row 'its root not in the file, but given' 'FAULTS: timestamp' $noRootSet @{ TestRoot = $rootFile; TestRootSha256 = $rootHash } `
        "  ends at:   CN=$marker-root, sha256 $rootHash"
    Row 'its root not in the file, and another one given' 'FAULTS: trust, timestamp' $noRootSet @{ TestRoot = $strangerFile; TestRootSha256 = $strangerHash } `
        "  ends at:   CN=$marker-authority, sha256 $authorityHash"
    Row 'a given root that is not the file meant' 'FAULTS: stopped' $noRootSet @{ TestRoot = $strangerFile; TestRootSha256 = $rootHash } `
        "STOPPED: -TestRoot is another file: sha256 $strangerHash"
    Row 'a given root without its hash' 'FAULTS: stopped' $noRootSet @{ TestRoot = $rootFile } `
        'STOPPED: -TestRoot and -TestRootSha256 are given together'
    Row 'a given root, to be shipped' 'FAULTS: stopped' $noRootSet @{ Mode = 'ship'; TestRoot = $rootFile; TestRootSha256 = $rootHash } `
        'STOPPED: -TestRoot is for -Mode test only'
    # Two things are wrong here, and the missing root must not hide the other.
    Row 'a chain without its root, changed after signing' 'FAULTS: signature, trust, timestamp' $changedNoRootSet @{} `
        "FAULT trust: proxd.exe: the unknown root must be the only reason against a test certificate; found: signtool exit 1, status HashMismatch, chain PartialChain"
    # The chain is read for a test only: an error there must not end the check of a good release.
    Row 'a chain of ours, whole in the file, to be shipped' 'FAULTS: trust, timestamp' $wholeSet @{ Mode = 'ship' } -never '  chain:'
    # .NET has a current folder of its own, and Set-Location does not move it.
    Push-Location -LiteralPath $work
    Row 'a folder and a root named from the current one' 'FAULTS: timestamp' (Split-Path -Leaf $signedSet) @{ TestRoot = 'root.cer'; TestRootSha256 = $rootHash }
    Pop-Location
    # PowerShell 7 only; Windows PowerShell does not know the setting.
    $PSNativeCommandUseErrorActionPreference = $true
    Row 'a caller who stops at every exit code' 'FAULTS: timestamp' $signedSet @{}
    $PSNativeCommandUseErrorActionPreference = $false
    # Windows PowerShell only: there each line in that stream becomes an error.
    Row 'a caller who captures the error stream' 'FAULTS: timestamp' $signedSet @{} -Captured
    Row 'one letter of the name differs' 'FAULTS: name, timestamp' $signedSet @{ Subject = $Subject.Replace('CN=Rig', 'CN=Rih') }
    Row 'only capital letters of the name differ' 'FAULTS: name, timestamp' $signedSet @{ Subject = $Subject.Replace('CN=Rig', 'CN=RIG') }
    Row 'a name that ours only begins with' 'FAULTS: name, timestamp' $signedSet @{ Subject = "CN=$marker" }
    Row 'our name with an invisible character' 'FAULTS: name, timestamp' $signedSet @{ Subject = $Subject.Insert(4, $invisible) }
    Row 'only the general number' 'FAULTS: number, timestamp' $generalSet @{}
    Row 'another profile''s number' 'FAULTS: number, timestamp' $theirSet @{}
    Row 'the general number given as ours' 'FAULTS: number, timestamp' $signedSet @{ ProfileNumber = $General }
    Row 'code signing given as our number' 'FAULTS: number, timestamp' $signedSet @{ ProfileNumber = $CodeSigning }
    Row 'lifetime signing given as our number' 'FAULTS: number, timestamp' $signedSet @{ ProfileNumber = $Lifetime }
    Row 'a placeholder left in place' 'FAULTS: name, number, timestamp' $signedSet @{ Subject = 'PLACEHOLDER'; ProfileNumber = 'PLACEHOLDER' }
    Row 'changed after signing' 'FAULTS: signature, trust, timestamp' $changedSet @{}
    Row 'one byte of the signature changed' 'FAULTS: signature, trust, timestamp' $damagedSet @{}
    Row 'one byte of the timestamp changed' 'FAULTS: trust, timestamp' $stampSet @{
        Mode = 'ship'; Unsigned = $other; Subject = $microsoft.Subject; ProfileNumber = $microsoftNumber
    }
    Row 'our certificate, to be shipped' 'FAULTS: trust, timestamp' $signedSet @{ Mode = 'ship' }
    Row 'signed by Microsoft, to be shipped' 'FAULTS: name, number' $microsoftSet @{ Mode = 'ship'; Unsigned = $other }
    Row 'signed by Microsoft, as a test' 'FAULTS: trust, name, number' $microsoftSet @{ Unsigned = $other }
    if ($null -eq $catalogSet) { Bad 'signed by a catalog only: no such program found here, so its two rows did not run' }
    elseif ($catalogFound -cne 'Valid, Catalog') { Bad "signed by a catalog only: Windows reads the copy of $catalogName as '$catalogFound'" }
    else {
        # Valid and Catalog: then `signature` can only be refused for the type.
        Write-Output "TOOK  $catalogName, $catalogFound"
        Row 'signed by a catalog only' 'FAULTS: signature, trust, name, number' $catalogSet @{ Mode = 'ship'; Unsigned = $other }
        # Import, which only a test calls, refuses such a program.
        Row 'signed by a catalog only, as a test' 'FAULTS: signature, trust, name, number' $catalogSet @{ Unsigned = $other }
    }
    Row 'three programs' 'FAULTS: files, timestamp' $threeSet @{}
    Row 'five programs' 'FAULTS: files, timestamp' $fiveSet @{}
    Row 'a hidden fifth program' 'FAULTS: files, timestamp' $hiddenSet @{}
    Row 'a fifth name with an invisible character' 'FAULTS: files, timestamp' $invisibleSet @{}
    Row 'a folder in place of a program' 'FAULTS: stopped' $folderSet @{}
    Row 'an empty subject' 'FAULTS: stopped' $signedSet @{ Subject = '' }
    Row 'a mode that does not exist' 'FAULTS: stopped' $signedSet @{ Mode = 'shipped' }
    Row 'one wrong file name' 'FAULTS: files, timestamp' $renamedSet @{}
    Row 'the unsigned hashes are these files''' 'FAULTS: files, timestamp' $signedSet @{ Unsigned = $signedHashes }
    Row 'one unsigned hash is empty' 'FAULTS: files, timestamp' $signedSet @{ Unsigned = $oneEmpty }
    Row 'one unsigned hash is absent' 'FAULTS: files, timestamp' $signedSet @{ Unsigned = $oneAbsent }
    Row 'an unsigned hash for a fifth program' 'FAULTS: files, timestamp' $signedSet @{ Unsigned = $oneMore }
    # The 0 of an earlier command must not stand for signtool's.
    $global:LASTEXITCODE = 0
    Row 'a signtool that gives no exit code' 'FAULTS: trust' $microsoftSet @{
        Mode = 'ship'; Unsigned = $other; Subject = $microsoft.Subject; ProfileNumber = $microsoftNumber; SignTool = $noCode
    }
    Row 'a signtool that cannot start' 'FAULTS: stopped' $signedSet @{ SignTool = (Join-Path $work 'not-there.exe') }
    # Here only Windows' own status can refuse the first, and only signtool's exit code the second.
    Row 'to be shipped, and signtool finds it good' 'FAULTS: trust, timestamp' $signedSet @{ Mode = 'ship'; SignTool = $saysGood }
    Row 'as a test, and signtool finds it good' 'FAULTS: trust, timestamp' $signedSet @{ SignTool = $saysGood }
    # The one row with a second flag on the chain: the unknown root must be the only one.
    $wait = ($shortCertificate.NotAfter - (Get-Date)).TotalSeconds + 2
    if ($wait -gt 0) { Start-Sleep -Seconds ([int][Math]::Ceiling($wait)) }
    Row 'our certificate, ended since' 'FAULTS: trust, timestamp' $endedSet @{}
    # Without this one a check that refuses everything would pass the table.
    Row 'GREEN: Microsoft''s programs, name and number' 'FAULTS: none' $microsoftSet @{
        Mode = 'ship'; Unsigned = $other; Subject = $microsoft.Subject; ProfileNumber = $microsoftNumber
    }
} catch {
    Bad "the table stopped: $($_.Exception.Message) (line $($_.InvocationInfo.ScriptLineNumber))"
} finally {
    # The stores written to come first, so that a store that cannot be read
    # does not keep them there. -DeleteKey: without it the private key stays.
    foreach ($path in 'Cert:\CurrentUser\My', 'Cert:\CurrentUser\CA', 'Cert:\') {
        $found = @()
        try { $found = @(Get-Left $path) } catch { Bad "looking in $path`: $($_.Exception.Message)" }
        foreach ($certificate in $found) {
            try { Remove-Item -LiteralPath $certificate.PSPath -DeleteKey }
            catch { Bad "removing from $path`: $($_.Exception.Message)" }
        }
    }
    # Its key is there before its certificate is in the store.
    try { if ([Security.Cryptography.CngKey]::Exists("$marker-chain")) { [Security.Cryptography.CngKey]::Open("$marker-chain").Delete() } }
    catch { Bad "removing the chain's key: $($_.Exception.Message)" }
    $left = 'not counted'
    try { $left = @(Get-Left 'Cert:\').Count } catch { Bad "counting: $($_.Exception.Message)" }
    $keysLeft = @($keyNames | Where-Object { [Security.Cryptography.CngKey]::Exists($_) }).Count
    if (Test-Path -LiteralPath $work) { Remove-Item -Recurse -Force -LiteralPath $work }
    Write-Output "LEFT  certificates: $left, keys: $keysLeft of $($keyNames.Count) made"
    if ($left -isnot [int] -or $left -ne 0 -or $keysLeft -ne 0) { Bad 'something may be left behind' }
}
if ($script:failed -ne 0) { Write-Output "$script:failed FAILED"; exit 1 }
Write-Output 'ALL ROWS PASSED'
exit 0
