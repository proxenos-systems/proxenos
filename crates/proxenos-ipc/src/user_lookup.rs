// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! OS-user resolution by UID, used by the daemon to populate
//! `OsUserInfo.username` / `display_name` for newly verified peer
//! connections.
//!
//! Lives in this crate (rather than `proxenos-kernel` or `proxenos-daemon`)
//! because the project README's `unsafe` allowlist permits it here:
//! `proxenos-ipc` already houses the `getpeereid` / `LOCAL_PEERPID` libc
//! calls in `peer.rs`. Co-locating the `getpwuid_r` call keeps every
//! libc-touching site in one crate.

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

/// Non-Unix fallback: there is no `getpwuid_r` analog, and the daemon
/// already synthesises a fallback name from the peer id (the named-pipe
/// peer carries no uid). Always `None`, so the daemon uses that path.
#[cfg(not(unix))]
pub fn lookup_local_user(_uid: u32) -> Option<OsUserName> {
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
