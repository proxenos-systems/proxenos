# rr-bun-bump — mjolnir batch v4 (replaces mjolnir-bunbump-v3.ps1; v1, v2 and v3 are never run).
# Run it FROM INSIDE the one folder, so win-pwsh never drops a helper script in the remote home:
#   tools/fleet/win-pwsh -c 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\Users\Public\proxenos-bun-bump\mjolnir-bunbump-v4.ps1'
#   (the end-state check alone, later, from any session: the same line with  -EndStateOnly )
# Every path is inside C:\Users\Public\proxenos-bun-bump (rr-bun-bump-plan-1 Q6). Live seat untouched: no reference
# to C:\Users\dustin\proxenos-seat, no start/stop of any task, service or process this script did not itself start.
# The expected proxenos-hcs-helper under C:\Users\Public\proxenos-rr-hcs is neither touched nor reported.
#
# rr-bun-bump-batches-2 changes over v3:
#  (1) no native command runs under ErrorActionPreference=Stop. hcsdiag, taskkill and rustup (the three native
#      calls that use 2>&1) run inside helpers that set a function-local Continue and check the exit code or the
#      process state themselves; under PS 5.1 Stop, any stderr line from a native command is a terminating error
#      (taskkill prints ERROR lines for children that already exited, which would skip the STOP message and the
#      end-state check). cargo runs through Start-Process with file redirects and is unaffected.
#  (3) functions whose RETURN VALUE is captured (Stop-Tree via Invoke-Guarded, Invoke-Guarded, Test-EndState) print with
#      Write-Host, not Write-Output: Write-Output lines would join the captured value, making $rcBuild/$endOk arrays of
#      text (always truthy) and, under -EndStateOnly, making the exit code always 0.
#  (2) the empty-array trap: `if ($hcsBefore -ne $null)` skips the check when no compute system exists at the start;
#      it is now `$null -ne $hcsBefore`, hcs.start always carries a marker line so an empty list is still a recorded
#      list, and Compare-Object (which rejects null/empty input) is replaced by a small set-difference helper.
# rr-bun-bump-c4-3 changes over v2:
#  (a) the script's OWN process joins a KILL_ON_JOB_CLOSE Job Object before any child starts (children inherit it),
#      and the script throws unless IsProcessInJob confirms membership. If the ssh session dies, the job closes and
#      Windows kills every process in it.
#  (b) the deadline is a wall-clock loop polling HasExited (not WaitForExit(ms)).
#  (c) `hcsdiag list` is recorded at the start and the close; a new compute system left behind FAILS the batch (a test
#      killed mid-boot can orphan a VM whose worker process does not name the folder).
#  (d) the folder-process check excludes the whole ancestor chain; only TCP listeners and UDP ports below 49152 are
#      judged, the other UDP endpoints are printed.
#
# DEADLINES (ceilings on one child each; if one trips, that is a STOP for the arbiter, never an automatic re-run with
# a larger figure). A Mac-side timeout around this run must exceed BuildSeconds + TestSeconds + ~300 s setup/close
# (2400 + 120 + 300 = 2820 s): use at least 3000 s, or none.
#   $TestSeconds  = 120   Source: results/transcripts/EmudhraGuest/hcs/hcs-stock.log:2739, EG-2's stock
#                         native_windows_vm run on mjolnir, "8 passed ... finished in 28.30s"; 120 s is ~4x that.
#   $BuildSeconds = 2400  Source: none measured (EG-2 recorded only warm incremental builds: 0.34 s, hcs-stock.log:1;
#                         11.77 s, hcs-probe.log:3); accepted by the arbiter as a labelled ceiling.
param([switch]$EndStateOnly, [int]$TestSeconds = 120, [int]$BuildSeconds = 2400)
$ErrorActionPreference = "Stop"
$d = "C:\Users\Public\proxenos-bun-bump"
$self = $PID

# ---------- helpers ----------
function Get-Ancestors {   # this process and every ancestor (the win-pwsh / -EndStateOnly wrappers included)
  $chain = New-Object System.Collections.Generic.List[int]
  $cur = $self
  while ($cur -and -not $chain.Contains($cur)) {
    $chain.Add($cur)
    $row = Get-CimInstance Win32_Process -Filter "ProcessId=$cur" -ErrorAction SilentlyContinue
    if (-not $row -or -not $row.ParentProcessId -or $row.ParentProcessId -eq 0) { break }
    $cur = [int]$row.ParentProcessId
  }
  return $chain
}
function Get-FolderProcs {
  $skip = Get-Ancestors
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*proxenos-bun-bump*" -and $skip -notcontains [int]$_.ProcessId }
}
function Get-Listeners {   # returns @{ Judged = sorted entries; Printed = other UDP endpoints }
  $tcp = @(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | ForEach-Object { "tcp:$($_.LocalAddress):$($_.LocalPort)" })
  $udp = @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | ForEach-Object { [pscustomobject]@{ Port = [int]$_.LocalPort; Text = "udp:$($_.LocalAddress):$($_.LocalPort)" } })
  $judged = @($tcp) + @($udp | Where-Object { $_.Port -lt 49152 } | ForEach-Object { $_.Text })
  $printed = @($udp | Where-Object { $_.Port -ge 49152 } | ForEach-Object { $_.Text })
  return @{ Judged = @($judged | Sort-Object -Unique); Printed = @($printed | Sort-Object -Unique) }
}
function Get-HcsIds {      # compute-system ids from `hcsdiag list`; throws if the tool cannot run
  $ErrorActionPreference = "Continue"      # local to this function: native stderr must not terminate (PS 5.1 Stop trap)
  $tool = Get-Command hcsdiag.exe -ErrorAction SilentlyContinue
  if (-not $tool) { throw "hcsdiag.exe not found: cannot record compute systems, so the batch will not start" }
  $raw = & hcsdiag.exe list 2>&1
  $hcsExit = $LASTEXITCODE
  if ($hcsExit -ne 0) { throw "hcsdiag list failed (exit $hcsExit): $($raw | Out-String)" }
  $raw | Out-String | Select-String -Pattern "[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}" -AllMatches |
    ForEach-Object { $_.Matches } | ForEach-Object { $_.Value.ToLower() } | Sort-Object -Unique
}
function Stop-Tree([int]$procId) {   # by PID, children included; only ever called on a PID this script started
  $ErrorActionPreference = "Continue"      # local: taskkill prints ERROR lines for children already gone; its exit code is not the judge
  & taskkill.exe /PID $procId /T /F 2>&1 | ForEach-Object { Write-Host "  watchdog: $_" }
  Start-Sleep -Milliseconds 500
  if (Get-Process -Id $procId -ErrorAction SilentlyContinue) {
    Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    if (Get-Process -Id $procId -ErrorAction SilentlyContinue) { Write-Host "  watchdog: PID $procId is STILL running after taskkill and Stop-Process" } else { Write-Host "  watchdog: PID $procId stopped" }
  } else { Write-Host "  watchdog: PID $procId stopped" }
}
function Get-SetDiff($before, $after) {   # no Compare-Object: it rejects null and empty input
  $a = @($before); $b = @($after); $out = @()
  foreach ($x in $a) { if ($b -notcontains $x) { $out += "< $x" } }
  foreach ($x in $b) { if ($a -notcontains $x) { $out += "> $x" } }
  return $out          # callers wrap the call in @( ): an empty result is nothing, a single one is a scalar
}
function Test-EndState($portsBefore, $hcsBefore) {
  $ok = $true
  $left = @(Get-FolderProcs)
  if ($left.Count -gt 0) {
    $ok = $false; Write-Host "END-STATE FAIL: processes naming the folder remain (ancestors excluded):"
    $left | ForEach-Object { Write-Host "  PID $($_.ProcessId) $($_.Name) $($_.CommandLine)" }
  } else { Write-Host "END-STATE OK: no process (outside this script's ancestor chain) names $d" }
  if ($portsBefore) {
    $now = Get-Listeners
    $diff = @(Get-SetDiff $portsBefore.Judged $now.Judged)
    if ($diff.Count -gt 0) { $ok = $false; Write-Host "END-STATE FAIL: judged listeners differ from the start (tcp listeners, udp < 49152):"; $diff | ForEach-Object { Write-Host "  $_" } }
    else { Write-Host "END-STATE OK: tcp listeners and udp ports < 49152 equal those at the start ($(@($portsBefore.Judged).Count) entries)" }
    $pd = @(Get-SetDiff $portsBefore.Printed $now.Printed)
    Write-Host "  (not judged) udp endpoints >= 49152: $(@($portsBefore.Printed).Count) at start, $(@($now.Printed).Count) now, $($pd.Count) differ"
    $pd | ForEach-Object { Write-Host "    $_" }
  }
  if ($null -ne $hcsBefore) {      # `-ne $null` on an EMPTY array filters to nothing and silently skips the check
    $hnow = @(Get-HcsIds)
    $new = @($hnow | Where-Object { @($hcsBefore) -notcontains $_ })
    if ($new.Count -gt 0) { $ok = $false; Write-Host "END-STATE FAIL: compute system(s) left behind that were not present at the start:"; $new | ForEach-Object { Write-Host "  $_" } }
    else { Write-Host "END-STATE OK: hcsdiag list shows no compute system that was not present at the start ($(@($hcsBefore).Count) at start, $($hnow.Count) now)" }
  }
  return $ok
}

# ---------- -EndStateOnly ----------
if ($EndStateOnly) {
  $pb = $null; $hb = $null
  if (Test-Path "$d\ports.start.json") { $j = Get-Content "$d\ports.start.json" -Raw | ConvertFrom-Json; $pb = @{ Judged = @($j.Judged); Printed = @($j.Printed) } }
  if (Test-Path "$d\hcs.start") { $hb = @(Get-Content "$d\hcs.start" | Where-Object { $_ -match '^[0-9a-f]{8}-' }) }   # the marker line is skipped; an empty list stays an empty array, not null
  $ok = Test-EndState $pb $hb
  exit ($(if ($ok) { 0 } else { 1 }))
}

# ---------- (a) Job Object, before anything else starts ----------
if (-not ("BunBumpJob" -as [type])) {
  Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class BunBumpJob {
  [StructLayout(LayoutKind.Sequential)] struct IO_COUNTERS { public ulong a,b,c,d,e,f; }
  [StructLayout(LayoutKind.Sequential)] struct BASIC { public long PerProcessUserTimeLimit, PerJobUserTimeLimit; public uint LimitFlags; public UIntPtr MinWs, MaxWs; public uint ActiveProcessLimit; public UIntPtr Affinity; public uint PriorityClass, SchedulingClass; }
  [StructLayout(LayoutKind.Sequential)] struct EXTENDED { public BASIC Basic; public IO_COUNTERS Io; public UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcess, PeakJob; }
  [DllImport("kernel32.dll", SetLastError=true)] static extern IntPtr CreateJobObject(IntPtr a, string name);
  [DllImport("kernel32.dll", SetLastError=true)] static extern bool SetInformationJobObject(IntPtr job, int cls, ref EXTENDED info, int len);
  [DllImport("kernel32.dll", SetLastError=true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr proc);
  [DllImport("kernel32.dll", SetLastError=true)] static extern bool IsProcessInJob(IntPtr proc, IntPtr job, out bool result);
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  static IntPtr job;   // the handle stays open for the life of this process; closing it kills the job's processes
  public static string Join() {
    job = CreateJobObject(IntPtr.Zero, null);
    if (job == IntPtr.Zero) return "CreateJobObject failed: " + Marshal.GetLastWin32Error();
    var info = new EXTENDED(); info.Basic.LimitFlags = 0x2000;   // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if (!SetInformationJobObject(job, 9, ref info, Marshal.SizeOf(typeof(EXTENDED)))) return "SetInformationJobObject failed: " + Marshal.GetLastWin32Error();
    if (!AssignProcessToJobObject(job, GetCurrentProcess())) return "AssignProcessToJobObject failed: " + Marshal.GetLastWin32Error();
    bool inJob; if (!IsProcessInJob(GetCurrentProcess(), job, out inJob)) return "IsProcessInJob failed: " + Marshal.GetLastWin32Error();
    return inJob ? "OK" : "IsProcessInJob says this process is NOT in the job";
  }
}
"@
}
$jobResult = [BunBumpJob]::Join()
if ($jobResult -ne "OK") { throw "Job Object not established: $jobResult" }
Write-Output "JOB OK: PID $self is in a KILL_ON_JOB_CLOSE job; children inherit it"

# ---------- (b) guarded child run: wall-clock loop on HasExited ----------
function Invoke-Guarded([string]$name, [string]$exe, [string[]]$argList, [string]$log, [int]$seconds) {
  Write-Host ">> $(Get-Date -Format o) $name (ceiling ${seconds}s): $exe $($argList -join ' ')"
  $p = Start-Process -FilePath $exe -ArgumentList $argList -NoNewWindow -PassThru -RedirectStandardOutput "$log.out" -RedirectStandardError "$log.err"
  $null = $p.Handle                       # keep the handle so ExitCode stays readable
  $startedPid = $p.Id
  $deadline = (Get-Date).AddSeconds($seconds)
  while (-not $p.HasExited) {
    if ((Get-Date) -ge $deadline) {
      Write-Host "!! $name exceeded ${seconds}s; stopping PID $startedPid and its children"
      Stop-Tree $startedPid
      Start-Sleep -Seconds 2
      return 124
    }
    Start-Sleep -Milliseconds 500
  }
  $p.WaitForExit()                        # no timeout: the process has exited, this only flushes the redirected streams
  return $p.ExitCode
}

# ---------- preflight and start-of-run state ----------
if (-not (Test-Path "$d\guest\bzImage") -or -not (Test-Path "$d\guest\rootdisk.vhdx") -or -not (Test-Path "$d\src.zip")) { throw "staging incomplete in $d" }
if (Test-Path "$d\src") { throw "$d\src exists; refusing" }
$hcsBefore = @(Get-HcsIds)                  # throws (before anything starts) if hcsdiag is unavailable
@("# hcsdiag list compute-system ids at start (a marker line keeps an empty list a recorded list)") + @($hcsBefore) | Set-Content "$d\hcs.start"
$portsBefore = Get-Listeners
@{ Judged = @($portsBefore.Judged); Printed = @($portsBefore.Printed) } | ConvertTo-Json | Set-Content "$d\ports.start.json"
Write-Output "start: $(@($hcsBefore).Count) compute system(s) in hcsdiag list; $(@($portsBefore.Judged).Count) judged listeners; $(@($portsBefore.Printed).Count) udp endpoints >= 49152 (printed, not judged)"

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
function Get-CacheState {
  $ErrorActionPreference = "Continue"      # local: rustup's stderr must not terminate (PS 5.1 Stop trap)
  "CARGO_HOME=$cargoHome"
  foreach ($sub in "registry","git") {
    $p = Join-Path $cargoHome $sub
    if (Test-Path $p) { $m = Get-ChildItem $p -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum; "$sub : $($m.Count) files, $($m.Sum) bytes" } else { "$sub : absent" }
  }
  "rustup toolchains:"
  try { $rt = & rustup toolchain list 2>&1; $rtExit = $LASTEXITCODE; $rt | ForEach-Object { "$_" }; "(rustup exit $rtExit)" } catch { "rustup unavailable: $($_.Exception.Message)" }
}
Get-CacheState | Set-Content "$d\state-left-behind.before"
Get-Content "$d\state-left-behind.before"

Get-FileHash "$d\guest\bzImage","$d\guest\rootdisk.vhdx","$d\src.zip" -Algorithm SHA256 | Format-Table Hash, Path -AutoSize | Out-String -Width 200
Expand-Archive -Path "$d\src.zip" -DestinationPath "$d\src"
Set-Location "$d\src"
Write-Output ("bun-version: " + (Get-Content ".bun-version"))
Write-Output ("rust-toolchain: " + ((Get-Content "rust-toolchain.toml" -ErrorAction SilentlyContinue) -join " "))

$env:CARGO_TARGET_DIR = "$d\target"
$env:TMP = "$d\tmp"; $env:TEMP = "$d\tmp"
$env:PROXENOS_RUN_WINDOWS_HCS_TESTS = "1"
$env:PROXENOS_WINDOWS_GUEST_KERNEL = "$d\guest\bzImage"
$env:PROXENOS_WINDOWS_GUEST_ROOTDISK = "$d\guest\rootdisk.vhdx"
Remove-Item Env:PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE -ErrorAction SilentlyContinue

# ---------- run ----------
$rcBuild = Invoke-Guarded "cargo test --no-run" "cargo" @("test","-p","proxenos-sandbox","--test","integration","--no-run") "$d\build.log" $BuildSeconds
Write-Output "build exit=$rcBuild"
$rcTest = 1
if ($rcBuild -eq 124) {
  Write-Output "STOP: the build ceiling (${BuildSeconds}s) tripped. Report to the arbiter. Do NOT re-run with a larger figure."
} elseif ($rcBuild -eq 0) {
  $rcTest = Invoke-Guarded "native_windows_vm" "cargo" @("test","-p","proxenos-sandbox","--test","integration","native_windows_vm","--","--nocapture") "$d\hcs-stock.log" $TestSeconds
  Write-Output "native_windows_vm exit=$rcTest"
  if ($rcTest -eq 124) { Write-Output "STOP: the test ceiling (${TestSeconds}s) tripped. Report to the arbiter. Do NOT re-run with a larger figure." }
  Get-Content "$d\hcs-stock.log.out" -ErrorAction SilentlyContinue | Select-String -Pattern "test result:|running [0-9]+ tests|skipping|PARITY-SKIP" | Select-Object -Last 6 | ForEach-Object { $_.Line }
}

# ---------- close: end-state check, state left behind ----------
Start-Sleep -Seconds 3                      # let a killed test's worker and any VM teardown settle before judging
$endOk = Test-EndState $portsBefore $hcsBefore
Get-CacheState | Set-Content "$d\state-left-behind.after"
Write-Output "state left behind (default CARGO_HOME caches and rustup toolchains; before vs after):"
@(Get-SetDiff (Get-Content "$d\state-left-behind.before") (Get-Content "$d\state-left-behind.after")) | ForEach-Object { Write-Output "  $_" }
Get-FileHash "$d\hcs-stock.log.out","$d\build.log.out","$d\state-left-behind.before","$d\state-left-behind.after","$d\ports.start.json","$d\hcs.start" -Algorithm SHA256 -ErrorAction SilentlyContinue | Format-Table Hash, Path -AutoSize | Out-String -Width 200
$final = if ($rcBuild -eq 0 -and $rcTest -eq 0 -and $endOk) { 0 } else { 1 }
Write-Output "BATCH rc=$final (build=$rcBuild test=$rcTest endstate=$endOk)"
exit $final
