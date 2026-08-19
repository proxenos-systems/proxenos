// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! OS-user resolution, used by the daemon to populate `OsUserInfo.username` /
//! `display_name` for newly verified peer connections. Two entry points, one
//! per identity shape: [`lookup_local_user`] by UID (Unix) and
//! [`lookup_local_user_by_sid`] by SID (Windows, R39). Each is a hard `None`
//! on the other platform, so the caller branches on what the peer carries
//! rather than on `cfg`.
//!
//! Lives in this crate (rather than `proxenos-kernel` or `proxenos-daemon`)
//! because the project README's `unsafe` allowlist permits it here:
//! `proxenos-ipc` already houses the `getpeereid` / `LOCAL_PEERPID` libc
//! calls in `peer.rs`. Co-locating the `getpwuid_r` call — and its Windows
//! twin, `LookupAccountSidW` — keeps every OS-identity site in one crate.

#[cfg(unix)]
use std::ffi::CStr;

/// Username + display-name pair for a local OS user.
#[derive(Debug, Clone)]
pub struct OsUserName {
    /// The login name (`pw_name`).
    pub username: String,
    /// First comma-separated field of `pw_gecos`. Falls back to
    /// `username` when the GECOS field is empty.
    pub display_name: String,
}

/// Resolve `uid` to its login name and display name via `getpwuid_r(3)`.
///
/// Returns `None` on `ENOENT` (no passwd entry), on any errno, or if the
/// returned strings are not valid UTF-8. The daemon synthesises a
/// fallback (e.g. `user-1000`) in that case rather than failing the
/// connection.
#[cfg(unix)]
pub fn lookup_local_user(uid: u32) -> Option<OsUserName> {
    // 4 KiB is large enough for any sane passwd row; if `getpwuid_r`
    // returns ERANGE we treat it the same as "not found".
    const BUF_LEN: usize = 4096;

    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0i8; BUF_LEN];
    let mut result: *mut libc::passwd = std::ptr::null_mut();

    // SAFETY: `getpwuid_r` writes the resolved entry into `pwd` and
    // string-pointer fields that index into `buf`. We pass valid,
    // appropriately-sized out-buffers we own; the function does not
    // retain them beyond the call. `result` is set to `&mut pwd` on
    // success and to NULL when there is no entry. Strings copied out
    // below are duplicated (`to_string()`) before `buf` and `pwd` go
    // out of scope, so the returned `OsUserName` outlives them safely.
    let rc = unsafe {
        libc::getpwuid_r(
            uid as libc::uid_t,
            &mut pwd,
            buf.as_mut_ptr() as *mut libc::c_char,
            BUF_LEN,
            &mut result,
        )
    };

    if rc != 0 || result.is_null() {
        return None;
    }

    // SAFETY: on success `pw_name` points into `buf` and is
    // NUL-terminated; the resulting `&CStr` borrows `buf`.
    let username = unsafe { CStr::from_ptr(pwd.pw_name) }
        .to_str()
        .ok()?
        .to_string();
    if username.is_empty() {
        return None;
    }

    let display_name = if pwd.pw_gecos.is_null() {
        username.clone()
    } else {
        // SAFETY: `pw_gecos`, when non-null, points into `buf` and is
        // NUL-terminated.
        let gecos = unsafe { CStr::from_ptr(pwd.pw_gecos) }
            .to_str()
            .unwrap_or("");
        let first_field = gecos.split(',').next().unwrap_or("").trim();
        if first_field.is_empty() {
            username.clone()
        } else {
            first_field.to_string()
        }
    };

    Some(OsUserName {
        username,
        display_name,
    })
}

/// Non-Unix fallback: there is no `getpwuid_r` analog and a named-pipe peer
/// carries no uid, so a uid on this platform is only ever the `0` placeholder.
/// Always `None`; the Windows path is [`lookup_local_user_by_sid`].
#[cfg(not(unix))]
pub fn lookup_local_user(_uid: u32) -> Option<OsUserName> {
    None
}

/// Resolve a Windows SID string to its account name and display name, via
/// `ConvertStringSidToSidW` + `LookupAccountSidW` (R39) — the `getpwuid_r`
/// analog for the transport that has SIDs instead of UIDs.
///
/// `username` is `DOMAIN\name` when the account is domain-qualified and
/// `name` when it is not; `display_name` is the same string (NT has no GECOS
/// field, and the friendly display name lives in a directory this must not
/// depend on). Returns `None` when the SID does not resolve — an account
/// deleted since it connected, or a SID from another machine — and the daemon
/// synthesises a fallback rather than failing the connection, exactly as the
/// Unix arm does on `ENOENT`.
#[cfg(windows)]
pub fn lookup_local_user_by_sid(sid: &str) -> Option<OsUserName> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
    use windows_sys::Win32::Security::{LookupAccountSidW, PSID, SID_NAME_USE};

    let wide: Vec<u16> = sid.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 buffer alive for the
    // call. On success the function LocalAlloc's a SID into `psid`, which we
    // own and free exactly once below; on failure it returns 0 and leaves
    // `psid` null.
    let mut psid: PSID = std::ptr::null_mut();
    let ok = unsafe { ConvertStringSidToSidW(wide.as_ptr(), &mut psid) };
    if ok == 0 || psid.is_null() {
        return None;
    }

    let mut name_len: u32 = 0;
    let mut domain_len: u32 = 0;
    let mut use_kind: SID_NAME_USE = 0;
    // SAFETY: the first call sizes both out-buffers; it is expected to fail
    // with ERROR_INSUFFICIENT_BUFFER and only the two lengths are written.
    unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            psid,
            std::ptr::null_mut(),
            &mut name_len,
            std::ptr::null_mut(),
            &mut domain_len,
            &mut use_kind,
        );
    }
    if name_len == 0 {
        // SAFETY: `psid` was LocalAlloc'd by ConvertStringSidToSidW above.
        unsafe { LocalFree(psid.cast()) };
        return None;
    }

    let mut name = vec![0u16; name_len as usize];
    let mut domain = vec![0u16; domain_len.max(1) as usize];
    // SAFETY: both buffers are sized by the call above and owned here; `psid`
    // is still valid. A zero (FALSE) return signals failure.
    let ok = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            psid,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut use_kind,
        )
    };
    // SAFETY: `psid` was LocalAlloc'd by ConvertStringSidToSidW and is freed
    // exactly once here; nothing below reads it.
    unsafe { LocalFree(psid.cast()) };
    if ok == 0 {
        return None;
    }

    let name = String::from_utf16_lossy(&name[..name_len as usize]);
    if name.is_empty() {
        return None;
    }
    let domain = String::from_utf16_lossy(&domain[..domain_len as usize]);
    let qualified = if domain.is_empty() {
        name
    } else {
        format!("{domain}\\{name}")
    };
    Some(OsUserName {
        display_name: qualified.clone(),
        username: qualified,
    })
}

/// Non-Windows fallback: SIDs exist only on Windows, and no peer on any other
/// transport carries one. Always `None`, so the caller's Unix branch is the
/// live one there.
#[cfg(not(windows))]
pub fn lookup_local_user_by_sid(_sid: &str) -> Option<OsUserName> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn lookup_current_uid_returns_some_or_none_without_panic() {
        // Best-effort: most environments have a passwd entry for the
        // current UID, but some hardened CI containers do not. We
        // assert the call doesn't panic and, if it does succeed, that
        // the username is non-empty.
        let uid = rustix::process::getuid().as_raw();
        if let Some(name) = lookup_local_user(uid) {
            assert!(
                !name.username.is_empty(),
                "username for uid {uid} was empty"
            );
            assert!(
                !name.display_name.is_empty(),
                "display_name for uid {uid} was empty"
            );
        }
    }

    #[test]
    fn lookup_unlikely_uid_returns_none() {
        // 99_999_999 sits above Linux's standard `nobody` (65534) and
        // far below macOS's `nobody` at u32::MAX - 1, with no standard
        // allocation in this range on either OS — so we expect None
        // rather than a panic or a bogus entry. (u32::MAX - 1 itself
        // is unsafe to use here: it maps to `nobody` on macOS.)
        let result = lookup_local_user(99_999_999);
        assert!(result.is_none(), "expected None, got {result:?}");
    }
}
