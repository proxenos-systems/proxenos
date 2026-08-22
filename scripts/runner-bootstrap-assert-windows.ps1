# Bootstrap assertions for the self-hosted Windows CI runner (hardening
# spec 4.4 / 3.3) -- the Windows sibling of runner-bootstrap-assert-macos.sh.
# Run at the START of every self-hosted windows job, AFTER the rustup step
# (a rust-toolchain.toml pin bump must install itself before being
# asserted).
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
# CurrentBuildNumber of the provisioned Windows 11 (26200 = the 25H2-era
# build baldur and Mjolnir run). A feature update bumps this: deliberate,
# with the pin bumped in the same change.
$ExpectedBuild = '26200'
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
if (Test-Path "$env:SystemRoot\System32\computecore.dll") { Ok 'HCS present (computecore.dll)' }
else { Fail 'computecore.dll missing -- HCS platform absent' }

# --- Disk floors ------------------------------------------------------------
$freeGb = [math]::Floor((Get-PSDrive C).Free / 1GB)
if ($freeGb -ge $WorkMinGb) { Ok ("C: free " + $freeGb + " GB") }
else { Fail ("C: free " + $freeGb + " GB below the " + $WorkMinGb + " GB floor -- no eviction timer exists yet; this floor is the only backstop") }
$tmpFreeGb = [math]::Floor((Get-PSDrive ([IO.Path]::GetTempPath().Substring(0,1))).Free / 1GB)
if ($tmpFreeGb -ge $TmpMinGb) { Ok ("TEMP volume free " + $tmpFreeGb + " GB") }
else { Fail ("TEMP volume free " + $tmpFreeGb + " GB below the " + $TmpMinGb + " GB floor") }

# --- Credential ABSENCE (hardening 4.3, every run) --------------------------
if (Get-Command gh -ErrorAction SilentlyContinue) { Fail 'gh on PATH -- the box must hold no GitHub token (3.6)' }
else { Ok 'no gh' }
if (Test-Path "$env:APPDATA\GitHub CLI\hosts.yml") { Fail 'gh hosts.yml present -- a resident GitHub credential (3.6)' }
else { Ok 'no gh hosts.yml' }
if ((Test-Path "$env:LOCALAPPDATA\Programs\Bitwarden") -or (Get-Command bw -ErrorAction SilentlyContinue)) { Fail 'Bitwarden present -- a CI box holds no password store' }
else { Ok 'no Bitwarden' }
$sshDir = "$env:USERPROFILE\.ssh"
$privKeys = @()
if (Test-Path $sshDir) {
    $privKeys = Get-ChildItem $sshDir -File -ErrorAction SilentlyContinue |
        Where-Object { (Get-Content $_.FullName -Raw -ErrorAction SilentlyContinue) -match 'PRIVATE KEY' }
}
if ($privKeys.Count -eq 0) { Ok 'no private keys under ~/.ssh' }
else { Fail ('private keys under ~/.ssh: ' + (($privKeys | ForEach-Object Name) -join ', ')) }
foreach ($d in "$env:USERPROFILE\.aws", "$env:APPDATA\gcloud", "$env:USERPROFILE\.azure") {
    if (Test-Path $d) { Fail ('cloud credential dir present: ' + $d) }
    else { Ok ('no ' + (Split-Path $d -Leaf)) }
}

# --- Service identity + elevation posture ----------------------------------
# "Some non-admin account" is not the contract. The runner service must be
# exactly NETWORK SERVICE, and that token must remain outside Administrators,
# so PR code gets neither a different resident identity nor an admin token.
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$sid = $identity.User.Value
$isAdmin = ([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($sid -eq 'S-1-5-20') { Ok 'identity is NT AUTHORITY\NETWORK SERVICE (S-1-5-20)' }
else { Fail ('runner identity is ' + $identity.Name + ' (' + $sid + '), expected NT AUTHORITY\NETWORK SERVICE (S-1-5-20)') }
if (-not $isAdmin) { Ok 'not elevated (the runner service posture)' }
else { Fail 'the runner session IS elevated -- PR code must never run with an admin token; the service account is wrong' }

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
