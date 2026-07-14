# win-custody-probe.ps1 -- Windows Credential Manager custody probe (byzantion/7.2)
#
# Probes the wincred surface exactly the way keyring 3's windows-native store
# uses it (CRED_TYPE_GENERIC, CRED_PERSIST_ENTERPRISE, target "{account}.{service}"),
# so a PASS/FAIL here predicts what proxd's KeyringBackend will see in the same
# session type. Two jobs:
#
#   1. The DPAPI session-type matrix (PRD 7.2 step 1): key-based SSH logons
#      cannot unlock the user's DPAPI master key, so vault ops may fail in
#      exactly the session type the dev loop uses. Run "-Mode probe" in each
#      session type and record the result. From the Mac (the script rides the
#      synced tree; parameters need a real -File invocation, win-pwsh -f
#      cannot pass them):
#
#        tools/fleet/win-pwsh -c 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File <repo>\tools\fleet\win-custody-probe.ps1 -Mode probe'
#
#   2. The per-user custody proof (future/0036 item 3): single ops against a
#      named target, run as a second local user / SYSTEM via schtasks. Reads
#      of another user's credential MUST fail (per-user vault isolation).
#
#        powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File win-custody-probe.ps1 -Mode read -Target "cred-<ref>.proxenos"
#
# ASCII-only by convention (see tools/fleet/README.md). Exit 0 = the requested
# operation(s) succeeded; exit 1 = any failure (Win32 codes in the output).
# A read never prints secret bytes: length + SHA-256 prefix only.
# All output via Write-Host (console stream) so return values never mix into it.

param(
    [string]$Mode = '',

    # Required for write/read/delete; optional override for probe.
    [string]$Target = '',

    # Blob written by probe/write. Never printed back verbatim.
    [string]$Secret = 'proxenos-custody-probe-secret'
)

$ErrorActionPreference = 'Stop'

if (@('probe', 'write', 'read', 'delete') -notcontains $Mode) {
    Write-Host "usage: -Mode probe|write|read|delete [-Target <name>] [-Secret <value>]"
    exit 2
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public class ProxenosCred
{
    public const uint CRED_TYPE_GENERIC = 1;
    public const uint CRED_PERSIST_ENTERPRISE = 3;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct CREDENTIAL
    {
        public uint Flags;
        public uint Type;
        public IntPtr TargetName;
        public IntPtr Comment;
        public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
        public uint CredentialBlobSize;
        public IntPtr CredentialBlob;
        public uint Persist;
        public uint AttributeCount;
        public IntPtr Attributes;
        public IntPtr TargetAlias;
        public IntPtr UserName;
    }

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CredWriteW(ref CREDENTIAL credential, uint flags);

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CredReadW(string target, uint type, uint flags, out IntPtr credential);

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CredDeleteW(string target, uint type, uint flags);

    [DllImport("advapi32.dll")]
    private static extern void CredFree(IntPtr buffer);

    // Filled by the last successful Read().
    public static string LastUserName;
    public static uint LastPersist;
    public static byte[] LastBlob;

    // Each op returns 0 on success, else the Win32 error code.

    public static int Write(string target, string user, byte[] blob)
    {
        CREDENTIAL c = new CREDENTIAL();
        c.Type = CRED_TYPE_GENERIC;
        c.Persist = CRED_PERSIST_ENTERPRISE;
        c.TargetName = Marshal.StringToCoTaskMemUni(target);
        c.Comment = Marshal.StringToCoTaskMemUni("proxenos custody probe");
        c.UserName = Marshal.StringToCoTaskMemUni(user);
        c.CredentialBlobSize = (uint)blob.Length;
        c.CredentialBlob = Marshal.AllocCoTaskMem(blob.Length);
        Marshal.Copy(blob, 0, c.CredentialBlob, blob.Length);
        bool ok = CredWriteW(ref c, 0);
        int err = ok ? 0 : Marshal.GetLastWin32Error();
        Marshal.FreeCoTaskMem(c.TargetName);
        Marshal.FreeCoTaskMem(c.Comment);
        Marshal.FreeCoTaskMem(c.UserName);
        Marshal.FreeCoTaskMem(c.CredentialBlob);
        return err;
    }

    public static int Read(string target)
    {
        IntPtr p;
        if (!CredReadW(target, CRED_TYPE_GENERIC, 0, out p))
        {
            return Marshal.GetLastWin32Error();
        }
        try
        {
            CREDENTIAL c = (CREDENTIAL)Marshal.PtrToStructure(p, typeof(CREDENTIAL));
            LastUserName = c.UserName == IntPtr.Zero ? "" : Marshal.PtrToStringUni(c.UserName);
            LastPersist = c.Persist;
            LastBlob = new byte[c.CredentialBlobSize];
            if (c.CredentialBlobSize > 0)
            {
                Marshal.Copy(c.CredentialBlob, LastBlob, 0, (int)c.CredentialBlobSize);
            }
            return 0;
        }
        finally
        {
            CredFree(p);
        }
    }

    public static int Delete(string target)
    {
        bool ok = CredDeleteW(target, CRED_TYPE_GENERIC, 0);
        return ok ? 0 : Marshal.GetLastWin32Error();
    }
}
'@

function Win32Message([int]$Code) {
    if ($Code -eq 0) { return 'OK' }
    $msg = (New-Object System.ComponentModel.Win32Exception($Code)).Message
    return ('code {0}: {1}' -f $Code, $msg)
}

function PersistName([uint32]$P) {
    switch ($P) {
        1 { return 'SESSION(1)' }
        2 { return 'LOCAL_MACHINE(2)' }
        3 { return 'ENTERPRISE(3)' }
        default { return ('UNKNOWN({0})' -f $P) }
    }
}

function BlobDigestPrefix([byte[]]$Blob) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $hex = -join ($sha.ComputeHash($Blob) | ForEach-Object { $_.ToString('x2') })
    return $hex.Substring(0, 16)
}

# --- session context (goes verbatim into the matrix / proof transcripts) ---
$sessionName = if ($env:SESSIONNAME) { $env:SESSIONNAME } else { '(none)' }
Write-Host ('host={0} time={1}' -f $env:COMPUTERNAME, (Get-Date -Format 'yyyy-MM-ddTHH:mm:ssK'))
Write-Host ('user={0} sid={1}' -f (whoami), ((whoami /user /fo csv | ConvertFrom-Csv).SID))
Write-Host ('session_id={0} session_name={1} interactive={2}' -f `
    (Get-Process -Id $PID).SessionId, $sessionName, [Environment]::UserInteractive)

$script:failures = 0

# Prints the op verdict (console stream), returns success as a bool.
function Report([string]$Op, [int]$Code) {
    $verdict = if ($Code -eq 0) { 'PASS' } else { 'FAIL' }
    Write-Host ('{0} {1}: {2}' -f $Op.ToUpper(), $verdict, (Win32Message $Code))
    if ($Code -ne 0) { $script:failures++ }
    return ($Code -eq 0)
}

$blob = [System.Text.Encoding]::UTF8.GetBytes($Secret)

switch ($Mode) {
    'probe' {
        # Mirrors keyring's "{account}.{service}" target order, test service.
        if (-not $Target) { $Target = 'custody-probe.proxenos-test' }
        Write-Host ('mode=probe target={0}' -f $Target)

        $wrote = Report 'write' ([ProxenosCred]::Write($Target, 'custody-probe', $blob))
        if ($wrote) {
            if ((Report 'read' ([ProxenosCred]::Read($Target)))) {
                $roundTrip = ([System.Convert]::ToBase64String([ProxenosCred]::LastBlob) -eq
                    [System.Convert]::ToBase64String($blob))
                Write-Host ('  persist={0} user={1} blob_round_trip={2}' -f `
                    (PersistName ([ProxenosCred]::LastPersist)), [ProxenosCred]::LastUserName, $roundTrip)
                if (-not $roundTrip) { $script:failures++ }
            }
            # Always attempt cleanup once the write landed.
            $null = Report 'delete' ([ProxenosCred]::Delete($Target))
        }

        if ($script:failures -eq 0) {
            Write-Host 'RESULT: PASS (this session type is DPAPI/vault-capable)'
        } else {
            Write-Host 'RESULT: FAIL (this session type cannot use the per-user vault)'
        }
    }
    'write' {
        if (-not $Target) { Write-Host 'ERROR: -Target is required for -Mode write'; exit 2 }
        Write-Host ('mode=write target={0}' -f $Target)
        $null = Report 'write' ([ProxenosCred]::Write($Target, 'custody-probe', $blob))
    }
    'read' {
        if (-not $Target) { Write-Host 'ERROR: -Target is required for -Mode read'; exit 2 }
        Write-Host ('mode=read target={0}' -f $Target)
        if ((Report 'read' ([ProxenosCred]::Read($Target)))) {
            # Never echo secret bytes; length + digest prefix is enough evidence.
            Write-Host ('  persist={0} user={1} blob_len={2} blob_sha256_16={3}' -f `
                (PersistName ([ProxenosCred]::LastPersist)), [ProxenosCred]::LastUserName, `
                [ProxenosCred]::LastBlob.Length, (BlobDigestPrefix ([ProxenosCred]::LastBlob)))
        }
    }
    'delete' {
        if (-not $Target) { Write-Host 'ERROR: -Target is required for -Mode delete'; exit 2 }
        Write-Host ('mode=delete target={0}' -f $Target)
        $null = Report 'delete' ([ProxenosCred]::Delete($Target))
    }
}

if ($script:failures -gt 0) { exit 1 } else { exit 0 }
