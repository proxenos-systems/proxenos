// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Resolve the current process's user SID (v1.0/phase-12 M12.5b).
//!
//! The privilege split needs the per-user daemon's own SID in two SDDLs: the
//! control HvSocket service's `BindSecurityDescriptor` (so the daemon can bind the
//! listener — the slice-A E1 finding) and the helper pipe's ACL (so the daemon can
//! connect to the helper). The daemon's user SID is enabled in its token whether
//! it runs elevated or per-user (elevation only *adds* the Administrators group),
//! so granting it covers both postures and retires the elevated-admin `BA` seam.

use std::io;

/// The current process token's user SID as a string (e.g. `S-1-5-21-…`).
pub fn current_user_sid() -> io::Result<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    // SAFETY: a standard Win32 token query. Open the current-process token for
    // query; size then fetch its `TokenUser` info; convert the SID to a string;
    // free the converted string, and close the token. Each handle/allocation is
    // released exactly once, and every pointer handed to the API is either valid
    // for the call or a correctly-sized buffer.
    unsafe {
        let mut token: windows_sys::Win32::Foundation::HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = current_user_sid_for_token(token);
        CloseHandle(token);
        result
    }
}

/// Inner: read the `TokenUser` SID from an opened token and stringify it.
///
/// # Safety
/// `token` must be a valid token handle opened with `TOKEN_QUERY`.
unsafe fn current_user_sid_for_token(
    token: windows_sys::Win32::Foundation::HANDLE,
) -> io::Result<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_USER, TokenUser};

    unsafe {
        let mut len: u32 = 0;
        // First call sizes the buffer (returns 0 + ERROR_INSUFFICIENT_BUFFER).
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u8; len as usize];
        if GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut wstr: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(token_user.User.Sid, &mut wstr) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut n = 0usize;
        while *wstr.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(wstr, n));
        LocalFree(wstr.cast());
        Ok(sid)
    }
}
