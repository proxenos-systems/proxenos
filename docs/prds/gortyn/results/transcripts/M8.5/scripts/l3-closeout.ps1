# gortyn/8.5 L3 close-out on mjolnir (OPERATOR-run, elevated over ssh; operator ruling 2026-10-22):
# revoke the host door's armed capability pair (the door then refuses every request while
# ssh_agent_forward_seat stays configured until the next seat update), and drop the two
# bundle-folder Defender exclusions (the seat-bin ones stay). The serve config stays. ASCII-only.
$R = 'C:\Users\Public\proxenos-8.5-L3'; $base = 'C:\Users\dustin\proxenos-seat'
$tc = "$base\bin\proxenos-test-client.exe"; $sd = "$base\state"; $log = "$R\l3-closeout.log"
function Say($m) { $m | Tee-Object -FilePath $log -Append }
Say "===== l3 close-out utc=$((Get-Date).ToUniversalTime().ToString('o')) whoami=$(whoami)"
foreach ($id in '38912243-ea04-4919-a3c1-9c13346956a6', '76b89dfb-a924-4ac3-9759-c1b388ed7d8a') {
  Say "--- revoke $id"; Say (& $tc --state-dir $sd cap revoke $id --reason 'gortyn-8.5 L3 done' 2>&1 | Out-String); Say "rc=$LASTEXITCODE"
  Say (& $tc --state-dir $sd cap get $id 2>&1 | Out-String)
}
Say "--- Defender: remove the bundle-folder exclusions"
Say (& powershell -NoProfile -ExecutionPolicy Bypass -File "$R\defender-exclude.ps1" remove-bundle 2>&1 | Out-String)
Say "done utc=$((Get-Date).ToUniversalTime().ToString('o'))"
