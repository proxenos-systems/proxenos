# gortyn/8.5 L3 arm (3) on mjolnir (OPERATOR-run): ssh <odin-dev uuid>.mesh through mjolnir's host
# pipe door; the door lists the peer's covered keys (record (c)), the signature is made at mac-dev,
# odin-dev admits by record (d). Writes: the owner's AgentForward capability (the seat's store) and a
# scratch HOME in C:\Users\Public\proxenos-8.5-L3\home (mjolnir's own ~\.ssh is never touched). ASCII-only.
$ErrorActionPreference = 'Continue'
$R = 'C:\Users\Public\proxenos-8.5-L3'; $base = 'C:\Users\dustin\proxenos-seat'
$tc = "$base\bin\proxenos-test-client.exe"; $sd = "$base\state"; $log = "$R\arm3.log"
$mac = '47a22b92-ecae-4dfc-8e0b-028ea98c47c9'; $odin = 'c41d6486-5f89-4b3e-9e51-357baef8e1da'
function Say($m) { $m | Tee-Object -FilePath $log -Append }
Say "===== arm3 utc=$((Get-Date).ToUniversalTime().ToString('o')) whoami=$(whoami)"
Say "--- 1. arm the door for mac-dev (owner capability)"
Say (& $tc --state-dir $sd cap arm-agent-forward $mac 2>&1 | Out-String); Say "arm rc=$LASTEXITCODE"
Say "--- 2. enable --identity-agent into the scratch HOME"
New-Item -ItemType Directory -Force "$R\home" | Out-Null
$env:HOME = "$R\home"
Say (& "$base\bin\proxenos-ssh.exe" enable --identity-agent 2>&1 | Out-String); Say "enable rc=$LASTEXITCODE"
$inc = "$R\home\.ssh\config.d\proxenos"
Say "--- 3. stock ssh-add -l at the door (expect mac-dev's covered key SHA256:17bkgg...vVw)"
$env:SSH_AUTH_SOCK = '\\.\pipe\proxenos-agent'
Say (& ssh-add.exe -l 2>&1 | Out-String); Say "ssh-add rc=$LASTEXITCODE"
Remove-Item Env:\SSH_AUTH_SOCK
Say "--- 4. ssh dustin@$odin.mesh (expect odin-dev's hostname)"
Say (& ssh.exe -F $inc -o BatchMode=yes -o ConnectTimeout=20 "dustin@$odin.mesh" 'hostname; date -u +%FT%TZ' 2>&1 | Out-String); Say "ssh rc=$LASTEXITCODE"
Say "done utc=$((Get-Date).ToUniversalTime().ToString('o'))"
