# rr-bun-bump — mjolnir CONSOLE batch v5 (rr-bun-bump-mjolnir-console-1). The operator runs it at mjolnir's console
# in a NORMAL PowerShell window (NOT "Run as administrator"), so the token is the filtered one and the tests' state
# directories are owned by the account:
#   powershell -NoProfile -ExecutionPolicy Bypass -File C:\Users\Public\proxenos-bun-bump\mjolnir-bunbump-console-v5.ps1
# v4 (c0454edd...) ran over ssh under the elevated token, and every native_windows_vm test's TempDir state dir was
# refused by Store::open's custody check as owned by BUILTIN\Administrators (rr-bun-bump-mjolnir-2).
#
# Changes over v4:
#  (a) prints `whoami /groups` first, so an HCS access failure explains itself (unelevated HCS access depends on
#      Hyper-V Administrators membership, unread on the filtered token), and REFUSES if the token is High integrity
#      (S-1-16-12288): an elevated window would repeat v4's custody failure.
#  (b) no hcsdiag here (it may need elevation). The compute-system before/after state is taken from the elevated ssh
#      side, by two separate steps run just before and just after this script.
#  (c) the old folder is owned by Administrators, so this script CREATES a NEW folder as the console user,
#      C:\Users\Public\proxenos-bun-bump-console (refusing if it exists), copies the staged bzImage, rootdisk.vhdx and
#      src.zip into it from the old folder (read-only use of the old folder), and refuses unless each copy's sha256
#      equals the recorded one (odin's bzImage and rootdisk.vhdx; the stage's src.zip of ad9a6a9a).
#  (d) the whole run is transcribed to <new folder>\console-run.log; every .out and .err file is hashed at the
#      close, and the last 80 lines of each .err are printed (v4 never read the .err files).
# Kept from v4: the KILL_ON_JOB_CLOSE Job Object with the IsProcessInJob check, the wall-clock polling deadlines
# (BuildSeconds 2400 labelled ceiling, TestSeconds 120 from EG-2's 28.30 s), taskkill /T /F on overrun, the
# folder-process and port end-state checks, and the PS 5.1 fixes (native calls under a function-local Continue,
# Write-Host in captured-return helpers, $null -ne for arrays, no Compare-Object). A ceiling trip is a STOP for
# the arbiter, never a re-run with a larger figure. The new folder is state left behind, on record; nothing is
# deleted. The live seat (C:\Users\dustin\proxenos-seat) and the helper under C:\Users\Public\proxenos-rr-hcs are
# never named.
param([int]$TestSeconds = 120, [int]$BuildSeconds = 2400)
$ErrorActionPreference = "Stop"
$old = "C:\Users\Public\proxenos-bun-bump"
$d = "C:\Users\Public\proxenos-bun-bump-console"
$self = $PID
$expected = @{
  "guest\bzImage"       = "e224dcfb02e50c3ce23c186dea69bc37ed41ab4f21b27cc69e754d57fbf6a8fc"
  "guest\rootdisk.vhdx" = "d07e7a1779692be37fcaa62b557432a654927ff16417558eba07a525c62eac48"
  "src.zip"             = "ac427dda9992f518be70f8483b01dbee7876ed6d7fd87ac12d47069c7dde9974"
}

# ---------- (a) the token, before anything is written ----------
$groups = (& whoami.exe /groups /fo csv | ConvertFrom-Csv)
Write-Host "whoami /groups:"
$groups | ForEach-Object { Write-Host ("  {0}  {1}  {2}" -f $_.'Group Name', $_.SID, $_.Attributes) }
if ($groups | Where-Object { $_.SID -eq "S-1-16-12288" }) {
  Write-Host "REFUSED: this window is elevated (High Mandatory Level). Open a normal PowerShell window, not 'Run as administrator', and run the same line."
  exit 2
}

# ---------- (c) the new folder, created by this (unelevated) user ----------
if (Test-Path $d) { Write-Host "REFUSED: $d already exists"; exit 2 }
New-Item -ItemType Directory -Path $d, "$d\guest", "$d\tmp" | Out-Null
Start-Transcript -Path "$d\console-run.log" | Out-Null
Write-Output "created $d as $(whoami.exe)"
Write-Output "whoami /groups (as printed above): $(@($groups).Count) groups; Hyper-V Administrators present: $([bool]($groups | Where-Object { $_.SID -eq 'S-1-5-32-578' }))"
Write-Output ("owner of the new folder: " + (Get-Acl $d).Owner)

# ---------- helpers ----------
function Get-Ancestors {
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
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*proxenos-bun-bump-console*" -and $skip -notcontains [int]$_.ProcessId }
}
function Get-Listeners {
  $tcp = @(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | ForEach-Object { "tcp:$($_.LocalAddress):$($_.LocalPort)" })
  $udp = @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | ForEach-Object { [pscustomobject]@{ Port = [int]$_.LocalPort; Text = "udp:$($_.LocalAddress):$($_.LocalPort)" } })
  $judged = @($tcp) + @($udp | Where-Object { $_.Port -lt 49152 } | ForEach-Object { $_.Text })
  $printed = @($udp | Where-Object { $_.Port -ge 49152 } | ForEach-Object { $_.Text })
  return @{ Judged = @($judged | Sort-Object -Unique); Printed = @($printed | Sort-Object -Unique) }
}
function Stop-Tree([int]$procId) {
  $ErrorActionPreference = "Continue"
  & taskkill.exe /PID $procId /T /F 2>&1 | ForEach-Object { Write-Host "  watchdog: $_" }
  Start-Sleep -Milliseconds 500
  if (Get-Process -Id $procId -ErrorAction SilentlyContinue) {
    Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    if (Get-Process -Id $procId -ErrorAction SilentlyContinue) { Write-Host "  watchdog: PID $procId is STILL running after taskkill and Stop-Process" } else { Write-Host "  watchdog: PID $procId stopped" }
  } else { Write-Host "  watchdog: PID $procId stopped" }
}
function Get-SetDiff($before, $after) {
  $a = @($before); $b = @($after); $out = @()
  foreach ($x in $a) { if ($b -notcontains $x) { $out += "< $x" } }
  foreach ($x in $b) { if ($a -notcontains $x) { $out += "> $x" } }
  return $out
}
function Test-EndState($portsBefore) {
  $ok = $true
  $left = @(Get-FolderProcs)
  if ($left.Count -gt 0) {
    $ok = $false; Write-Host "END-STATE FAIL: processes naming the folder remain (ancestors excluded):"
    $left | ForEach-Object { Write-Host "  PID $($_.ProcessId) $($_.Name) $($_.CommandLine)" }
  } else { Write-Host "END-STATE OK: no process (outside this script's ancestor chain) names $d" }
  $now = Get-Listeners
  $diff = @(Get-SetDiff $portsBefore.Judged $now.Judged)
  if ($diff.Count -gt 0) { $ok = $false; Write-Host "END-STATE FAIL: judged listeners differ from the start (tcp listeners, udp < 49152):"; $diff | ForEach-Object { Write-Host "  $_" } }
  else { Write-Host "END-STATE OK: tcp listeners and udp ports < 49152 equal those at the start ($(@($portsBefore.Judged).Count) entries)" }
  $pd = @(Get-SetDiff $portsBefore.Printed $now.Printed)
  Write-Host "  (not judged) udp endpoints >= 49152: $(@($portsBefore.Printed).Count) at start, $(@($now.Printed).Count) now, $($pd.Count) differ"
  $pd | ForEach-Object { Write-Host "    $_" }
  Write-Host "  (compute systems are judged from the elevated ssh side, before and after this script)"
  return $ok
}

# ---------- Job Object, before any child starts ----------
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
  static IntPtr job;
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

function Invoke-Guarded([string]$name, [string]$exe, [string[]]$argList, [string]$log, [int]$seconds) {
  Write-Host ">> $(Get-Date -Format o) $name (ceiling ${seconds}s): $exe $($argList -join ' ')"
  $p = Start-Process -FilePath $exe -ArgumentList $argList -NoNewWindow -PassThru -RedirectStandardOutput "$log.out" -RedirectStandardError "$log.err"
  $null = $p.Handle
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
  $p.WaitForExit()
  return $p.ExitCode
}

# ---------- staged inputs: copied from the old folder, checked against the recorded hashes ----------
foreach ($rel in $expected.Keys) {
  Copy-Item -LiteralPath (Join-Path $old $rel) -Destination (Join-Path $d $rel)
  $got = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $d $rel)).Hash.ToLower()
  if ($got -ne $expected[$rel]) { Write-Output "STOP: $rel sha256 $got != recorded $($expected[$rel])"; Stop-Transcript | Out-Null; exit 1 }
  Write-Output "staged OK: $rel $got"
}

$portsBefore = Get-Listeners
@{ Judged = @($portsBefore.Judged); Printed = @($portsBefore.Printed) } | ConvertTo-Json | Set-Content "$d\ports.start.json"
Write-Output "start: $(@($portsBefore.Judged).Count) judged listeners; $(@($portsBefore.Printed).Count) udp endpoints >= 49152 (printed, not judged)"

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
function Get-CacheState {
  $ErrorActionPreference = "Continue"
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

Expand-Archive -Path "$d\src.zip" -DestinationPath "$d\src"
Set-Location "$d\src"
Write-Output ("bun-version: " + (Get-Content ".bun-version"))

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
  Get-Content "$d\hcs-stock.log.out" -ErrorAction SilentlyContinue | Select-String -Pattern "test result:|running [0-9]+ tests|skipping|PARITY-SKIP|in-guest" | Select-Object -Last 12 | ForEach-Object { $_.Line }
}

# ---------- close ----------
Set-Location $d
Start-Sleep -Seconds 3
$endOk = Test-EndState $portsBefore
Get-CacheState | Set-Content "$d\state-left-behind.after"
Write-Output "state left behind (default CARGO_HOME caches and rustup toolchains; before vs after; both read in $d):"
@(Get-SetDiff (Get-Content "$d\state-left-behind.before") (Get-Content "$d\state-left-behind.after")) | ForEach-Object { Write-Output "  $_" }
Write-Output "state left behind (this run): the folder $d itself, created by $(whoami.exe)."
foreach ($e in @(Get-ChildItem "$d\*.err" -ErrorAction SilentlyContinue)) {
  Write-Output "===== last 80 lines of $($e.Name) ($((Get-Content $e.FullName).Count) lines)"
  Get-Content $e.FullName -Tail 80 | ForEach-Object { Write-Output $_ }
}
Get-FileHash "$d\*.out","$d\*.err","$d\state-left-behind.before","$d\state-left-behind.after","$d\ports.start.json" -Algorithm SHA256 -ErrorAction SilentlyContinue | Format-Table Hash, Path -AutoSize | Out-String -Width 200
$final = if ($rcBuild -eq 0 -and $rcTest -eq 0 -and $endOk) { 0 } else { 1 }
Write-Output "BATCH rc=$final (build=$rcBuild test=$rcTest endstate=$endOk)"
Stop-Transcript | Out-Null
exit $final
