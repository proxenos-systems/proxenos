// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Peer-credential primitives.
//!
//! [`PeerInfo`] is the per-connection attribution the daemon sees. The
//! platform-specific readers live behind `cfg`: `read_peer_info` reads UID+PID
//! from a UDS via `rustix` on Linux (`SO_PEERCRED`) / `libc` on macOS
//! (`getpeereid` + best-effort `LOCAL_PEERPID`), and `read_named_pipe_client`
//! reads the client PID **and the client's SID** from a named-pipe server on
//! Windows (`GetNamedPipeClientProcessId` +
//! `ImpersonateNamedPipeClient`/`GetTokenInformation(TokenUser)`). NT has no
//! UID, so there is no UID comparison on that transport: the pipe's DACL is
//! the access boundary, and — since R39 — the host listener actually HAS one
//! (`Listener::bind_pipe` scopes it to the daemon's own SID + `LocalSystem`).
//! [`verify_uid`] is a pure function so the rejection logic is unit-testable
//! without a socket.

use crate::error::IpcError;
use proxenos_types::Guid;
use std::io;

/// Verified credentials for a connected peer.
///
/// `Clone`, not `Copy`, since the `sid` field: a Windows SID is a
/// variable-length string with no sensible fixed-size inline form, and the
/// alternative — a ~190-byte array copied on every attribution read — is worse
/// than one small allocation per accepted connection.
#[derive(Debug, Clone)]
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

    /// Peer's Windows security identifier, in SDDL string form
    /// (`S-1-5-21-...`), read off the client's token via
    /// `ImpersonateNamedPipeClient` (R39). `Some` for a named-pipe peer on the
    /// Windows host listener; `None` on every other transport and on every
    /// non-Windows target.
    ///
    /// This is the field `uid` could not be. `IdentityStore`'s contract
    /// (`identity/src/lib.rs`: "Decimal UID on Unix, SID on Windows") cannot
    /// be met from a `u32`, so before this field every Windows peer
    /// stringified the `uid: 0` placeholder and collapsed onto ONE `"0"` owner
    /// record regardless of which account connected. Consumers that build an
    /// `OsUserInfo` MUST prefer this when present; the Unix path is unchanged
    /// byte for byte.
    ///
    /// Unconditional and not `cfg`-gated, matching how `vm_id` (v1.0/phase-12)
    /// and `mesh_id` (ADR 0015) joined this struct: the frozen attribution
    /// surface is one shape on every target.
    pub sid: Option<Box<str>>,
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
        sid: None,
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
        sid: None,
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

/// This process's OS identity in the form a peer's is stored in: the decimal
/// uid on Unix, read as the listener's own peer check reads it, and the
/// process token's user SID on Windows.
pub fn current_process_identity() -> io::Result<String> {
    #[cfg(unix)]
    {
        Ok(current_uid().to_string())
    }
    #[cfg(windows)]
    {
        crate::pipe_security::current_process_user_sid()
    }
}

/// Read the connected client's PID and SID from a named-pipe server handle
/// (Windows).
///
/// The named-pipe analog of [`read_peer_info`]: `GetNamedPipeClientProcessId`
/// fills `pid`, and the client's token — reached by impersonating it — fills
/// `sid` (R39). NT has no UID concept reachable here, so `uid` stays the `0`
/// placeholder (documented on [`PeerInfo::uid`], same as the vsock path) and
/// `cid`/`vm_id` are `None` (the host listener is not a per-sandbox channel);
/// `sid` is what carries identity on this transport, and the pipe's DACL —
/// scoped by [`crate::Listener::bind_pipe`] — is what carries access.
///
/// A SID that cannot be read is an ERROR, never a `PeerInfo` without one:
/// [`crate::Listener::accept`] drops the connection. Falling back to "unknown"
/// would re-create the exact defect this closes — every peer collapsing onto
/// one owner record. The error carries the PID when that read succeeded:
/// [`crate::Listener::accept_raw_pipe`] returns such a client as
/// [`crate::RawPipeClient::Unattributed`], which can only be refused
/// (gortyn/8.3 review, F6 and D3).
#[cfg(windows)]
pub(crate) fn read_named_pipe_client(
    server: &tokio::net::windows::named_pipe::NamedPipeServer,
) -> Result<PeerInfo, (Option<i32>, IpcError)> {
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
        return Err((None, IpcError::PeerCred(io::Error::last_os_error())));
    }
    let client_pid =
        client_pid_i32(client_pid).map_err(|error| (None, IpcError::PeerCred(error)))?;
    let sid = read_named_pipe_client_sid(handle)
        .map_err(|error| (Some(client_pid), IpcError::PeerCred(error)))?;
    Ok(PeerInfo {
        uid: 0,
        pid: Some(client_pid),
        cid: None,
        vm_id: None,
        mesh_id: None,
        sid: Some(sid.into_boxed_str()),
    })
}

/// The process at the other end of a named pipe, held open (owed
/// release-readiness/t6/03). The HCS helper reads that process's token, to give a
/// shared folder the rights of the user who asked for it.
///
/// The handle can only be asked about the process. While it is open, Windows gives
/// the process id to nobody else.
#[cfg(windows)]
#[derive(Debug)]
pub struct PipeClientProcess {
    process: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
impl PipeClientProcess {
    /// Open the process of `peer`, the client that `server` is connected to.
    ///
    /// The process is found by its id, which Windows can give to another process
    /// once the client has ended. So the pipe is asked AFTER the open, and a client
    /// whose end is closed by then yields no process. That is no proof about the
    /// process: another one can hold that end through a copy of the handle, and a
    /// client that ended with bytes unread may still look connected (Microsoft's
    /// description of `PeekNamedPipe`, not tested). What decides is the caller's
    /// comparison of the process's user with [`PeerInfo::sid`], which no process id
    /// has a part in.
    pub(crate) fn open(
        server: &tokio::net::windows::named_pipe::NamedPipeServer,
        peer: &PeerInfo,
    ) -> io::Result<Self> {
        use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        let pid = peer
            .pid
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or_else(|| io::Error::other("the named-pipe client has no process id"))?;
        // SAFETY: no pointer is passed. The result is null on failure, else a
        // handle that this call opened and nothing else owns.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `process` is the live, unowned handle from the call above.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        // SAFETY: the pipe handle is borrowed from `server` for the call. Every out
        // pointer is null, which the call allows: it then reads no byte and only
        // answers whether the pipe is connected.
        let connected = unsafe {
            PeekNamedPipe(
                server.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if connected == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { process })
    }
}

#[cfg(windows)]
impl std::os::windows::io::AsHandle for PipeClientProcess {
    fn as_handle(&self) -> std::os::windows::io::BorrowedHandle<'_> {
        self.process.as_handle()
    }
}

/// A named-pipe client's pid in `PeerInfo`'s width (gortyn/phase-8 review
/// W20): `i32::try_from`, never a wrapping `as`. The ONE conversion: the
/// daemon's door converts its OWN pid by calling it too
/// (`host_door::pid_to_compare`, which reads an `Err` as its `-1` sentinel),
/// so the two can only be equal when they name the same process. A pid that
/// does not fit is an unreadable pid: the caller drops the client as it drops
/// one whose pid read failed. Pure, so its table runs on every lane.
pub fn client_pid_i32(pid: u32) -> io::Result<i32> {
    i32::try_from(pid).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("named-pipe client pid {pid} does not fit a signed 32-bit pid"),
        )
    })
}

/// Restores the calling thread's own token on drop.
///
/// Impersonation is a THREAD property, so a missed `RevertToSelf` would leave
/// a runtime worker thread running as the last client that connected — a far
/// worse bug than the one being fixed. The guard makes that unrepresentable:
/// every path out of [`read_named_pipe_client_sid`], including a panic, runs
/// it. Nothing between the impersonation and this guard's drop may `await`,
/// which is why the reader is a synchronous fn.
///
/// A `RevertToSelf` that FAILS aborts the process (gortyn/phase-8 review W11).
/// No documented failure mode is known; but a thread that could not revert
/// still carries the client's token, and the next task the runtime schedules
/// on it would run as that client. The token's level is the CLIENT's choice
/// (see [`read_named_pipe_client_sid`]), so it can be impersonation level.
/// Continuing is never safer than stopping, and a panic would unwind on the
/// same thread, so it aborts after an ERROR naming why.
#[cfg(windows)]
struct ImpersonationGuard;

#[cfg(windows)]
impl Drop for ImpersonationGuard {
    fn drop(&mut self) {
        // SAFETY: `RevertToSelf` takes no arguments and restores this thread's
        // primary token. It is safe to call whether or not impersonation is
        // active; we only construct this guard after a successful
        // `ImpersonateNamedPipeClient`. A zero (FALSE) return signals failure.
        let reverted = unsafe { windows_sys::Win32::Security::RevertToSelf() };
        if reverted == 0 {
            tracing::error!(
                error = %io::Error::last_os_error(),
                "RevertToSelf failed after reading a named-pipe client's identity: this \
                 thread may still carry the client's token; aborting the process rather \
                 than run anything further on it"
            );
            std::process::abort();
        }
    }
}

/// The connected client's SID, as a string, from a named-pipe server handle.
///
/// `ImpersonateNamedPipeClient` is the documented primitive for this
/// (`docs/future/0032` names it), and it is what makes the answer
/// non-spoofable: unlike a PID -> `OpenProcess` -> token walk it cannot race
/// process-id reuse, and it needs no rights on the client process.
///
/// The token's level is the CLIENT's choice, set by the security QoS it opens
/// with (gortyn/phase-8 review W19); this server never reads or relies on it.
/// tokio's `ClientOptions` opens with `SECURITY_IDENTIFICATION |
/// SECURITY_SQOS_PRESENT` by default, so this crate's own clients hand over an
/// identification-level token — enough to query `TokenUser` and not enough to
/// act as them. A client that opens with no QoS (a plain `CreateFileW`, such as
/// `ssh.exe` at the host agent door) gets Win32's default, IMPERSONATION level.
/// Either way only `TokenUser` is read, and the revert is synchronous and
/// checked ([`ImpersonationGuard`]); an ANONYMOUS-level client's token cannot
/// be opened at all, and reads as an error.
#[cfg(windows)]
fn read_named_pipe_client_sid(
    handle: std::os::windows::io::RawHandle,
) -> Result<String, io::Error> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Pipes::ImpersonateNamedPipeClient;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    // SAFETY: `handle` is a live, connected named-pipe server handle borrowed
    // for this call. A zero (FALSE) return signals failure and leaves the
    // thread un-impersonated.
    let ok = unsafe { ImpersonateNamedPipeClient(handle) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let _revert = ImpersonationGuard;

    let mut token: windows_sys::Win32::Foundation::HANDLE = std::ptr::null_mut();
    // SAFETY: `GetCurrentThread` returns a pseudo-handle that needs no close.
    // `OpenThreadToken` writes an owned token handle into `token` (closed
    // below) on success. `open_as_self = TRUE` so the open is access-checked
    // against this PROCESS's token rather than the client's token we just
    // adopted (identification level for a tokio client, whatever level the
    // client chose otherwise) — without it the open fails for a client of
    // lower privilege.
    let ok = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `token` is a valid handle opened with `TOKEN_QUERY` just above.
    let sid = unsafe { crate::pipe_security::token_user_sid_string(token) };
    // SAFETY: `token` was opened by `OpenThreadToken` and is closed exactly
    // once here.
    unsafe {
        CloseHandle(token);
    }
    sid
}

// Cross-platform: the `PeerInfo` shape (the v1.0/phase-12 `vm_id` field, the
// ADR 0015 `mesh_id` field, and the R39 `sid` field) must hold on every target
// so the frozen attribution surface needs no trait change. Runs in the normal
// gate on macOS/Linux/Windows, with or without the `mesh` feature (the fields
// are unconditional by design).
#[cfg(test)]
mod shape_tests {
    use super::PeerInfo;
    use proxenos_types::Guid;

    /// gortyn/phase-8 review W20: a named-pipe client's pid converts with
    /// `try_from`, never a wrapping cast — a pid at or past 2^31 is an error
    /// (the pid-unreadable drop), never a negative pid that a wrapped daemon
    /// pid could equal. Every lane: the conversion is pure.
    #[test]
    fn a_pipe_client_pid_converts_without_wrapping() {
        use super::client_pid_i32;
        assert_eq!(client_pid_i32(0).unwrap(), 0);
        assert_eq!(client_pid_i32(4).unwrap(), 4);
        assert_eq!(client_pid_i32(i32::MAX as u32).unwrap(), i32::MAX);
        for wide in [1u32 << 31, (1u32 << 31) + 4, u32::MAX] {
            let error = client_pid_i32(wide).expect_err("a pid past i32 is unreadable");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert!(error.to_string().contains(&wide.to_string()), "{error}");
        }
    }

    /// The code of the item that opens at `anchor` in `peer.rs`, to its
    /// closing brace at column 0: comment lines dropped, CRLF normalized (a
    /// Windows checkout). The anchors are `concat!`ed so this module's own
    /// text never matches them.
    fn peer_item(anchor: &str) -> String {
        let code: String = include_str!("peer.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let (_, item) = code
            .split_once(anchor)
            .unwrap_or_else(|| panic!("peer.rs no longer contains `{anchor}`"));
        let (item, _) = item
            .split_once("\n}\n")
            .unwrap_or_else(|| panic!("`{anchor}` is unclosed"));
        item.to_owned()
    }

    /// W20's call site, which the conversion table cannot see (no rig yields
    /// a pid at or past 2^31): the named-pipe reader converts the client's pid
    /// through `client_pid_i32` and `?`s the failure (the pid-unreadable
    /// drop) before the pid reaches `PeerInfo`, and no raw `as i32` cast
    /// comes back. The reader is `cfg(windows)`, so a scrape is its only pin;
    /// it runs on every lane.
    #[test]
    fn the_pipe_reader_converts_its_client_pid_through_the_helper() {
        let reader = peer_item(concat!("fn read_named_pipe_client", "("));
        let converted = reader
            .find("client_pid_i32(client_pid)")
            .expect("the reader converts through `client_pid_i32`");
        let failed = reader[converted..]
            .find(")?;")
            .map(|at| converted + at)
            .expect("the conversion's failure returns");
        let used = reader
            .find("pid: Some(client_pid)")
            .expect("the converted pid is the one reported");
        assert!(converted < failed && failed < used, "{reader}");
        assert!(!reader.contains(" as i32"), "a raw `as i32` cast is back");
    }

    /// W11: `ImpersonationGuard`'s drop READS `RevertToSelf`'s BOOL and aborts
    /// on FALSE — a thread that could not revert still carries the client's
    /// token. A failure cannot be injected and the drop is `cfg(windows)`, so a
    /// scrape is its only pin; it runs on every lane. It pins the form (the
    /// one call bound, its zero arm aborting), not the OS's behaviour.
    #[test]
    fn the_impersonation_guard_checks_revert_to_self() {
        let drop = peer_item(concat!("impl Drop for ImpersonationGuard", " {"));
        assert_eq!(
            drop.matches("RevertToSelf()").count(),
            1,
            "one RevertToSelf call: {drop}"
        );
        let call = drop
            .find("let reverted = unsafe { windows_sys::Win32::Security::RevertToSelf() };")
            .expect("RevertToSelf's BOOL is bound");
        let checked = drop
            .find("if reverted == 0 {")
            .expect("the BOOL is checked");
        let aborted = drop
            .find("std::process::abort();")
            .expect("a failed revert aborts");
        assert!(call < checked && checked < aborted, "{drop}");
        let arm = &drop[checked..aborted];
        assert!(
            !arm.contains('}'),
            "the abort is inside the failure arm: {arm}"
        );
    }

    #[test]
    fn carries_optional_vm_id() {
        let g = Guid::from_bytes([1u8; 16]);
        let with = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: Some(g),
            mesh_id: None,
            sid: None,
        };
        let without = PeerInfo {
            uid: 0,
            pid: Some(42),
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: None,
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
            sid: None,
        };
        assert_eq!(mesh.mesh_id, Some(id));
        // A mesh peer is neither a vsock nor an HvSocket peer.
        assert!(mesh.cid.is_none() && mesh.vm_id.is_none());
        // ...and carries no SID: that is the Windows named-pipe transport's.
        assert!(mesh.sid.is_none());
    }

    #[test]
    fn carries_a_sid() {
        let sid = "S-1-5-21-720390108-2935705586-3133287330-1000";
        let pipe = PeerInfo {
            uid: 0,
            pid: Some(1234),
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: Some(sid.into()),
        };
        assert_eq!(pipe.sid.as_deref(), Some(sid));
        // The SID rides ALONGSIDE the uid placeholder rather than in it —
        // that is the whole reason the field exists.
        assert_eq!(pipe.uid, 0);
        // Cloning keeps it: `PeerInfo` gave up `Copy` for this field, so the
        // clone must be the thing callers get.
        assert_eq!(pipe.clone().sid, pipe.sid);
    }
}

/// Owed release-readiness/t6/03: the client's process, held open. No opt-in, no
/// admin rights: the client is this test.
#[cfg(all(test, windows))]
mod client_process_tests {
    use super::{PeerInfo, PipeClientProcess};
    use std::fs::{File, OpenOptions};
    use std::os::windows::io::{AsHandle as _, AsRawHandle as _};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::System::Threading::GetProcessId;

    /// A connected pipe. The client's end is a plain file, so dropping it closes the
    /// handle there and then; tokio's client closes its own only once the runtime
    /// has seen its cancelled read.
    async fn connected(tag: &str) -> (NamedPipeServer, File) {
        let name = format!(
            r"\\.\pipe\proxenos-client-process-{tag}-{}",
            std::process::id()
        );
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)
            .expect("create");
        let client = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&name)
            .expect("open");
        server.connect().await.expect("connect");
        (server, client)
    }

    /// The client as far as `open` asks: this test's process id. Windows names no user
    /// for a plain file's end before it has sent something.
    fn this_process() -> PeerInfo {
        PeerInfo {
            uid: 0,
            pid: i32::try_from(std::process::id()).ok(),
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: None,
        }
    }

    #[tokio::test]
    async fn the_handle_names_the_connected_clients_process() {
        let (server, _client) = connected("held").await;
        let process = PipeClientProcess::open(&server, &this_process()).expect("the process");
        // SAFETY: the handle is borrowed from `process` for the call.
        let pid = unsafe { GetProcessId(process.as_handle().as_raw_handle()) };
        assert_eq!(pid, std::process::id());
    }

    /// The process of a client that closed its end could already be another one
    /// under the same id. Here the id is still this test's, so opening it works and
    /// only the question to the pipe can refuse. Which error Windows gives then is not
    /// in its documentation, so the test does not name one.
    #[tokio::test]
    async fn a_client_that_has_gone_has_no_process() {
        let (server, client) = connected("gone").await;
        drop(client);
        PipeClientProcess::open(&server, &this_process()).expect_err("the client has gone");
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
