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
# 2026-10-15). The script never changes the rule, so the dead-man neither
# records nor restores it; `status` reports it, read-only, and nothing
# gates on it.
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
# start time + boot time) is alive and `armed-<G>` is absent. A claim that
# fails with no winner on disk is no decision: it throws, and nothing
# restores without a recorded decision (the callback: `reverting`; `revert`:
# `reverting`, or `verified` for a planned reopen). Restores are exclusive:
# each holds the root's `restoring` file open, unshared, from its first read
# to its last effect (`deadman` refuses while it is held; Windows closes it
# when its process dies), and installs nothing once its generation is no
# longer `current`, so a delayed restore never overwrites a later generation.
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
# a script from here. An existing root with any other owner or ACE refuses,
# and so does one that held an entry before its ACL landed (it stays
# protected, marked `refused`, until it is removed by hand). `deadman`,
# `arm`, `revert` and the callback each check the root before they read
# anything beneath it; the callback retries a check whose READ fails, never
# one that reads and refuses. A generation's files are created new, never
# opened over a name that already exists.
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
  # The shape `deadman` mints, and nothing else: the value becomes a path.
  # Kept equal to $script:GenerationPattern (the self-test checks it).
  [ValidatePattern('^[0-9]{8}T[0-9]{6}Z-[0-9a-f]{8}$')][string]$Generation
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
# The callback retries in-script: the task has no restart policy that
# covers a failing action and its triggers are one-shot, so a throw before
# or during the restore would leave the flip until the next boot. The steps
# before the restore (the generation directory's existence, the root's read,
# `current`, the two claims) share 3 attempts, 60 s apart; the restore gets
# 3 more, each at most one 60 s `sshd -t` plus a restart. With the 30 min
# arm-owner wait: well inside the task's 45 min limit.
$script:RestoreAttempts = 3
$script:RestoreRetrySeconds = 60
$script:GenerationPattern = '^[0-9]{8}T[0-9]{6}Z-[0-9a-f]{8}$'

function Config-Path { Join-Path $script:SshDir 'sshd_config' }
function Gen-Dir([string]$g) { Join-Path $script:Root "gen-$g" }
function Current-Path { Join-Path $script:Root 'current' }
function Decision-Path([string]$g) { Join-Path (Join-Path $script:Root 'decisions') $g }
function Arming-Path([string]$g) { Join-Path $script:Root "arming-$g" }
function Armed-Path([string]$g) { Join-Path $script:Root "armed-$g" }
function Restore-LockPath { Join-Path $script:Root 'restoring' }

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
# The existing root's facts, read-only, as SID strings; Get-RootRefusal
# judges them. A READ that fails throws (the callback retries it), apart
# from the judgment, which refuses at once. Get-Acl follows a junction or
# symlink to its target, so a link's ACL is never read: the link alone
# refuses. The owner is read as a SID, never translated to a name.
function Sys-ReadRoot([string]$path) {
  if ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    return @{ ReparsePoint = $true; Owner = ''; Protected = $false; Grants = @() }
  }
  $acl = Get-Acl -LiteralPath $path
  $owner = $acl.GetOwner([Security.Principal.SecurityIdentifier])
  @{
    ReparsePoint = $false
    Owner = $(if ($null -ne $owner) { [string]$owner.Value } else { '' })
    Protected = [bool]$acl.AreAccessRulesProtected
    Grants = @(foreach ($r in $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])) { [string]$r.IdentityReference.Value })
  }
}
# A path's attributes, raw; Test-Exists judges what a fault means.
function Sys-Attributes([string]$path) { [IO.File]::GetAttributes($path) }
# Every read of a record file, raw; Read-Small judges what a fault means.
function Sys-ReadText([string]$path) { [IO.File]::ReadAllText($path) }
function Sys-SecureRoot([string]$path) {
  Trip 'state root ACL'
  if (Test-Path -LiteralPath $path) {
    $why = Get-RootRefusal $path (Sys-ReadRoot $path)
    if ($why) { throw $why }
    return
  }
  $system = New-Object Security.Principal.SecurityIdentifier 'S-1-5-18'
  $admins = New-Object Security.Principal.SecurityIdentifier 'S-1-5-32-544'
  $null = New-Item -ItemType Directory -Path $path
  $acl = New-Object Security.AccessControl.DirectorySecurity
  $acl.SetAccessRuleProtection($true, $false)
  $acl.SetOwner($admins)
  foreach ($sid in @($system, $admins)) {
    $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule $sid, 'FullControl', 'ContainerInherit,ObjectInherit', 'None', 'Allow'))
  }
  Set-Acl -LiteralPath $path -AclObject $acl
  Refuse-IfPlanted $path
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
      $null = $p.WaitForExit(5000)   # it holds the redirect files until it is gone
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
# For `status` only, never a gate: 'enabled' | 'disabled' | 'absent' |
# 'unknown' (not-found is category ObjectNotFound, measured on mjolnir).
function Sys-RuleState {
  try { $r = Get-NetFirewallRule -Name $script:RuleName -ErrorAction Stop }
  catch {
    if ($_.CategoryInfo.Category -eq 'ObjectNotFound') { return 'absent' }
    return 'unknown'
  }
  if ([string]$r.Enabled -eq 'True') { 'enabled' } else { 'disabled' }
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
function Sys-OverSsh { [bool]$env:SSH_CONNECTION }
function Sys-SshServerAddress {
  if (-not $env:SSH_CONNECTION) { return '' }
  $f = $env:SSH_CONNECTION -split ' '
  if ($f.Count -ge 3) { $f[2] } else { '' }
}
function Sys-RegisterTask([string]$g, [datetime]$at, [string]$scriptPath) {
  Trip 'task registration'
  $action = New-ScheduledTaskAction -Execute $script:PowerShellExe -Argument (Callback-Arguments $scriptPath $g)
  # The T+N boundary in UTC (Task Scheduler's "synchronize across time
  # zones"): a time-zone or DST change cannot move it. A local boundary
  # would fire late after the clock steps back.
  $once = New-ScheduledTaskTrigger -Once -At $at
  $once.StartBoundary = $at.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", [Globalization.CultureInfo]::InvariantCulture)
  $triggers = @($once, (New-ScheduledTaskTrigger -AtStartup))
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -MultipleInstances IgnoreNew `
    -ExecutionTimeLimit (New-TimeSpan -Minutes 45) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
  $null = Register-ScheduledTask -TaskName "$($script:TaskPrefix)$g" -TaskPath $script:TaskPath `
    -Action $action -Trigger $triggers -Principal $principal -Settings $settings
}
# @{ Exists; Enabled; Running (an instance runs now); Once (datetime or $null); Boot (bool); Execute; Arguments }
function Sys-TaskState([string]$g) {
  $t = Get-ScheduledTask -TaskName "$($script:TaskPrefix)$g" -TaskPath $script:TaskPath -ErrorAction SilentlyContinue
  if ($null -eq $t) { return @{ Exists = $false; Enabled = $false; Running = $false; Once = $null; Boot = $false; Execute = ''; Arguments = '' } }
  $once = $null; $boot = $false
  foreach ($tr in $t.Triggers) {
    $kind = $tr.CimClass.CimClassName
    if ($kind -eq 'MSFT_TaskTimeTrigger' -and $tr.Enabled) { $once = [datetime]::Parse($tr.StartBoundary) }
    if ($kind -eq 'MSFT_TaskBootTrigger' -and $tr.Enabled) { $boot = $true }
  }
  $act = @($t.Actions)
  $exe = ''; $arg = ''
  if ($act.Count -eq 1) { $exe = [string]$act[0].Execute; $arg = [string]$act[0].Arguments }
  @{ Exists = $true; Enabled = ($t.State -ne 'Disabled'); Running = ($t.State -eq 'Running'); Once = $once; Boot = $boot; Execute = $exe; Arguments = $arg }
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
# File.Move never replaces an existing target: the one compare-and-swap.
function Sys-MoveNew([string]$from, [string]$to) { Trip 'rename'; [IO.File]::Move($from, $to) }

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

# Anything created in the window before the root's ACL landed is refused,
# not trusted. The root STAYS protected (re-enabling inheritance would open
# a concurrent run's live generation to ProgramData's user-create rights)
# and is marked `refused`, so no later run adopts an entry made, and owned,
# by someone else.
function Refuse-IfPlanted([string]$path) {
  if (@(Get-ChildItem -LiteralPath $path -Force).Count -eq 0) { return }
  try { [IO.File]::WriteAllText((Join-Path $path 'refused'), "an entry appeared before the ACL landed; remove this root by hand`r`n") } catch { }
  throw "state root $path was not empty after it was secured: refusing (remove it by hand, then rerun)"
}
# Is the path there? $false only for a path that is not there
# (FileNotFoundException, or DirectoryNotFoundException for a missing
# parent); any other fault THROWS. Test-Path answers most faults with
# $false, so it never decides a gate: a faulted probe of the root would
# skip its ACL check, one of the `refused` marker would trust a refused
# root, and one of the callback's generation directory would read as
# "nothing to do".
function Test-Exists([string]$path) {
  try { $null = Sys-Attributes $path; $true } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] { $false }
}
function Get-RefusedMark([string]$path) {
  if (Test-Exists (Join-Path $path 'refused')) {
    "state root $path was refused when it was made (an entry appeared before its ACL landed): refusing (remove it by hand, then rerun)"
  }
}
# The judgment on Sys-ReadRoot's facts: why the root refuses, or $null.
# SYSTEM or Administrators own it, its ACL is protected, and it grants no one
# else.
function Get-RootRefusal([string]$path, $f) {
  $system = 'S-1-5-18'; $admins = 'S-1-5-32-544'
  if ($f.ReparsePoint) { return "state root $path is a reparse point (a junction or link): refusing" }
  if ($f.Owner -ne $system -and $f.Owner -ne $admins) { return "state root $path is owned by '$($f.Owner)', not SYSTEM/Administrators: refusing" }
  if (-not $f.Protected) { return "state root $path inherits its ACL: refusing" }
  foreach ($sid in @($f.Grants)) {
    if ($sid -ne $system -and $sid -ne $admins) { return "state root $path grants ${sid}: refusing" }
  }
  $null
}
# `arm`, `revert` and the callback act on what `deadman` left, so each
# checks the root before it reads anything beneath it: why it refuses, or
# $null for a sound root (or none: no root means no generation, which each
# caller refuses on its own). A READ that fails throws (the root's and the
# `refused` marker's existence probes included, Test-Exists); a root that
# reads and fails its check returns why, so a caller can retry the one and
# never the other.
function Test-StateRoot {
  if (-not (Test-Exists $script:Root)) { return $null }
  $why = Get-RootRefusal $script:Root (Sys-ReadRoot $script:Root)
  if ($why) { return $why }
  Get-RefusedMark $script:Root
}

# Create-new, never open-existing: a name someone else made first is
# refused, so its owner and DACL never carry over. Flushed to disk before it
# returns, so a crash cannot leave a short file that reads as complete.
function Write-NewFile([string]$path, [byte[]]$bytes) {
  try { $fs = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None) }
  catch [IO.IOException] {
    if (Test-Path -LiteralPath $path) { throw "$path already exists (this run did not make it): refusing" }
    throw
  }
  try { $fs.Write($bytes, 0, $bytes.Length); $fs.Flush($true) } finally { $fs.Dispose() }
}
function Get-Sha256([byte[]]$bytes) {
  $h = [Security.Cryptography.SHA256]::Create()
  try { [BitConverter]::ToString($h.ComputeHash($bytes)) -replace '-', '' } finally { $h.Dispose() }
}

# Exactly one creator wins: a complete temp file renamed into an ABSENT name
# (File.Move never replaces), so no reader ever sees a partial decision.
# $false means LOST: the target exists. Any other rename fault (a scanner
# holding the temp file, a full disk) is retried twice, then throws -- it is
# no decision at all, and a caller that read it as "lost" would act on a
# winner that does not exist.
function New-Exclusive([string]$path, [string]$content) {
  $tmp = "$path.tmp-$PID-$([guid]::NewGuid().ToString('N'))"
  Write-NewFile $tmp ((New-Object Text.UTF8Encoding $false).GetBytes($content))
  try {
    $attempt = 0
    while ($true) {
      $attempt++
      try { Sys-MoveNew $tmp $path; return $true }
      catch [IO.IOException] {
        if (Test-Path -LiteralPath $path) { return $false }
        if ($attempt -ge 3) { throw "could not create $path, and no other writer did ($($_.Exception.Message)): refusing" }
        Sys-Sleep 1
      }
    }
  } finally {
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
  }
}
# A record file's trimmed text (`current`, a decision, an ownership
# record), or $null when the file is not there: FileNotFoundException, or
# DirectoryNotFoundException for a missing parent. Any other fault THROWS.
# Read as absent, a faulted `current` would send the callback (and a
# restore's re-check) down the stale branch, which drops the dead-man with
# the flip in place; so absence is never judged by Test-Path, which answers
# most faults with $false.
function Read-Small([string]$path) {
  try { $t = Sys-ReadText $path } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] { return $null }
  $t.Trim()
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
# arm and revert restart sshd, which may end the ssh session they run from
# mid-verb: a revert of a verified flip would leave sshd stopped with no
# dead-man. The console only.
function Need-Console([string]$verb) {
  if (Sys-OverSsh) { throw "$verb runs from the console, never over ssh (SSH_CONNECTION is set): restarting sshd may end this session mid-$verb" }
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
  $why = Get-RefusedMark $script:Root
  if ($why) { throw $why }
  # A restore still running holds the restore lock to its last effect: no
  # new generation begins under it (Open-RestoreLock).
  (Open-RestoreLock).Dispose()
  $null = New-Item -ItemType Directory -Force -Path (Join-Path $script:Root 'decisions')
  $g = '{0}-{1}' -f (Sys-Now).ToString('yyyyMMddTHHmmssZ'), ([guid]::NewGuid().ToString('N').Substring(0, 8))
  if (-not (New-Exclusive (Current-Path) $g)) { throw 'another deadman claimed the generation first: refusing' }
  $d = Gen-Dir $g
  $null = New-Item -ItemType Directory -Path $d
  $cls = Get-ListenClass (Sys-Listeners $Port)
  # One read of sshd_config: the copy and the recorded sha256 are the same
  # bytes, so the restore can check one against the other. A live file that
  # moved meanwhile refuses rather than record a pair that disagree.
  $cfg = Config-Path
  $bytes = [IO.File]::ReadAllBytes($cfg)
  $sha = Get-Sha256 $bytes
  Write-NewFile (Join-Path $d 'sshd_config.before') $bytes
  if ((Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash -ne $sha) { throw 'sshd_config changed while deadman recorded it: refusing (run revert, then deadman again)' }
  # The durable copy goes first and before.txt records its hash; a deadman
  # that dies before before.txt is a half-made generation (Restore-Generation).
  $durable = Join-Path $d 'callback.ps1'
  Write-NewFile $durable ([IO.File]::ReadAllBytes($PSCommandPath))
  $cbsha = (Get-FileHash -LiteralPath $durable -Algorithm SHA256).Hash
  if ($cbsha -ne (Get-FileHash -LiteralPath $PSCommandPath -Algorithm SHA256).Hash) { throw 'the durable callback copy does not match this script: refusing' }
  # Renamed in whole: a crash leaves before.txt absent or complete, never a
  # partial record that reads as one.
  $record = (@("sha256=$sha", "port=$Port", "listen_class=$cls", "callback_sha256=$cbsha") -join "`r`n") + "`r`n"
  if (-not (New-Exclusive (Join-Path $d 'before.txt') $record)) { throw "generation ${g}'s before.txt already exists (this run did not make it): refusing" }
  $at = (Sys-Now).AddMinutes($DeadmanMinutes)   # UTC, as Sys-Now is
  Sys-RegisterTask $g $at $durable
  $t = Sys-TaskState $g
  if (-not ($t.Exists -and $t.Enabled -and $t.Boot -and $null -ne $t.Once)) { throw "the dead-man task for $g did not register with both triggers" }
  Assert-DeadmanIntact $g $t
  if (-not (New-Exclusive (Join-Path $d 'ready') 'ready')) { throw "generation ${g}'s ready marker already exists (this run did not make it): refusing" }
  Write-Log $g "READY generation ${g}: revert at $($at.ToString('o')) and at startup (task $($script:TaskPath)$($script:TaskPrefix)$g); before: listen=$cls sha256=$sha"
}

function Invoke-Arm {
  Need-Admin
  Need-Console 'arm'
  $why = Test-StateRoot
  if ($why) { throw $why }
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
  if (-not (New-Exclusive (Armed-Path $g) 'armed')) {
    throw "generation ${g}: sshd_config is flipped and sshd restarted, but armed-$g already existed (this arm did not write it): refusing to report ARMED; run revert"
  }
  Write-Log $g "ARMED ${g}: listen=$(Get-ListenClass (Sys-Listeners $p)). Now: verify through the mesh, then the off-box gate"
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
    if ($won -eq 'reverting') {
      # A callback whose every restore attempt failed leaves `reverting`
      # recorded and nothing running: saying "in control" would strand it.
      if ((Sys-TaskState $g).Running) { throw "generation $g was decided 'reverting' first: its rollback is running" }
      throw "generation $g was decided 'reverting' first, and no rollback is running: run revert at the console"
    }
    if ($won -ne 'verified') { throw "generation $g was decided '$won' first: refusing" }
  }
  Sys-UnregisterTask $g
  Write-Log $g "VERIFIED ${g}: loopback-only; the dead-man is cancelled"
}

# A refusal whose message already says what to do carries that as a typed
# mark, Data['advice']: 'hand' (only a hand restore clears it) or 'wait'
# (a held lock: wait for it, then rerun). Revert adds no rerun advice to
# either; the callback never retries a 'hand' one. The mark is read, never
# the prose.
function New-AdvisedError([string]$msg, [string]$advice) {
  $e = New-Object InvalidOperationException $msg
  $e.Data['advice'] = $advice
  $e
}
# The advice a caught error carries ('hand', 'wait'), or $null.
function Get-Advice($err) {
  for ($x = $err.Exception; $null -ne $x; $x = $x.InnerException) { if ($x.Data['advice']) { return $x.Data['advice'] } }
  $null
}

# A restore's exclusivity: ONE handle on the root's `restoring` file, opened
# with no sharing and held from the restore's first read to its last effect.
# Windows refuses any other open of that file while the handle lives (from
# another process or this one) and closes it when its process dies, so a
# crashed restore never blocks the next, and no liveness record (no CIM
# read) stands between the callback and its rollback. The file's bytes mean
# nothing: a file left behind is not a held lock. Only a sharing violation
# (an IOException with HResult 0x80070020, ERROR_SHARING_VIOLATION) means
# another holder; any other fault (an ACL, a path, the disk) is re-thrown
# as it was, its own type, message and position, never as a restore to
# wait for.
function Open-RestoreLock {
  $path = Restore-LockPath
  try { [IO.File]::Open($path, [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None) }
  catch {
    $e = $_.Exception; if ($e -isnot [IO.IOException]) { $e = $e.InnerException }
    if (-not ($e -is [IO.IOException] -and $e.HResult -eq -2147024864)) { throw }
    throw (New-AdvisedError "could not take the restore lock $path ($($e.Message)): another restore may be running; wait for it, then rerun" 'wait')
  }
}

# The shared restore: idempotent, safe on a never-armed generation, and
# exclusive (Open-RestoreLock): two restores never overlap, so one delayed
# past another's finish cannot install its bytes under a later generation.
function Restore-Generation([string]$g) {
  $lock = Open-RestoreLock
  try {
  $d = Gen-Dir $g
  # A deadman that failed between claiming `current` and writing before.txt
  # (an unreadable sshd_config, a failed copy) never reached READY,
  # so arm never ran: release the generation instead of wedging every later
  # deadman behind a revert that cannot read its record.
  if (-not (Test-Path -LiteralPath (Join-Path $d 'before.txt'))) {
    # ...unless the tombstones say arm DID run (the record was removed by
    # hand afterwards): releasing then would drop the dead-man on a flipped box.
    if (((Read-Small (Arming-Path $g)) -like 'arm *') -or (Test-Path -LiteralPath (Armed-Path $g))) {
      throw (New-AdvisedError "generation $g has no before-record, yet arm ran (arming-$g / armed-$g): refusing to release it; restore sshd_config by hand (runbook section 4b)" 'hand')
    }
    if ((Read-Small (Current-Path)) -eq $g) { Remove-Item -LiteralPath (Current-Path) -Force }
    Write-Log $g "RELEASED ${g}: no before-record (deadman never completed); nothing to restore"
    Sys-UnregisterTask $g
    return
  }
  # The restore is the one path that can install bytes other than the flip's
  # own: it installs only a complete record's copy, only while that copy
  # still hashes to the recorded sha256, and only once `sshd -t` accepts it.
  # Each refusal leaves the generation for `revert`, or a hand restore.
  $before = Read-Before $g
  foreach ($k in 'sha256', 'callback_sha256') {
    if ([string]$before[$k] -notmatch '^[0-9A-F]{64}$') { throw (New-AdvisedError "generation ${g}'s before-record has no valid ${k}: refusing to restore (runbook section 4b, by hand)" 'hand') }
  }
  if ([string]$before['port'] -notmatch '^[0-9]{1,5}$') { throw (New-AdvisedError "generation ${g}'s before-record has no valid port: refusing to restore (runbook section 4b, by hand)" 'hand') }
  $savedPath = Join-Path $d 'sshd_config.before'
  $saved = [IO.File]::ReadAllBytes($savedPath)
  if ((Get-Sha256 $saved) -ne $before['sha256']) { throw (New-AdvisedError "generation ${g}'s sshd_config.before no longer hashes to the recorded sha256: refusing to restore it (runbook section 4b, by hand)" 'hand') }
  $cfg = Config-Path
  $changed = ((Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash -ne $before['sha256'])
  # sshd may run the flipped config whenever arm got as far as its claim
  # (it claims before it writes), even with the bytes already back: a retry
  # after a failed restart must restart again.
  $armRan = ((Read-Small (Arming-Path $g)) -like 'arm *') -or (Test-Path -LiteralPath (Armed-Path $g))
  if ($changed -or $armRan) { Sys-TestConfig $savedPath }
  # Under the lock no other restore can release `current`, and no deadman
  # can claim it while it names ${g} (New-Exclusive never replaces), so a
  # generation still current here stays current through the write and the
  # restart. One that is not (another restore finished it; a later
  # generation may have begun) installs nothing. A read that faults throws
  # (Read-Small), so only a real read takes this branch and drops the task.
  $cur = Read-Small (Current-Path)
  # With `current` released and the live file already the recorded bytes,
  # the restore had landed (a retry after a late fault, or another restore
  # of this generation): say so, not "installed nothing".
  if ($cur -ne $g) {
    $curName = if ($cur) { "'$cur'" } else { 'none' }
    $line = "RESTORE of ${g} installed nothing: the current generation is now $curName; a stale restore never touches the listener"
    if (-not $cur -and -not $changed) { $line = "RESTORE of ${g} had already landed (the recorded bytes are back and ${g} is released); this attempt only drops its task" }
    try { Write-Log $g $line } catch { } finally { Sys-UnregisterTask $g }
    return
  }
  if ($changed) { [IO.File]::WriteAllBytes($cfg, $saved) }
  if ($changed -or $armRan) { Sys-RestartSshd }
  if ((Read-Small (Current-Path)) -eq $g) { Remove-Item -LiteralPath (Current-Path) -Force }
  # The listener probe is a CIM call, informational here: its failure must
  # not skip the unregister.
  $cls = 'unknown'
  try { $cls = Get-ListenClass (Sys-Listeners ([int]$before['port'])) } catch { }
  # Last: the callback may be the task's own running instance. A log write
  # that fails is not a failed restore (the callback would retry one that
  # is done, and report it FAILED).
  try { Write-Log $g "REVERTED ${g}: listen=$cls" } catch { } finally { Sys-UnregisterTask $g }
  } finally { $lock.Dispose() }
}

# Is the `arm *` ownership record's process still the one that wrote it?
# pid + start time + boot time, so a recycled pid or a reboot reads dead.
# A failed read (Sys-BootId is a CIM call, and may fail early in a boot)
# reads dead: the callback fails toward rollback, never stalls before it.
function Test-ArmOwnerAlive([string]$rec) {
  $f = $rec -split ' '
  if ($f.Count -lt 4) { return $false }
  try { $f[3] -eq (Sys-BootId) -and $f[2] -eq (Sys-ProcessStart ([int]$f[1])) } catch { $false }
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

# One callback step, retried while it THROWS, RestoreRetrySeconds apart,
# until $budget.retries runs out; then it throws, naming the console. A
# step that reads and refuses returns instead of throwing, so it is never
# retried. $logged: the root has passed its check, so the generation's
# log may be written; before that only the task's output is. A failed log
# write never ends the retry.
function Invoke-CallbackStep([string]$g, [string]$what, [bool]$logged, $budget, [scriptblock]$step) {
  $attempt = 0
  while ($true) {
    $attempt++
    try { & $step; return }
    catch {
      $why = $_.Exception.Message
      # A refusal only a hand restore clears is met once: retrying cannot
      # clear it, and its own advice stands ("run revert" would refuse
      # again, by hand).
      if ((Get-Advice $_) -eq 'hand') {
        $msg = "callback for ${g}: $what REFUSED ($why)"
        if ($logged) { try { Write-Log $g $msg } catch { } } else { Write-Output "$((Sys-Now).ToString('o')) $msg" }
        throw $msg
      }
      $last = ($budget.retries -le 0)
      if ($last) { $msg = "callback for ${g}: $what FAILED on attempt $attempt, no retries left ($why); run revert at the console" }
      else { $msg = "callback for ${g}: $what attempt $attempt failed ($why); retrying in $($script:RestoreRetrySeconds) s" }
      if ($logged) { try { Write-Log $g $msg } catch { } } else { Write-Output "$((Sys-Now).ToString('o')) $msg" }
      if ($last) { throw $msg }
      $budget.retries = $budget.retries - 1
      Sys-Sleep $script:RestoreRetrySeconds
    }
  }
}

function Invoke-Callback {
  $g = $Generation
  if (-not $g) { Write-Output "callback: no generation directory for '$g'; nothing to do"; return }
  # The steps before the restore share one budget (the restore gets its
  # own): a transient fault in any of them would otherwise spend the
  # one-shot trigger with the flip still in place.
  $preRestore = @{ retries = $script:RestoreAttempts - 1 }
  $st = @{ dir = $false; why = $null; current = $null; lost = $false; won = $null }
  # The generation directory's existence is the first of them, and the one
  # read beneath a root that has not passed its check: only a path that is
  # not there means nothing to do; any other fault is retried
  # (Test-Exists).
  Invoke-CallbackStep $g 'the generation directory probe' $false $preRestore { $st.dir = Test-Exists (Gen-Dir $g) }
  if (-not $st.dir) { Write-Output "callback: no generation directory for '$g'; nothing to do"; return }
  # Past it, nothing beneath a root that has not passed its check is read,
  # or written (the log included). A READ of its ACL that fails is retried;
  # a root that reads and fails refuses at once.
  Invoke-CallbackStep $g 'the state root check' $false $preRestore { $st.why = Test-StateRoot }
  if ($st.why) { Write-Output "callback for ${g}: REFUSED: $($st.why)"; throw $st.why }
  Invoke-CallbackStep $g 'reading the current generation' $true $preRestore { $st.current = Read-Small (Current-Path) }
  if ($st.current -ne $g) {
    Write-Log $g "callback for ${g}: the current generation is '$($st.current)'; a stale callback never touches the listener"
    Sys-UnregisterTask $g
    return
  }
  Invoke-CallbackStep $g 'the ownership claim' $true $preRestore { $st.lost = -not (New-Exclusive (Arming-Path $g) "reverting $PID") }
  # A wait that faults ends as the bounded wait does: in rollback, never in
  # a throw before it (Test-ArmOwnerAlive's rule).
  if ($st.lost) {
    try { Wait-ArmOwner $g }
    catch { $why = $_.Exception.Message; try { Write-Log $g "callback for ${g}: the arm-owner wait failed ($why): proceeding with rollback" } catch { } }
  }
  # Lost or won, the file on disk is the decision; New-Exclusive throws when
  # neither happened, and that claim is retried. Only a recorded `reverting`
  # restores: any other value refuses at once.
  Invoke-CallbackStep $g 'the decision claim' $true $preRestore {
    $null = New-Exclusive (Decision-Path $g) 'reverting'
    $st.won = Read-Small (Decision-Path $g)
  }
  $won = $st.won
  if ($won -eq 'verified') {
    Write-Log $g "callback for ${g}: verified first; a successful no-op"
    Sys-UnregisterTask $g
    return
  }
  if ($won -ne 'reverting') { throw "callback for ${g}: the decision reads '$won', not reverting: refusing to restore" }
  # The log is a record, never a gate: a write that fails does not stop
  # the rollback.
  try { Write-Log $g "callback for ${g}: rolling back" } catch { }
  Invoke-CallbackStep $g 'rollback' $true @{ retries = $script:RestoreAttempts - 1 } { Restore-Generation $g }
}

function Invoke-Revert {
  Need-Admin
  Need-Console 'revert'
  # revert installs bytes from the root, so it checks the root as `arm` and
  # the callback do, before it reads `current` or anything else beneath it.
  # A root that fails restores nothing: its record and its copy may not be
  # the ones `deadman` wrote.
  $why = Test-StateRoot
  if ($why) {
    throw "revert REFUSED, nothing restored: $why. Restore sshd_config by hand, using nothing from the state root (runbook section 4b, 'A refused state root')"
  }
  $g = Read-Small (Current-Path)
  if (-not $g) {
    # No generation, but a task may outlive it (Restore-Generation releases
    # `current` before it unregisters, and that call can fail): a callback
    # with no current generation is a no-op anyway, so it is safe to remove,
    # and `deadman` refuses while any remains.
    # A task whose generation is not `current` is already inert: its
    # callback takes the stale branch and never touches the listener. So
    # every such task goes, `current` re-read immediately before each
    # removal (a concurrent deadman claims `current` BEFORE it registers its
    # task, so a live generation is never removed).
    $found = @(Sys-OtherDeadmanTasks)
    foreach ($o in $found) {
      if ((Read-Small (Current-Path)) -eq $o) { Write-Output "revert: kept the dead-man task for $o (it is now the current generation)"; continue }
      Sys-UnregisterTask $o
      Write-Output "revert: removed the dead-man task for $o (not the current generation)"
    }
    if ($found.Count -eq 0) { Write-Output 'revert: no flip generation recorded; nothing to do' }
    return
  }
  if (-not (New-Exclusive (Arming-Path $g) "reverting $PID")) {
    $rec = Read-Small (Arming-Path $g)
    if ($rec -like 'arm *' -and -not (Test-Path -LiteralPath (Armed-Path $g)) -and (Test-ArmOwnerAlive $rec)) {
      throw "arm ($rec) is still running for ${g}: wait for it, then revert"
    }
  }
  # A verified decision stays as its tombstone; a manual revert is the
  # operator's planned reopen (runbook section 7's worked example). With no
  # decision on disk (New-Exclusive throws then) or any other value, nothing
  # restores.
  $null = New-Exclusive (Decision-Path $g) 'reverting'
  $won = Read-Small (Decision-Path $g)
  if ($won -ne 'reverting' -and $won -ne 'verified') { throw "generation ${g}'s decision reads '$won', not reverting or verified: refusing to restore" }
  # The decision is on disk before the restore takes its lock, so any
  # failure from here on (the lock, whatever the cause, or a later step of
  # the restore) leaves it standing: every such refusal says so, after its
  # own cause. A cause that gives its own advice (Get-Advice: a hand
  # restore, or a held lock's wait and rerun) gets none added; any other
  # is told to rerun once it is fixed, ONE rerun directive either way.
  try { Restore-Generation $g }
  catch {
    $m = $_.Exception.Message
    $rerun = if (Get-Advice $_) { '' } else { ': rerun revert once the cause is fixed' }
    throw "$m (generation ${g}'s decision is already recorded as '$won' and stands$rerun)"
  }
}

function Invoke-Status {
  # The state root is SYSTEM + Administrators only: unelevated, every read
  # below would say "(none)" while a dead-man is live.
  if (-not (Sys-IsAdmin)) {
    'generation:   (unknown: the state root is readable only elevated; run elevated, an Administrator PowerShell)'
    $g = $null
  } else {
    $g = Read-Small (Current-Path)
    "generation:   $(if ($g) { $g } else { '(none)' })"
  }
  # The port deadman recorded, as arm, verify and the callback judge it.
  $p = $Port
  if ($g -and (Test-Path -LiteralPath (Join-Path (Gen-Dir $g) 'before.txt'))) {
    $rp = [string](Read-Before $g)['port']
    if ($rp -match '^[0-9]{1,5}$') { $p = [int]$rp }
  }
  if ($g) {
    "ready:        $(Test-Path -LiteralPath (Join-Path (Gen-Dir $g) 'ready'))"
    "arming:       $(Read-Small (Arming-Path $g))"
    "armed:        $(Test-Path -LiteralPath (Armed-Path $g))"
    "decision:     $(Read-Small (Decision-Path $g))"
    $t = Sys-TaskState $g
    "dead-man:     exists=$($t.Exists) enabled=$($t.Enabled) running=$($t.Running) once=$($t.Once) boot=$($t.Boot)"
  }
  "listen class: $(Get-ListenClass (Sys-Listeners $p)) (port $p)"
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
  Chk 'class worst wins' (Get-ListenClass @('::1', '192.0.2.230')) 'lan'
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
  $script:ArmWaitPolls = 3; $script:ArmWaitSeconds = 0; $script:RestoreRetrySeconds = 0
  $script:box = @{}
  # Fault switches (each off after Reset-Box): failMove = a target path or
  # leaf name whose rename fails with no winner; failTests / failRestarts =
  # how many sshd -t runs / restarts fail next; plant = a file the listener
  # probe plants in the fresh generation directory; plantInRoot = an entry
  # in the state root before its ACL lands; rootBad = the root reads as
  # inheriting its ACL; rootReadFails = how many reads of the root's ACL
  # throw next (rootReads counts them all); failMoveLeft = how many of
  # failMove's renames fail before one succeeds ($null: every one);
  # plantArmedOnRestart = armed-<G> appears during arm's restart;
  # admin / overSsh = the caller is elevated / in an ssh session;
  # listenFails / bootFails = the listener probe / the boot-time read throw;
  # dirProbeFails = how many existence probes (any path) throw next, set
  # where the callback's generation-directory probe is the next one;
  # rootProbeFails / refusedProbeFails = how many probes of the state root
  # itself / of its `refused` marker throw next; laterOnTest = a generation
  # that becomes `current` during the restore's sshd -t (another restore's
  # release and a later deadman); currentReadFails = how many reads of
  # `current` throw next; currentReadFailsOnTest = how many the restore's
  # sshd -t arms (so the fault lands on the restore's re-read of `current`);
  # testFailText = the text the next sshd -t refuses with (one shot);
  # unregisterFails = how many task removals throw next.
  function Reset-Box([bool]$ruleOn = $true) {
    if (Test-Path -LiteralPath $script:Root) { Remove-Item -LiteralPath $script:Root -Recurse -Force }
    [IO.File]::WriteAllText((Config-Path), $g5)
    $script:box = @{ rule = $(if ($ruleOn) { 'enabled' } else { 'disabled' }); restarts = 0; tasks = @{}; now = [datetime]::SpecifyKind([datetime]'2026-10-15T08:00:00', 'Utc'); boot = 'boot-1'; ssh = '127.0.0.1'; procs = @{}; sleeps = 0
      failMove = $null; failMoveLeft = $null; failTests = 0; failRestarts = 0; plant = $null; plantInRoot = $false; rootBad = $false
      rootReadFails = 0; rootReads = 0; plantArmedOnRestart = $false
      admin = $true; overSsh = $false; listenFails = $false; bootFails = $false
      dirProbeFails = 0; laterOnTest = $null; currentReadFails = 0; currentReadFailsOnTest = 0
      rootProbeFails = 0; refusedProbeFails = 0; testFailText = $null; unregisterFails = 0 }
    $script:box.procs[$PID] = 'start-self'
  }
  function script:Sys-IsAdmin { $script:box.admin }
  function script:Sys-OverSsh { $script:box.overSsh }
  function script:Sys-CheckPaths { }
  function script:Sys-SecureRoot([string]$p) {
    if (Test-Path -LiteralPath $p) { return }
    $null = New-Item -ItemType Directory -Path $p
    if ($script:box.plantInRoot) { [IO.File]::WriteAllText((Join-Path $p 'planted'), 'planted') }
    Refuse-IfPlanted $p
  }
  function script:Sys-ReadRoot([string]$p) {
    $script:box.rootReads++
    if ($script:box.rootReadFails -gt 0) { $script:box.rootReadFails--; throw 'fake: the ACL read failed' }
    @{ ReparsePoint = $false; Owner = 'S-1-5-32-544'; Protected = (-not $script:box.rootBad); Grants = @('S-1-5-18', 'S-1-5-32-544') }
  }
  # A fault is a plain IOException, the base of both not-found types.
  function script:Sys-Attributes([string]$p) {
    if ($script:box.dirProbeFails -gt 0) { $script:box.dirProbeFails--; throw (New-Object IO.IOException 'fake: the directory probe failed') }
    if ($script:box.rootProbeFails -gt 0 -and $p -eq $script:Root) { $script:box.rootProbeFails--; throw (New-Object IO.IOException 'fake: the root probe failed') }
    if ($script:box.refusedProbeFails -gt 0 -and (Split-Path -Leaf $p) -eq 'refused') { $script:box.refusedProbeFails--; throw (New-Object IO.IOException 'fake: the refused-marker probe failed') }
    [IO.File]::GetAttributes($p)
  }
  function script:Sys-ReadText([string]$p) {
    if ($script:box.currentReadFails -gt 0 -and (Split-Path -Leaf $p) -eq 'current') { $script:box.currentReadFails--; throw (New-Object IO.IOException 'fake: the read of current failed') }
    [IO.File]::ReadAllText($p)
  }
  function script:Sys-TestConfig([string]$p) {
    if ($script:box.currentReadFailsOnTest -gt 0) { $script:box.currentReadFails = $script:box.currentReadFailsOnTest; $script:box.currentReadFailsOnTest = 0 }
    if ($script:box.laterOnTest) { Remove-Item -LiteralPath (Current-Path) -Force; $null = New-Exclusive (Current-Path) $script:box.laterOnTest; $script:box.laterOnTest = $null }
    if ($script:box.testFailText) { $t = $script:box.testFailText; $script:box.testFailText = $null; throw $t }
    if ($script:box.failTests -gt 0) { $script:box.failTests--; throw 'sshd -t refused (fake fault)' }
    if (([IO.File]::ReadAllText($p)) -match 'BROKEN') { throw 'sshd -t refused' }
  }
  function script:Sys-RestartSshd {
    if ($script:box.failRestarts -gt 0) { $script:box.failRestarts--; throw 'fake sshd restart failure' }
    $script:box.restarts++
    if ($script:box.plantArmedOnRestart) { $script:box.plantArmedOnRestart = $false; $null = New-Exclusive (Armed-Path (Read-Small (Current-Path))) 'armed' }
  }
  function script:Sys-RuleState { $script:box.rule }
  function script:Sys-Listeners([int]$p) {
    if ($script:box.listenFails) { throw 'fake: the listener probe failed' }
    if ($script:box.plant) {
      [IO.File]::WriteAllText((Join-Path (Gen-Dir (Read-Small (Current-Path))) $script:box.plant), 'planted')
      $script:box.plant = $null
    }
    if ([IO.File]::ReadAllText((Config-Path)) -match '(?m)^ListenAddress 127\.0\.0\.1') { @('127.0.0.1', '::1') } else { @('0.0.0.0', '::') }
  }
  function script:Sys-BootId { if ($script:box.bootFails) { throw 'fake: the boot-time read failed' }; $script:box.boot }
  function script:Sys-ProcessStart([int]$i) { $script:box.procs[$i] }
  function script:Sys-SshServerAddress { $script:box.ssh }
  function script:Sys-RegisterTask([string]$g, [datetime]$at, [string]$sp) { $script:box.tasks[$g] = @{ Exists = $true; Enabled = $true; Running = $false; Once = $at; Boot = $true; Execute = $script:PowerShellExe; Arguments = (Callback-Arguments $sp $g) } }
  function script:Sys-TaskState([string]$g) { if ($script:box.tasks.ContainsKey($g)) { $script:box.tasks[$g] } else { @{ Exists = $false; Enabled = $false; Running = $false; Once = $null; Boot = $false; Execute = ''; Arguments = '' } } }
  function script:Sys-OtherDeadmanTasks {
    $k = @($script:box.tasks.Keys)
    if ($script:box.ContainsKey('claimOnList')) { $null = New-Exclusive (Current-Path) $script:box.claimOnList }
    $k
  }
  function script:Sys-UnregisterTask([string]$g) {
    if ($script:box.unregisterFails -gt 0) { $script:box.unregisterFails--; throw 'fake: the task removal failed' }
    $script:box.tasks.Remove($g)
  }
  function script:Sys-Now { $script:box.now }
  function script:Sys-Sleep([int]$s) { $script:box.sleeps++ }
  function script:Sys-MoveNew([string]$from, [string]$to) {
    $f = $script:box.failMove
    if ($f -and ($to -eq $f -or (Split-Path -Leaf $to) -eq $f) -and ($null -eq $script:box.failMoveLeft -or $script:box.failMoveLeft -gt 0)) {
      if ($null -ne $script:box.failMoveLeft) { $script:box.failMoveLeft-- }
      throw (New-Object IO.IOException 'fake: the rename failed and left no file')
    }
    [IO.File]::Move($from, $to)
  }
  $orig = $g5   # what Reset-Box writes

    # (a) the happy path: deadman -> arm -> verify, then a late callback.
    Reset-Box
    Throws 'arm refuses without a dead-man (rule 3)' { Invoke-Arm } 'run deadman first'
    Invoke-Deadman | Out-Null
    $g = Read-Small (Current-Path)
    Chk 'deadman: READY with both triggers' ("$(Test-Path (Join-Path (Gen-Dir $g) 'ready')) $($script:box.tasks[$g].Boot)") 'True True'
    Chk 'deadman: the durable callback is a copy of this script' ((Get-FileHash (Join-Path (Gen-Dir $g) 'callback.ps1')).Hash) ((Get-FileHash $PSCommandPath).Hash)
    Chk 'deadman: the T+N trigger is registered in UTC' $script:box.tasks[$g].Once.Kind 'Utc'
    Chk 'deadman mints a generation of the -Generation shape' ($g -match $script:GenerationPattern) $true
    Throws 'a second deadman refuses' { Invoke-Deadman } 'already recorded'
    Invoke-Arm | Out-Null
    Chk 'arm: loopback, the rule untouched, one restart' ("$(Get-ListenClass (Sys-Listeners 22)) $($script:box.rule) $($script:box.restarts)") 'loopback enabled 1'
    $script:box.ssh = '192.0.2.25'
    Throws 'verify refuses a LAN session' { Invoke-Verify } 'not the loopback listener'
    $script:box.ssh = '::1'
    Invoke-Verify | Out-Null
    Chk 'verify: decided verified, task cancelled' ("$(Read-Small (Decision-Path $g)) $($script:box.tasks.ContainsKey($g))") 'verified False'
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'a late callback after verify is a no-op' (Get-ListenClass (Sys-Listeners 22)) 'loopback'
    Invoke-Revert | Out-Null
    Chk 'manual revert of a verified flip restores the bytes' ([IO.File]::ReadAllText((Config-Path))) $orig
    Chk 'manual revert: rule untouched, generation released' ("$($script:box.rule) $(Test-Path (Current-Path))") 'enabled False'

    # (b) the dead-man fires before verify: rollback.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'callback before verify restores the recorded bytes' ([IO.File]::ReadAllText((Config-Path))) $orig
    Chk 'callback: task gone, decision reverting' ("$($script:box.tasks.ContainsKey($g)) $(Read-Small (Decision-Path $g))") 'False reverting'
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

    # (f) the rule is never touched, whatever its state; a config edited
    # since deadman refuses arm.
    foreach ($state in 'disabled', 'absent', 'unknown') {
      Reset-Box; $script:box.rule = $state
      Invoke-Deadman | Out-Null; Invoke-Arm | Out-Null; Invoke-Revert | Out-Null
      Chk "a flip and revert with the rule $state leave it $state" $script:box.rule $state
    }
    Reset-Box
    Invoke-Deadman | Out-Null
    [IO.File]::AppendAllText((Config-Path), "BROKEN`r`n")
    Throws 'arm refuses a config edited since deadman' { Invoke-Arm } 'changed since deadman'
    Invoke-Revert | Out-Null
    Chk 'revert after a refused arm restores the recorded bytes' ([IO.File]::ReadAllText((Config-Path))) $orig

    # (g) a deadman that died after claiming the generation but before its
    # before-record (an unreadable sshd_config): revert releases it, deadman runs again.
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

    # (l) the sweep: a complete but undecided generation that is not current
    # IS removed (its callback is inert); one that becomes current while the
    # sweep runs (a concurrent deadman) is kept by the re-check.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    Remove-Item -LiteralPath (Current-Path) -Force
    Invoke-Revert | Out-Null
    Chk 'a non-current complete, undecided task is removed' $script:box.tasks.ContainsKey($g) $false
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    Remove-Item -LiteralPath (Current-Path) -Force
    $script:box.claimOnList = $g    # deadman B claims `current` as the sweep lists
    Invoke-Revert | Out-Null
    Chk 'a generation that became current during the sweep keeps its task' $script:box.tasks.ContainsKey($g) $true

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

    # (m) a rename that fails with no winner on disk is no decision: it
    # throws (after two retries), so nothing restores on it and nothing
    # reports a state the box is not in.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.failMove = Decision-Path $g
    $Generation = $g
    Throws 'a decision claim that fails with no winner throws, never reads as lost' { Invoke-Callback } 'no other writer did'
    Chk 'that callback restored nothing and released nothing' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $(Test-Path (Decision-Path $g))" "loopback $g False"
    Throws 'revert, too, throws on a claim with no winner' { Invoke-Revert } 'no other writer did'
    Chk 'that revert restored nothing' (Get-ListenClass (Sys-Listeners 22)) 'loopback'
    $script:box.failMove = $null
    $null = New-Exclusive (Decision-Path $g) 'garbage'
    Throws 'the callback restores only on a recorded reverting' { Invoke-Callback } 'refusing to restore'
    Throws 'revert restores only on a recorded reverting or verified' { Invoke-Revert } 'refusing to restore'
    Chk 'neither restored on the unknown decision' (Get-ListenClass (Sys-Listeners 22)) 'loopback'
    Reset-Box; $script:box.failMove = 'ready'
    Throws 'deadman never prints READY for a marker it could not write' { Invoke-Deadman } 'no other writer did'
    Reset-Box; $script:box.plant = 'ready'
    Throws 'deadman refuses a ready marker it did not write' { Invoke-Deadman } 'ready marker already exists'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.failMove = Armed-Path $g
    Throws 'arm never prints ARMED for a marker it could not write' { Invoke-Arm } 'no other writer did'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.plantArmedOnRestart = $true
    Throws 'arm refuses an armed marker it did not write' { Invoke-Arm } 'refusing to report ARMED'

    # (n) the restore installs only a complete record's copy that still
    # hashes to the record, and only once sshd -t accepts it.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $bt = Join-Path (Gen-Dir $g) 'before.txt'
    $full = [IO.File]::ReadAllText($bt)
    [IO.File]::WriteAllText($bt, $full.Substring(0, 20))
    Throws 'revert refuses a truncated before-record' { Invoke-Revert } 'no valid sha256'
    [IO.File]::WriteAllText($bt, (($full -split "`r`n")[0..1] -join "`r`n"))
    Throws 'revert refuses a before-record with no callback_sha256' { Invoke-Revert } 'no valid callback_sha256'
    [IO.File]::WriteAllText($bt, $full)
    [IO.File]::WriteAllText((Join-Path (Gen-Dir $g) 'sshd_config.before'), "PasswordAuthentication yes`r`n")
    Throws 'revert refuses a copy that no longer hashes to the record' { Invoke-Revert } 'no longer hashes'
    Chk 'no refused restore touched the flipped config' (Get-ListenClass (Sys-Listeners 22)) 'loopback'
    Reset-Box
    [IO.File]::WriteAllText((Config-Path), "$g5" + "BROKEN`r`n")
    Invoke-Deadman | Out-Null
    [IO.File]::WriteAllText((Config-Path), $g5)
    Throws 'revert runs sshd -t on the copy before it writes it' { Invoke-Revert } 'sshd -t refused'
    Chk 'the refused copy was never written' ([IO.File]::ReadAllText((Config-Path))) $orig

    # (o) a retried restore restarts sshd while arm's record stands, though
    # the bytes are already back (an arm that died after its restart).
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $null = New-Exclusive (Arming-Path $g) "arm 99999 start-gone boot-1"
    [IO.File]::WriteAllText((Config-Path), (Get-FlippedConfig $g5 $g 22))
    $script:box.failRestarts = 1
    Throws 'a revert whose restart fails throws' { Invoke-Revert } 'fake sshd restart failure'
    Chk 'the failed revert kept the generation' (Read-Small (Current-Path)) $g
    Invoke-Revert | Out-Null
    Chk 'the retried revert restarts sshd though the bytes are back' "$($script:box.restarts) $(Test-Path (Current-Path))" '1 False'

    # (p) the callback retries a failed restore in-script; verify tells a
    # running rollback from a decided-but-idle one.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.failTests = 1
    $Generation = $g; Invoke-Callback | Out-Null
    Chk 'a callback retries a failed restore and completes it' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path)) $($script:box.tasks.ContainsKey($g)) $($script:box.sleeps)" 'True False False 1'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.failTests = $script:RestoreAttempts
    $Generation = $g
    Throws 'a callback whose every attempt fails throws' { Invoke-Callback } 'sshd -t refused'
    Chk 'it made every attempt and kept the generation' "$($script:box.sleeps) $(Read-Small (Current-Path)) $(Get-ListenClass (Sys-Listeners 22))" "$($script:RestoreAttempts - 1) $g loopback"
    $script:box.ssh = '::1'
    Throws 'verify after a failed rollback says run revert' { Invoke-Verify } 'no rollback is running: run revert'
    $script:box.tasks[$g].Running = $true
    Throws 'verify while a rollback runs says it is running' { Invoke-Verify } 'its rollback is running'
    Invoke-Revert | Out-Null
    Chk 'revert after the failed callback restores the recorded bytes' ([IO.File]::ReadAllText((Config-Path))) $orig

    # (q) a root that held an entry before its ACL landed stays refused for
    # every later run; arm and the callback re-check the root; a
    # generation's files are created new, never adopted.
    Reset-Box; $script:box.plantInRoot = $true
    Throws 'deadman refuses a root that was not empty once secured' { Invoke-Deadman } 'not empty after it was secured'
    $script:box.plantInRoot = $false
    Throws 'a later deadman refuses that root' { Invoke-Deadman } 'was refused when it was made'
    Throws 'and so does arm' { Invoke-Arm } 'was refused when it was made'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.rootBad = $true
    Throws 'arm re-checks the state root' { Invoke-Arm } 'inherits its ACL'
    $script:box.rootBad = $false
    Invoke-Arm | Out-Null
    $script:box.rootBad = $true
    $Generation = $g
    Throws 'the callback re-checks the state root' { Invoke-Callback } 'inherits its ACL'
    $script:box.rootBad = $false
    Chk 'neither acted on the refused root' "$(Get-ListenClass (Sys-Listeners 22)) $(Test-Path (Decision-Path $g)) $($script:box.restarts)" 'loopback False 1'
    foreach ($f in 'sshd_config.before', 'callback.ps1', 'before.txt') {
      Reset-Box; $script:box.plant = $f
      Throws "deadman refuses a planted $f" { Invoke-Deadman } 'already exists'
      Chk "deadman adopted no planted $f (no task registered)" $script:box.tasks.Count 0
    }

    # (r) arm and revert refuse an ssh session: their restart may end it.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.overSsh = $true
    Throws 'arm refuses to run over ssh' { Invoke-Arm } 'from the console, never over ssh'
    Throws 'revert refuses to run over ssh' { Invoke-Revert } 'from the console, never over ssh'
    $script:box.overSsh = $false
    Chk 'the refused arm and revert changed nothing' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Read-Small (Current-Path)) $($script:box.restarts)" "True $g 0"

    # (s) a failed listener probe cannot skip the unregister; a failed
    # boot-time read reads the arm owner dead (rollback, not a stall).
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.listenFails = $true
    $Generation = $g
    try { Invoke-Callback | Out-Null } catch { }
    $script:box.listenFails = $false
    Chk 'a failed REVERTED probe still restores and unregisters' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path)) $($script:box.tasks.ContainsKey($g))" 'True False False'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $script:box.procs[4343] = 'start-live'
    $null = New-Exclusive (Arming-Path $g) "arm 4343 start-live boot-1"
    $script:box.bootFails = $true
    $Generation = $g
    try { Invoke-Callback | Out-Null } catch { }
    $script:box.bootFails = $false
    Chk 'a failed boot-time read reads the owner dead: rollback, no wait' "$(Read-Small (Decision-Path $g)) $($script:box.sleeps) $(Test-Path (Current-Path))" 'reverting 0 False'

    # (t) status: unelevated it says so instead of "(none)"; elevated it
    # reads the recorded port, not this invocation's.
    Reset-Box
    Invoke-Deadman | Out-Null
    $script:box.admin = $false
    Chk 'status unelevated says run elevated' ((@(Invoke-Status) -join "`n") -like '*run elevated*') $true
    $script:box.admin = $true
    Chk 'status reads the port deadman recorded' ((@(& { $Port = 2222; Invoke-Status }) -join "`n") -like '*(port 22)*') $true

    # (u) -Generation admits only the minted shape (it becomes a path).
    $pattern = ''
    try {
      $attr = @((Get-Command -Name $PSCommandPath).Parameters['Generation'].Attributes | Where-Object { $_ -is [System.Management.Automation.ValidatePatternAttribute] })
      if ($attr.Count -eq 1) { $pattern = $attr[0].RegexPattern }
    } catch { $pattern = "unreadable: $($_.Exception.Message)" }
    Chk '-Generation carries the minted-shape pattern' $pattern $script:GenerationPattern
    Chk 'a path-shaped generation does not match it' ('..\..\ssh' -match $script:GenerationPattern) $false

    # (v) a generation with no before-record whose tombstones say arm ran
    # is not released: that would drop the dead-man on a flipped box.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    Remove-Item -LiteralPath (Join-Path (Gen-Dir $g) 'before.txt') -Force
    Throws 'revert refuses to release an armed generation with no before-record' { Invoke-Revert } 'yet arm ran'
    Chk 'the refused release kept the generation and its task' "$(Read-Small (Current-Path)) $($script:box.tasks.ContainsKey($g))" "$g True"

    # (w) the callback's steps before the restore retry a transient fault
    # (the one-shot trigger is spent otherwise), within the restore's own
    # bound; a root that READS and fails refuses at once, unretried.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rootReadFails = 1
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a root read that faults once is retried, then the callback rolls back' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Read-Small (Decision-Path $g)) $(Test-Path (Current-Path)) $($script:box.sleeps)" 'True reverting False 1'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $logPath = Join-Path (Gen-Dir $g) 'log.txt'
    $logLines = @(Get-Content -LiteralPath $logPath).Count
    $script:box.rootReadFails = 99; $script:box.rootReads = 0
    $Generation = $g
    Throws 'a root read that keeps faulting ends with run revert at the console' { Invoke-Callback } 'run revert at the console'
    Chk 'it read the root once per attempt, wrote no log and acted on nothing' "$($script:box.rootReads) $($script:box.sleeps) $(@(Get-Content -LiteralPath $logPath).Count -eq $logLines) $(Get-ListenClass (Sys-Listeners 22)) $(Test-Path (Decision-Path $g)) $(Read-Small (Current-Path))" "$($script:RestoreAttempts) $($script:RestoreAttempts - 1) True loopback False $g"
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rootBad = $true; $script:box.rootReads = 0
    $Generation = $g
    Throws 'a root that reads wrong refuses at once' { Invoke-Callback } 'inherits its ACL'
    Chk 'that refusal read the root once, never slept, decided nothing' "$($script:box.rootReads) $($script:box.sleeps) $(Test-Path (Decision-Path $g))" '1 0 False'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    # Three failed renames make one New-Exclusive throw (it retries twice);
    # the fourth, the step's retry, lands.
    $script:box.failMove = Decision-Path $g; $script:box.failMoveLeft = 3
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a decision claim that faults is retried, then the callback rolls back' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Read-Small (Decision-Path $g)) $(Test-Path (Current-Path)) $($script:box.sleeps)" 'True reverting False 3'

    # (x) revert is the one path that installs bytes from the root: it
    # checks the root as arm and the callback do, before it reads anything
    # beneath it, and a root that fails restores nothing.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rootBad = $true
    Throws 'revert refuses an unsecured state root and names the hand restore' { Invoke-Revert } 'Restore sshd_config by hand'
    Chk 'that revert installed nothing and kept the generation' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $($script:box.restarts) $($script:box.tasks.ContainsKey($g))" "loopback $g 1 True"
    $script:box.rootBad = $false
    Invoke-Revert | Out-Null
    Chk 'revert on a root that checks out still restores' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path))" 'True False'
    # The attack the check exists for: a root refused at its first deadman,
    # then a complete generation planted in it, its copy hashing to its
    # record and passing sshd -t.
    Reset-Box; $script:box.plantInRoot = $true
    try { Invoke-Deadman | Out-Null } catch { }
    $script:box.plantInRoot = $false
    $pg = '20261015T080000Z-0badf00d'
    $null = New-Item -ItemType Directory -Force -Path (Join-Path $script:Root 'decisions')
    $null = New-Item -ItemType Directory -Path (Gen-Dir $pg)
    $evil = (New-Object Text.UTF8Encoding $false).GetBytes("PasswordAuthentication yes`r`n")
    [IO.File]::WriteAllBytes((Join-Path (Gen-Dir $pg) 'sshd_config.before'), $evil)
    [IO.File]::WriteAllText((Join-Path (Gen-Dir $pg) 'before.txt'), "sha256=$(Get-Sha256 $evil)`r`nport=22`r`nlisten_class=wildcard`r`ncallback_sha256=$('A' * 64)`r`n")
    [IO.File]::WriteAllText((Current-Path), $pg)
    [IO.File]::WriteAllText((Decision-Path $pg), 'reverting')
    [IO.File]::WriteAllText((Config-Path), (Get-FlippedConfig $g5 $pg 22))
    Throws 'revert refuses a refused root, a planted generation and all' { Invoke-Revert } 'was refused when it was made'
    Chk 'that revert installed none of the planted bytes' "$(([IO.File]::ReadAllText((Config-Path))).Contains('PasswordAuthentication yes')) $($script:box.restarts)" 'False 0'
    # A fault on the marker's probe is never "not refused" (Test-Exists).
    $script:box.refusedProbeFails = 1
    Throws 'a refused-marker probe that faults never trusts that root' { Invoke-Revert } 'the refused-marker probe failed'
    Chk 'that revert installed none of the planted bytes either' "$(([IO.File]::ReadAllText((Config-Path))).Contains('PasswordAuthentication yes')) $($script:box.restarts)" 'False 0'

    # (y) the root's judgment, on facts as Sys-ReadRoot reads them.
    $sound = @{ ReparsePoint = $false; Owner = 'S-1-5-32-544'; Protected = $true; Grants = @('S-1-5-18', 'S-1-5-32-544') }
    Chk 'root: SYSTEM + Administrators, protected, is sound' "$(Get-RootRefusal 'R' $sound)" ''
    Chk 'root: a link refuses' ((Get-RootRefusal 'R' @{ ReparsePoint = $true; Owner = ''; Protected = $false; Grants = @() }) -like '*reparse point*') $true
    Chk 'root: another owner refuses' ((Get-RootRefusal 'R' @{ ReparsePoint = $false; Owner = 'S-1-5-21-1-2-3-1001'; Protected = $true; Grants = $sound.Grants }) -like '*is owned by*') $true
    Chk 'root: an inherited ACL refuses' ((Get-RootRefusal 'R' @{ ReparsePoint = $false; Owner = 'S-1-5-18'; Protected = $false; Grants = $sound.Grants }) -like '*inherits its ACL*') $true
    Chk 'root: a grant to Users refuses' ((Get-RootRefusal 'R' @{ ReparsePoint = $false; Owner = 'S-1-5-18'; Protected = $true; Grants = @('S-1-5-18', 'S-1-5-32-545') }) -like '*grants S-1-5-32-545*') $true

    # (z) the log is a record, never a gate: a log that cannot be written
    # (a directory stands in for a locked file) stops neither the wait on a
    # dead arm owner nor the rollback, and a done restore is not reported
    # FAILED.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path)
    $null = New-Exclusive (Arming-Path $g) "arm 99999 start-gone boot-1"
    [IO.File]::WriteAllText((Config-Path), (Get-FlippedConfig $g5 $g 22))
    $logPath = Join-Path (Gen-Dir $g) 'log.txt'
    Remove-Item -LiteralPath $logPath -Force
    $null = New-Item -ItemType Directory -Path $logPath
    $threw = $false
    $Generation = $g
    try { Invoke-Callback | Out-Null } catch { $threw = $true }
    Chk 'an unwritable log never stops the rollback' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path)) $($script:box.tasks.ContainsKey($g)) threw=$threw" 'True False False threw=False'

    # (aa) restores are exclusive: while one holds the restore lock (this
    # test's handle stands in for another process) a second refuses and
    # installs nothing, and deadman refuses; a lock file no handle holds
    # (its restore died) is no lock; and a restore whose generation stopped
    # being current installs nothing over the later one.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $held = [IO.File]::Open((Restore-LockPath), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try { Throws 'revert refuses while another restore holds the restore lock, naming its recorded decision' { Invoke-Revert } "could not take the restore lock*another restore may be running*decision is already recorded as 'reverting'" } finally { $held.Dispose() }
    Chk 'that lock-refused revert installed nothing and kept the generation' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $($script:box.restarts)" "loopback $g 1"
    try { Invoke-Revert | Out-Null } catch { }
    Chk 'a lock file no handle holds is no lock: the next revert restores' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path)) $(Test-Path (Restore-LockPath))" 'True False True'
    Reset-Box
    $null = New-Item -ItemType Directory -Path $script:Root
    $held = [IO.File]::Open((Restore-LockPath), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try { Throws 'deadman refuses while a restore holds the restore lock' { Invoke-Deadman } 'could not take the restore lock' } finally { $held.Dispose() }
    Chk 'that deadman claimed no generation and registered no task' "$(Test-Path (Current-Path)) $($script:box.tasks.Count)" 'False 0'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $later = '20261015T090000Z-0000beef'
    $script:box.laterOnTest = $later
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a restore whose generation stopped being current installs nothing over the later one' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $($script:box.restarts)" "loopback $later 1"

    # (ab) the callback's first read, the generation directory's existence,
    # is in the shared budget: a fault there is retried, then the callback
    # rolls back; only a path that is not there (no generation directory,
    # or no state root at all) means nothing to do; and Invoke-Callback's own
    # body never asks Test-Path, which answers a fault as "absent".
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.dirProbeFails = 1
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a generation-directory probe that faults once is retried, then the callback rolls back' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Read-Small (Decision-Path $g)) $(Test-Path (Current-Path)) $($script:box.sleeps)" 'True reverting False 1'
    $Generation = '20261015T070000Z-0000dead'
    $out = ''; try { $out = @(Invoke-Callback) -join "`n" } catch { $out = "threw: $($_.Exception.Message)" }
    Chk 'a callback with no generation directory says nothing to do' ($out -like '*nothing to do*') $true
    Reset-Box
    $out = ''; try { $out = @(Invoke-Callback) -join "`n" } catch { $out = "threw: $($_.Exception.Message)" }
    Chk 'a callback with no state root says nothing to do' ($out -like '*nothing to do*') $true
    Chk 'Invoke-Callback itself calls no Test-Path' ((${function:Invoke-Callback}.ToString()) -match 'Test-Path') $false

    # (ac) a record read that faults is never "absent" (Read-Small): a
    # restore whose re-read of `current` faults refuses a revert, keeping
    # the task and the flip, and the callback retries it; the callback's own
    # read of `current` is retried too; a `current` that is really gone
    # still takes the stale branch; and Read-Small's own body never asks
    # Test-Path.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.currentReadFailsOnTest = 1
    Throws 'a revert whose re-read of current faults refuses' { Invoke-Revert } 'the read of current failed'
    Chk 'that refused revert installed nothing and kept the task and the generation' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $($script:box.tasks.ContainsKey($g)) $($script:box.restarts)" "loopback $g True 1"
    $script:box.currentReadFailsOnTest = 1
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a callback whose re-read of current faults retries the restore, then rolls back' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Test-Path (Current-Path)) $($script:box.tasks.ContainsKey($g)) $($script:box.sleeps)" 'True False False 1'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.currentReadFails = 1
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a callback whose read of current faults once retries it, then rolls back' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $(Read-Small (Decision-Path $g)) $(Test-Path (Current-Path)) $($script:box.sleeps)" 'True reverting False 1'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    Remove-Item -LiteralPath (Current-Path) -Force
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    Chk 'a callback whose current is really gone takes the stale branch: listener untouched, task dropped' "$(Get-ListenClass (Sys-Listeners 22)) $($script:box.tasks.ContainsKey($g)) $($script:box.sleeps)" 'loopback False 0'
    Chk 'Read-Small itself calls no Test-Path' ((${function:Read-Small}.ToString()) -match 'Test-Path') $false

    # (ad) the root gate's existence probe never reads a fault as absent
    # (Test-Exists): a faulted probe of the root never skips its ACL check,
    # at the console (refused) or in the callback (retried, then checked);
    # a root that is really absent still reads as no generation; and the
    # gates' own bodies never ask Test-Path. The `refused` marker's probe is
    # pinned in (x).
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.rootBad = $true; $script:box.rootProbeFails = 1
    Throws 'a revert whose root probe faults refuses, never skipping the root check' { Invoke-Revert } 'the root probe failed'
    Chk 'that revert installed nothing from a root that reads wrong' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $($script:box.restarts) $($script:box.tasks.ContainsKey($g))" "loopback $g 1 True"
    $script:box.rootProbeFails = 1; $script:box.rootReads = 0
    $Generation = $g
    Throws 'a callback whose root probe faults retries it, then still checks the root' { Invoke-Callback } 'inherits its ACL'
    Chk 'that callback read the root once, after one retry, and decided nothing' "$($script:box.rootReads) $($script:box.sleeps) $(Test-Path (Decision-Path $g)) $(Get-ListenClass (Sys-Listeners 22))" '1 1 False loopback'
    $script:box.rootBad = $false
    Reset-Box
    $out = ''; try { $out = @(Invoke-Revert) -join "`n" } catch { $out = "threw: $($_.Exception.Message)" }
    Chk 'a revert with no state root at all says nothing to do' ($out -like '*nothing to do*') $true
    Chk 'the existence probe and the root gates call no Test-Path' ((${function:Test-Exists}.ToString() + ${function:Test-StateRoot}.ToString() + ${function:Get-RefusedMark}.ToString()) -match 'Test-Path') $false

    # (ae) only a sharing violation reads as another restore: a lock open
    # that fails for any other reason refuses with its own fault, and a
    # revert past its decision always says, after the cause, that the
    # decision stands (with rerun advice only where a rerun can succeed).
    # A directory at the lock path stands in for an ACL fault (access
    # denied, not an IOException); a missing root for another IOException
    # (not found, not a sharing violation).
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    Remove-Item -LiteralPath (Restore-LockPath) -Force -ErrorAction SilentlyContinue
    $null = New-Item -ItemType Directory -Path (Restore-LockPath)
    $msg = $null; try { Invoke-Revert | Out-Null } catch { $msg = $_.Exception.Message }
    Chk 'a revert whose lock open faults for another reason refuses with that fault, not as another restore' "$($null -ne $msg) $($msg -like '*another restore may be running*') $($msg -like '*restoring*')" 'True False True'
    Chk 'that refusal gives its cause first, then the recorded decision that stands' ($msg -like "*restoring*decision is already recorded as 'reverting' and stands: rerun revert once the cause is fixed)") $true
    Chk 'that lock-faulted revert installed nothing and kept the generation and its task' "$(Get-ListenClass (Sys-Listeners 22)) $(Read-Small (Current-Path)) $($script:box.restarts) $($script:box.tasks.ContainsKey($g))" "loopback $g 1 True"
    # A later step of the restore that fails says the same, after its cause.
    Remove-Item -LiteralPath (Restore-LockPath) -Force
    $script:box.failTests = 1
    $msg = $null; try { Invoke-Revert | Out-Null } catch { $msg = $_.Exception.Message }
    Chk 'a revert whose restore fails later gives that cause first, then the recorded decision that stands' ($msg -like "sshd -t refused (fake fault)*decision is already recorded as 'reverting' and stands: rerun revert once the cause is fixed)") $true
    # A cause that already directs a hand restore gets no rerun advice: a
    # rerun cannot clear it.
    [IO.File]::WriteAllText((Join-Path (Gen-Dir $g) 'before.txt'), 'sha256=')
    $msg = $null; try { Invoke-Revert | Out-Null } catch { $msg = $_.Exception.Message }
    $handNote = $msg -like "*by hand)*decision is already recorded as 'reverting' and stands)"
    Chk 'a revert refused for a hand restore says its decision stands, with no rerun advice' "$handNote $($msg -like '*rerun*')" 'True False'
    $keepRoot = $script:Root; $msg = $null
    try {
      $script:Root = Join-Path $tmpRoot 'no-such-root'
      try { $s = Open-RestoreLock; $s.Dispose() } catch { $msg = $_.Exception.Message }
    } finally { $script:Root = $keepRoot }
    Chk 'a lock open that fails with another IOException names that fault, not another restore' "$($null -ne $msg) $($msg -like '*another restore may be running*')" 'True False'

    # (af) a refusal's advice is typed, never read from its prose
    # (New-AdvisedError, Get-Advice): a cause that only SAYS "by hand" still
    # gets the rerun advice; the held lock's refusal, which carries its own
    # "wait for it, then rerun", gets no second one; a fault after the
    # restore landed (the task's removal) leaves a rerun that only removes
    # the dead-man task; the callback meets a hand-restore refusal once,
    # with no "run revert" added, yet still retries a held lock; and its
    # retry after a late fault logs that the restore had landed.
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.testFailText = 'sshd -t refused: edit it by hand (fake stderr)'
    $msg = $null; try { Invoke-Revert | Out-Null } catch { $msg = $_.Exception.Message }
    Chk 'a cause that only says "by hand" in its text still gets the rerun advice' ($msg -like "sshd -t refused: edit it by hand (fake stderr)*and stands: rerun revert once the cause is fixed)") $true
    $held = [IO.File]::Open((Restore-LockPath), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    $msg = $null
    try { try { Invoke-Revert | Out-Null } catch { $msg = $_.Exception.Message } } finally { $held.Dispose() }
    $reruns = [regex]::Matches("$msg", 'rerun').Count
    $own = $msg -like '*wait for it, then rerun (generation*and stands)'
    Chk 'the held lock''s refusal gives one rerun directive, its own' "$reruns $own" '1 True'
    $script:box.unregisterFails = 1
    $first = $null; try { Invoke-Revert | Out-Null } catch { $first = $_.Exception.Message }
    $second = ''; try { $second = @(Invoke-Revert) -join "`n" } catch { $second = "threw: $($_.Exception.Message)" }
    Chk 'a task removal that fails after the restore landed: the rerun only removes the dead-man task' "$([IO.File]::ReadAllText((Config-Path)) -eq $orig) $($null -ne $first) $($second -like '*removed the dead-man task for*') $($script:box.tasks.ContainsKey($g))" 'True True True False'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    [IO.File]::WriteAllText((Join-Path (Gen-Dir $g) 'before.txt'), 'sha256=')
    $Generation = $g; $msg = $null; try { Invoke-Callback | Out-Null } catch { $msg = $_.Exception.Message }
    Chk 'a callback meets a hand-restore refusal once, with no "run revert" added' "$($script:box.sleeps) $($msg -like '*by hand*') $($msg -like '*run revert*')" '0 True False'
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $held = [IO.File]::Open((Restore-LockPath), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    $msg = $null
    try { $Generation = $g; try { Invoke-Callback | Out-Null } catch { $msg = $_.Exception.Message } } finally { $held.Dispose() }
    Chk 'a callback meeting a held lock still retries it within its budget' "$($script:box.sleeps) $($msg -like '*another restore may be running*run revert at the console')" "$($script:RestoreAttempts - 1) True"
    Reset-Box
    Invoke-Deadman | Out-Null; $g = Read-Small (Current-Path); Invoke-Arm | Out-Null
    $script:box.unregisterFails = 1
    $Generation = $g; try { Invoke-Callback | Out-Null } catch { }
    $log = [IO.File]::ReadAllText((Join-Path (Gen-Dir $g) 'log.txt'))
    Chk 'a callback retry after its restore landed logs that it had landed, not that it installed nothing' "$($log -like '*had already landed*') $($log -like '*installed nothing*') $([IO.File]::ReadAllText((Config-Path)) -eq $orig) $($script:box.tasks.ContainsKey($g)) $($script:box.sleeps)" 'True False True False 1'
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
