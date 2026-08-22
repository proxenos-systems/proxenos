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
# Modes:
#   default   -- toolchain, platform, virtualization AVAILABILITY, disk,
#                credential ABSENCE, elevation posture. Cheap; per-job.
#   -Hcs      -- additionally prove live HCS works by running the two
#                prebuilt, unelevated-built test suites under THIS
#                (elevated) process and asserting the evidence conjunction.
#                Invoked ONLY by the proxenos-hcs-selftest scheduled task
#                (SYSTEM, RunLevel Highest -- homelab-iac
#                scripts/hcs-selftest-task.ps1); the task's work-order
#                environment carries the staged guest artifacts and the
#                test binaries the unelevated workflow built. Its recorded
#                verdict is the ONLY path to the `hcs` runner label.
#
# Pins are the block below. Bumping one is a provisioning decision, not a
# drive-by edit: the pin exists so drift on the box is loud, not absorbed.

param([switch]$Hcs)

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

$Mode = if ($Hcs) { 'hcs' } else { 'default' }
Write-Host ("== bootstrap assertions (" + $Mode + " mode) ==")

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

# --- Virtualization AVAILABILITY (never claims the hcs label) ---------------
# The `hcs` capability label may only ever be claimed on a recorded -Hcs
# selftest verdict; these two checks make a lost capability loud, nothing
# more.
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

# --- Elevation posture ------------------------------------------------------
# The runner service must be UNELEVATED (PR code never gets an admin
# token); the -Hcs mode runs only under the SYSTEM scheduled task and must
# be elevated. Asserted in BOTH directions so a mis-wired task or a
# mis-configured service is loud, not absorbed.
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($Hcs) {
    if ($isAdmin) { Ok 'elevated (the SYSTEM selftest task context)' }
    else { Fail 'hcs mode is NOT elevated -- HcsCreateComputeSystem needs a high-integrity token; this mode must run via the proxenos-hcs-selftest task' }
} else {
    if (-not $isAdmin) { Ok 'not elevated (the runner service posture)' }
    else { Fail 'the runner session IS elevated -- PR code must never run with an admin token; the service account is wrong' }
}

# --- hcs mode: run the prebuilt live suites and assert the evidence ---------
if ($Hcs -and $Failures.Count -eq 0) {
    Write-Host '== live HCS self-test =='
    # The suites were BUILT by the unelevated workflow (cargo test
    # --no-run) so target/ never gains SYSTEM-owned files; this elevated
    # pass only EXECUTES the two binaries. Inputs arrive as environment
    # from the task wrapper's work order:
    #   PROXENOS_HCS_SANDBOX_TEST_BIN  proxenos-sandbox integration binary
    #   PROXENOS_HCS_DAEMON_TEST_BIN   proxenos-daemon integration binary
    #   PROXENOS_WINDOWS_GUEST_KERNEL / _ROOTDISK  staged guest artifacts
    foreach ($v in 'PROXENOS_HCS_SANDBOX_TEST_BIN', 'PROXENOS_HCS_DAEMON_TEST_BIN',
            'PROXENOS_WINDOWS_GUEST_KERNEL', 'PROXENOS_WINDOWS_GUEST_ROOTDISK') {
        $val = [Environment]::GetEnvironmentVariable($v)
        if (-not $val -or -not (Test-Path $val)) { Fail ('hcs: ' + $v + ' unset or dangling') }
    }
    if ($Failures.Count -eq 0) {
        $log = Join-Path $env:TEMP 'hcs-selftest-suites.log'
        Remove-Item $log -ErrorAction SilentlyContinue
        $env:PROXENOS_RUN_WINDOWS_HCS_TESTS = '1'
        $env:PROXENOS_RUN_WINDOWS_DAEMON_E2E = '1'
        # The daemon suite's recipe-launch test is part of the verdict (it
        # proves egress + an in-guest harness install) and needs real
        # internet; the brokered-flagship test needs a host LM Studio a
        # CI-only box does not run -- excluded by --skip, so its self-skip
        # marker never appears and cannot be confused with a silent skip.
        $env:PROXENOS_LIVE_INTERNET_TESTS = '1'
        # Session-0 cannot reach the user Credential Manager (DPAPI); the
        # daemon e2e's backend doctor probe would false-fail there.
        $env:PROXENOS_SKIP_BACKEND_DOCTOR = '1'
        # PARITY arms the proxenos-sandbox suites: any parity skip PANICS,
        # so the sandbox half cannot green-by-skip. The daemon suite is NOT
        # parity-armed (the macOS avf lesson) -- the skip-grammar grep
        # below covers it.
        $env:PROXENOS_REQUIRE_LIFECYCLE_PARITY = '1'

        # --nocapture is load-bearing: libtest discards a passing test's
        # stderr otherwise and every skip marker + evidence line with it.
        # --test-threads=1 serializes UVM boots (the serial-sandboxes rule).
        & $env:PROXENOS_HCS_SANDBOX_TEST_BIN native_windows_vm --nocapture --test-threads=1 *>> $log
        if ($LASTEXITCODE -ne 0) { Fail ('hcs: the native_windows_vm suite FAILED (exit ' + $LASTEXITCODE + ') -- parity-armed, so a skip is also a failure; log tail follows') }
        & $env:PROXENOS_HCS_DAEMON_TEST_BIN windows_daemon_ --skip windows_daemon_brokered_flagship_lmstudio --nocapture --test-threads=1 *>> $log
        if ($LASTEXITCODE -ne 0) { Fail ('hcs: the windows_daemon_e2e suite FAILED (exit ' + $LASTEXITCODE + '); log tail follows') }

        if ($Failures.Count -eq 0) {
            $text = Get-Content $log -Raw
            # Skip grammar: every spelling the two suites actually print --
            # "skipping windows ..." (all three daemon gates), "skipping
            # vm_..." / "skipping live_hcs..." (the sandbox opt-in texts,
            # normally fatal under parity but guarded anyway), and
            # "skipping (" (the generic shared-helper shape the macOS
            # round-3 review found). Deliberately NOT a bare "skipping":
            # in-guest npm output is streamed into this log.
            $skipRe = 'skipping (windows|vm_|live_hcs|\()|PARITY-SKIP'
            if ($text -match $skipRe) {
                Fail ('hcs: a scoped test self-skipped -- green-by-skip is not evidence: ' + (($text -split "`n" | Select-String -Pattern $skipRe | Select-Object -First 3) -join ';'))
            } elseif ($text -notmatch 'test native_windows_vm::vm_create_exec_destroy_round_trip') {
                Fail 'hcs: the canonical boot-exec-destroy round trip was never selected -- the filter or the binary is wrong'
            } elseif ($text -notmatch 'test windows_daemon_e2e::windows_daemon_create_exec_destroy_with_dataplanes') {
                Fail 'hcs: the daemon dataplanes e2e was never selected -- the filter or the binary is wrong'
            } elseif ($text -notmatch 'in-guest claude --version ->') {
                # The recipe-launch e2e prints this only after a real exec
                # inside a booted UVM installed the harness over the
                # CONNECT egress. Selected + zero skips + exit 0 + this
                # line = a real pass.
                Fail 'hcs: suites passed and nothing skipped, but the in-guest exec evidence line is absent'
            } else {
                Ok 'hcs: both suites green, zero skips, in-guest exec evidence present'
            }
        }
        if ($Failures.Count -gt 0) { Get-Content $log -Tail 40 | Write-Host }
        Remove-Item $log -ErrorAction SilentlyContinue
    }
}

# --- Verdict ----------------------------------------------------------------
Write-Host ''
if ($Failures.Count -eq 0) {
    Write-Host ("bootstrap-assert: ALL CHECKS PASSED (" + $Mode + " mode)")
    exit 0
} else {
    Write-Host ("bootstrap-assert: " + $Failures.Count + " FAILURE(S) (" + $Mode + " mode):")
    $Failures | ForEach-Object { Write-Host ("  - " + $_) }
    exit 1
}
