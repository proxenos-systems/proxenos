# Inline (-c) command whose output is appended to 03-peek.txt after a-peek.ps1's own output.
Get-Content C:\Users\dustin\proxenos-seat\seat-starts.log -Tail 12; (Get-Item C:\Users\dustin\proxenos-seat\seat-starts.log).LastWriteTimeUtc.ToString("o")
