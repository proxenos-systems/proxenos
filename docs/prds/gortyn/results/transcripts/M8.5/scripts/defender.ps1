# READ-ONLY: Defender's view of the L3 bundle and the seat bin.
"== utc $((Get-Date).ToUniversalTime().ToString('o'))"
"== signatures"; Get-MpComputerStatus | Format-List AntivirusSignatureVersion,AntivirusSignatureLastUpdated,RealTimeProtectionEnabled | Out-String
"== detections"; Get-MpThreatDetection | Sort-Object InitialDetectionTime -Descending | Select-Object -First 10 | Format-List InitialDetectionTime,ThreatID,ActionSuccess,Resources | Out-String -Width 300
"== threats"; Get-MpThreat | Format-List ThreatID,ThreatName,SeverityID,IsActive,DidThreatExecute | Out-String -Width 300
"== exclusions (count only)"; $p = Get-MpPreference; "paths=$(@($p.ExclusionPath).Count) procs=$(@($p.ExclusionProcess).Count)"
foreach ($d in 'C:\Users\Public\proxenos-8.5-L3\bundle','C:\Users\dustin\proxenos-seat\bin') {
  "== $d"; Get-ChildItem $d -File | ForEach-Object { $h = try { (Get-FileHash $_.FullName -ErrorAction Stop).Hash.ToLower().Substring(0,16) } catch { 'UNREADABLE' }; "{0,-30} {1,10} {2}" -f $_.Name, $_.Length, $h } }
