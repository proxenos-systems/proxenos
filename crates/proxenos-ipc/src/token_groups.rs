// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Whether this process's token holds a group, ENABLED (gortyn/phase-8 code
//! security review, W3): the daemon's startup refuses `[mesh] serve_ssh_agent` on
//! a network logon, which a token marks with the enabled `NETWORK` group
//! (`S-1-5-2`). Windows-only beside the crate's other Win32 FFI.

use std::io;

use windows_sys::Win32::Foundation::{BOOL, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows_sys::Win32::Security::{CheckTokenMembership, PSID};

/// `NT AUTHORITY\NETWORK`: present and enabled in the token of a process
/// started from a network logon (an SSH session, for one).
pub const NETWORK_LOGON_SID: &str = "S-1-5-2";

/// True iff the calling thread's effective token (the process token, at
/// startup) holds `sid` as an ENABLED group — `CheckTokenMembership`'s answer,
/// which a deny-only group fails. The test instrument at the daemon's
/// `agent/upstream_tests.rs` reads the same fact through `whoami /groups`.
pub fn current_token_has_enabled_group(sid: &str) -> io::Result<bool> {
    let wide: Vec<u16> = sid.encode_utf16().chain(std::iter::once(0)).collect();
    let mut psid: PSID = std::ptr::null_mut();
    // SAFETY: `wide` is a NUL-terminated UTF-16 buffer alive for the call; on
    // success `psid` receives a LocalAlloc'd SID, freed exactly once below on
    // every path past this check. BOOL + GetLastError idiom.
    let ok = unsafe { ConvertStringSidToSidW(wide.as_ptr(), &mut psid) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut member: BOOL = 0;
    // SAFETY: a null token handle asks about the calling thread's effective
    // token (CheckTokenMembership duplicates the primary token when the
    // thread is not impersonating); `psid` is the valid SID converted above;
    // `member` is a writable local. The error is captured before the free can
    // touch the thread's last-error value.
    let ok = unsafe { CheckTokenMembership(std::ptr::null_mut(), psid, &mut member) };
    let result = if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(member != 0)
    };
    // SAFETY: `psid` was LocalAlloc'd by ConvertStringSidToSidW and is freed
    // exactly once here.
    unsafe {
        LocalFree(psid);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The read answers both ways for groups whose membership is certain:
    /// every token holds Everyone, enabled; none holds an unassigned SID.
    #[test]
    fn the_read_answers_for_a_held_and_an_unheld_group() {
        assert!(
            current_token_has_enabled_group("S-1-1-0").unwrap(),
            "Everyone"
        );
        assert!(
            !current_token_has_enabled_group("S-1-5-21-1-2-3-4242").unwrap(),
            "an unassigned SID"
        );
        assert!(current_token_has_enabled_group("not a sid").is_err());
    }
}
