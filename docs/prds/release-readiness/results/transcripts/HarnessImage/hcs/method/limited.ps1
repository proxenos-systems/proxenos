# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# limited.ps1 -Cmd "<cmd.exe command line>" [-Wait]: run a command under a Safer NORMALUSER token
# (Administrators deny-only, privileges stripped) at Medium integrity: the bench's "user's context"
# over an ssh session that carries the full admin token. runas /trustlevel is a no-op over ssh.
param([Parameter(Mandatory)][string]$Cmd, [switch]$Wait)
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class Lim {
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferCreateLevel(uint scope, uint level, uint openFlags, out IntPtr h, IntPtr r);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferComputeTokenFromLevel(IntPtr h, IntPtr inTok, out IntPtr outTok, uint flags, IntPtr r);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferCloseLevel(IntPtr h);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool ConvertStringSidToSid(string s, out IntPtr sid);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SetTokenInformation(IntPtr t, int cls, ref TML info, int len);
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool CreateProcessAsUser(IntPtr t, string app, string cmd, IntPtr pa, IntPtr ta, bool inh, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
  [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr h, out uint c);
  [StructLayout(LayoutKind.Sequential)] public struct SAA { public IntPtr Sid; public uint Attributes; }
  [StructLayout(LayoutKind.Sequential)] public struct TML { public SAA Label; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct SI { public int cb; public string r, desk, title; public int x,y,xs,ys,xc,yc,fill,flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] public struct PI { public IntPtr hp, ht; public int pid, tid; }
  public static string Run(string cmd, bool wait) {
    IntPtr lvl, tok, sid;
    if (!SaferCreateLevel(2, 0x20000, 1, out lvl, IntPtr.Zero)) return "SaferCreateLevel err=" + Marshal.GetLastWin32Error();
    if (!SaferComputeTokenFromLevel(lvl, IntPtr.Zero, out tok, 0, IntPtr.Zero)) return "SaferCompute err=" + Marshal.GetLastWin32Error();
    SaferCloseLevel(lvl);
    ConvertStringSidToSid("S-1-16-8192", out sid);
    var tml = new TML(); tml.Label.Sid = sid; tml.Label.Attributes = 0x20;
    if (!SetTokenInformation(tok, 25, ref tml, Marshal.SizeOf(tml) + 12)) return "SetIL err=" + Marshal.GetLastWin32Error();
    var si = new SI(); si.cb = Marshal.SizeOf(si); PI pi;
    if (!CreateProcessAsUser(tok, null, "cmd.exe /c " + cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref si, out pi)) return "CreateProcessAsUser err=" + Marshal.GetLastWin32Error();
    if (!wait) return "pid=" + pi.pid;
    WaitForSingleObject(pi.hp, 0xFFFFFFFF); uint c; GetExitCodeProcess(pi.hp, out c); return "pid=" + pi.pid + " rc=" + c;
  }
}
"@
[Lim]::Run($Cmd, [bool]$Wait)
