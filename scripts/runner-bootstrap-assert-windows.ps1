# Bootstrap assertions for the self-hosted Windows CI runner (hardening
# spec 4.4 / 3.3) -- the Windows sibling of runner-bootstrap-assert-macos.sh.
# Run at the START of every self-hosted windows job, AFTER the rustup step
# (a rust-toolchain.toml pin bump must install itself before being
# asserted); the nightly refresh job (nightly-cache-refresh.yml
# refresh-windows) runs it after its wipe, since it holds the disk floor.
#
# Design rules (the macOS script's, restated):
#   - No silent skips: every check either passes or FAILS the run.
#   - Checks ACCUMULATE so one run reports the complete damage, then exit 1.
#   - Non-interactive by construction: nothing here may prompt; a probe
#     that cannot answer is not a pass.
#
# Pins are the block below. Bumping one is a provisioning decision, not a
# drive-by edit: the pin exists so drift on the box is loud, not absorbed.

$ProgressPreference = 'SilentlyContinue'

# --- Pins -------------------------------------------------------------------
$ExpectedArch = 'AMD64'
# CurrentBuildNumber of the provisioned Windows 11. 26300 is the build saga
# reported in run 44722053583 on 2026-11-20, and the operator accepted it. A
# deliberate OS update bumps this pin in the same change.
$ExpectedBuild = '26300'
$ProtocMinMajor = 35
$WorkMinGb = 60
$TmpMinGb = 10
$ToolsDir = 'C:\tools'

$Failures = @()
function Fail([string]$msg) {
    $script:Failures += $msg
    if ($env:GITHUB_ACTIONS -eq 'true') { Write-Host ("::error::bootstrap-assert: " + $msg) }
    Write-Host ("FAIL: " + $msg)
}
function Ok([string]$msg) { Write-Host ("  ok: " + $msg) }

# Absence checks are security assertions. AccessDenied, a provider failure, or
# any command-resolution error other than the exact not-found exception is an
# unknown result and therefore a failure, never evidence that an item is absent.
function Get-PathPresence {
    param(
        [AllowNull()][string]$Path,
        [Parameter(Mandatory = $true)][string]$Purpose
    )
    if ([string]::IsNullOrWhiteSpace($Path)) {
        Fail ('could not inspect ' + $Purpose + ': resolved path is empty')
        return 'unknown'
    }
    try {
        if (Test-Path -LiteralPath $Path -ErrorAction Stop) { return 'present' }
        return 'absent'
    } catch {
        Fail ('could not inspect ' + $Purpose + ' at ' + $Path + ': ' +
            $_.Exception.Message)
        return 'unknown'
    }
}

function Get-CommandPresence {
    param(
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][string]$Purpose
    )
    try {
        $null = Get-Command $Name -ErrorAction Stop
        return 'present'
    } catch [System.Management.Automation.CommandNotFoundException] {
        return 'absent'
    } catch {
        Fail ('could not resolve ' + $Purpose + ' command ' + $Name + ': ' +
            $_.Exception.Message)
        return 'unknown'
    }
}

function Get-NetworkServiceProfilePath {
    try {
        $profileKey = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\S-1-5-20'
        $profileImagePath = (Get-ItemProperty -LiteralPath $profileKey `
            -Name ProfileImagePath -ErrorAction Stop).ProfileImagePath
        if ([string]::IsNullOrWhiteSpace($profileImagePath)) {
            throw 'ProfileImagePath is empty'
        }

        $nativeWindows = Split-Path ([Environment]::SystemDirectory) -Parent
        $systemRootToken = '%SystemRoot%'
        if ($profileImagePath.StartsWith(
                $systemRootToken, [StringComparison]::OrdinalIgnoreCase)) {
            $profileImagePath = $nativeWindows +
                $profileImagePath.Substring($systemRootToken.Length)
        }
        if (-not [IO.Path]::IsPathRooted($profileImagePath)) {
            throw ('ProfileImagePath is not rooted: ' + $profileImagePath)
        }

        $actualProfile = [IO.Path]::GetFullPath($profileImagePath).TrimEnd('\')
        $expectedProfile = (Join-Path $nativeWindows `
            'ServiceProfiles\NetworkService').TrimEnd('\')
        if (-not $actualProfile.Equals(
                $expectedProfile, [StringComparison]::OrdinalIgnoreCase)) {
            throw ('profile path is ' + $actualProfile + ', expected ' +
                $expectedProfile)
        }
        if (-not (Test-Path -LiteralPath $actualProfile -PathType Container `
                -ErrorAction Stop)) {
            throw ('profile directory is absent: ' + $actualProfile)
        }
        return $actualProfile
    } catch {
        Fail ('could not resolve the native Network Service profile: ' +
            $_.Exception.Message)
        return $null
    }
}

Write-Host '== bootstrap assertions (default mode) =='

# --- Platform ---------------------------------------------------------------
if ($env:PROCESSOR_ARCHITECTURE -eq $ExpectedArch) { Ok ("arch " + $ExpectedArch) }
else { Fail ("arch is " + $env:PROCESSOR_ARCHITECTURE + ", pinned " + $ExpectedArch) }

$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuildNumber
if ($build -eq $ExpectedBuild) { Ok ("windows build " + $build) }
else { Fail ("windows build is " + $build + ", pinned " + $ExpectedBuild + " -- a deliberate OS update bumps the pin in the same change") }

# --- Toolchain --------------------------------------------------------------
# The active rustup toolchain must match the channel the repo pins -- a
# runner quietly on the wrong channel builds something CI never claims to
# have tested.
$tomlPath = Join-Path $PSScriptRoot '..\rust-toolchain.toml'
$channel = (Select-String -Path $tomlPath -Pattern 'channel\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$active = (& rustup show active-toolchain 2>$null) -join ' '
if ($LASTEXITCODE -eq 0 -and $active -match [regex]::Escape($channel)) { Ok ("rustup active toolchain matches pin " + $channel) }
else { Fail ("rustup active toolchain (" + $active + ") does not match rust-toolchain.toml channel " + $channel) }

$linkGlob = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\*\bin\Hostx64\x64\link.exe'
if (Test-Path $linkGlob) { Ok 'MSVC link.exe present (VS Build Tools)' }
else { Fail 'link.exe missing -- VS Build Tools VCTools workload absent' }

$protocOut = ((& protoc --version 2>$null) -join ' ')
if ($LASTEXITCODE -eq 0 -and $protocOut -match 'libprotoc (\d+)\.') {
    $maj = [int]$Matches[1]
    if ($maj -ge $ProtocMinMajor) { Ok ("protoc " + $protocOut) }
    else { Fail ("protoc major " + $maj + " below floor " + $ProtocMinMajor) }
} else { Fail 'protoc not runnable on PATH' }

foreach ($p in @(
        ($ToolsDir + '\z3\bin\libz3.dll'),
        ($ToolsDir + '\z3\bin\libz3.lib'),
        ($ToolsDir + '\z3\include\z3.h'))) {
    if (Test-Path $p) { Ok ("z3: " + $p) }
    else { Fail ("z3 artifact missing: " + $p + " -- proxenos-prover cannot build (5.1.2: the exclusion is not silent)") }
}
if ($env:Z3_SYS_Z3_HEADER -and (Test-Path $env:Z3_SYS_Z3_HEADER)) { Ok 'Z3_SYS_Z3_HEADER set and resolves' }
else { Fail 'Z3_SYS_Z3_HEADER unset or dangling (the runner .env carries it)' }

if (Get-Command cargo-nextest -ErrorAction SilentlyContinue) { Ok 'cargo-nextest present' }
else { Fail 'cargo-nextest missing (provisioning owns the tool set)' }
if (Get-Command git -ErrorAction SilentlyContinue) { Ok 'git present' }
else { Fail 'git missing' }
if (Get-Command bash -ErrorAction SilentlyContinue) { Ok 'bash present (Git for Windows -- the shell: bash steps)' }
else { Fail 'bash missing -- Git for Windows usr\bin must be on the runner PATH' }

# --- Virtualization AVAILABILITY (not a capability verdict) -----------------
# These checks make a lost platform capability loud. Availability alone does
# not prove that a live HCS workload can run.
$vmc = Get-Service vmcompute -ErrorAction SilentlyContinue
if ($vmc -and $vmc.Status -eq 'Running' -and $vmc.StartType -eq 'Automatic') { Ok 'vmcompute Running/Automatic' }
else { Fail ('vmcompute not Running/Automatic (S-1-5-83-0 resolution and every HCS call need it): ' + $vmc.Status + '/' + $vmc.StartType) }
# Do not resolve system tools through runner-controlled environment variables:
# a workflow can replace SystemRoot, but this process API still returns the
# native system directory selected by Windows.
$systemDirectory = [Environment]::SystemDirectory
if (Test-Path (Join-Path $systemDirectory 'computecore.dll')) { Ok 'HCS present (computecore.dll)' }
else { Fail 'computecore.dll missing -- HCS platform absent' }

# --- Disk floors ------------------------------------------------------------
$freeGb = [math]::Floor((Get-PSDrive C).Free / 1GB)
if ($freeGb -ge $WorkMinGb) { Ok ("C: free " + $freeGb + " GB") }
else { Fail ("C: free " + $freeGb + " GB below the " + $WorkMinGb + " GB floor -- the nightly wipe (nightly-cache-refresh.yml refresh-windows) bounds target/ when its wipe step runs (not while a check refuses; a target.wipe-* left by a failed delete is retried each night, and fails that night's step while it still cannot be deleted, owed release-readiness/t13/143); NETWORK SERVICE's temp folder is not bounded (owed release-readiness/t9/38) and needs a hand cleanup; this floor is the backstop") }
$tmpFreeGb = [math]::Floor((Get-PSDrive ([IO.Path]::GetTempPath().Substring(0,1))).Free / 1GB)
if ($tmpFreeGb -ge $TmpMinGb) { Ok ("TEMP volume free " + $tmpFreeGb + " GB") }
else { Fail ("TEMP volume free " + $tmpFreeGb + " GB below the " + $TmpMinGb + " GB floor") }

# --- Credential ABSENCE (hardening 4.3, every run) --------------------------
$userProfile = Get-NetworkServiceProfilePath
$roamingAppData = if ($userProfile) {
    Join-Path $userProfile 'AppData\Roaming'
} else { $null }
$localAppData = if ($userProfile) {
    Join-Path $userProfile 'AppData\Local'
} else { $null }

$ghState = Get-CommandPresence -Name 'gh' -Purpose 'GitHub CLI'
if ($ghState -eq 'present') { Fail 'gh on PATH -- the box must hold no GitHub token (3.6)' }
elseif ($ghState -eq 'absent') { Ok 'no gh' }

$ghHostsPath = if ($roamingAppData) {
    Join-Path $roamingAppData 'GitHub CLI\hosts.yml'
} else { $null }
$ghHostsState = Get-PathPresence -Path $ghHostsPath -Purpose 'gh hosts.yml'
if ($ghHostsState -eq 'present') { Fail 'gh hosts.yml present -- a resident GitHub credential (3.6)' }
elseif ($ghHostsState -eq 'absent') { Ok 'no gh hosts.yml' }

$bitwardenPath = if ($localAppData) {
    Join-Path $localAppData 'Programs\Bitwarden'
} else { $null }
$bitwardenPathState = Get-PathPresence -Path $bitwardenPath -Purpose 'Bitwarden install'
$bwState = Get-CommandPresence -Name 'bw' -Purpose 'Bitwarden CLI'
if ($bitwardenPathState -eq 'present' -or $bwState -eq 'present') {
    Fail 'Bitwarden present -- a CI box holds no password store'
} elseif ($bitwardenPathState -eq 'absent' -and $bwState -eq 'absent') {
    Ok 'no Bitwarden'
}

$sshDir = if ($userProfile) {
    Join-Path $userProfile '.ssh'
} else { $null }
$sshState = Get-PathPresence -Path $sshDir -Purpose 'SSH credential directory'
if ($sshState -eq 'absent') {
    Ok 'no private keys under ~/.ssh'
} elseif ($sshState -eq 'present') {
    try {
        $privKeys = @()
        foreach ($file in @(Get-ChildItem -LiteralPath $sshDir -File -Force -Recurse `
                -ErrorAction Stop)) {
            $content = Get-Content -LiteralPath $file.FullName -Raw -ErrorAction Stop
            if ($content -match 'PRIVATE KEY') { $privKeys += $file }
        }
        if ($privKeys.Count -eq 0) { Ok 'no private keys under ~/.ssh' }
        else { Fail ('private keys under ~/.ssh: ' + (($privKeys | ForEach-Object Name) -join ', ')) }
    } catch {
        Fail ('could not inspect every file under the SSH credential directory: ' +
            $_.Exception.Message)
    }
}

$cloudCredentialPaths = @(
    @{ Name = '.aws'; Root = $userProfile; Child = '.aws' },
    @{ Name = 'gcloud'; Root = $roamingAppData; Child = 'gcloud' },
    @{ Name = '.azure'; Root = $userProfile; Child = '.azure' }
)
foreach ($entry in $cloudCredentialPaths) {
    $cloudPath = if ($entry.Root) {
        Join-Path $entry.Root $entry.Child
    } else { $null }
    $cloudState = Get-PathPresence -Path $cloudPath -Purpose (
        $entry.Name + ' credential directory')
    if ($cloudState -eq 'present') { Fail ('cloud credential dir present: ' + $cloudPath) }
    elseif ($cloudState -eq 'absent') { Ok ('no ' + $entry.Name) }
}

# --- Service identity + elevation posture ----------------------------------
# "Some non-admin account" is not the contract. The runner service must be
# exactly NETWORK SERVICE, and that token must remain outside Administrators,
# so PR code gets neither a different resident identity nor an admin token. It
# must also stay outside Hyper-V Administrators: that group is not an admin
# token, but it may carry the raw HCS authority the separate privilege-floor
# experiment exists to measure.
# KEEP IN LOCKSTEP: nightly-cache-refresh.yml refresh-windows' wipe step copies
# the SID and role tests below, since it runs before this script.
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$sid = $identity.User.Value
$principal = [Security.Principal.WindowsPrincipal]$identity
$isAdmin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($sid -eq 'S-1-5-20') { Ok 'identity is NT AUTHORITY\NETWORK SERVICE (S-1-5-20)' }
else { Fail ('runner identity is ' + $identity.Name + ' (' + $sid + '), expected NT AUTHORITY\NETWORK SERVICE (S-1-5-20)') }
if (-not $isAdmin) { Ok 'not elevated (the runner service posture)' }
else { Fail 'the runner session IS elevated -- PR code must never run with an admin token; the service account is wrong' }

$hyperVAdministratorsSid = 'S-1-5-32-578'
try {
    $forbiddenSid = [Security.Principal.SecurityIdentifier]::new($hyperVAdministratorsSid)
    $tokenGroups = @($identity.Groups | ForEach-Object { $_.Value })
    if ($null -eq $identity.Groups -or $tokenGroups.Count -eq 0) {
        throw 'current token returned no group SID collection'
    }
    $membershipPresent = $tokenGroups -contains $hyperVAdministratorsSid
    $membershipEnabled = $principal.IsInRole($forbiddenSid)
    if ($membershipPresent -or $membershipEnabled) {
        Fail ('runner token contains Hyper-V Administrators (' + $hyperVAdministratorsSid +
            ') -- PR code must never receive the raw HCS capability')
    } else {
        Ok ('runner token excludes Hyper-V Administrators (' + $hyperVAdministratorsSid + ')')
    }
} catch {
    Fail ('could not prove Hyper-V Administrators absence from the runner token: ' +
        $_.Exception.Message)
}

# --- Rejected privileged surface must be ABSENT -----------------------------
# Review round 2 disabled the prototype before registration; round 3 removes
# it. Do not treat a query failure as absence: the live prototype's task DACL
# admits only SYSTEM/Administrators, so NETWORK SERVICE sees AccessDenied while
# it exists. Only Task Scheduler's exact FILE_NOT_FOUND HRESULT is a pass.
$legacyHcsTask = '\proxenos-hcs-selftest'
$taskNotFoundHresult = -2147024894 # 0x80070002
try {
    $scheduler = New-Object -ComObject 'Schedule.Service'
    $scheduler.Connect()
    $rootFolder = $scheduler.GetFolder('\')
    try {
        $null = $rootFolder.GetTask($legacyHcsTask)
        Fail ('legacy privileged scheduled task still exists: ' + $legacyHcsTask)
    } catch {
        $queryHresult = $_.Exception.HResult
        if ($queryHresult -eq $taskNotFoundHresult) {
            Ok ('legacy privileged scheduled task absent: ' + $legacyHcsTask)
        } else {
            Fail ('could not prove legacy scheduled task absence; query failed with HRESULT ' +
                $queryHresult + ': ' + $_.Exception.Message)
        }
    }
} catch {
    Fail ('could not query Task Scheduler to prove legacy task absence: ' +
        $_.Exception.Message)
}

# The task's body/work-order root inherited Authenticated Users:Modify on the
# rejected install. With no task pointing at it the tree is inert, but its
# reappearance is still configuration drift worth failing loudly.
$legacyHcsRoot = 'C:\proxenos-ci'
try {
    if (Test-Path -LiteralPath $legacyHcsRoot -ErrorAction Stop) {
        Fail ('legacy runner-writable HCS task root still exists: ' + $legacyHcsRoot)
    } else {
        Ok ('legacy runner-writable HCS task root absent: ' + $legacyHcsRoot)
    }
} catch {
    Fail ('could not prove legacy HCS task root absence: ' + $_.Exception.Message)
}

# The production helper accepts a caller-supplied HCS document and is not a CI
# boundary. It may ship inside hosted-built bundles, but it must not be installed
# as a service on the PR runner. sc.exe's native 1060 is the only absence result.
$legacyHcsService = 'proxenos-hcs-helper'
$scExe = Join-Path $systemDirectory 'sc.exe'
if (-not (Test-Path -LiteralPath $scExe -PathType Leaf)) {
    Fail ('sc.exe missing; cannot prove legacy helper service absence: ' + $scExe)
} else {
    try {
        $serviceQuery = @(& $scExe query $legacyHcsService 2>&1)
        $serviceQueryCode = $LASTEXITCODE
        if ($serviceQueryCode -eq 1060) {
            Ok ('legacy HCS helper service absent: ' + $legacyHcsService)
        } elseif ($serviceQueryCode -eq 0) {
            Fail ('legacy HCS helper service still exists: ' + $legacyHcsService)
        } else {
            $detail = ($serviceQuery | Select-Object -First 3) -join ' '
            Fail ('could not prove legacy HCS helper service absence; sc.exe exit ' +
                $serviceQueryCode + ': ' + $detail)
        }
    } catch {
        Fail ('could not query SCM for legacy helper service absence: ' +
            $_.Exception.Message)
    }
}

# Refuse the same helper installed under a different SCM key as well. Querying
# the complete service inventory is deliberately fail-closed; the exact sc.exe
# check above preserves the native 1060 discriminator for the reserved name.
try {
    $helperServices = @(Get-CimInstance -ClassName Win32_Service -ErrorAction Stop |
        Where-Object {
            @($_.Name, $_.DisplayName, $_.PathName) | Where-Object {
                $null -ne $_ -and
                $_.IndexOf('proxenos-hcs-helper',
                    [StringComparison]::OrdinalIgnoreCase) -ge 0
            }
        })
    if ($helperServices.Count -eq 0) {
        Ok 'no renamed or relocated HCS helper service'
    } else {
        Fail ('HCS helper service surface exists: ' +
            (($helperServices | ForEach-Object { $_.Name + '=' + $_.PathName }) -join '; '))
    }
} catch {
    Fail ('could not inventory services for renamed HCS helper surface: ' +
        $_.Exception.Message)
}

# --- Verdict ----------------------------------------------------------------
Write-Host ''
if ($Failures.Count -eq 0) {
    Write-Host 'bootstrap-assert: ALL CHECKS PASSED (default mode)'
    exit 0
} else {
    Write-Host ("bootstrap-assert: " + $Failures.Count + " FAILURE(S) (default mode):")
    $Failures | ForEach-Object { Write-Host ("  - " + $_) }
    exit 1
}
