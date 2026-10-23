# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G11 (gortyn/7.0, Q4): NCryptSignHash, ECDSA_P256, over a CALLER digest,
# through Windows' Microsoft Smart Card Key Storage Provider — on mjolnir, with
# the inbox PIV minidriver. Prints JSON lines: the KSP's keys, the chosen key's
# public point, and the signature (IEEE P1363 r||s) with its timing; the
# signature is verified off-box by `piv-spike verify` (the workspace's verify).
#
#   g11.ps1 -Serial 39070350 -PubKeyHex <the enrolled SEC1 point> -DigestHex <32 bytes> [-FactoryPin]
#
# Pinning: the KSP does not expose the serial, so the key is chosen by the
# ENROLLED PUBLIC KEY of the fixture's slot 9c, and -Serial must be the
# fixture's literal (the spike signs with 39070350 only). With -FactoryPin,
# the fixture's FACTORY PIN (123456, public) goes in as the key's SmartCardPin
# property (SSH has no desktop for Windows' PIN dialog; no PIN file is written
# on mjolnir); without it, the KSP's own UI is asked. Without a matching key
# the script stops before any signature (a read-only enumeration).
#
# G11's first run (M7.0-g11-windows.txt, RUN 1) used this file as of 51c2d375.
# Fixed after it (the #621 review): the no-scope arm now passes NULL (the run's
# `$null` reached NCryptEnumKeys as "", NTE_INVALID_PARAMETER), the reader
# scopes come from SCardListReaders (the run's one hard-coded name happened to
# be mjolnir's only reader), the enumeration state is freed, ECDH keys are
# skipped, and an export or sign failure is reported as one and exits 2. The
# fixed script re-ran read-only on mjolnir 2026-10-14 00:11Z (RUN 2, the same
# transcript).
param(
    [Parameter(Mandatory = $true)][string]$Serial,
    [Parameter(Mandatory = $true)][string]$PubKeyHex,
    [Parameter(Mandatory = $true)][string]$DigestHex,
    [switch]$FactoryPin
)
$ErrorActionPreference = 'Stop'
if ($Serial -ne '39070350') { Write-Output '{"refused":"the spike signs with 39070350 only"}'; exit 64 }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Nc {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct NCryptKeyName { public string pszName; public string pszAlgid; public int dwLegacyKeySpec; public int dwFlags; }
    [DllImport("ncrypt.dll", CharSet = CharSet.Unicode)] public static extern int NCryptOpenStorageProvider(out IntPtr h, string name, int flags);
    [DllImport("ncrypt.dll", CharSet = CharSet.Unicode)] public static extern int NCryptEnumKeys(IntPtr h, string scope, out IntPtr keyName, ref IntPtr state, int flags);
    // PowerShell passes $null to a `string` parameter as "", never NULL: the
    // no-scope call takes the pointer itself.
    [DllImport("ncrypt.dll", EntryPoint = "NCryptEnumKeys")] public static extern int NCryptEnumKeysNoScope(IntPtr h, IntPtr scope, out IntPtr keyName, ref IntPtr state, int flags);
    [DllImport("winscard.dll")] public static extern int SCardEstablishContext(int scope, IntPtr r1, IntPtr r2, out IntPtr ctx);
    [DllImport("winscard.dll", CharSet = CharSet.Unicode, EntryPoint = "SCardListReadersW")] public static extern int SCardListReaders(IntPtr ctx, IntPtr groups, char[] readers, ref int cch);
    [DllImport("winscard.dll")] public static extern int SCardReleaseContext(IntPtr ctx);
    [DllImport("ncrypt.dll", CharSet = CharSet.Unicode)] public static extern int NCryptOpenKey(IntPtr hProv, out IntPtr hKey, string name, int legacyKeySpec, int flags);
    [DllImport("ncrypt.dll", CharSet = CharSet.Unicode)] public static extern int NCryptExportKey(IntPtr hKey, IntPtr hExp, string blobType, IntPtr param, byte[] output, int cbOutput, out int cbResult, int flags);
    [DllImport("ncrypt.dll", CharSet = CharSet.Unicode)] public static extern int NCryptSetProperty(IntPtr h, string prop, byte[] val, int cb, int flags);
    [DllImport("ncrypt.dll")] public static extern int NCryptSignHash(IntPtr hKey, IntPtr padding, byte[] hash, int cbHash, byte[] sig, int cbSig, out int cbResult, int flags);
    [DllImport("ncrypt.dll")] public static extern int NCryptFreeObject(IntPtr h);
    [DllImport("ncrypt.dll")] public static extern int NCryptFreeBuffer(IntPtr p);
}
'@

function Hex([byte[]]$b) { ($b | ForEach-Object { $_.ToString('x2') }) -join '' }
function UnHex([string]$s) { [byte[]]( -split ($s -replace '..', '$& ') | ForEach-Object { [Convert]::ToByte($_, 16) }) }
function Out([hashtable]$h) { Write-Output ($h | ConvertTo-Json -Compress) }
$SILENT = 0x40
$want = UnHex $PubKeyHex
$digest = UnHex $DigestHex

$prov = [IntPtr]::Zero
$rc = [Nc]::NCryptOpenStorageProvider([ref]$prov, 'Microsoft Smart Card Key Storage Provider', 0)
Out @{ ev = 'open_provider'; status = ('0x{0:x8}' -f $rc) }
if ($rc -ne 0) { exit 2 }

# The readers, from winscard (SCARD_SCOPE_USER, all groups).
$readers = @()
$ctx = [IntPtr]::Zero
$rc = [Nc]::SCardEstablishContext(0, [IntPtr]::Zero, [IntPtr]::Zero, [ref]$ctx)
if ($rc -eq 0) {
    $cch = 0
    $rc = [Nc]::SCardListReaders($ctx, [IntPtr]::Zero, $null, [ref]$cch)
    if ($rc -eq 0 -and $cch -gt 0) {
        $chars = New-Object char[] $cch
        $rc = [Nc]::SCardListReaders($ctx, [IntPtr]::Zero, $chars, [ref]$cch)
        if ($rc -eq 0) { $readers = @((-join $chars).Split([char]0) | Where-Object { $_ }) }
    }
    [void][Nc]::SCardReleaseContext($ctx)
}
Out @{ ev = 'readers'; status = ('0x{0:x8}' -f $rc); readers = $readers }

# The scope: none (NULL), then each reader (`\\.\<reader>\`) — the Smart Card
# KSP may refuse a null scope from a session with no interactive desktop.
$scopes = @('') + @($readers | ForEach-Object { "\\.\$_\" })
$keys = @()
foreach ($scope in $scopes) {
    $state = [IntPtr]::Zero
    while ($true) {
        $p = [IntPtr]::Zero
        if ($scope -eq '') {
            $rc = [Nc]::NCryptEnumKeysNoScope($prov, [IntPtr]::Zero, [ref]$p, [ref]$state, $SILENT)
        } else {
            $rc = [Nc]::NCryptEnumKeys($prov, $scope, [ref]$p, [ref]$state, $SILENT)
        }
        if ($rc -ne 0) { Out @{ ev = 'enum_end'; scope = $(if ($scope -eq '') { '(NULL)' } else { $scope }); status = ('0x{0:x8}' -f $rc) }; break }
        $k = [System.Runtime.InteropServices.Marshal]::PtrToStructure($p, [type][Nc+NCryptKeyName])
        $keys += $k
        [void][Nc]::NCryptFreeBuffer($p)
    }
    if ($state -ne [IntPtr]::Zero) { [void][Nc]::NCryptFreeBuffer($state) }
    if ($keys.Count -gt 0) { break }
}
foreach ($k in $keys) { Out @{ ev = 'key'; name = $k.pszName; algid = $k.pszAlgid; spec = $k.dwLegacyKeySpec } }

$chosen = [IntPtr]::Zero
foreach ($k in ($keys | Where-Object { $_.pszAlgid -like 'ECDSA*' })) {
    $h = [IntPtr]::Zero
    $rc = [Nc]::NCryptOpenKey($prov, [ref]$h, $k.pszName, $k.dwLegacyKeySpec, $SILENT)
    if ($rc -ne 0) { Out @{ ev = 'open_key'; name = $k.pszName; status = ('0x{0:x8}' -f $rc) }; continue }
    $buf = New-Object byte[] 256; $n = 0
    $rc = [Nc]::NCryptExportKey($h, [IntPtr]::Zero, 'ECCPUBLICBLOB', [IntPtr]::Zero, $buf, 256, [ref]$n, $SILENT)
    # BCRYPT_ECCKEY_BLOB: magic(4) cbKey(4) X(cbKey) Y(cbKey). A failed export
    # is reported as one, never parsed into a point.
    $cb = $(if ($rc -eq 0 -and $n -ge 8) { [BitConverter]::ToInt32($buf, 4) } else { 0 })
    if ($cb -le 0 -or $n -lt 8 + 2 * $cb) {
        Out @{ ev = 'key_public'; name = $k.pszName; status = ('0x{0:x8}' -f $rc); exported = $n; sec1 = $null }
        [void][Nc]::NCryptFreeObject($h); continue
    }
    $pt = [byte[]](@(4) + $buf[8..(8 + 2 * $cb - 1)])
    $match = ((Hex $pt) -eq (Hex $want))
    Out @{ ev = 'key_public'; name = $k.pszName; status = ('0x{0:x8}' -f $rc); sec1 = (Hex $pt); matches_enrolled = $match }
    if ($match) { $chosen = $h; break } else { [void][Nc]::NCryptFreeObject($h) }
}
if ($chosen -eq [IntPtr]::Zero) { Out @{ ev = 'failed'; why = 'the enrolled key is not in the Smart Card KSP' }; exit 2 }

if ($FactoryPin) {
    $pb = [System.Text.Encoding]::Unicode.GetBytes('123456' + [char]0)
    $rc = [Nc]::NCryptSetProperty($chosen, 'SmartCardPin', $pb, $pb.Length, 0)
    Out @{ ev = 'set_pin'; status = ('0x{0:x8}' -f $rc) }
}
$sig = New-Object byte[] 132; $n = 0
$flags = $(if ($FactoryPin) { $SILENT } else { 0 })
Out @{ ev = 'sign_call'; note = 'TOUCH the key when it blinks' }
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$rc = [Nc]::NCryptSignHash($chosen, [IntPtr]::Zero, $digest, $digest.Length, $sig, $sig.Length, [ref]$n, $flags)
$ms = $sw.ElapsedMilliseconds
$ok = ($rc -eq 0 -and $n -gt 0)
Out @{ ev = 'sign'; status = ('0x{0:x8}' -f $rc); ms = $ms; len = $n; sig = $(if ($ok) { Hex $sig[0..($n - 1)] } else { $null }) }
[void][Nc]::NCryptFreeObject($chosen)
[void][Nc]::NCryptFreeObject($prov)
if (-not $ok) { exit 2 }
