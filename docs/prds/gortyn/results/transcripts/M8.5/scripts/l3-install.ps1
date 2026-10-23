# gortyn/8.5 L3 step 1 on mjolnir (OPERATOR-run; the seat dir is written only here, under the
# operator's words on the L3 card): the phase-8 head bundle becomes the seat binary, and the seat
# config gains the three L3 lines. Never back to 0.29.0's store-refusing bundle. ASCII-only.
#   ssh_agent_socket       = '\\.\pipe\openssh-ssh-agent'   (top level: the pipe upstream, 8.1/8.2)
#   ssh_agent_forward_seat = '<mac-dev uuid>'               (top level: the host pipe door's peer, 8.3)
#   [mesh] serve_agent     = true                           (serve proxenos/agent/1, 8.2)
$ErrorActionPreference = 'Stop'
$R = 'C:\Users\Public\proxenos-8.5-L3'; $B = "$R\bundle"; $base = 'C:\Users\dustin\proxenos-seat'
$cfg = "$base\state\config.toml"; $log = "$R\l3-install.log"; $mac = '47a22b92-ecae-4dfc-8e0b-028ea98c47c9'
function Say($m) { $m | Tee-Object -FilePath $log -Append }
$esc = [char]27
function Stamp($line) { $t = [datetime]::MinValue; [void][datetime]::TryParse(($line -split '\s+')[0], [ref]$t); $t.ToUniversalTime() }
$t0 = (Get-Date).ToUniversalTime()
Say "===== l3 install utc=$($t0.ToString('o')) whoami=$(whoami)"

# 1. The bundle, verified against its own SHA256SUMS and pinned to the reviewed head.
$sums = Get-Content "$B\SHA256SUMS" | Where-Object { $_ -match '\S' }
foreach ($l in $sums) {
  $h, $n = ($l -split '\s+\*?', 2); $n = $n.TrimStart('*').Trim()
  # a missing file is an ABORT, never a skip: a skip would leave a mixed bin (Defender removed two once)
  if (-not (Test-Path "$B\$n")) { Say "ABORT: $n is listed in SHA256SUMS but missing from the bundle"; exit 3 }
  $got = try { (Get-FileHash "$B\$n" -ErrorAction Stop).Hash.ToLower() } catch { Say "ABORT: $n unreadable: $($_.Exception.Message)"; exit 3 }
  if ($got -ne $h.ToLower()) { Say "ABORT: $n is $got, SHA256SUMS says $h"; exit 3 }
}
$m = Get-Content "$B\manifest.json" -Raw | ConvertFrom-Json
if (-not $m.git_sha_full.StartsWith('8d58fade')) { Say "ABORT: manifest git_sha_full is $($m.git_sha_full)"; exit 3 }
Say "bundle verified: $($sums.Count) sums, git_sha_full=$($m.git_sha_full)"

# 2. The config, copied aside (my folder) before any edit; the edit keeps the file's DACL.
$before = "$R\config.toml.before-$($t0.ToString('yyyyMMddTHHmmssZ'))"
Copy-Item $cfg $before
$text = [IO.File]::ReadAllText($cfg).Replace("`r`n", "`n")
if ($text -match '(?m)^\s*(ssh_agent_socket|ssh_agent_forward_seat|serve_agent)\s*=') { Say "ABORT: an L3 key is already in config.toml"; exit 3 }
$i = $text.IndexOf("`n[mesh]`n")
if ($i -lt 0) { Say "ABORT: no [mesh] table"; exit 3 }
$top = "# gortyn/8.5 L3 ($($t0.ToString('yyyy-MM-dd'))): the pipe upstream and the host door's peer.`nssh_agent_socket = '\\.\pipe\openssh-ssh-agent'`nssh_agent_forward_seat = '$mac'`n"
$text = $text.Substring(0, $i + 1) + $top + "`n[mesh]`nserve_agent = true`n" + $text.Substring($i + 8)

# 3. Stop ONLY the seat (its task loop, then its proxd); llama is left running.
Stop-ScheduledTask -TaskName proxenos-seat
Get-CimInstance Win32_Process -Filter "Name='proxd.exe'" | Where-Object { $_.ExecutablePath -like "$base\bin\*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Start-Sleep -Seconds 2
if (Get-CimInstance Win32_Process -Filter "Name='proxd.exe'" | Where-Object { $_.ExecutablePath -like "$base\bin\*" }) { Say "ABORT: proxd still running"; exit 3 }
Say "seat stopped"

# 4. The running bin copied aside first (the a290d7e6 branch bundle has expired: this is the only
#    copy, and the fallback l3-rollback.ps1 restores), then the new binaries copied over (never
#    moved), then the config written in place.
$keep = "$R\bin-before-$($t0.ToString('yyyyMMddTHHmmssZ'))"
Copy-Item "$base\bin" $keep -Recurse
foreach ($n in Get-ChildItem $keep -File) {
  if ((Get-FileHash $n.FullName).Hash -ne (Get-FileHash "$base\bin\$($n.Name)").Hash) { Say "ABORT: the copy of $($n.Name) differs"; exit 3 }
}
Say "kept the running bin: $keep ($((Get-ChildItem $keep -File).Count) files, proxd $((Get-FileHash "$keep\proxd.exe").Hash.ToLower().Substring(0,16)))"
"$keep" | Set-Content "$R\last-bin-before.txt"; "$before" | Set-Content "$R\last-config-before.txt"
foreach ($n in 'proxd.exe','proxenos-ssh.exe','proxenos-test-client.exe','proxenos-hcs-helper.exe','manifest.json','sbom.spdx.json','SHA256SUMS','selfhost') {
  if (Test-Path "$B\$n") { Copy-Item "$B\$n" "$base\bin\$n" -Force }
}
[IO.File]::WriteAllText($cfg, $text, (New-Object System.Text.UTF8Encoding $false))
Say "bin replaced; config: +ssh_agent_socket +ssh_agent_forward_seat (top), +serve_agent under [mesh]; was saved to $before"
Say (& "$base\bin\proxd.exe" --version 2>&1)

# 5. Start, and wait for the ready line written after the start.
$start = (Get-Date).ToUniversalTime()
Start-ScheduledTask -TaskName proxenos-seat
$ready = $null
for ($k = 0; $k -lt 120 -and -not $ready; $k++) {
  Start-Sleep -Seconds 1
  $tail = Get-Content "$base\proxd.log" -Tail 400 | ForEach-Object { $_ -replace "$esc\[[0-9;]*m", '' }
  $ready = $tail | Where-Object { $_ -match 'proxd: ready' -and (Stamp $_) -ge $start } | Select-Object -First 1
}
if (-not $ready) { Say "NOT READY after 120 s: the log tail follows"; $tail | Select-Object -Last 25 | ForEach-Object { Say $_ }; exit 4 }
$tail | Where-Object { (Stamp $_) -ge $start -and $_ -match 'WARN|ERROR|serve_agent|ready|mesh_started|forward' } | ForEach-Object { Say $_ }
Say "ready; utc=$((Get-Date).ToUniversalTime().ToString('o'))"
