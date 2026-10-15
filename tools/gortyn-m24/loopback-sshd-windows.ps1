# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/8.4 P8-25 -- flip a Windows seat's sshd to loopback-only, reversibly.
#
# The Windows twin of loopback-sshd-{linux,macos}.sh (runbook section 4b). On Windows
# the inbox OpenSSH `sshd` service owns its own bind, so `ListenAddress` in
# %ProgramData%\ssh\sshd_config decides; the flip writes the two loopback
# lines and restarts the service. The inbound firewall rule
# `OpenSSH-Server-In-TCP` ("OpenSSH SSH Server (sshd)") stays ENABLED: the
# loopback bind is the exposure control (PRD decision 9, amended
# 2026-10-15). The script records the rule's state and puts it back on
# revert if something else turned it off.
#
#   loopback-sshd-windows.ps1 status            # what is recorded, what is listening
#   loopback-sshd-windows.ps1 deadman [-DeadmanMinutes 20]   # FIRST: the two-trigger revert task
#   loopback-sshd-windows.ps1 arm               # the edit and the restart (the rule stays on)
#   loopback-sshd-windows.ps1 verify            # loopback-only? claim verified + cancel the dead-man
#   loopback-sshd-windows.ps1 revert            # put the box back as recorded
#   loopback-sshd-windows.ps1 self-test         # hermetic; fakes every system call
#
# Run elevated (an Administrator PowerShell at the CONSOLE): the edit, the
# service restart and the SYSTEM task all need it, and a restart of the
# service may end the ssh session it would run from (VERIFY at the attended
# run). Nothing happens without an explicit verb.
#
# UNEXECUTED: as of the PR that adds it, no verb but `self-test` has run on
# any Windows box. Its first execution is gortyn/8.4 P8-27's attended run,
# whose transcript must include one deliberate firing of EACH trigger on a
# throwaway generation (the PRD's P8-25 pin).
#
# THE DEAD-MAN (runbook section 5's shape, F-9). `deadman` registers ONE scheduled
# task running as SYSTEM with TWO triggers -- once at T+N and at startup (a
# reboot cancels a pending one-shot) -- whose action is a DURABLE copy of this
# script in the generation's own directory, `callback -Generation <G>`.
# `arm` refuses unless that exact generation is READY and its task still
# carries both triggers. Both `verify` and the callback race ONE atomic
# decision file per generation (`verified` | `reverting`, a complete temp
# file renamed into an absent name); the loser honours the winner, so a
# verified flip survives a late callback and a late `verify` cannot claim a
# rolled-back flip. `arm` and the callback race a separate `arming-<G>`
# ownership file the same way: a callback that wins it first means `arm`
# never runs; one that loses waits while the recorded arm process (pid +
# start time + boot time) is alive and `armed-<G>` is absent.
#
# section 5 guards NOT carried over (findings, stated): the bash twins' hermetic
# concurrency barriers and command-override seams (this script's self-test
# replaces the `Sys-*` functions in-process instead); the legacy-layout
# revert (no Windows seat ever ran a legacy flip); an unbounded wait on a
# live arm owner (bounded here at 30 min, then the callback proceeds, logged).
#
# The state root %ProgramData%\proxenos-loopback-sshd is created with a
# PROTECTED ACL (SYSTEM + Administrators only): ProgramData's inherited ACL
# lets ordinary users create files beneath it, and the SYSTEM task executes
# a script from here. An existing root with any other owner or ACE refuses.
#
# The GATE is not this script -- it is `tools/fleet/scan-ssh-exposure.sh
# --expect-loopback` from OFF the box (thor). `verify` is the local half.

[CmdletBinding()]
param(
  [Parameter(Position = 0)]
  [ValidateSet('status', 'deadman', 'arm', 'verify', 'revert', 'callback', 'self-test')]
  [string]$Verb,
  [ValidateRange(5, 240)][int]$DeadmanMinutes = 20,
  [ValidateRange(1, 65535)][int]$Port = 22,
  [string]$Generation
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$script:RuleName = 'OpenSSH-Server-In-TCP'
$script:TaskPath = '\Proxenos\'
$script:TaskPrefix = 'proxenos-loopback-deadman-'
# Paths from the system, never the caller's environment: a user-scope
# %ProgramData% or %SystemRoot% would otherwise point the SYSTEM task (and
# `sshd -t`, run elevated) at a directory outside the protected root.
# GetFolderPath('Windows') is GetWindowsDirectory (the kernel); ProgramData
# is cross-checked against that drive by Sys-CheckPaths before any effect.
$script:WinDir = [Environment]::GetFolderPath('Windows')
$script:ProgramDataDir = [Environment]::GetFolderPath('CommonApplicationData')
$script:Root = [IO.Path]::Combine($script:ProgramDataDir, 'proxenos-loopback-sshd')
$script:SshDir = [IO.Path]::Combine($script:ProgramDataDir, 'ssh')
$script:SshdExe = [IO.Path]::Combine($script:WinDir, 'System32\OpenSSH\sshd.exe')
$script:PowerShellExe = [IO.Path]::Combine($script:WinDir, 'System32\WindowsPowerShell\v1.0\powershell.exe')
$script:ArmWaitPolls = 360        # x 5 s = 30 min
$script:ArmWaitSeconds = 5

function Config-Path { Join-Path $script:SshDir 'sshd_config' }
function Gen-Dir([string]$g) { Join-Path $script:Root "gen-$g" }
function Current-Path { Join-Path $script:Root 'current' }
function Decision-Path([string]$g) { Join-Path (Join-Path $script:Root 'decisions') $g }
function Arming-Path([string]$g) { Join-Path $script:Root "arming-$g" }
function Armed-Path([string]$g) { Join-Path $script:Root "armed-$g" }

# ---- the system layer: every effect on the box, replaced by self-test ----
# Each EFFECTFUL real function first trips this wire: should a self-test fake
# ever fail to replace it, the self-test throws instead of touching sshd, the
# firewall or the Task Scheduler on the box it runs on.
$script:SelfTesting = $false
function Trip([string]$what) { if ($script:SelfTesting) { throw "self-test reached the REAL $what" } }

function Sys-CheckPaths {
  $want = [IO.Path]::Combine([IO.Path]::GetPathRoot($script:WinDir), 'ProgramData')
  if (-not $script:WinDir -or $script:ProgramDataDir -ne $want) {
    throw "ProgramData resolves to '$($script:ProgramDataDir)', not '$want' on the Windows drive: refusing"
  }
  if ($env:ProgramData -and $env:ProgramData -ne $script:ProgramDataDir) {
    throw "this session's %ProgramData% ('$env:ProgramData') is not the system's ('$($script:ProgramDataDir)'): refusing"
  }
}
function Sys-IsAdmin {
  $id = [Security.Principal.WindowsIdentity]::GetCurrent()
  (New-Object Security.Principal.WindowsPrincipal $id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
function Sys-SecureRoot([string]$path) {
  Trip 'state root ACL'
  $system = New-Object Security.Principal.SecurityIdentifier 'S-1-5-18'
  $admins = New-Object Security.Principal.SecurityIdentifier 'S-1-5-32-544'
  if (Test-Path -LiteralPath $path) {
    # Get-Acl follows a junction or symlink to its target: a link is refused
    # outright, so the checks below always read the directory itself.
    if ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
      throw "state root $path is a reparse point (a junction or link): refusing"
    }
    $acl = Get-Acl -LiteralPath $path
    $owner = (New-Object Security.Principal.NTAccount $acl.Owner).Translate([Security.Principal.SecurityIdentifier])
    if ($owner -ne $system -and $owner -ne $admins) { throw "state root $path is owned by $($acl.Owner), not SYSTEM/Administrators: refusing" }
    if (-not $acl.AreAccessRulesProtected) { throw "state root $path inherits its ACL: refusing" }
    foreach ($r in $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])) {
      if ($r.IdentityReference -ne $system -and $r.IdentityReference -ne $admins) {
        throw "state root $path grants $($r.IdentityReference): refusing"
      }
    }
    return
  }
  $null = New-Item -ItemType Directory -Path $path
  $acl = New-Object Security.AccessControl.DirectorySecurity
  $acl.SetAccessRuleProtection($true, $false)
  $acl.SetOwner($admins)
  foreach ($sid in @($system, $admins)) {
    $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule $sid, 'FullControl', 'ContainerInherit,ObjectInherit', 'None', 'Allow'))
  }
  Set-Acl -LiteralPath $path -AclObject $acl
  # Anything created in the window before the ACL landed is refused, not trusted.
  # The root goes back to inheriting first: the existing-root branch above
  # refuses that, so a later run cannot adopt a root holding an entry made
  # (and owned) by someone else.
  if (@(Get-ChildItem -LiteralPath $path -Force).Count -ne 0) {
    try {
      $acl.SetAccessRuleProtection($false, $false)
      Set-Acl -LiteralPath $path -AclObject $acl
    } finally {
      throw "state root $path was not empty after it was secured: refusing (remove it by hand, then rerun)"
    }
  }
}
function Sys-TestConfig([string]$path) {
  Trip 'sshd -t'
  # Measured on mjolnir (Windows PowerShell 5.1, OpenSSH 9.5p2, 2026-10-15):
  # `& sshd -t ... 2>&1` throws NativeCommandError on the first stderr line
  # under 'Stop', and under 'Continue' the `2>&1 |` pipe never returned once
  # sshd wrote to stderr. So sshd runs as its own process, its streams go to
  # files, and the wait is bounded: a hang refuses, never stalls `arm`. A
  # warning still refuses (an unexpected keyword is not a flip to arm).
  $err = "$path.sshd-t.err"; $out = "$path.sshd-t.out"
  try {
    $p = Start-Process -FilePath $script:SshdExe -ArgumentList '-t', '-f', "`"$path`"" `
      -RedirectStandardError $err -RedirectStandardOutput $out -NoNewWindow -PassThru
    $null = $p.Handle   # cache the handle, or ExitCode reads empty after exit
    if (-not $p.WaitForExit(60000)) {
      # It may exit between the wait and the stop: the message stays ours.
      Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
      throw "sshd -t did not finish on ${path} within 60 s: refusing"
    }
    $lines = @(@(Get-Content -LiteralPath $err -ErrorAction SilentlyContinue) + @(Get-Content -LiteralPath $out -ErrorAction SilentlyContinue) | Where-Object { $_ })
    if ($p.ExitCode -ne 0) { throw "sshd -t refused ${path} (exit $($p.ExitCode)): $($lines -join ' | ')" }
    if ($lines.Count -gt 0) { throw "sshd -t accepted ${path} but printed: $($lines -join ' | '): refusing" }
  } finally {
    Remove-Item -LiteralPath $err, $out -Force -ErrorAction SilentlyContinue
  }
}
function Sys-RestartSshd { Trip 'sshd restart'; Restart-Service -Name sshd }
# ONE type, compared as strings: 'enabled' | 'disabled' | 'absent' |
# 'unknown'. Only a definite not-found is 'absent' (category ObjectNotFound,
# measured on mjolnir 2026-10-15); any other failure (access, a stopped
# firewall service) is 'unknown', which `status` prints and `deadman` and
# `revert` refuse to act on.
function Sys-RuleState {
  try { $r = Get-NetFirewallRule -Name $script:RuleName -ErrorAction Stop }
  catch {
    if ($_.CategoryInfo.Category -eq 'ObjectNotFound') { return 'absent' }
    return 'unknown'
  }
  if ([string]$r.Enabled -eq 'True') { 'enabled' } else { 'disabled' }
}
function Sys-SetRule([bool]$enabled) {
  Trip 'firewall rule'
  if ($enabled) { Enable-NetFirewallRule -Name $script:RuleName } else { Disable-NetFirewallRule -Name $script:RuleName }
}
function Sys-Listeners([int]$p) {
  @(Get-NetTCPConnection -State Listen | Where-Object { $_.LocalPort -eq $p } | ForEach-Object { [string]$_.LocalAddress })
}
function Sys-BootId { [string](Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToUniversalTime().ToString('o') }
function Sys-ProcessStart([int]$procId) {
  $p = Get-Process -Id $procId -ErrorAction SilentlyContinue
  if ($null -eq $p) { return $null }
  try { $p.StartTime.ToUniversalTime().ToString('o') } catch { $null }
}
function Sys-SshServerAddress {
  if (-not $env:SSH_CONNECTION) { return '' }
  $f = $env:SSH_CONNECTION -split ' '
  if ($f.Count -ge 3) { $f[2] } else { '' }
}
function Sys-RegisterTask([string]$g, [datetime]$at, [string]$scriptPath) {
  Trip 'task registration'
  $action = New-ScheduledTaskAction -Execute $script:PowerShellExe -Argument (Callback-Arguments $scriptPath $g)
  $triggers = @((New-ScheduledTaskTrigger -Once -At $at), (New-ScheduledTaskTrigger -AtStartup))
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -MultipleInstances IgnoreNew `
    -ExecutionTimeLimit (New-TimeSpan -Minutes 45) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
  $null = Register-ScheduledTask -TaskName "$($script:TaskPrefix)$g" -TaskPath $script:TaskPath `
    -Action $action -Trigger $triggers -Principal $principal -Settings $settings
}
# @{ Exists; Enabled; Once (datetime or $null); Boot (bool); Execute; Arguments }
function Sys-TaskState([string]$g) {
  $t = Get-ScheduledTask -TaskName "$($script:TaskPrefix)$g" -TaskPath $script:TaskPath -ErrorAction SilentlyContinue
  if ($null -eq $t) { return @{ Exists = $false; Enabled = $false; Once = $null; Boot = $false; Execute = ''; Arguments = '' } }
  $once = $null; $boot = $false
  foreach ($tr in $t.Triggers) {
    $kind = $tr.CimClass.CimClassName
    if ($kind -eq 'MSFT_TaskTimeTrigger' -and $tr.Enabled) { $once = [datetime]::Parse($tr.StartBoundary) }
    if ($kind -eq 'MSFT_TaskBootTrigger' -and $tr.Enabled) { $boot = $true }
  }
  $act = @($t.Actions)
  $exe = ''; $arg = ''
  if ($act.Count -eq 1) { $exe = [string]$act[0].Execute; $arg = [string]$act[0].Arguments }
  @{ Exists = $true; Enabled = ($t.State -ne 'Disabled'); Once = $once; Boot = $boot; Execute = $exe; Arguments = $arg }
}
function Sys-OtherDeadmanTasks {
  @(Get-ScheduledTask -TaskPath $script:TaskPath -ErrorAction SilentlyContinue |
    Where-Object { $_.TaskName -like "$($script:TaskPrefix)*" } | ForEach-Object { $_.TaskName.Substring($script:TaskPrefix.Length) })
}
function Sys-UnregisterTask([string]$g) {
  Trip 'task removal'
  $t = Get-ScheduledTask -TaskName "$($script:TaskPrefix)$g" -TaskPath $script:TaskPath -ErrorAction SilentlyContinue
  if ($null -ne $t) { Unregister-ScheduledTask -TaskName "$($script:TaskPrefix)$g" -TaskPath $script:TaskPath -Confirm:$false }
}
function Sys-Now { [datetime]::UtcNow }
function Sys-Sleep([int]$s) { Start-Sleep -Seconds $s }

# ---- pure helpers ----

function Callback-Arguments([string]$scriptPath, [string]$g) {
  "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$scriptPath`" callback -Generation $g"
}

# The rollback path is only as good as what its triggers launch: the durable
# copy must still be the bytes `deadman` recorded, and the task's ONE action
# must run exactly that copy (runbook section 5: READY, and `arm` again, revalidate
# the durable copy and both paths).
function Assert-DeadmanIntact([string]$g, $t) {
  $durable = Join-Path (Gen-Dir $g) 'callback.ps1'
  if (-not (Test-Path -LiteralPath $durable)) { throw "generation ${g}'s durable callback is missing: refusing" }
  $want = (Read-Before $g)['callback_sha256']
  if (-not $want -or (Get-FileHash -LiteralPath $durable -Algorithm SHA256).Hash -ne $want) {
    throw "generation ${g}'s durable callback no longer matches what deadman recorded: refusing"
  }
  if ($t.Execute -ne $script:PowerShellExe -or $t.Arguments -cne (Callback-Arguments $durable $g)) {
    throw "generation ${g}'s dead-man task does not run its durable callback: refusing"
  }
}

# Exactly one creator wins: a complete temp file renamed into an ABSENT name
# (File.Move never replaces), so no reader ever sees a partial decision.
function New-Exclusive([string]$path, [string]$content) {
  $tmp = "$path.tmp-$PID-$([guid]::NewGuid().ToString('N'))"
  [IO.File]::WriteAllText($tmp, $content, (New-Object Text.UTF8Encoding $false))
  try { [IO.File]::Move($tmp, $path); return $true }
  catch [IO.IOException] { Remove-Item -LiteralPath $tmp -Force; return $false }
}
function Read-Small([string]$path) {
  if (-not (Test-Path -LiteralPath $path)) { return $null }
  ([IO.File]::ReadAllText($path)).Trim()
}

# Worst wins, the scanner's classes: wildcard > lan > loopback; none if empty.
function Get-ListenClass([string[]]$addrs) {
  $rank = @{ none = 0; loopback = 1; lan = 2; wildcard = 3 }
  $worst = 'none'
  foreach ($a in $addrs) {
    if ([string]::IsNullOrWhiteSpace($a)) { continue }
    $x = $a.Trim().Trim('[', ']')
    if ($x -eq '::1' -or $x -like '127.*' -or $x -like '::ffff:127.*') { $c = 'loopback' }
    elseif ($x -eq '0.0.0.0' -or $x -eq '::') { $c = 'wildcard' }
    else { $c = 'lan' }
    if ($rank[$c] -gt $rank[$worst]) { $worst = $c }
  }
  $worst
}

# The loopback pair goes before the first `Match` block (keywords after a
# Match line belong to it); line endings are kept. Refuses a config that
# already binds anything or names a different port: the restore is a byte
# copy of the recorded file, and the flip claims only what it wrote.
function Get-FlippedConfig([string]$text, [string]$g, [int]$p) {
  $nl = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
  $lines = [Collections.Generic.List[string]]($text -split "`r?`n")
  $trailing = ($lines.Count -gt 0 -and $lines[$lines.Count - 1] -eq '')
  if ($trailing) { $lines.RemoveAt($lines.Count - 1) }
  $insertAt = $lines.Count
  for ($i = 0; $i -lt $lines.Count; $i++) {
    $l = $lines[$i].Trim()
    if ($l -match '^(?i)ListenAddress\s') { throw "sshd_config already has an active ListenAddress (line $($i + 1)): refusing" }
    if ($l -match '^(?i)Port\s+(\d+)' -and [int]$Matches[1] -ne $p) { throw "sshd_config sets Port $($Matches[1]), not ${p}: refusing" }
    if ($l -match '^(?i)Match\s' -and $insertAt -eq $lines.Count) { $insertAt = $i }
  }
  $block = @("# proxenos-loopback-sshd $g (gortyn/8.4): loopback only", 'ListenAddress 127.0.0.1', 'ListenAddress ::1')
  $lines.InsertRange($insertAt, [string[]]$block)
  ($lines -join $nl) + $nl
}

function Write-Log([string]$g, [string]$msg) {
  $line = "$((Sys-Now).ToString('o')) $msg"
  Write-Output $line
  $d = Gen-Dir $g
  if ($g -and (Test-Path -LiteralPath $d)) { Add-Content -LiteralPath (Join-Path $d 'log.txt') -Value $line }
}
function Need-Admin {
  if (-not (Sys-IsAdmin)) { throw 'run elevated (an Administrator PowerShell)' }
  Sys-CheckPaths
}
function Read-Before([string]$g) {
  $h = @{}
  foreach ($l in [IO.File]::ReadAllLines((Join-Path (Gen-Dir $g) 'before.txt'))) {
    $k, $v = $l -split '=', 2; $h[$k] = $v
  }
  $h
}

# ---- verbs ----

function Invoke-Deadman {
  Need-Admin
  if (Test-Path -LiteralPath (Current-Path)) { throw "a flip generation is already recorded ($(Read-Small (Current-Path))): run revert first" }
  $others = @(Sys-OtherDeadmanTasks)
  if ($others.Count -gt 0) { throw "dead-man task(s) already registered: $($others -join ', '): run revert first" }
  Sys-SecureRoot $script:Root
  $null = New-Item -ItemType Directory -Force -Path (Join-Path $script:Root 'decisions')
  $g = '{0}-{1}' -f (Sys-Now).ToString('yyyyMMddTHHmmssZ'), ([guid]::NewGuid().ToString('N').Substring(0, 8))
  if (-not (New-Exclusive (Current-Path) $g)) { throw 'another deadman claimed the generation first: refusing' }
  $d = Gen-Dir $g
  $null = New-Item -ItemType Directory -Path $d
  $cfg = Config-Path
  [IO.File]::WriteAllBytes((Join-Path $d 'sshd_config.before'), [IO.File]::ReadAllBytes($cfg))
  $sha = (Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash
  $ruleWas = Sys-RuleState
  if ($ruleWas -eq 'unknown') { throw "the state of $($script:RuleName) cannot be read: refusing (revert, then fix the firewall query)" }
  $cls = Get-ListenClass (Sys-Listeners $Port)
  # The durable copy goes first and before.txt records its hash; a deadman
  # that dies before before.txt is a half-made generation (Restore-Generation).
  $durable = Join-Path $d 'callback.ps1'
  [IO.File]::WriteAllBytes($durable, [IO.File]::ReadAllBytes($PSCommandPath))
  $cbsha = (Get-FileHash -LiteralPath $durable -Algorithm SHA256).Hash
  if ($cbsha -ne (Get-FileHash -LiteralPath $PSCommandPath -Algorithm SHA256).Hash) { throw 'the durable callback copy does not match this script: refusing' }
  [IO.File]::WriteAllLines((Join-Path $d 'before.txt'), [string[]]@("sha256=$sha", "rule_state=$ruleWas", "port=$Port", "listen_class=$cls", "callback_sha256=$cbsha"))
  $at = (Sys-Now).AddMinutes($DeadmanMinutes).ToLocalTime()
  Sys-RegisterTask $g $at $durable
  $t = Sys-TaskState $g
  if (-not ($t.Exists -and $t.Enabled -and $t.Boot -and $null -ne $t.Once)) { throw "the dead-man task for $g did not register with both triggers" }
  Assert-DeadmanIntact $g $t
  $null = New-Exclusive (Join-Path $d 'ready') 'ready'
  Write-Log $g "READY generation ${g}: revert at $($at.ToString('o')) and at startup (task $($script:TaskPath)$($script:TaskPrefix)$g); before: rule=$ruleWas listen=$cls sha256=$sha"
}

function Invoke-Arm {
  Need-Admin
  $g = Read-Small (Current-Path)
  if (-not $g) { throw 'no dead-man generation: run deadman first (rule 3)' }
  $d = Gen-Dir $g
  if (-not (Test-Path -LiteralPath (Join-Path $d 'ready'))) { throw "generation $g is not READY: run revert, then deadman" }
  if (Test-Path -LiteralPath (Armed-Path $g)) { throw "generation $g is already armed" }
  $t = Sys-TaskState $g
  if (-not ($t.Exists -and $t.Enabled -and $t.Boot -and $null -ne $t.Once -and $t.Once.ToUniversalTime() -gt (Sys-Now))) {
    throw "generation ${g}'s dead-man task lacks a live T+N trigger or the startup trigger: refusing"
  }
  Assert-DeadmanIntact $g $t
  $before = Read-Before $g
  # The port deadman recorded, not this invocation's -Port: the flip, verify
  # and the SYSTEM callback (which passes no -Port) all judge the same one.
  $p = [int]$before['port']
  $cfg = Config-Path
  if ((Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash -ne $before['sha256']) { throw 'sshd_config changed since deadman recorded it: refusing (revert, then deadman again)' }
  # Everything that can refuse runs BEFORE the ownership claim, so a refused
  # arm leaves no record a callback would have to wait out.
  $new = Get-FlippedConfig ([IO.File]::ReadAllText($cfg)) $g $p
  $staged = Join-Path $d 'sshd_config.flipped'
  [IO.File]::WriteAllText($staged, $new, (New-Object Text.UTF8Encoding $false))
  Sys-TestConfig $staged
  if (Read-Small (Decision-Path $g)) { throw "generation $g already has a decision ($(Read-Small (Decision-Path $g))): refusing" }
  $owner = "arm $PID $(Sys-ProcessStart $PID) $(Sys-BootId)"
  if (-not (New-Exclusive (Arming-Path $g) $owner)) { throw "generation ${g}'s ownership was claimed first ($(Read-Small (Arming-Path $g))): refusing" }
  # A callback may have decided between the check above and the claim.
  if (Read-Small (Decision-Path $g)) { throw "generation $g was decided ($(Read-Small (Decision-Path $g))) while arming: refusing" }
  # In place: the file keeps its ACL (sshd checks it).
  [IO.File]::WriteAllText($cfg, $new, (New-Object Text.UTF8Encoding $false))
  Write-Log $g "ARMING ${g}: sshd_config written; restarting sshd"
  Sys-RestartSshd
  $null = New-Exclusive (Armed-Path $g) 'armed'
  Write-Log $g "ARMED ${g}: listen=$(Get-ListenClass (Sys-Listeners $p)) rule=$(Sys-RuleState). Now: verify through the mesh, then the off-box gate"
}

function Invoke-Verify {
  # Elevated too: cancelling a SYSTEM task needs it. An administrator's ssh
  # session is elevated on Windows OpenSSH (VERIFY at the attended run).
  Need-Admin
  $g = Read-Small (Current-Path)
  if (-not $g) { throw 'no flip generation recorded' }
  if (-not (Test-Path -LiteralPath (Armed-Path $g))) { throw "generation $g is not armed" }
  $p = [int](Read-Before $g)['port']
  $addrs = Sys-Listeners $p
  $cls = Get-ListenClass $addrs
  if ($cls -ne 'loopback') { throw "port $p listens as '$cls', not loopback-only: the dead-man stays armed" }
  $server = Sys-SshServerAddress
  if ((Get-ListenClass @($server)) -ne 'loopback') {
    throw "this session's SSH_CONNECTION server address is '$server', not the loopback listener: verify from a session that came in through the mesh"
  }
  if (-not (New-Exclusive (Decision-Path $g) 'verified')) {
    $won = Read-Small (Decision-Path $g)
    if ($won -ne 'verified') { throw "generation $g was decided '$won' first: rollback is in control" }
  }
  Sys-UnregisterTask $g
  Write-Log $g "VERIFIED ${g}: loopback-only; the dead-man is cancelled"
}

# The shared restore: idempotent, safe on a never-armed generation.
function Restore-Generation([string]$g) {
  $d = Gen-Dir $g
  # A deadman that failed between claiming `current` and writing before.txt
  # (an unreadable sshd_config, a failed copy) never reached READY,
  # so arm never ran: release the generation instead of wedging every later
  # deadman behind a revert that cannot read its record.
  if (-not (Test-Path -LiteralPath (Join-Path $d 'before.txt'))) {
    if ((Read-Small (Current-Path)) -eq $g) { Remove-Item -LiteralPath (Current-Path) -Force }
    Write-Log $g "RELEASED ${g}: no before-record (deadman never completed); nothing to restore"
    Sys-UnregisterTask $g
    return
  }
  $before = Read-Before $g
  $cfg = Config-Path
  $saved = [IO.File]::ReadAllBytes((Join-Path $d 'sshd_config.before'))
  $changed = $false
  if ((Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash -ne $before['sha256']) {
    [IO.File]::WriteAllBytes($cfg, $saved)
    $changed = $true
  }
  if ($changed -or (Test-Path -LiteralPath (Armed-Path $g))) { Sys-RestartSshd }
  $ruleNow = Sys-RuleState
  if ($before['rule_state'] -eq 'enabled') {
    switch ($ruleNow) {
      'disabled' { Sys-SetRule $true }
      'absent' { Write-Log $g "WARNING: $($script:RuleName) was enabled at deadman and is now absent; not recreated" }
      'unknown' { throw "the state of $($script:RuleName) cannot be read: sshd_config is restored but generation $g is NOT released; fix the firewall query, then revert again" }
    }
  }
  if ((Read-Small (Current-Path)) -eq $g) { Remove-Item -LiteralPath (Current-Path) -Force }
  Write-Log $g "REVERTED ${g}: listen=$(Get-ListenClass (Sys-Listeners ([int]$before['port']))) rule=$(Sys-RuleState)"
  # Last: the callback may be the task's own running instance.
  Sys-UnregisterTask $g
}

# Is the `arm *` ownership record's process still the one that wrote it?
# pid + start time + boot time, so a recycled pid or a reboot reads dead.
function Test-ArmOwnerAlive([string]$rec) {
  $f = $rec -split ' '
  $f.Count -ge 4 -and (Sys-BootId) -eq $f[3] -and (Sys-ProcessStart ([int]$f[1])) -eq $f[2]
}

function Wait-ArmOwner([string]$g) {
  for ($i = 0; $i -lt $script:ArmWaitPolls; $i++) {
    $rec = Read-Small (Arming-Path $g)
    if ($null -eq $rec -or $rec -notlike 'arm *') { return }
    if (Test-Path -LiteralPath (Armed-Path $g)) { return }
    if (-not (Test-ArmOwnerAlive $rec)) { Write-Log $g "arm owner ($rec) is gone without armed-${g}: resuming rollback"; return }
    Sys-Sleep $script:ArmWaitSeconds
  }
  Write-Log $g "arm owner still alive after $($script:ArmWaitPolls * $script:ArmWaitSeconds) s: proceeding with rollback"
}

function Invoke-Callback {
  $g = $Generation
  if (-not $g -or -not (Test-Path -LiteralPath (Gen-Dir $g))) { Write-Output "callback: no generation directory for '$g'; nothing to do"; return }
  $current = Read-Small (Current-Path)
  if ($current -ne $g) {
    Write-Log $g "callback for ${g}: the current generation is '$current'; a stale callback never touches the listener"
    Sys-UnregisterTask $g
    return
  }
  if (-not (New-Exclusive (Arming-Path $g) "reverting $PID")) { Wait-ArmOwner $g }
  if (-not (New-Exclusive (Decision-Path $g) 'reverting')) {
    $won = Read-Small (Decision-Path $g)
    if ($won -eq 'verified') {
      Write-Log $g "callback for ${g}: verified first; a successful no-op"
      Sys-UnregisterTask $g
      return
    }
  }
  Write-Log $g "callback for ${g}: rolling back"
  Restore-Generation $g
}

function Invoke-Revert {
  Need-Admin
  $g = Read-Small (Current-Path)
  if (-not $g) {
    # No generation, but a task may outlive it (Restore-Generation releases
    # `current` before it unregisters, and that call can fail): a callback
    # with no current generation is a no-op anyway, so it is safe to remove,
    # and `deadman` refuses while any remains.
    # Only a task whose generation can never arm again is removed: one with a
    # terminal decision, or one whose deadman never wrote before.txt. A live
    # generation (a concurrent deadman that just claimed `current`) has
    # neither, and is re-checked against `current` at the moment of removal.
    $removed = 0
    foreach ($o in @(Sys-OtherDeadmanTasks)) {
      $decided = [bool](Read-Small (Decision-Path $o))
      $halfMade = -not (Test-Path -LiteralPath (Join-Path (Gen-Dir $o) 'before.txt'))
      if (($decided -or $halfMade) -and (Read-Small (Current-Path)) -ne $o) {
        Sys-UnregisterTask $o; $removed++
        Write-Output "revert: removed the orphaned dead-man task for $o"
      } else { Write-Output "revert: kept the dead-man task for $o (its generation is live)" }
    }
    if ($removed -eq 0) { Write-Output 'revert: no flip generation recorded; nothing removed' }
    return
  }
  if (-not (New-Exclusive (Arming-Path $g) "reverting $PID")) {
    $rec = Read-Small (Arming-Path $g)
    if ($rec -like 'arm *' -and -not (Test-Path -LiteralPath (Armed-Path $g)) -and (Test-ArmOwnerAlive $rec)) {
      throw "arm ($rec) is still running for ${g}: wait for it, then revert"
    }
  }
  # A verified decision stays as its tombstone; a manual revert is the
  # operator's planned reopen (runbook section 7's worked example).
  $null = New-Exclusive (Decision-Path $g) 'reverting'
  Restore-Generation $g
}

function Invoke-Status {
  $g = Read-Small (Current-Path)
  "generation:   $(if ($g) { $g } else { '(none)' })"
  if ($g) {
    "ready:        $(Test-Path -LiteralPath (Join-Path (Gen-Dir $g) 'ready'))"
    "arming:       $(Read-Small (Arming-Path $g))"
    "armed:        $(Test-Path -LiteralPath (Armed-Path $g))"
    "decision:     $(Read-Small (Decision-Path $g))"
    $t = Sys-TaskState $g
    "dead-man:     exists=$($t.Exists) enabled=$($t.Enabled) once=$($t.Once) boot=$($t.Boot)"
  }
  "listen class: $(Get-ListenClass (Sys-Listeners $Port)) (port $Port)"
  "rule:         $(Sys-RuleState) ($($script:RuleName))"
  $active = @([IO.File]::ReadAllLines((Config-Path)) | Where-Object { $_.Trim() -match '^(?i)ListenAddress\s' })
  "ListenAddress lines: $(if ($active.Count) { $active -join ' | ' } else { '(none active)' })"
}

# ---- self-test: every Sys-* replaced by a fake box in a temp root ----

function Invoke-SelfTest {
  $script:SelfTesting = $true
  $script:fail = 0; $script:checks = 0
  function Chk([string]$name, $got, $want) {
    $script:checks++
    if ("$got" -eq "$want") { Write-Output "PASS  $name" }
    else { Write-Output "FAIL  ${name}: got '$got', want '$want'"; $script:fail = 1 }
  }
  function Throws([string]$name, [scriptblock]$b, [string]$like) {
    $msg = $null
    try { & $b | Out-Null } catch { $msg = $_.Exception.Message }
    if ($null -eq $msg) { Chk $name 'no error' "error like *$like*" }
    elseif ($msg -like "*$like*") { Chk $name 'refused' 'refused' }
    else { Chk $name $msg "error like *$like*" }
  }

  # (1) the pure helpers
  Chk 'class loopback pair' (Get-ListenClass @('127.0.0.1', '::1')) 'loopback'
  Chk 'class wildcard pair' (Get-ListenClass @('0.0.0.0', '::')) 'wildcard'
  Chk 'class worst wins' (Get-ListenClass @('::1', '192.168.1.230')) 'lan'
  Chk 'class empty is none' (Get-ListenClass @()) 'none'
  $g5 = "#Port 22`r`n#AddressFamily any`r`n#ListenAddress 0.0.0.0`r`n#ListenAddress ::`r`nPasswordAuthentication no`r`nMatch Group administrators`r`n       AuthorizedKeysFile __PROGRAMDATA__/ssh/administrators_authorized_keys`r`n"
  $flipped = Get-FlippedConfig $g5 'G' 22
  $flines = $flipped -split "`r`n"
  Chk 'flip: the pair lands before the Match block' (($flines[5..7]) -join '|') '# proxenos-loopback-sshd G (gortyn/8.4): loopback only|ListenAddress 127.0.0.1|ListenAddress ::1'
  Chk 'flip: the Match block follows, unchanged' $flines[8] 'Match Group administrators'
  Chk 'flip: CRLF kept, no bare LF' ($flipped -replace "`r`n", '').Contains("`n") $false
  Chk 'flip: appended when there is no Match' ((Get-FlippedConfig "Port 22`n" 'G' 22) -split "`n")[3] 'ListenAddress ::1'
  Throws 'flip refuses an active ListenAddress' { Get-FlippedConfig "ListenAddress 0.0.0.0`n" 'G' 22 } 'already has an active ListenAddress'
  Throws 'flip refuses a different Port' { Get-FlippedConfig "Port 2222`n" 'G' 22 } 'sets Port 2222'

  Throws 'the tripwire stops a real effect during self-test' { Sys-RestartSshd } 'self-test reached the REAL sshd restart'

  # (2) the transaction against a fake box
  $tmpRoot = Join-Path ([IO.Path]::GetTempPath()) "lsw-selftest-$PID-$([guid]::NewGuid().ToString('N').Substring(0, 6))"
  $null = New-Item -ItemType Directory -Path $tmpRoot
  # Everything after the temp root exists runs inside the try, so a throw
  # anywhere below still removes it.
  try {
  $script:Root = Join-Path $tmpRoot 'state'
  $script:SshDir = Join-Path $tmpRoot 'ssh'
  $null = New-Item -ItemType Directory -Path $script:SshDir
  $script:ArmWaitPolls = 3; $script:ArmWaitSeconds = 0
  $script:box = @{}
  function Reset-Box([bool]$ruleOn = $true) {
    if (Test-Path -LiteralPath $script:Root) { Remove-Item -LiteralPath $script:Root -Recurse -Force }
    [IO.File]::WriteAllText((Config-Path), $g5)
    $script:box = @{ rule = $(if ($ruleOn) { 'enabled' } else { 'disabled' }); restarts = 0; tasks = @{}; now = [datetime]::SpecifyKind([datetime]'2026-10-15T08:00:00', 'Utc'); boot = 'boot-1'; ssh = '127.0.0.1'; procs = @{}; sleeps = 0 }
    $script:box.procs[$PID] = 'start-self'
  }
  function script:Sys-IsAdmin { $true }
  function script:Sys-CheckPaths { }
  function script:Sys-SecureRoot([string]$p) { if (-not (Test-Path -LiteralPath $p)) { $null = New-Item -ItemType Directory -Path $p } }
  function script:Sys-TestConfig([string]$p) { if (([IO.File]::ReadAllText($p)) -match 'BROKEN') { throw 'sshd -t refused' } }
  function script:Sys-RestartSshd { $script:box.restarts++ }
  function script:Sys-RuleState { $script:box.rule }
  function script:Sys-SetRule([bool]$e) { if ($script:box.rule -ne 'enabled' -and $script:box.rule -ne 'disabled') { throw 'no such rule' }; $script:box.rule = $(if ($e) { 'enabled' } else { 'disabled' }) }
  function script:Sys-Listeners([int]$p) {
    if ([IO.File]::ReadAllText((Config-Path)) -match '(?m)^ListenAddress 127\.0\.0\.1') { @('127.0.0.1', '::1') } else { @('0.0.0.0', '::') }
  }
  function script:Sys-BootId { $script:box.boot }
  function script:Sys-ProcessStart([int]$i) { $script:box.procs[$i] }
  function script:Sys-SshServerAddress { $script:box.ssh }
  function script:Sys-RegisterTask([string]$g, [datetime]$at, [string]$sp) { $script:box.tasks[$g] = @{ Exists = $true; Enabled = $true; Once = $at; Boot = $true; Execute = $script:PowerShellExe; Arguments = (Callback-Arguments $sp $g) } }
  function script:Sys-TaskState([string]$g) { if ($script:box.tasks.ContainsKey($g)) { $script:box.tasks[$g] } else { @{ Exists = $false; Enabled = $false; Once = $null; Boot = $false; Execute = ''; Arguments = '' } } }
  function script:Sys-OtherDeadmanTasks { @($script:box.tasks.Keys) }
  function script:Sys-UnregisterTask([string]$g) { $script:box.tasks.Remove($g) }
  function script:Sys-Now { $script:box.now }
  function script:Sys-Sleep([int]$s) { $script:box.sleeps++ }
  $orig = $g5   # what Reset-Box writes

    # (a) the happy path: deadman -> arm -> verify, then a late callback.
    Reset-Box
    Throws 'arm refuses without a dead-man (rule 3)' { Invoke-Arm } 'run deadman first'
    Invoke-Deadman | Out-Null
    $g = Read-Small (Current-Path)
    Chk 'deadman: READY with both triggers' ("$(Test-Path (Join-Path (Gen-Dir $g) 'ready')) $($script:box.tasks[$g].Boot)") 'True True'
    Chk 'deadman: the durable callback is a copy of this script' ((Get-FileHash (Join-Path (Gen-Dir $g) 'callback.ps1')).Hash) ((Get-FileHash $PSCommandPath).Hash)
    Throws 'a second deadman refuses' { Invoke-Deadman } 'already recorded'
    Invoke-Arm | Out-Null
    Chk 'arm: loopback, the rule left enabled, one restart' ("$(Get-ListenClass (Sys-Listeners 22)) $($script:box.rule) $($script:box.restarts)") 'loopback enabled 1'
    $script:box.ssh = '192.168.1.25'
    Throws 'verify refuses a LAN session' { Invoke-Verify } 'not the loopback listener'
    $script:box.ssh = '::1'
    Invoke-Verify | Out-Null
    Chk 'verify: decided verified, task cancelled' ("$(Read-Small (Decision-Path $g)) $($script:box.tasks.ContainsKey($g))") 'verified False'
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'a late callback after verify is a no-op' (Get-ListenClass (Sys-Listeners 22)) 'loopback'
    Invoke-Revert | Out-Null
    Chk 'manual revert of a verified flip restores the bytes' ([IO.File]::ReadAllText((Config-Path))) $orig
    Chk 'manual revert: rule on, generation released' ("$($script:box.rule) $(Test-Path (Current-Path))") 'enabled False'

    # (b) the dead-man fires before verify: rollback.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rule = 'disabled'   # something else turned the rule off mid-flip
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'callback before verify restores the recorded bytes' ([IO.File]::ReadAllText((Config-Path))) $orig
    Chk 'callback: the recorded rule state back, task gone, decision reverting' ("$($script:box.rule) $($script:box.tasks.ContainsKey($g)) $(Read-Small (Decision-Path $g))") 'enabled False reverting'
    # A verifier paused before the decision wakes after the rollback, on a
    # box that (somehow) looks flipped again: the decision still refuses it.
    $null = New-Exclusive (Current-Path) $g
    [IO.File]::WriteAllText((Config-Path), (Get-FlippedConfig $g5 $g 22))
    Throws 'a verify after the rollback cannot claim it' { Invoke-Verify } "decided 'reverting' first"
    Remove-Item -LiteralPath (Current-Path) -Force

    # (c) a callback that wins the ownership race before arm: arm never runs.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $null = New-Exclusive (Arming-Path $g) 'reverting 1'
    Throws 'arm refuses once a callback owns the generation' { Invoke-Arm } 'claimed first'
    Chk 'the refused arm wrote nothing to sshd_config' ([IO.File]::ReadAllText((Config-Path))) $orig
    $null = New-Exclusive (Decision-Path $g) 'reverting'
    Throws 'arm refuses a decided generation' { Invoke-Arm } 'already has a decision'
    Invoke-Revert | Out-Null

    # (d) arm crashed mid-flight (owner dead, no armed marker): the callback rolls back.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $null = New-Exclusive (Arming-Path $g) "arm 99999 start-gone boot-1"
    [IO.File]::WriteAllText((Config-Path), (Get-FlippedConfig $g5 $g 22))
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'a dead arm owner does not block rollback' ([IO.File]::ReadAllText((Config-Path))) $orig
    Chk 'a dead arm owner is not waited for' $script:box.sleeps 0
    # A reused pid with another start time is not the owner either.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.procs[4242] = 'start-new'
    $null = New-Exclusive (Arming-Path $g) "arm 4242 start-old boot-1"
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'a recycled pid is not the arm owner' ("$(Read-Small (Decision-Path $g)) $($script:box.sleeps)") 'reverting 0'
    # A LIVE owner mid-arm (no armed marker yet) is waited for, up to the bound.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.procs[4343] = 'start-live'
    $null = New-Exclusive (Arming-Path $g) "arm 4343 start-live boot-1"
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'a live arm owner is waited for, bounded' $script:box.sleeps $script:ArmWaitPolls
    # The same owner after a reboot (another boot id) is not alive.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.procs[4343] = 'start-live'
    $null = New-Exclusive (Arming-Path $g) "arm 4343 start-live boot-0"
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'an owner from an earlier boot is not waited for' $script:box.sleeps 0

    # (e) a stale callback from an older generation never touches a newer flip.
    Reset-Box
    Invoke-Deadman | Out-Null; $old = Read-Small (Current-Path)
    Invoke-Revert | Out-Null
    $script:box.now = $script:box.now.AddMinutes(1)
    Invoke-Deadman | Out-Null; $new = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $Generation = $old; Invoke-Callback | Out-Null
    Chk 'a stale callback is a no-op on the newer flip' ("$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path))") "loopback $new"

    # (f) a box whose rule was already off stays off; sshd -t gates the write.
    Reset-Box $false
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null; Invoke-Revert | Out-Null
    Chk 'revert never enables a rule that was off' $script:box.rule 'disabled'
    Reset-Box
    Invoke-Deadman | Out-Null
    [IO.File]::AppendAllText((Config-Path), "BROKEN`r`n")
    Throws 'arm refuses a config edited since deadman' { Invoke-Arm } 'changed since deadman'
    Invoke-Revert | Out-Null
    Chk 'revert after a refused arm restores the recorded bytes' ([IO.File]::ReadAllText((Config-Path))) $orig

    # (g) a deadman that died after claiming the generation but before its
    # before-record (the rule read threw): revert releases it, deadman runs again.
    Reset-Box
    $null = New-Item -ItemType Directory -Force -Path (Join-Path $script:Root 'decisions')
    $null = New-Exclusive (Current-Path) 'G-half'
    $null = New-Item -ItemType Directory -Path (Gen-Dir 'G-half')
    Invoke-Revert | Out-Null
    Chk 'revert releases a half-made generation' (Test-Path (Current-Path)) $false
    Invoke-Deadman | Out-Null
    Chk 'deadman runs again after the release' ((Read-Small (Current-Path)) -ne 'G-half') $true

    # (i) an orphaned task (its generation released, the unregister failed)
    # does not wedge deadman: revert with no generation removes it.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    # The real orphan: a revert/callback decided `reverting`, released
    # `current`, then failed to unregister.
    $null = New-Exclusive (Decision-Path $g) 'reverting'
    Remove-Item -LiteralPath (Current-Path) -Force
    Throws 'deadman refuses while an orphaned task remains' { Invoke-Deadman } 'already registered'
    Invoke-Revert | Out-Null
    Chk 'revert with no generation removes the orphaned task' $script:box.tasks.Count 0
    Invoke-Deadman | Out-Null
    Chk 'deadman runs again after the sweep' (Test-Path (Current-Path)) $true

    # (k) the rule's three end states at revert, each by its own branch: on
    # and unchanged (no warning, no SetRule), turned off (re-enabled), gone
    # since deadman recorded it on (a WARNING, not recreated).
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null; Invoke-Revert | Out-Null
    $log = [IO.File]::ReadAllText((Join-Path (Gen-Dir $g) 'log.txt'))
    Chk 'revert with the rule on and unchanged logs no absent-rule warning' ($log -match 'is now absent') $false
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rule = 'absent'
    Invoke-Revert | Out-Null
    $log = [IO.File]::ReadAllText((Join-Path (Gen-Dir $g) 'log.txt'))
    Chk 'revert after the rule vanished warns and does not recreate it' ("$($log -match 'is now absent') $($script:box.rule)") 'True absent'

    # (m) an unreadable rule state: deadman refuses; a revert restores the
    # config, then FAILS loudly and keeps the generation for a second revert.
    Reset-Box
    $script:box.rule = 'unknown'
    Throws 'deadman refuses an unreadable rule state' { Invoke-Deadman } 'cannot be read'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rule = 'unknown'
    Throws 'revert fails loudly on an unreadable rule state' { Invoke-Revert } 'is NOT released'
    Chk 'that revert restored the config and kept the generation' ("$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $((Read-Small (Current-Path)) -eq $g)") 'True True'
    $script:box.rule = 'enabled'
    Invoke-Revert | Out-Null
    Chk 'a second revert releases it once the state reads' (Test-Path (Current-Path)) $false

    # (l) a revert that read `current` empty never removes a LIVE
    # generation's task: one with its before-record and no decision (a
    # concurrent deadman). A half-made orphan beside it is removed.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    Remove-Item -LiteralPath (Current-Path) -Force
    $script:box.tasks['G-orphan'] = @{ Exists = $true }
    $null = New-Item -ItemType Directory -Path (Gen-Dir 'G-orphan')
    Invoke-Revert | Out-Null
    Chk 'a live generation keeps its task through a sweep' $script:box.tasks.ContainsKey($g) $true
    Chk 'the half-made orphan beside it is removed' $script:box.tasks.ContainsKey('G-orphan') $false

    # (j) a box without the sshd rule: recorded 'absent', nothing throws, and
    # revert neither recreates it nor fails.
    Reset-Box
    $script:box.rule = 'absent'
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    Chk 'deadman records an absent rule' (Read-Before $g)['rule_state'] 'absent'
    Invoke-Revert | Out-Null
    Chk 'revert with an absent rule restores and releases' ("$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path)) $($script:box.rule)") 'True False absent'

    # (h) the rollback path must still be what deadman published: arm
    # refuses a durable callback that changed or vanished, and a task whose
    # action runs anything else.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $cb = Join-Path (Gen-Dir $g) 'callback.ps1'
    [IO.File]::AppendAllText($cb, "`n# altered")
    Throws 'arm refuses an altered durable callback' { Invoke-Arm } 'no longer matches'
    Remove-Item -LiteralPath $cb -Force
    Throws 'arm refuses a missing durable callback' { Invoke-Arm } 'durable callback is missing'
    Invoke-Revert | Out-Null
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.tasks[$g].Arguments = (Callback-Arguments 'C:\elsewhere\x.ps1' $g)
    Throws 'arm refuses a task that runs another script' { Invoke-Arm } 'does not run its durable callback'
    Chk 'none of the refused arms touched sshd_config' ([IO.File]::ReadAllText((Config-Path))) $orig
  } finally {
    Remove-Item -LiteralPath $tmpRoot -Recurse -Force -ErrorAction SilentlyContinue
  }
  Write-Output ''
  Write-Output ("loopback-sshd-windows self-test: {0} checks, {1}" -f $script:checks, $(if ($script:fail) { 'FAILED' } else { 'OK' }))
  exit $script:fail
}

switch ($Verb) {
  'status' { Invoke-Status }
  'deadman' { Invoke-Deadman }
  'arm' { Invoke-Arm }
  'verify' { Invoke-Verify }
  'revert' { Invoke-Revert }
  'callback' { Invoke-Callback }
  'self-test' { Invoke-SelfTest }
  default { Get-Content -LiteralPath $PSCommandPath -TotalCount 21 | Select-Object -Skip 3 | ForEach-Object { $_ -replace '^# ?', '' }; exit 2 }
}
