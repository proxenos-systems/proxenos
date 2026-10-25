# gortyn/8.5 L3 (OPERATOR-run, elevated over ssh): Defender exclusions for the four exact exe paths
# Defender's ML detection removed on 2026-10-22 (Trojan:Win32/Bearfoos.B!ml; owed/t9/05).
#   defender-exclude.ps1 add | remove-bundle | remove-all
param([Parameter(Mandatory)][ValidateSet('add','remove-bundle','remove-all')]$Mode)
$bundle = 'C:\Users\Public\proxenos-8.5-L3\bundle'; $bin = 'C:\Users\dustin\proxenos-seat\bin'
$b = "$bundle\proxenos-ssh.exe", "$bundle\proxenos-hcs-helper.exe"
$s = "$bin\proxenos-ssh.exe", "$bin\proxenos-hcs-helper.exe"
switch ($Mode) {
  'add'           { Add-MpPreference -ExclusionPath ($b + $s) }
  'remove-bundle' { Remove-MpPreference -ExclusionPath $b }
  'remove-all'    { Remove-MpPreference -ExclusionPath ($b + $s) }
}
"$Mode done $((Get-Date).ToUniversalTime().ToString('o'))"; "exclusion paths now:"; (Get-MpPreference).ExclusionPath
