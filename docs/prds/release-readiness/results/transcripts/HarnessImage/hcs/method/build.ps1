# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# build.ps1 -Src <dir under src\> [-Guest <archive>]: release build of proxd, the test client and the helper.
param([Parameter(Mandatory)][string]$Src, [string]$Guest = "")
$ErrorActionPreference = "Continue"
$HI = "C:\Users\Public\proxenos-hi"
$env:CARGO_TARGET_DIR = "$HI\target"
if ($Guest) { $env:PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE = $Guest }
$log = "$HI\runs\build-$(Split-Path $Src -Leaf)-$(Get-Date -Format yyyyMMddTHHmmss).log"
Set-Location "$HI\src\$Src"
"BUILD src=$Src guest=$Guest log=$log" | Tee-Object -FilePath $log
cargo build --release -p proxenos-daemon -p proxenos-test-client -p proxenos-hcs-helper *>> $log
"BUILD rc=$LASTEXITCODE" | Tee-Object -FilePath $log -Append
Get-Content $log -Tail 25
