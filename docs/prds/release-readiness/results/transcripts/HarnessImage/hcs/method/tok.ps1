# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# tok.ps1 (elevated): F-1 + one IMG smoke from a proxd started by a scheduled task "Run with limited
# privileges" (S4U, RunLevel Limited) under dustin — a true filtered token — on D=3 (own pipe/state/collection).
$HI = "C:\Users\Public\proxenos-hi"; $B = "$HI\bin\018566fa"; $ST = "$HI\state\s3"; $H = "$HI\state\h3"; $R = "$HI\runs\tok"
$pi = "5049c0de-0000-4000-8000-000000000001"; $img = "$H\AppData\Local\proxenos-recipes\$pi\harness_image.vhdx"
New-Item -ItemType Directory -Force $ST, "$ST\tmp", "$H\AppData\Local\proxenos-recipes\$pi", "$H\AppData\Roaming", $R | Out-Null
Copy-Item -Force "$B\proxd.exe" "$ST\proxd-hi3.exe"
Set-Content -NoNewline -Path "$R\ctl.3" -Value "mode=on`nimage=$img`ndev=/dev/sdb`nlazy=1`nlock=on`nlockopen=r`nace=vm`n"
@"
@echo off
set HOME=$H
set USERPROFILE=$H
set LOCALAPPDATA=$H\AppData\Local
set APPDATA=$H\AppData\Roaming
set TEMP=$ST\tmp
set TMP=$ST\tmp
set PROXENOS_SPLICE_IMAGE_CTL=$R\ctl.3
set PROXENOS_SPLICE_PIPE=\\.\pipe\proxenos-hi-3
set PROXENOS_SPLICE_HELPER_PIPE=\\.\pipe\proxenos-hi-helper
set PROXENOS_SKIP_BACKEND_DOCTOR=1
cd /d $R
"$ST\proxd-hi3.exe" --state-dir $ST --log-level info --backend memory >> "$R\proxd.3.log" 2>&1
"@ | Set-Content -Path "$R\d3.cmd" -Encoding ascii
$a = New-ScheduledTaskAction -Execute "cmd.exe" -Argument "/c `"$R\d3.cmd`""
$p = New-ScheduledTaskPrincipal -UserId "MJOLNIR\Dustin" -LogonType S4U -RunLevel Limited
$s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Hours 1) -AllowStartIfOnBatteries
Register-ScheduledTask -TaskName "proxenos-hi-d3" -TaskPath "\proxenos-hi\" -Action $a -Principal $p -Settings $s | Out-Null
Start-ScheduledTask -TaskPath "\proxenos-hi\" -TaskName "proxenos-hi-d3"
for ($i = 0; $i -lt 60; $i++) { Start-Sleep 1; & "$B\proxenos-test-client.exe" --pipe \\.\pipe\proxenos-hi-3 open-session *> $null; if ($LASTEXITCODE -eq 0) { break } }
"daemon3 up=$($LASTEXITCODE -eq 0) after ${i}s pid=$((Get-Process proxd-hi3 -ErrorAction SilentlyContinue).Id)"
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class Tok {
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool i, int pid);
  [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr p, uint a, out IntPtr t);
  [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr t, int c, IntPtr b, int l, out int r);
  static int Int(IntPtr t, int c) { IntPtr b = Marshal.AllocHGlobal(64); int r; GetTokenInformation(t, c, b, 64, out r); int v = Marshal.ReadInt32(b); Marshal.FreeHGlobal(b); return v; }
  public static string Show(int pid) {
    IntPtr p = OpenProcess(0x1000, false, pid); IntPtr t; if (!OpenProcessToken(p, 8, out t)) return "OpenProcessToken failed";
    IntPtr b = Marshal.AllocHGlobal(256); int r; GetTokenInformation(t, 25, b, 256, out r);
    IntPtr sid = Marshal.ReadIntPtr(b); int n = Marshal.ReadByte(sid, 1); int rid = Marshal.ReadInt32(sid, 8 + 4 * (n - 1)); Marshal.FreeHGlobal(b);
    return "TokenElevation=" + Int(t, 20) + " ElevationType=" + Int(t, 18) + " IntegrityRID=0x" + rid.ToString("x");
  }
}
"@
$d3 = (Get-Process proxd-hi3).Id; "proxd-hi3 pid=$d3 :: " + [Tok]::Show($d3)
$d1 = (Get-Process proxd-hi1 -ErrorAction SilentlyContinue).Id; if ($d1) { "proxd-hi1 pid=$d1 (restricted-token, for comparison) :: " + [Tok]::Show($d1) }
$o = & "$B\proxenos-test-client.exe" --pipe \\.\pipe\proxenos-hi-3 recipe launch $pi --exec-wall-ms 120000 --exec 'findmnt -no SOURCE,FSTYPE,OPTIONS -T /harness; cat /dev/.proxenos-disk.txt' 2>&1
$o | Set-Content "$R\launch-tok.json"
try { $j = ($o -join "`n") | ConvertFrom-Json; $j.steps | ForEach-Object { "step rc=$($_.exit_code) " + ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_.stdout_base64)) -replace '\s+', ' ') } } catch { "launch: " + ($o | Select -First 1) }
Get-Content "$R\proxd.3.log" | Select-String "CreateVirtualDisk|ACE granted|ACE revoked|harness image attributes" | ForEach-Object { ($_.Line -replace '\x1b\[[0-9;]*m', '').Substring(0, [Math]::Min(330, $_.Line.Length)) }
(Get-Acl $img).Owner
Stop-Process -Id $d3 -Force; "proxd-hi3 stopped; task left registered: \proxenos-hi\proxenos-hi-d3 (state: $((Get-ScheduledTask -TaskPath '\proxenos-hi\' -TaskName proxenos-hi-d3).State))"
