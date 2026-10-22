# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# daemon.ps1 -D <1|2> -Run <run dir> -Action start|stop|status [-Bin <bin dir>]
# A scratch proxd, UNELEVATED, under C:\Users\Public\proxenos-hi only, on scratch pipes (never the live
# seat's \\.\pipe\proxenos or its helper pipe). Each daemon runs its own binary copy proxd-hi<D>.exe, so
# it is found by process NAME (an unelevated caller is denied WMI: 0x80041003, measured).
# Elevated caller (the ssh session): de-elevated through limited.ps1 and detached via WMI.
# Unelevated caller (the detached runner): Start-Process with its own (already limited) token.
param([Parameter(Mandatory)][int]$D, [Parameter(Mandatory)][string]$Run, [Parameter(Mandatory)][string]$Action,
      [string]$Bin = "C:\Users\Public\proxenos-hi\bin\cur")
$HI = "C:\Users\Public\proxenos-hi"; $ST = "$HI\state\s$D"; $H = "$HI\state\h"; $N = "proxd-hi$D"
function Mine { Get-Process -Name $N -ErrorAction SilentlyContinue }
switch ($Action) {
  "status" { Mine | ForEach-Object { "proxd d=$D pid=$($_.Id)" } }
  "stop" {
    $p = Mine; if (-not $p) { "daemon $D not running"; break }
    foreach ($x in $p) { Stop-Process -Id $x.Id -Force; "proxd d=$D pid=$($x.Id) killed" }
    Start-Sleep 1
  }
  "start" {
    if (Mine) { "daemon $D already up: stop it first"; exit 3 }
    New-Item -ItemType Directory -Force $ST, "$ST\tmp", "$H\AppData\Local", "$H\AppData\Roaming", $Run | Out-Null
    Copy-Item -Force "$Bin\proxd.exe" "$ST\$N.exe"
    "BIN d=$D src=$Bin sha=$((Get-FileHash "$ST\$N.exe").Hash.Substring(0,16))"
    $ctl = "$Run\ctl.$D"; if (-not (Test-Path $ctl)) { Set-Content -NoNewline -Path $ctl -Value "mode=off`n" }
    $cmd = @"
@echo off
set HOME=$H
set USERPROFILE=$H
set LOCALAPPDATA=$H\AppData\Local
set APPDATA=$H\AppData\Roaming
set TEMP=$ST\tmp
set TMP=$ST\tmp
set PROXENOS_SPLICE_IMAGE_CTL=$ctl
set PROXENOS_SPLICE_PIPE=\\.\pipe\proxenos-hi-$D
set PROXENOS_SPLICE_HELPER_PIPE=\\.\pipe\proxenos-hi-helper
set PROXENOS_SKIP_BACKEND_DOCTOR=1
cd /d $Run
"$ST\$N.exe" --state-dir $ST --log-level info --backend memory >> "$Run\proxd.$D.log" 2>&1
"@
    Set-Content -Path "$Run\d$D.cmd" -Value $cmd -Encoding ascii
    $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($admin) {
      $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File $HI\runs\limited.ps1 -Cmd `"$Run\d$D.cmd`"" }
      "launcher admin=True wmi=$($r.ReturnValue)"
    } else {
      Start-Process -WindowStyle Hidden -FilePath cmd.exe -ArgumentList "/c `"$Run\d$D.cmd`"" | Out-Null
      "launcher admin=False"
    }
    $tc = "$Bin\proxenos-test-client.exe"
    for ($i = 0; $i -lt 120; $i++) {
      Start-Sleep 1
      & $tc --pipe "\\.\pipe\proxenos-hi-$D" open-session *> $null
      if ($LASTEXITCODE -eq 0) { break }
    }
    $ok = $LASTEXITCODE -eq 0
    "daemon $D pid=$((Mine).Id) up=$(if ($ok) {'yes'} else {'NO'}) after ${i}s"
  }
}
