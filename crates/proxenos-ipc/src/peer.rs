// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Peer-credential primitives.
//!
//! [`PeerInfo`] is the type the daemon sees after a successful UID check.
//! [`verify_uid`] is a pure function so the rejection logic is unit-testable
//! without a socket. The platform-specific `read_peer_info` calls live behind
//! `cfg(target_os = ...)` and use `rustix` on Linux (`SO_PEERCRED`) and `libc`
//! on macOS (`getpeereid` + best-effort `LOCAL_PEERPID`).

use crate::error::IpcError;
use std::io;

/// Verified credentials for a connected peer.
#[derive(Debug, Clone, Copy)]
pub struct PeerInfo {
    /// Peer's user ID, verified against the daemon's own UID before the
    /// connection is yielded by the listener.
    ///
    /// **Vsock peers** (4.5b): the VSOCK socket family carries no UID
    /// concept; vsock connections set this field to `0` as a
    /// placeholder. Authorization for vsock peers happens via the
    /// `SandboxControlHello` nonce check, not via UID. Callers that
    /// branch on `uid` for security decisions MUST first check
    /// `cid.is_some()` to avoid mistaking a vsock peer for the
    /// daemon's own UID-0 process.
    pub uid: u32,

    /// Peer's process ID when the OS makes it available. Linux UDS
    /// always populates this via `SO_PEERCRED`; macOS UDS does so
    /// best-effort via `LOCAL_PEERPID` and reports `None` on errno.
    /// Vsock connections (4.5b) always set `None` — the vsock socket
    /// family does not expose a peer PID.
    pub pid: Option<i32>,

    /// Peer's vsock CID (4.5b). `Some` for connections accepted on a
    /// vsock listener; `None` for UDS connections. Used by
    /// `NativeMacOsVmBackend::accept_control_handshake` to identify
    /// the connecting AVF guest VM via
    /// `Attribution::lookup_vsock(cid)`.
    pub cid: Option<u32>,
}

/// Compares two UIDs. Pure; not the syscall path.
pub(crate) fn verify_uid(peer: u32, daemon: u32) -> Result<(), IpcError> {
    if peer == daemon {
        Ok(())
    } else {
        Err(IpcError::PeerCred(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("peer uid {peer} does not match daemon uid {daemon}"),
        )))
    }
}

/// Read the connected peer's credentials from a UDS stream.
///
/// Linux reads `SO_PEERCRED` via `rustix`; macOS reads `getpeereid`
/// plus best-effort `LOCAL_PEERPID` via `libc`. The daemon's IPC
/// listener uses this for UID verification; the egress proxy
/// (v1.0/phase-3) uses the returned `pid` to attribute a connection to
/// its originating sandbox via [`crate`]-external `Attribution`.
#[cfg(target_os = "linux")]
pub fn read_peer_info(stream: &tokio::net::UnixStream) -> Result<PeerInfo, IpcError> {
    use std::os::fd::AsFd;
    let ucred = rustix::net::sockopt::socket_peercred(stream.as_fd())
        .map_err(|e| IpcError::PeerCred(io::Error::from(e)))?;
    Ok(PeerInfo {
        uid: ucred.uid.as_raw(),
        pid: Some(ucred.pid.as_raw_nonzero().get()),
        cid: None,
    })
}

/// macOS counterpart of the Linux `read_peer_info`. See the Linux
/// variant's docs.
#[cfg(target_os = "macos")]
pub fn read_peer_info(stream: &tokio::net::UnixStream) -> Result<PeerInfo, IpcError> {
    use std::os::fd::AsRawFd;

    let fd = stream.as_raw_fd();
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: `fd` is borrowed from `stream` and remains valid for this call.
    // `getpeereid` writes the effective peer uid/gid into stack-local out
    // parameters we own. No FD ownership is transferred.
    let rc = unsafe { libc::getpeereid(fd, &mut uid, &mut gid) };
    if rc != 0 {
        return Err(IpcError::PeerCred(io::Error::last_os_error()));
    }

    Ok(PeerInfo {
        uid,
        pid: read_peer_pid_macos(fd),
        cid: None,
    })
}

#[cfg(target_os = "macos")]
fn read_peer_pid_macos(fd: std::os::fd::RawFd) -> Option<i32> {
    let mut pid: libc::pid_t = 0;
    let mut len: libc::socklen_t = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `fd` is a valid socket descriptor; we initialise `len` to the
    // exact buffer size and treat any non-zero return as "not available". On
    // success the kernel writes a single `pid_t` into the local. Failure does
    // not leave the local in an indeterminate observable state — we either
    // return the value we wrote or discard it.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            &mut pid as *mut _ as *mut libc::c_void,
            &mut len,
        )
    };
    if rc == 0 && pid > 0 {
        Some(pid as i32)
    } else {
        None
    }
}

/// Returns the current process's UID. Used by the listener to populate the
/// expected UID against which incoming peers are verified.
#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_uids_pass() {
        assert!(verify_uid(1000, 1000).is_ok());
        assert!(verify_uid(0, 0).is_ok());
    }

    #[test]
    fn mismatched_uids_reject_with_permission_denied() {
        let err = verify_uid(1001, 1000).unwrap_err();
        match err {
            IpcError::PeerCred(io_err) => {
                assert_eq!(io_err.kind(), std::io::ErrorKind::PermissionDenied);
                let msg = io_err.to_string();
                assert!(
                    msg.contains("1001"),
                    "message should mention peer uid: {msg}"
                );
                assert!(
                    msg.contains("1000"),
                    "message should mention daemon uid: {msg}"
                );
            }
            other => panic!("expected PeerCred, got {other:?}"),
        }
    }

    #[test]
    fn current_uid_is_nonnegative() {
        // Smoke test: the call doesn't panic and returns a u32. We can't assert
        // a specific value across CI environments.
        let _ = current_uid();
    }
}
