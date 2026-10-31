$ErrorActionPreference = 'Continue'
"== date"; Get-Date -Format o
"== seat proxd"; Get-Process proxd -ErrorAction SilentlyContinue | Select-Object Id, StartTime, Path | Format-Table -AutoSize | Out-String -Width 200
"== listeners (proxd)"; $p = (Get-Process proxd -ErrorAction SilentlyContinue).Id; if ($p) { Get-NetTCPConnection -State Listen -OwningProcess $p -ErrorAction SilentlyContinue | Select-Object LocalAddress, LocalPort, OwningProcess | Format-Table -AutoSize | Out-String }
"== all listeners"; Get-NetTCPConnection -State Listen | Select-Object LocalAddress, LocalPort, OwningProcess | Sort-Object LocalPort | Format-Table -AutoSize | Out-String
"== folder"; Test-Path C:\Users\Public\proxenos-audit-attribution
"== toolchains"; & rustup toolchain list
"== targets 1.98.0"; & rustup target list --installed --toolchain 1.98.0
"== panoptest"; & C:\Users\Dustin\.cargo\bin\panoptest.exe --version
"== git"; & git --version
"== tar"; & tar --version
"== free mem GB"; [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory/1MB,1)
