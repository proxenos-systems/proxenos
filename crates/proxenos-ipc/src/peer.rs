// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Peer-credential primitives.
//!
//! [`PeerInfo`] is the per-connection attribution the daemon sees. The
//! platform-specific readers live behind `cfg`: `read_peer_info` reads UID+PID
//! from a UDS via `rustix` on Linux (`SO_PEERCRED`) / `libc` on macOS
//! (`getpeereid` + best-effort `LOCAL_PEERPID`), and `read_named_pipe_client`
//! reads the client PID from a named-pipe server on Windows
//! (`GetNamedPipeClientProcessId`; the pipe ACL is the access boundary, so
//! there is no UID check). [`verify_uid`] is a pure function so the rejection
//! logic is unit-testable without a socket.

use crate::error::IpcError;
use proxenos_types::Guid;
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

    /// Peer's Hyper-V compute-system GUID (`VmId`) — the Windows analog of
    /// `cid` (v1.0/phase-12 M12.1). `Some` for an HvSocket peer adopted via
    /// `Connection::from_owned_hvsocket`; `None` on Unix and for the Windows
    /// named-pipe host listener. The Windows sandbox backend consults it
    /// against its backend-local `Guid -> SandboxId` map in
    /// `accept_control_handshake` — the GUID counterpart of the macOS CID check
    /// — because the 128-bit GUID does not fit the frozen
    /// `attribute_connection_vsock(cid: u32)` slot.
    pub vm_id: Option<Guid>,

    /// Peer's mesh identity — the TLS-verified 32-byte Ed25519 `EndpointId`
    /// (ADR 0015). `Some` for a stream adopted via
    /// `Connection::from_iroh_stream` (the `mesh` feature); `None` on every
    /// local transport. Like vsock/named-pipe peers, a mesh peer carries the
    /// `uid: 0` placeholder — its authorization happened at the transport
    /// admission gate (`after_handshake` membership check against the
    /// phone-rooted `AuthorizedSet`), not via UID. The field is present
    /// unconditionally (not feature-gated) so the frozen attribution surface
    /// is identical with and without the `mesh` feature.
    pub mesh_id: Option<[u8; 32]>,
}

/// Compares two UIDs. Pure; not the syscall path. Unix-only (the Windows
/// named-pipe listener gates by ACL, not UID).
#[cfg(unix)]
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
        vm_id: None,
        mesh_id: None,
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
        vm_id: None,
        mesh_id: None,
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

/// Read the connected client's PID from a named-pipe server handle (Windows).
///
/// The named-pipe analog of [`read_peer_info`]: `GetNamedPipeClientProcessId`
/// fills `pid`. NT has no UID concept reachable here — the named pipe's ACL is
/// the access boundary (the listener performs no UID check), so `uid` is the
/// `0` placeholder (documented on [`PeerInfo::uid`], same as the vsock path)
/// and `cid`/`vm_id` are `None` (the host listener is not a per-sandbox
/// channel).
#[cfg(windows)]
pub(crate) fn read_named_pipe_client(
    server: &tokio::net::windows::named_pipe::NamedPipeServer,
) -> Result<PeerInfo, IpcError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;

    let handle = server.as_raw_handle();
    let mut client_pid: u32 = 0;
    // SAFETY: `handle` is a live named-pipe server handle borrowed from
    // `server` for the duration of this call. `GetNamedPipeClientProcessId`
    // writes the connected client's PID into the `client_pid` out-param we own
    // and transfers no ownership. A zero (FALSE) return signals failure.
    let ok = unsafe { GetNamedPipeClientProcessId(handle, &mut client_pid) };
    if ok == 0 {
        return Err(IpcError::PeerCred(io::Error::last_os_error()));
    }
    Ok(PeerInfo {
        uid: 0,
        pid: Some(client_pid as i32),
        cid: None,
        vm_id: None,
        mesh_id: None,
    })
}

// Cross-platform: the `PeerInfo` shape (incl. the v1.0/phase-12 `vm_id` field
// and the ADR 0015 `mesh_id` field) must hold on every target so the frozen
// attribution surface needs no trait change. Runs in the normal gate on
// macOS/Linux/Windows, with or without the `mesh` feature (the field is
// unconditional by design).
#[cfg(test)]
mod shape_tests {
    use super::PeerInfo;
    use proxenos_types::Guid;

    #[test]
    fn carries_optional_vm_id() {
        let g = Guid::from_bytes([1u8; 16]);
        let with = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: Some(g),
            mesh_id: None,
        };
        let without = PeerInfo {
            uid: 0,
            pid: Some(42),
            cid: None,
            vm_id: None,
            mesh_id: None,
        };
        assert_eq!(with.vm_id, Some(g));
        assert!(without.vm_id.is_none());
        assert!(with.cid.is_none());
    }

    #[test]
    fn carries_mesh_id() {
        let id = [7u8; 32];
        let mesh = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: Some(id),
        };
        assert_eq!(mesh.mesh_id, Some(id));
        // A mesh peer is neither a vsock nor an HvSocket peer.
        assert!(mesh.cid.is_none() && mesh.vm_id.is_none());
    }
}

// These tests exercise the Unix UID path (`verify_uid` / `current_uid`); the
// Windows named-pipe attribution is behavior-tested in the `windows_seam`
// integration suite (Mjolnir-only).
#[cfg(all(test, unix))]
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
