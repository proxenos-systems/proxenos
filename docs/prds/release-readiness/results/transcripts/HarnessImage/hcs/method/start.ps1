# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# start.ps1 -Name <run name> -Script <C:/... phase .sh>: run a phase script in git-bash UNELEVATED and
# DETACHED (WMI -> limited.ps1), so it survives the ssh session. Log: runs\<name>.out.
param([Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][string]$Script)
$HI = "C:\Users\Public\proxenos-hi"
New-Item -ItemType Directory -Force "$HI\state\bh" | Out-Null
$cmd = @"
@echo off
set HOME=$HI\state\bh
set MSYS_NO_PATHCONV=1
"C:\Program Files\Git\bin\bash.exe" --noprofile --norc $Script > "$HI\runs\$Name.out" 2>&1
echo EXIT %ERRORLEVEL% >> "$HI\runs\$Name.out"
"@
Set-Content -Path "$HI\runs\$Name.cmd" -Value $cmd -Encoding ascii
$r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File $HI\runs\limited.ps1 -Cmd `"$HI\runs\$Name.cmd`"" }
"started $Name wmi=$($r.ReturnValue) launcher=$($r.ProcessId)"
