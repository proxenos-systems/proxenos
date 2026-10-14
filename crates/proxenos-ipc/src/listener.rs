// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Connection listener with per-platform peer attribution.
//!
//! Three transports. **UDS** (Phase 1.5+, Unix) is the original: the daemon
//! binds a Unix-domain socket under `$XDG_RUNTIME_DIR`, writes the absolute
//! path to a discovery file for clients, and verifies each accepted peer's UID
//! matches the daemon's via `SO_PEERCRED` (Linux) or `getpeereid` (macOS).
//! UID-mismatched peers are rejected and counted; the loop continues so one bad
//! client can't stall the daemon.
//!
//! **Vsock** (4.5b, Unix) is the macOS-side addition: the daemon binds a vsock
//! listener at (CID=2, port=52000) for AVF guest VMs' control channels. Vsock
//! has no peer-credential mechanism — authorization runs through the
//! `SandboxControlHello` nonce check at the kernel layer instead. The
//! connecting guest's CID is recorded in `PeerInfo.cid` for attribution.
//!
//! **Named pipe** (v1.0/phase-12 M12.1, Windows) is the host-listener analog of
//! the UDS: the daemon serves `\\.\pipe\proxenos`, standing up the next pipe
//! instance ahead of each accept (closing the `ERROR_PIPE_BUSY` window). NT has
//! no UID concept reachable here, so there is no UID comparison: the pipe's
//! DACL is the access boundary, and [`Listener::bind_pipe`] scopes it to the
//! daemon's own user SID + `LocalSystem` (R39 — before that the host pipe took
//! the OS DEFAULT DACL, which grants `Everyone` read, while four places in this
//! crate described the ACL as the boundary). The client PID **and SID** are
//! read via `GetNamedPipeClientProcessId` + `ImpersonateNamedPipeClient` for
//! attribution.
//!
//! All three accept paths are resilient to transient `accept(2)` failures: a
//! peer that vanishes between readiness and accept, a signal, or a momentarily
//! exhausted descriptor table must never take the listener down or turn its
//! loop into a spin. tokio clears readiness only on `WouldBlock`, so an
//! unabsorbed error re-polls to the same error immediately.
//!
//! The transports share one `Listener` type with a cfg-gated enum inner;
//! `accept()` dispatches and constructs the right `PeerInfo` per transport. UDS
//! gets a bind + discovery file (removed on `Drop`); vsock and named pipes have
//! no on-disk artifact.

use crate::connection::Connection;
use crate::error::IpcError;
use crate::peer::{self, PeerInfo};

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use crate::peer::{current_uid, verify_uid};
#[cfg(windows)]
use crate::pipe_security::PipeSecurity;
#[cfg(unix)]
use crate::vsock::AsyncVsockListener;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use tokio::net::UnixListener;
#[cfg(windows)]
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

/// How long a Unix accept loop waits before retrying after DESCRIPTOR
/// exhaustion (`EMFILE` / `ENFILE` / `ENOBUFS` / `ENOMEM`).
///
/// tokio (1.52) clears a resource's readiness ONLY on `WouldBlock`, so an
/// `accept(2)` that fails for any other reason leaves readiness set and the
/// next poll returns the same error immediately. Without a pause that is a hot
/// loop at full CPU, one log line per iteration, for as long as the condition
/// lasts. The coop budget forces a yield roughly every 128 iterations, so it
/// starves the runtime rather than deadlocking it — which is worse to
/// diagnose, not better.
#[cfg(unix)]
const ACCEPT_EXHAUSTION_BACKOFF: std::time::Duration = std::time::Duration::from_millis(100);

/// What an `accept(2)` error means for the accept loop.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcceptFault {
    /// Per-connection and transient — the peer went away between the kernel's
    /// readiness signal and our `accept`, or a signal interrupted the call.
    /// The listener is fine; take the next connection.
    RetryNow,
    /// Resource exhaustion. The listener is fine and the condition is expected
    /// to clear, but retrying immediately would spin (see
    /// `ACCEPT_EXHAUSTION_BACKOFF`).
    Backoff,
    /// The listener itself is broken (a closed or invalid descriptor, an
    /// unbound socket). Retrying cannot help; propagate so the caller can
    /// stop rather than loop forever.
    Fatal,
}

/// Classify an `accept(2)` failure. Pure, so the mapping is unit-testable
/// without exhausting a real descriptor table.
#[cfg(unix)]
fn classify_accept_error(e: &std::io::Error) -> AcceptFault {
    match e.raw_os_error() {
        Some(libc::EMFILE) | Some(libc::ENFILE) | Some(libc::ENOBUFS) | Some(libc::ENOMEM) => {
            AcceptFault::Backoff
        }
        _ => match e.kind() {
            std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::Interrupted => {
                AcceptFault::RetryNow
            }
            _ => AcceptFault::Fatal,
        },
    }
}

/// Create one named-pipe server instance, optionally with a scoped security
/// descriptor. `first` claims the name (the first instance); successors pass
/// `false`. When `security` is `Some`, the instance is created with that SDDL's
/// `SECURITY_ATTRIBUTES` so only the granted principals may connect.
#[cfg(windows)]
fn create_pipe_instance(
    name: &std::ffi::OsStr,
    first: bool,
    security: Option<&PipeSecurity>,
) -> std::io::Result<NamedPipeServer> {
    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first);
    match security {
        None => opts.create(name),
        Some(sec) => {
            let mut attrs = sec.attributes();
            // SAFETY: `attrs.lpSecurityDescriptor` points into `sec`'s owned,
            // still-alive descriptor; `create_with_security_attributes_raw` reads
            // `attrs` during `CreateNamedPipe`, which copies the descriptor into
            // the kernel pipe object. `attrs` outlives the call.
            unsafe {
                opts.create_with_security_attributes_raw(
                    name,
                    &mut attrs as *mut _ as *mut std::ffi::c_void,
                )
            }
        }
    }
}

/// One named-pipe server instance OWNED by this process's own user SID
/// (`O:<sid>`), with the host pipe's scoped DACL. Without the explicit owner
/// an elevated process's pipe is owned by `BUILTIN\Administrators`, which the
/// upstream agent dial's owner check (gortyn/8.1 P8-7a) does not admit as the
/// daemon's own. For a rig standing in for the operator's agent service
/// (gortyn/8.2: the key-holding seat's suites on the Windows lane, hosted
/// arms elevated): the instance is NOT a [`Listener`] because the agent
/// protocol is raw bytes, not this crate's framing. `first` claims the name;
/// successors pass `false`.
///
/// Test-only surface: built for this crate's tests and behind the dev-only
/// `test-seams` feature (the `proxenos-sandbox` / `proxenos-credentials`
/// precedent), never in a production build. The descriptor is built ONCE per
/// process (the token SID cannot change under it), not per instance.
#[cfg(all(windows, any(test, feature = "test-seams")))]
pub fn create_owned_pipe_instance(
    name: &std::ffi::OsStr,
    first: bool,
) -> std::io::Result<NamedPipeServer> {
    static OWNED: std::sync::OnceLock<PipeSecurity> = std::sync::OnceLock::new();
    let security = match OWNED.get() {
        Some(security) => security,
        None => {
            let sid = crate::pipe_security::current_process_user_sid()?;
            let sddl = format!("O:{sid}{}", crate::pipe_security::host_pipe_sddl(&sid));
            // A racing first caller may have set it; either value is the same.
            let _ = OWNED.set(PipeSecurity::from_sddl(&sddl)?);
            OWNED.get().expect("set above")
        }
    };
    create_pipe_instance(name, first, Some(security))
}

#[cfg(unix)]
const SOCKET_MODE: u32 = 0o600;
#[cfg(unix)]
const DISCOVERY_MODE: u32 = 0o600;

/// State of the spare accept descriptor.
#[cfg(unix)]
enum ReserveState {
    /// The spare descriptor is held and ready to be lent to an `accept(2)`.
    /// The `File` is never read: it exists only to occupy a descriptor slot,
    /// and DROPPING it is what frees that slot for the accept.
    Held(#[expect(dead_code, reason = "held for its Drop, never read")] std::fs::File),
    /// The spare is not currently held, but reopening it is expected to work
    /// once descriptors free up.
    Vacant,
    /// The reserve has been given up on: opening `/dev/null` failed for a
    /// reason spare capacity cannot fix (`ENOENT` / `EACCES` under a hardened
    /// mount namespace). Accepts continue **unreserved** — the reserve is
    /// defence in depth, and losing it must never cost the listener.
    GivenUp,
}

/// One descriptor held aside so an incoming connection can always be accepted
/// even when the rest of the process table is full. The reserve is dropped for
/// the accept syscall and reopened synchronously afterwards. If the accepted
/// stream consumes the last slot, the next accept waits (with the normal
/// exhaustion backoff) until the reserve can be restored.
///
/// Every reserve-open/reopen error this type substitutes for the accept result
/// is an exhaustion errno, so that error classifies [`AcceptFault::Backoff`]. A
/// reserve failure that capacity cannot fix degrades to
/// [`ReserveState::GivenUp`] instead of reaching the accept loop, where a
/// `Fatal` classification would tear the listener down over a spare descriptor.
/// Errors returned by the actual accept operation remain unchanged and may
/// intentionally classify `RetryNow`, `Backoff`, or `Fatal`.
#[cfg(unix)]
struct AcceptFdReserve(std::sync::Mutex<ReserveState>);

#[cfg(unix)]
impl AcceptFdReserve {
    /// Total by construction: a listener never fails to bind over the spare
    /// descriptor. An exhaustion failure starts `Vacant` (the first accept
    /// retries the open); anything else starts `GivenUp`.
    fn new() -> Self {
        Self(std::sync::Mutex::new(
            match std::fs::File::open("/dev/null") {
                Ok(file) => ReserveState::Held(file),
                Err(e) => Self::degrade("open", &e),
            },
        ))
    }

    /// Decide what a failed `/dev/null` open means, and log it. Exhaustion is
    /// transient (`Vacant`, retried on the next accept); anything else is
    /// structural (`GivenUp`, logged once per occurrence).
    fn degrade(site: &'static str, e: &std::io::Error) -> ReserveState {
        if classify_accept_error(e) == AcceptFault::Backoff {
            ReserveState::Vacant
        } else {
            tracing::warn!(
                site,
                error = %e,
                "accept fd reserve unavailable; accepting without a spare descriptor"
            );
            ReserveState::GivenUp
        }
    }

    fn poll_accept<T>(
        &self,
        op: impl FnOnce() -> std::task::Poll<std::io::Result<T>>,
    ) -> std::task::Poll<std::io::Result<T>> {
        // The guarded state is a plain descriptor slot with no invariant a
        // panic could break, so a poisoned lock is recovered rather than
        // re-panicked: this runs inside the daemon's main `select!`, where a
        // panic here would take the process down instead of degrading.
        let mut reserve = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(*reserve, ReserveState::GivenUp) {
            return op();
        }
        if matches!(*reserve, ReserveState::Vacant) {
            match std::fs::File::open("/dev/null") {
                Ok(file) => *reserve = ReserveState::Held(file),
                Err(e) => match Self::degrade("reopen", &e) {
                    // Exhaustion: surface it so the loop backs off and retries
                    // once capacity returns.
                    ReserveState::Vacant => return std::task::Poll::Ready(Err(e)),
                    state => {
                        *reserve = state;
                        return op();
                    }
                },
            }
        }

        // Free exactly one slot for accept. `poll_accept` is cancel-safe: a
        // Pending result accepted nothing, while a Ready stream is returned
        // without another await.
        *reserve = ReserveState::Vacant;
        let result = op();
        match std::fs::File::open("/dev/null") {
            Ok(file) => *reserve = ReserveState::Held(file),
            Err(e) => {
                let pending = matches!(result, std::task::Poll::Pending);
                match Self::degrade("reopen", &e) {
                    ReserveState::Vacant if pending => {
                        // Another task consumed the slot between our pending
                        // accept and the reopen. Surface exhaustion so the
                        // async loop's timer, rather than a readiness edge
                        // that may never recur, drives the retry.
                        return std::task::Poll::Ready(Err(e));
                    }
                    // A successful accepted stream owns the reserve slot.
                    // Return it without another await; the NEXT accept
                    // restores the reserve after capacity is available.
                    ReserveState::Vacant => {}
                    state => *reserve = state,
                }
            }
        }
        result
    }
}

/// Accept support for a raw Unix-domain listener whose caller owns attribution.
///
/// This shares the host IPC listener's descriptor reserve, transient-error
/// handling and exhaustion backoff. It reads no peer credentials, wraps no
/// protocol, and never unlinks the socket: the owning subsystem controls those.
#[cfg(unix)]
pub struct UnixAcceptSupport {
    reserve: AcceptFdReserve,
    rejected: AtomicU64,
}

#[cfg(unix)]
impl Default for UnixAcceptSupport {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(unix)]
impl UnixAcceptSupport {
    /// Reserve a descriptor before accepting; reserve failure degrades safely.
    pub fn new() -> Self {
        Self {
            reserve: AcceptFdReserve::new(),
            rejected: AtomicU64::new(0),
        }
    }

    /// Accept one raw stream, retrying transient faults with bounded backoff.
    /// Returns the actual fatal I/O error when retrying cannot repair a listener.
    pub async fn accept(
        &self,
        listener: &UnixListener,
    ) -> std::io::Result<(tokio::net::UnixStream, tokio::net::unix::SocketAddr)> {
        accept_uds(listener, &self.reserve, &self.rejected).await
    }

    /// Number of transient or exhaustion faults absorbed since construction.
    pub fn rejected_count(&self) -> u64 {
        self.rejected.load(Ordering::Relaxed)
    }
}

#[cfg(unix)]
async fn accept_uds(
    listener: &UnixListener,
    reserve: &AcceptFdReserve,
    rejected: &AtomicU64,
) -> std::io::Result<(tokio::net::UnixStream, tokio::net::unix::SocketAddr)> {
    loop {
        let accepted =
            std::future::poll_fn(|cx| reserve.poll_accept(|| listener.poll_accept(cx))).await;
        match accepted {
            Ok(accepted) => return Ok(accepted),
            Err(error) => absorb_accept_error(error, "uds", rejected).await?,
        }
    }
}

/// Absorb a non-fatal `accept(2)` error on a Unix listener: log it, count
/// it, and pause for descriptor exhaustion so the caller's retry is not a
/// spin. Returns `Err` only for a fault retrying cannot fix, which the
/// caller propagates.
///
/// The named-pipe arm was hardened against this same class in `69193ee`
/// ("keep the named-pipe listener resilient to transient accept errors")
/// and the two Unix arms were left propagating — a HALF-fixed class, which
/// is exactly why a reviewer who reads only `accept_pipe` concludes it was
/// addressed. Both Unix arms now share this one body.
#[cfg(unix)]
async fn absorb_accept_error(
    e: std::io::Error,
    transport: &'static str,
    rejected: &AtomicU64,
) -> std::io::Result<()> {
    match classify_accept_error(&e) {
        AcceptFault::RetryNow => {
            tracing::warn!(transport, error = %e, "transient accept error; continuing");
            rejected.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        AcceptFault::Backoff => {
            tracing::warn!(
                transport,
                error = %e,
                backoff_ms = ACCEPT_EXHAUSTION_BACKOFF.as_millis() as u64,
                "accept failed on resource exhaustion; backing off"
            );
            rejected.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(ACCEPT_EXHAUSTION_BACKOFF).await;
            Ok(())
        }
        AcceptFault::Fatal => Err(e),
    }
}

/// Inner-listener type-erased dispatch. The public `Listener` API is the same
/// across transports.
enum ListenerInner {
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(unix)]
    Vsock(AsyncVsockListener),
    #[cfg(windows)]
    NamedPipe(NamedPipeState),
}

/// Windows named-pipe listener state: the pre-created idle server instance
/// (replaced ahead of each accept) and the pipe name used to mint successors.
/// The mutex is held only synchronously (never across an `await`), so a plain
/// `std::sync::Mutex` is correct.
#[cfg(windows)]
struct NamedPipeState {
    server: std::sync::Mutex<Option<NamedPipeServer>>,
    name: std::ffi::OsString,
    /// `Some` for a `bind_pipe_scoped` listener: the scoped security descriptor
    /// re-applied to every successor instance minted on accept. `None` keeps the
    /// default ACL (the existing host listener).
    security: Option<PipeSecurity>,
}

/// A stream-socket listener that yields peer-credential-verified (UDS) or
/// attribution-tagged (vsock CID / named-pipe PID) connections.
pub struct Listener {
    inner: ListenerInner,
    /// UDS socket path, present only when `inner` is Unix. Used by
    /// [`Listener::socket_path`] and `Drop` cleanup.
    #[cfg(unix)]
    socket_path: Option<PathBuf>,
    /// UDS discovery file, removed on drop. None for vsock.
    #[cfg(unix)]
    discovery_path: Option<PathBuf>,
    /// Daemon's own UID; checked against UDS peers' UIDs. Unused for vsock.
    #[cfg(unix)]
    daemon_uid: u32,
    /// Synthetic identifier for vsock listeners (e.g., "vsock://2:52000");
    /// returned by [`Listener::socket_path`] for log lines.
    #[cfg(unix)]
    vsock_path: Option<PathBuf>,
    /// Emergency descriptor slot shared by the Unix listener's accepts.
    #[cfg(unix)]
    accept_reserve: AcceptFdReserve,
    rejected: AtomicU64,
}

impl Listener {
    /// Bind a UDS at `socket_path` and write the discovery file at
    /// `discovery_path` containing the absolute socket path.
    ///
    /// Both files are chmodded to `0600`. On `EADDRINUSE`, attempts a single
    /// retry after unlinking the stale socket — the caller's daemon-state
    /// lockfile is what makes that safe.
    #[cfg(unix)]
    pub async fn bind(socket_path: PathBuf, discovery_path: PathBuf) -> Result<Self, IpcError> {
        let daemon_uid = current_uid();
        let accept_reserve = AcceptFdReserve::new();

        let inner = match UnixListener::bind(&socket_path) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                std::fs::remove_file(&socket_path).map_err(|src| IpcError::Bind {
                    path: socket_path.clone(),
                    source: src,
                })?;
                UnixListener::bind(&socket_path).map_err(|src| IpcError::Bind {
                    path: socket_path.clone(),
                    source: src,
                })?
            }
            Err(e) => {
                return Err(IpcError::Bind {
                    path: socket_path.clone(),
                    source: e,
                });
            }
        };

        std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(SOCKET_MODE))?;
        write_discovery_file(&discovery_path, &socket_path)?;

        Ok(Self {
            inner: ListenerInner::Unix(inner),
            socket_path: Some(socket_path),
            discovery_path: Some(discovery_path),
            daemon_uid,
            vsock_path: None,
            accept_reserve,
            rejected: AtomicU64::new(0),
        })
    }

    /// Bind a vsock listener at `(cid, port)` (4.5b).
    ///
    /// On macOS, the daemon binds at `cid = VMADDR_CID_HOST = 2`,
    /// `port = 52000` for AVF guest VMs to dial in. On Linux,
    /// `cid = VMADDR_CID_ANY = 0xFFFFFFFF` accepts from any guest
    /// (currently unused in production; available for future
    /// QEMU-based sandboxes).
    ///
    /// No on-disk artifact is created; vsock listeners discover
    /// each other via the well-known port instead of a file path.
    #[cfg(unix)]
    pub async fn bind_vsock(cid: u32, port: u32) -> Result<Self, IpcError> {
        let accept_reserve = AcceptFdReserve::new();
        let inner = AsyncVsockListener::bind(cid, port).map_err(|e| IpcError::Bind {
            path: PathBuf::from(format!("vsock://{cid}:{port}")),
            source: e,
        })?;
        Ok(Self {
            inner: ListenerInner::Vsock(inner),
            socket_path: None,
            discovery_path: None,
            daemon_uid: 0, // unused for vsock; documented in PeerInfo
            vsock_path: Some(PathBuf::from(format!("vsock://{cid}:{port}"))),
            accept_reserve,
            rejected: AtomicU64::new(0),
        })
    }

    /// Bind a Windows named-pipe host listener at `name` (e.g.
    /// [`default_pipe_name`]). Claims the name with the first pipe instance
    /// (failing if another server already owns it) and stands up one idle
    /// instance for the first accept.
    ///
    /// No on-disk artifact is created; the pipe name *is* the address and the
    /// pipe's DACL is the access boundary (NT has no UID check). That DACL is
    /// SCOPED — `crate::pipe_security::host_pipe_sddl` over the calling process's
    /// own user SID plus `LocalSystem`, applied to the first instance and to
    /// every successor minted on accept.
    ///
    /// R39: this used to pass `None`, taking the OS default named-pipe DACL,
    /// which grants `Everyone` read — so any local account could open the
    /// daemon's control socket, on the transport that is the UDS peer-cred
    /// check's only Windows counterpart. The scoping is done HERE rather than
    /// at the daemon call site so no caller can accidentally get the default
    /// again; [`Self::bind_pipe_scoped`] remains for a pipe that needs a
    /// different principal set (the M12.5b helper).
    ///
    /// Fails if the process's own SID cannot be read — the daemon must not
    /// come up serving a pipe it could not scope.
    #[cfg(windows)]
    pub fn bind_pipe(name: impl Into<std::ffi::OsString>) -> Result<Self, IpcError> {
        let name = name.into();
        let sid =
            crate::pipe_security::current_process_user_sid().map_err(|source| IpcError::Bind {
                path: PathBuf::from(&name),
                source,
            })?;
        Self::bind_pipe_scoped(name, &crate::pipe_security::host_pipe_sddl(&sid))
    }

    /// Bind a Windows named-pipe host listener with a **scoped** security
    /// descriptor. `sddl` is an SDDL string (e.g.
    /// `"D:P(A;;FA;;;SY)(A;;FA;;;<sid>)"`) applied to the first instance AND every
    /// successor minted on accept, so only the granted principals may connect.
    ///
    /// This is the M12.5b helper <-> daemon pipe — the project's first named-pipe
    /// trust boundary, and since R39 the primitive [`Self::bind_pipe`] builds
    /// on as well. Use this directly only when the principal set differs from
    /// the host listener's (daemon SID + `LocalSystem`); `bind_pipe` is the
    /// right call for an ordinary host pipe.
    #[cfg(windows)]
    pub fn bind_pipe_scoped(
        name: impl Into<std::ffi::OsString>,
        sddl: &str,
    ) -> Result<Self, IpcError> {
        let name = name.into();
        let security = PipeSecurity::from_sddl(sddl).map_err(|source| IpcError::Bind {
            path: PathBuf::from(&name),
            source,
        })?;
        Self::bind_pipe_inner(name, Some(security))
    }

    #[cfg(windows)]
    fn bind_pipe_inner(
        name: std::ffi::OsString,
        security: Option<PipeSecurity>,
    ) -> Result<Self, IpcError> {
        let server = create_pipe_instance(&name, true, security.as_ref()).map_err(|source| {
            IpcError::Bind {
                path: PathBuf::from(&name),
                source,
            }
        })?;
        Ok(Self {
            inner: ListenerInner::NamedPipe(NamedPipeState {
                server: std::sync::Mutex::new(Some(server)),
                name,
                security,
            }),
            rejected: AtomicU64::new(0),
        })
    }

    /// Accept the next connection.
    ///
    /// **UDS**: peer-cred verifies UID; rejects mismatches with a warn-log +
    /// counter increment, continues the loop. Returns only on a UID-verified
    /// connection or a fatal `accept(2)` error.
    ///
    /// **Vsock**: no peer-cred verification (vsock has no UID). Returns on the
    /// first successful accept; per-connection authorization runs through the
    /// kernel's `SandboxControlHello` nonce check downstream.
    ///
    /// Both Unix arms absorb transient and exhaustion `accept(2)` failures
    /// (see `absorb_accept_error`) and propagate only faults a retry
    /// cannot fix — so the caller's loop never hot-spins on a descriptor
    /// table that is momentarily full.
    ///
    /// **Named pipe**: no UID check — the pipe's scoped DACL is the boundary
    /// (see `bind_pipe`). Waits for a client on the idle instance,
    /// immediately stands up the next instance, and attributes the client by
    /// PID **and SID**; a client whose credentials can't be read is dropped +
    /// counted and the loop continues (never attributed to a placeholder).
    pub async fn accept(&self) -> Result<(PeerInfo, Connection), IpcError> {
        match &self.inner {
            #[cfg(unix)]
            ListenerInner::Unix(listener) => self.accept_unix(listener).await,
            #[cfg(unix)]
            ListenerInner::Vsock(listener) => self.accept_vsock(listener).await,
            #[cfg(windows)]
            ListenerInner::NamedPipe(state) => self.accept_pipe(state).await,
        }
    }

    #[cfg(unix)]
    async fn accept_unix(&self, inner: &UnixListener) -> Result<(PeerInfo, Connection), IpcError> {
        loop {
            let (stream, _addr) = accept_uds(inner, &self.accept_reserve, &self.rejected).await?;
            let peer = match peer::read_peer_info(&stream) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(error = %e, "failed to read peer credentials; closing");
                    self.rejected.fetch_add(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                }
            };
            if verify_uid(peer.uid, self.daemon_uid).is_err() {
                tracing::warn!(
                    rejected_uid = peer.uid,
                    daemon_uid = self.daemon_uid,
                    "rejecting peer with mismatched uid"
                );
                self.rejected.fetch_add(1, Ordering::Relaxed);
                drop(stream);
                continue;
            }
            return Ok((peer.clone(), Connection::from_parts(stream, peer)));
        }
    }

    #[cfg(unix)]
    async fn accept_vsock(
        &self,
        inner: &AsyncVsockListener,
    ) -> Result<(PeerInfo, Connection), IpcError> {
        loop {
            let accepted = std::future::poll_fn(|cx| {
                self.accept_reserve.poll_accept(|| inner.poll_accept(cx))
            })
            .await;
            let (stream, addr) = match accepted {
                Ok(accepted) => accepted,
                Err(e) => {
                    absorb_accept_error(e, "vsock", &self.rejected).await?;
                    continue;
                }
            };
            let peer = PeerInfo {
                uid: 0,
                pid: None,
                cid: Some(addr.cid()),
                vm_id: None,
                mesh_id: None,
                sid: None,
            };
            return Ok((peer.clone(), Connection::from_parts(stream, peer)));
        }
    }

    #[cfg(windows)]
    async fn accept_pipe(
        &self,
        state: &NamedPipeState,
    ) -> Result<(PeerInfo, Connection), IpcError> {
        loop {
            // Take the idle instance, wait for a client, then immediately stand
            // up the next instance so the following accept() has one ready.
            //
            // Resilience: an earlier accept that failed *after* taking the instance
            // but *before* refilling the slot (a transient connect/create error)
            // leaves the slot empty — stand a fresh instance up rather than panic,
            // so a misbehaving local client cannot permanently wedge the listener.
            let server = {
                let mut guard = state
                    .server
                    .lock()
                    .expect("named-pipe listener mutex poisoned");
                match guard.take() {
                    Some(server) => server,
                    None => create_pipe_instance(&state.name, false, state.security.as_ref())?,
                }
            };

            // Wait for a client. A transient connect failure (e.g. a client that
            // opens then immediately closes — ERROR_NO_DATA / ERROR_PIPE_NOT_CONNECTED)
            // must NOT propagate and wedge the listener: drop and retry; the take
            // above self-heals the now-empty slot on the next iteration. Mirrors the
            // resilient PID-read path below.
            if let Err(e) = server.connect().await {
                tracing::warn!(error = %e, "named-pipe connect failed; retrying");
                self.rejected.fetch_add(1, Ordering::Relaxed);
                drop(server);
                continue;
            }

            // Connected; stand up the next instance so the following accept() has one
            // ready. On the rare create failure the slot is left empty, but the take
            // above self-heals on the next call rather than panicking.
            let next = create_pipe_instance(&state.name, false, state.security.as_ref())?;
            *state
                .server
                .lock()
                .expect("named-pipe listener mutex poisoned") = Some(next);

            match peer::read_named_pipe_client(&server) {
                Ok(peer) => return Ok((peer.clone(), Connection::from_parts(server, peer))),
                Err(e) => {
                    tracing::warn!(error = %e, "failed to read named-pipe client pid; closing");
                    self.rejected.fetch_add(1, Ordering::Relaxed);
                    drop(server);
                }
            }
        }
    }

    /// Number of connections rejected since the listener was bound.
    pub fn rejected_count(&self) -> u64 {
        self.rejected.load(Ordering::Relaxed)
    }

    /// Path of the bound socket (UDS), synthetic vsock URL, or named-pipe name —
    /// used for log lines.
    pub fn socket_path(&self) -> &Path {
        #[cfg(unix)]
        {
            self.socket_path
                .as_deref()
                .or(self.vsock_path.as_deref())
                .expect("listener has either a socket_path or a vsock_path")
        }
        #[cfg(windows)]
        {
            match &self.inner {
                ListenerInner::NamedPipe(state) => Path::new(&state.name),
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // Only the UDS transport has on-disk artifacts to clean; vsock
        // listeners and Windows named pipes have none.
        #[cfg(unix)]
        {
            if let Some(p) = &self.socket_path {
                let _ = std::fs::remove_file(p);
            }
            if let Some(p) = &self.discovery_path {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Default socket path: `${XDG_RUNTIME_DIR}/proxenos-${uid}.sock` if the env
/// var is set, otherwise `${TMPDIR:-/tmp}/proxenos-${uid}.sock`.
#[cfg(unix)]
pub fn default_socket_path(uid: u32) -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .or_else(|| std::env::var_os("TMPDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    dir.join(format!("proxenos-{uid}.sock"))
}

/// The host agent door's socket (gortyn/4.4): the IPC socket's SIBLING —
/// `<dir>/proxenos-<uid>.sock` ⇒ `<dir>/proxenos-<uid>-agent.sock`.
///
/// The ONE derivation, called by `proxd` (which binds it) and by
/// `proxenos-ssh enable --identity-agent` (which points OpenSSH at it). It is
/// derived from the IPC socket's PATH alone, never from `uid` + the environment
/// a second time: a client only ever knows the path it read from
/// `<state_dir>/socket-path` or was handed with `--socket`, and the daemon's
/// environment is not the client's.
///
/// An owner-authority listener lives beside the IPC socket so that its
/// reachability is never wider than the IPC listener's: the door's only gate is
/// uid equality, and on the Linux container tier a sandbox sharing a directory
/// with the daemon presents the daemon's uid. The rule this function IS — same
/// parent, a different name — is what makes "under any directory `d` iff the
/// IPC socket is" true by construction.
///
/// `None` for a path that does not END in a file name — `/`, a trailing `..`,
/// and also a trailing `/` or `/.`: there `Path` resolves the "file name" to
/// the DIRECTORY's own name, and a sibling named from it would land BESIDE the
/// directory instead of inside it (`/run/user/1000/` ⇒
/// `/run/user/1000-agent.sock`). A client's `--socket` is an arbitrary string,
/// so this is refused here rather than trusted there. Each caller phrases its
/// own refusal. Not `cfg(unix)`: it is pure path arithmetic, so every lane
/// COMPILES it. Its twins live beside the daemon's door tests, which are
/// Unix-only — do not read them as Windows coverage for this function.
pub fn agent_door_socket_path(socket_path: &Path) -> Option<PathBuf> {
    let file_name = socket_path.file_name()?;
    if !socket_path
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(file_name.as_encoded_bytes())
    {
        return None;
    }
    let mut name = socket_path.file_stem()?.to_os_string();
    name.push("-agent.sock");
    Some(socket_path.with_file_name(name))
}

/// Every owner-authority listener the daemon binds in its runtime directory,
/// named from the IPC socket's path: the socket itself and the host agent door
/// beside it ([`agent_door_socket_path`]). This is the ONE list: the N12
/// runtime-dir hook warns on a sandbox bind naming any of these exactly, and a
/// real-daemon test enumerates the sockets `proxd` actually leaves in its
/// runtime directory and requires them to be this set, so a new listener that
/// lands there without joining the list fails that test rather than silently
/// escaping the hook (gortyn/4.6 review F-35).
pub fn runtime_dir_listeners(socket_path: &Path) -> Vec<PathBuf> {
    let mut listeners = vec![socket_path.to_path_buf()];
    listeners.extend(agent_door_socket_path(socket_path));
    listeners
}

/// Default named-pipe address for the daemon's host listener on Windows:
/// `\\.\pipe\proxenos`.
///
/// The name is a single well-known string, NOT SID-namespaced. M12.1 deferred
/// namespacing to M12.5 "where the Windows service model is resolved"; M12.5
/// shipped as the privileged-helper split and never revisited this pipe, so
/// that deferral stood stale until R39 — which resolves the security half a
/// different way. Access is now gated by the pipe's DACL
/// ([`Listener::bind_pipe`], scoped to the daemon's own SID + `LocalSystem`),
/// which is what a SID-namespaced name would have been standing in for.
///
/// What remains is a COEXISTENCE question, not a security one: two daemons run
/// by two users on one machine contend for the single name, and the second
/// bind fails with the first-instance error rather than serving its own user.
/// Namespacing the name would fix that; nothing about it is load-bearing for
/// access control any more.
#[cfg(windows)]
pub fn default_pipe_name() -> std::ffi::OsString {
    std::ffi::OsString::from(r"\\.\pipe\proxenos")
}

/// Default named-pipe address for the M12.5b privileged HCS-lifecycle helper:
/// `\\.\pipe\proxenos-hcs-helper`. Distinct from the host listener
/// ([`default_pipe_name`]) — this pipe is served by the elevated helper and
/// connected only by the per-user daemon, scoped by a per-instance SDDL
/// ([`Listener::bind_pipe_scoped`]).
#[cfg(windows)]
pub fn default_helper_pipe_name() -> std::ffi::OsString {
    std::ffi::OsString::from(r"\\.\pipe\proxenos-hcs-helper")
}

#[cfg(unix)]
fn write_discovery_file(path: &Path, socket_path: &Path) -> Result<(), IpcError> {
    use std::io::Write;
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "discovery path has no parent directory",
        )
    })?;
    std::fs::create_dir_all(parent)?;

    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(socket_path.as_os_str().as_encoded_bytes())?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(DISCOVERY_MODE))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

// The pure `accept(2)` fault mapping. The socket-level behaviour (a genuinely
// full descriptor table with an already-queued peer) is
// `tests/integration/accept_resilience.rs`.
#[cfg(all(test, unix))]
mod accept_fault_tests {
    use super::{AcceptFault, classify_accept_error};
    use std::io::Error;

    #[test]
    fn exhaustion_errnos_back_off() {
        for errno in [libc::EMFILE, libc::ENFILE, libc::ENOBUFS, libc::ENOMEM] {
            assert_eq!(
                classify_accept_error(&Error::from_raw_os_error(errno)),
                AcceptFault::Backoff,
                "errno {errno} is descriptor/memory exhaustion, not a broken listener"
            );
        }
    }

    #[test]
    fn per_connection_faults_retry_immediately() {
        for errno in [libc::ECONNABORTED, libc::EINTR] {
            assert_eq!(
                classify_accept_error(&Error::from_raw_os_error(errno)),
                AcceptFault::RetryNow,
                "errno {errno} is per-connection; the listener is fine"
            );
        }
    }

    #[test]
    fn a_broken_listener_is_fatal() {
        // A closed or invalid listener descriptor: retrying cannot help, and
        // absorbing it would loop forever.
        for errno in [libc::EBADF, libc::EINVAL, libc::ENOTSOCK] {
            assert_eq!(
                classify_accept_error(&Error::from_raw_os_error(errno)),
                AcceptFault::Fatal,
                "errno {errno} means the listener itself is broken"
            );
        }
        // And an error with no errno at all stays fatal rather than being
        // silently absorbed.
        assert_eq!(
            classify_accept_error(&Error::other("synthetic")),
            AcceptFault::Fatal
        );
    }

    /// The retry policy must actually suspend on exhaustion, not merely
    /// classify it as recoverable. Polling once pins suspension without a
    /// wall-clock race; fatal errors remain the original errno and uncounted.
    #[tokio::test]
    async fn accept_error_recovery_suspends_exhaustion_and_preserves_fatal_faults() {
        use super::absorb_accept_error;
        use std::future::Future as _;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::task::Poll;

        for errno in [libc::EMFILE, libc::ENFILE, libc::ENOBUFS, libc::ENOMEM] {
            let rejected = AtomicU64::new(0);
            let mut recovery = Box::pin(absorb_accept_error(
                Error::from_raw_os_error(errno),
                "test",
                &rejected,
            ));
            std::future::poll_fn(|cx| {
                assert!(
                    recovery.as_mut().poll(cx).is_pending(),
                    "exhaustion must suspend before retrying"
                );
                Poll::Ready(())
            })
            .await;
            assert_eq!(rejected.load(Ordering::Relaxed), 1);
        }
        for errno in [libc::ECONNABORTED, libc::EINTR] {
            let rejected = AtomicU64::new(0);
            let mut recovery = Box::pin(absorb_accept_error(
                Error::from_raw_os_error(errno),
                "test",
                &rejected,
            ));
            std::future::poll_fn(|cx| {
                assert!(
                    matches!(recovery.as_mut().poll(cx), Poll::Ready(Ok(()))),
                    "per-peer fault retries immediately"
                );
                Poll::Ready(())
            })
            .await;
            assert_eq!(rejected.load(Ordering::Relaxed), 1);
        }
        for errno in [libc::EBADF, libc::EINVAL, libc::ENOTSOCK] {
            let rejected = AtomicU64::new(0);
            let mut recovery = Box::pin(absorb_accept_error(
                Error::from_raw_os_error(errno),
                "test",
                &rejected,
            ));
            std::future::poll_fn(|cx| {
                match recovery.as_mut().poll(cx) {
                    Poll::Ready(Err(error)) => assert_eq!(error.raw_os_error(), Some(errno)),
                    other => panic!("fatal error must propagate without retry: {other:?}"),
                }
                Poll::Ready(())
            })
            .await;
            assert_eq!(rejected.load(Ordering::Relaxed), 0);
        }
    }
}
