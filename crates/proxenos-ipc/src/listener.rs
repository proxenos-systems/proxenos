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

#[cfg(windows)]
use crate::peer::PipeClientProcess;
#[cfg(unix)]
use crate::peer::{current_uid, verify_uid};
#[cfg(windows)]
use crate::pipe_security::PipeSecurity;
#[cfg(unix)]
use crate::socket_look::{SocketFile, clear_leftover, socket_file};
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

/// Create one named-pipe server instance with a scoped security descriptor.
/// `first` claims the name (the first instance); successors pass `false`. The
/// instance is created with `security`'s `SECURITY_ATTRIBUTES`, so only the
/// granted principals may connect. The descriptor is REQUIRED (gortyn/phase-8
/// review W12): no caller can ask for the OS default named-pipe DACL, which
/// grants `Everyone` read (R39).
///
/// Every instance sets `PIPE_REJECT_REMOTE_CLIENTS` EXPLICITLY (gortyn/phase-8
/// review W15): a client on another machine is refused by the pipe itself,
/// before any DACL or SID check sees it. tokio's `ServerOptions` default is
/// the same today; a default is not a decision, so it is stated here and
/// pinned by `every_pipe_instance_rejects_remote_clients_explicitly`.
#[cfg(windows)]
pub(crate) fn create_pipe_instance(
    name: &std::ffi::OsStr,
    first: bool,
    security: &PipeSecurity,
) -> std::io::Result<NamedPipeServer> {
    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first);
    opts.reject_remote_clients(true);
    let mut attrs = security.attributes();
    // SAFETY: `attrs.lpSecurityDescriptor` points into `security`'s owned,
    // still-alive descriptor; `create_with_security_attributes_raw` reads
    // `attrs` during `CreateNamedPipe`, which copies the descriptor into the
    // kernel pipe object. `attrs` outlives the call.
    unsafe {
        opts.create_with_security_attributes_raw(
            name,
            &mut attrs as *mut _ as *mut std::ffi::c_void,
        )
    }
}

/// How long a named-pipe accept waits before standing up an instance again
/// after the create failed (gortyn/phase-8 review W5), or before it goes on to
/// the next one after its connect failed: the Unix loops' exhaustion backoff and
/// the host agent door's pause, so either is a slow retry, never a spin.
#[cfg_attr(not(windows), allow(dead_code))]
const PIPE_CREATE_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// Stand a pipe instance up, retrying a failed create after `pause` until it
/// succeeds (gortyn/phase-8 review W5).
///
/// Every create after the bind goes through here ([`next_pipe_client`]).
/// Returning the error instead would make the host IPC pipe's loop
/// (`spawn_accept`, which logs and re-polls at once) a hot loop with a WARN per
/// turn for as long as the create kept failing. Absorbing it HERE is what every
/// caller inherits: the IPC loop and the host agent door alike.
///
/// The streak is the listener's (`failing`), not this call's: the daemon's IPC
/// loop drops and re-creates its accept whenever reaping a finished
/// connection wins its select, and a streak per call would WARN again each
/// time. The first failure of a streak WARNs, the rest log at debug, and the
/// first success after one logs at INFO. Cancel safe: this holds nothing across
/// the pause (the instance in hand is its caller's guard's). Pure over its
/// creator, so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
async fn create_until_ready<T>(
    failing: &std::sync::atomic::AtomicBool,
    pause: std::time::Duration,
    mut create: impl FnMut() -> std::io::Result<T>,
) -> T {
    loop {
        match create() {
            Ok(instance) => {
                if failing.swap(false, Ordering::Relaxed) {
                    tracing::info!("named-pipe listener is standing up pipe instances again");
                }
                return instance;
            }
            Err(error) => {
                if failing.swap(true, Ordering::Relaxed) {
                    tracing::debug!(%error, "named-pipe instance create failed again");
                } else {
                    tracing::warn!(
                        %error,
                        retry_ms = pause.as_millis() as u64,
                        "named-pipe listener could not stand up its next pipe instance; \
                         retrying (further failures at debug until it recovers)"
                    );
                }
                tokio::time::sleep(pause).await;
            }
        }
    }
}

/// One named-pipe server instance OWNED by this process's own user SID
/// (`O:<sid>`), with the host pipe's scoped DACL — exactly the host pipe's
/// SDDL, `host_pipe_sddl`, which carries the owner itself since gortyn/phase-8
/// review W1 (production and this rig build ONE string). Without the explicit
/// owner an elevated process's pipe is owned by `BUILTIN\Administrators`,
/// which the upstream agent dial's owner check (gortyn/8.1 P8-7a) does not
/// admit as the daemon's own. For a rig standing in for the operator's agent service
/// (gortyn/8.2: the key-holding seat's suites on the Windows lane, whose saga
/// runner is NETWORK SERVICE, not elevated — the gortyn/phase-8 review's CI
/// run 38851691158): the instance is NOT a [`Listener`] because the agent
/// protocol is raw bytes, not this crate's framing. `first` claims the name;
/// successors pass `false`.
///
/// Test-only surface: built for this crate's tests and behind the dev-only
/// `test-seams` feature (the `proxenos-sandbox` precedent), never in a
/// production build. The descriptor is built ONCE per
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
            let sddl = crate::pipe_security::host_pipe_sddl(&sid);
            // A racing first caller may have set it; either value is the same.
            let _ = OWNED.set(PipeSecurity::from_sddl(&sddl)?);
            OWNED.get().expect("set above")
        }
    };
    create_pipe_instance(name, first, security)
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

/// How [`NamedPipeState`] makes an instance: `(name, first, security)`.
#[cfg(windows)]
type CreateInstance = fn(&std::ffi::OsStr, bool, &PipeSecurity) -> std::io::Result<NamedPipeServer>;

/// Windows named-pipe listener state: the pre-created idle server instance
/// (replaced ahead of each accept) and the pipe name used to mint successors.
/// The slot's mutex is held only synchronously (never across an `await`), so a
/// plain `std::sync::Mutex` is correct.
#[cfg(windows)]
struct NamedPipeState {
    server: std::sync::Mutex<Option<HeldInstance<NamedPipeServer>>>,
    /// One accept at a time, held for the whole accept (gortyn/8.3 review,
    /// F3). Every caller runs one accept loop per listener; this makes that
    /// the only possible shape, since `accept` takes `&self`. While it is held
    /// nothing else takes from or refills the slot, which is what lets
    /// [`PendingInstance`] return a cancelled accept's instance there without
    /// ever dropping one that is already connected.
    accept_lock: tokio::sync::Mutex<()>,
    /// Whether the last create failed: the WARN-once streak of
    /// [`create_until_ready`] (gortyn/phase-8 review W5).
    create_failing: std::sync::atomic::AtomicBool,
    /// Whether the last connect failed: the WARN-once streak of
    /// [`next_pipe_client`]'s own failures.
    connect_failing: std::sync::atomic::AtomicBool,
    /// [`create_pipe_instance`] on every bind. A value, because a test cannot
    /// make Windows refuse an instance on demand: it sets its own.
    create: CreateInstance,
    /// The pids of anonymous clients [`Listener::accept`] already WARNed for
    /// (gortyn/8.3 review, N4); bounded by [`UNATTRIBUTED_WARN_CAP`].
    unattributed_warned: std::sync::Mutex<std::collections::HashSet<i32>>,
    name: std::ffi::OsString,
    /// The scoped security descriptor the first instance was created with,
    /// re-applied to every successor minted on accept. Required: no listener
    /// takes the OS default DACL (R39; gortyn/phase-8 review W12).
    security: PipeSecurity,
}

/// A client [`Listener::accept_raw_pipe`] accepted. A [`PeerInfo`] always
/// carries a SID (R39: an unreadable SID is an error, never a `PeerInfo`
/// without one), so a client whose token could not be read is its own variant
/// and can only be refused (gortyn/8.3 review, D3).
#[cfg(windows)]
pub enum RawPipeClient {
    /// Attributed by PID and SID.
    Attributed(PeerInfo, NamedPipeServer),
    /// The PID was read and the token was not: an anonymous-level open, or a
    /// failed impersonation. `error` is the read's cause.
    Unattributed {
        /// The client's process id, from `GetNamedPipeClientProcessId`.
        pid: i32,
        /// Why its SID could not be read.
        error: IpcError,
        /// The connected instance, for the caller to close.
        server: NamedPipeServer,
    },
}

/// How many distinct anonymous client pids [`Listener::accept`] WARNs for
/// before the rest log at debug: the host agent door's cap for its own
/// refused principals (proxenos-daemon's `REFUSAL_WARN_CAP`).
#[cfg_attr(not(windows), allow(dead_code))]
const UNATTRIBUTED_WARN_CAP: usize = 64;

/// Whether this anonymous client is the first of its pid, and so WARNs
/// (gortyn/8.3 review, N4). The pid is the only handle such a client has, so
/// a recycled pid reads as a repeat; the set is bounded, so a process looping
/// on fresh pids cannot grow it. Pure, so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
fn first_unattributed(warned: &mut std::collections::HashSet<i32>, pid: i32) -> bool {
    warned.len() < UNATTRIBUTED_WARN_CAP && warned.insert(pid)
}

/// What an instance has been through since it was created.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstanceStage {
    /// It waits for its one client.
    Listening,
    /// A client landed on it and has not been handed over yet.
    Connected,
    /// Its connect failed. It only holds the pipe's name until the next
    /// instance stands.
    ConnectFailed,
}

/// A pipe instance and its stage. The stage travels with it through the slot,
/// so an instance that is past `Listening` never gets a second connect: mio
/// starts a read into a buffer inside the handle when a connect completes, and
/// nothing empties it, so a second client could be handed the first one's bytes
/// (read in mio 1.2.0's source, not measured).
#[cfg_attr(not(windows), allow(dead_code))]
struct HeldInstance<T> {
    instance: T,
    stage: InstanceStage,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl<T> HeldInstance<T> {
    fn listening(instance: T) -> Self {
        Self {
            instance,
            stage: InstanceStage::Listening,
        }
    }
}

/// The instance an accept has in hand. Dropped before
/// [`PendingInstance::refill`] (the accept future was cancelled), it goes back
/// into the slot, stage and all, instead of closing.
#[cfg_attr(not(windows), allow(dead_code))]
struct PendingInstance<'a, T> {
    slot: &'a std::sync::Mutex<Option<HeldInstance<T>>>,
    held: Option<HeldInstance<T>>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl<T> PendingInstance<'_, T> {
    fn held(&mut self) -> &mut HeldInstance<T> {
        self.held.as_mut().expect("held until the refill")
    }

    /// Put `next` in the slot and only then give up the instance in hand, so
    /// one of the two holds the pipe's name throughout.
    fn refill(mut self, next: T) -> HeldInstance<T> {
        *self
            .slot
            .lock()
            .expect("named-pipe listener mutex poisoned") = Some(HeldInstance::listening(next));
        self.held.take().expect("held until the refill")
    }
}

impl<T> Drop for PendingInstance<'_, T> {
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            // Never panic in a drop: a poisoned slot is still a slot.
            let mut slot = self
                .slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // The accept lock makes this accept the slot's only user, so it is
            // empty here. Were it not, either instance would hold the name.
            if slot.is_none() {
                *slot = Some(held);
            }
        }
    }
}

/// Wait for a client on the slot's instance, stand the next instance up, and
/// return the connected one.
///
/// **The listener never closes its last instance** (`docs/future/0262`). The
/// pipe's name is free as soon as no instance of it is open, and another
/// account that creates it then keeps it. So the instance in hand, its client
/// connected or its connect failed, stays open until the next one stands, across
/// a create that keeps failing: the client waits and is then served. A cancelled
/// accept (the daemon's IPC loop drops one whenever reaping a finished connection
/// wins its select) returns it to the slot, and the next accept goes on from its
/// stage: straight to the refill when it already had its connect.
///
/// A failed connect is retried on the next instance after `pause`, so connects
/// that keep failing at once are a slow retry and never a spin: without a wait
/// this future would not yield, and its caller could not stop it. The next
/// instance is in the slot by then, and a client can already open it.
///
/// Every exit leaves an instance in the slot. Should it be empty all the same,
/// the create claims the name as a FIRST instance (`create(true)`): it waits
/// while the name is held and never joins a pipe that is already there.
///
/// The caller holds the accept lock. Generic over the instance, its connect and
/// its create, so the whole step runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
async fn next_pipe_client<T>(
    slot: &std::sync::Mutex<Option<HeldInstance<T>>>,
    create_failing: &std::sync::atomic::AtomicBool,
    connect_failing: &std::sync::atomic::AtomicBool,
    pause: std::time::Duration,
    rejected: &AtomicU64,
    connect: impl AsyncFn(&T) -> std::io::Result<()>,
    create: impl Fn(bool) -> std::io::Result<T>,
) -> T {
    loop {
        let taken = slot
            .lock()
            .expect("named-pipe listener mutex poisoned")
            .take();
        let held = match taken {
            Some(held) => held,
            None => HeldInstance::listening(
                create_until_ready(create_failing, pause, || create(true)).await,
            ),
        };
        let mut pending = PendingInstance {
            slot,
            held: Some(held),
        };

        // A client that opens and closes at once is NOT a failed connect
        // (gortyn/phase-8 review W13): mio 1.2.0 maps ERROR_NO_DATA (and
        // ERROR_PIPE_CONNECTED) to a SUCCESSFUL connect, so such a client goes on
        // to its attribution.
        let held = pending.held();
        if held.stage == InstanceStage::Listening {
            held.stage = match connect(&held.instance).await {
                Ok(()) => {
                    if connect_failing.swap(false, Ordering::Relaxed) {
                        tracing::info!("named-pipe listener is taking clients again");
                    }
                    InstanceStage::Connected
                }
                Err(error) => {
                    if connect_failing.swap(true, Ordering::Relaxed) {
                        tracing::debug!(%error, "named-pipe connect failed again");
                    } else {
                        tracing::warn!(
                            %error,
                            "named-pipe connect failed; replacing the instance (further \
                             failures at debug until one succeeds)"
                        );
                    }
                    rejected.fetch_add(1, Ordering::Relaxed);
                    InstanceStage::ConnectFailed
                }
            };
        }

        let next = create_until_ready(create_failing, pause, || create(false)).await;
        let held = pending.refill(next);
        if held.stage == InstanceStage::Connected {
            return held.instance;
        }
        drop(held);
        tokio::time::sleep(pause).await;
    }
}

/// A stream-socket listener that yields peer-credential-verified (UDS) or
/// attribution-tagged (vsock CID / named-pipe PID) connections.
pub struct Listener {
    inner: ListenerInner,
    /// UDS socket path, present only when `inner` is Unix. Used by
    /// [`Listener::socket_path`] and `Drop` cleanup.
    #[cfg(unix)]
    socket_path: Option<PathBuf>,
    /// The file that the bind made at `socket_path`. `Drop` removes that one only.
    #[cfg(unix)]
    socket_file: Option<SocketFile>,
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
    /// Both files are chmodded to `0600`. A socket that an ended daemon left at
    /// the path is replaced. One that something still listens on is not, nor is a
    /// file, a folder or a link: the bind refuses and leaves it (`socket_look`,
    /// `docs/future/0020`). No lock would do instead: two daemons with different
    /// state directories share this path.
    #[cfg(unix)]
    pub async fn bind(socket_path: PathBuf, discovery_path: PathBuf) -> Result<Self, IpcError> {
        let daemon_uid = current_uid();
        let accept_reserve = AcceptFdReserve::new();

        clear_leftover(&socket_path).await?;
        let inner = UnixListener::bind(&socket_path).map_err(|source| {
            // Somebody took the name since the look: theirs, not to be fought for.
            if source.kind() == std::io::ErrorKind::AddrInUse {
                IpcError::SocketChanged {
                    path: socket_path.clone(),
                }
            } else {
                IpcError::Bind {
                    path: socket_path.clone(),
                    source,
                }
            }
        })?;

        std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(SOCKET_MODE))?;
        let socket_file = socket_file(&socket_path)?;
        write_discovery_file(&discovery_path, &socket_path)?;

        Ok(Self {
            inner: ListenerInner::Unix(inner),
            socket_path: Some(socket_path),
            socket_file,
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
            socket_file: None,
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
    /// every successor minted on accept. The same string makes that SID the
    /// pipe object's OWNER, elevated or not, which is what
    /// [`crate::Connection::connect_pipe`]'s server check admits (review W1).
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
        Self::bind_pipe_inner(name, security)
    }

    #[cfg(windows)]
    fn bind_pipe_inner(name: std::ffi::OsString, security: PipeSecurity) -> Result<Self, IpcError> {
        let server =
            create_pipe_instance(&name, true, &security).map_err(|source| IpcError::Bind {
                path: PathBuf::from(&name),
                source,
            })?;
        Ok(Self {
            inner: ListenerInner::NamedPipe(NamedPipeState {
                server: std::sync::Mutex::new(Some(HeldInstance::listening(server))),
                accept_lock: tokio::sync::Mutex::new(()),
                create_failing: std::sync::atomic::AtomicBool::new(false),
                connect_failing: std::sync::atomic::AtomicBool::new(false),
                create: create_pipe_instance,
                unattributed_warned: std::sync::Mutex::default(),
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
    /// An instance create that fails is retried after a pause until it succeeds,
    /// while the connected client waits and the pipe's name stays held
    /// (`next_pipe_client`), so this arm returns no error and a caller that
    /// re-polls at once never spins.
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

    /// Accept the next named-pipe client as a RAW byte stream (gortyn/8.3,
    /// P8-18): the host agent door's bytes are the ssh-agent protocol, not
    /// this crate's framing, so [`Self::accept`]'s `Connection` would garble
    /// them.
    ///
    /// Everything else is [`Self::accept`]'s, by construction — the same loop:
    /// the next instance stood up before the client is returned, and the
    /// client attributed by PID and SID with `ImpersonateNamedPipeClient`
    /// bounded inside this crate. One difference (gortyn/8.3 review, F6 and
    /// D3): a client whose PID was read but whose TOKEN was not (an
    /// anonymous-level open, or a failed impersonation) is returned as
    /// [`RawPipeClient::Unattributed`], never as a [`PeerInfo`], so the door
    /// can refuse it with its own reason and the read's cause. proxd's own
    /// upstream dial opens that way, and the door names that configuration
    /// error. [`Self::accept`] drops such a client. A client whose PID cannot
    /// be read is dropped and counted here too. The caller gets the attributed
    /// stream and decides admission; it never gets a raw handle to attribute
    /// itself.
    #[cfg(windows)]
    pub async fn accept_raw_pipe(&self) -> Result<RawPipeClient, IpcError> {
        match &self.inner {
            ListenerInner::NamedPipe(state) => self.accept_pipe_server(state).await,
        }
    }

    /// [`Self::accept`] on a named pipe, with the client's process held open
    /// ([`PipeClientProcess`], owed release-readiness/t6/03).
    ///
    /// A process that cannot be opened is an answer and not a failed accept: the
    /// client is attributed all the same, and the HCS helper must still stop a VM
    /// for it. Only a request that needs the process refuses for want of it.
    #[cfg(windows)]
    pub async fn accept_with_client_process(
        &self,
    ) -> Result<(PeerInfo, Connection, std::io::Result<PipeClientProcess>), IpcError> {
        match &self.inner {
            ListenerInner::NamedPipe(state) => {
                let (peer, server) = self.accept_attributed(state).await?;
                let process = PipeClientProcess::open(&server, &peer);
                let conn = Connection::from_parts(server, peer.clone());
                Ok((peer, conn, process))
            }
        }
    }

    #[cfg(windows)]
    async fn accept_pipe(
        &self,
        state: &NamedPipeState,
    ) -> Result<(PeerInfo, Connection), IpcError> {
        let (peer, server) = self.accept_attributed(state).await?;
        Ok((peer.clone(), Connection::from_parts(server, peer)))
    }

    /// The next client whose SID could be read, on its pipe instance.
    #[cfg(windows)]
    async fn accept_attributed(
        &self,
        state: &NamedPipeState,
    ) -> Result<(PeerInfo, NamedPipeServer), IpcError> {
        loop {
            match self.accept_pipe_server(state).await? {
                RawPipeClient::Attributed(peer, server) => return Ok((peer, server)),
                // R39: a client without a readable SID is never served here.
                // Each pid WARNs once, as the door's refusals do (review N4):
                // a process opening this pipe anonymously in a loop must not
                // flood the log.
                RawPipeClient::Unattributed { pid, error, server } => {
                    let first = first_unattributed(
                        &mut state
                            .unattributed_warned
                            .lock()
                            .expect("named-pipe listener mutex poisoned"),
                        pid,
                    );
                    if first {
                        tracing::warn!(
                            pid,
                            %error,
                            "named-pipe client pid {pid} read, its SID unreadable; closing \
                             (later connections from this process log at debug)"
                        );
                    } else {
                        tracing::debug!(
                            pid,
                            %error,
                            "named-pipe client pid {pid} read, its SID unreadable; closing"
                        );
                    }
                    self.rejected.fetch_add(1, Ordering::Relaxed);
                    drop(server);
                }
            }
        }
    }

    #[cfg(windows)]
    async fn accept_pipe_server(&self, state: &NamedPipeState) -> Result<RawPipeClient, IpcError> {
        let _one_accepter = state.accept_lock.lock().await;
        loop {
            let server = next_pipe_client(
                &state.server,
                &state.create_failing,
                &state.connect_failing,
                PIPE_CREATE_RETRY_PAUSE,
                &self.rejected,
                async |server: &NamedPipeServer| server.connect().await,
                |first| (state.create)(&state.name, first, &state.security),
            )
            .await;
            match peer::read_named_pipe_client(&server) {
                Ok(peer) => return Ok(RawPipeClient::Attributed(peer, server)),
                Err((Some(pid), error)) => {
                    return Ok(RawPipeClient::Unattributed { pid, error, server });
                }
                Err((None, error)) => {
                    tracing::warn!(%error, "named-pipe client pid unreadable; closing");
                    self.rejected.fetch_add(1, Ordering::Relaxed);
                    drop(server);
                }
            }
        }
    }

    /// Number of connections rejected since the listener was bound.
    ///
    /// On Windows a client that a cancelled accept left waiting counts too, for
    /// as long as no later accept takes it up: read when the loop has ended, it
    /// is a client that nobody will serve.
    pub fn rejected_count(&self) -> u64 {
        let rejected = self.rejected.load(Ordering::Relaxed);
        #[cfg(windows)]
        let rejected = {
            let ListenerInner::NamedPipe(state) = &self.inner;
            let slot = state
                .server
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let waiting = slot
                .as_ref()
                .is_some_and(|held| held.stage == InstanceStage::Connected);
            rejected + u64::from(waiting)
        };
        rejected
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
            // Only the socket this listener made: the name may lead to a
            // successor's by now. `inner` is still open here, so the file's
            // number cannot have been given to another socket.
            if let Some(p) = &self.socket_path {
                match socket_file(p) {
                    Ok(None) => {}
                    Ok(now) if now == self.socket_file => {
                        let _ = std::fs::remove_file(p);
                    }
                    _ => tracing::warn!(
                        path = %p.display(),
                        "the daemon's socket path no longer leads to the socket that this \
                         daemon made; leaving it as it is"
                    ),
                }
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
/// uid equality, and in a sandbox that shares the host's kernel a process could
/// present the daemon's uid. The rule this function IS — same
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
/// COMPILES it. Its twins live in the daemon's `host_door_tests`, which run on
/// every lane since gortyn/8.1 (only the bind's tests there are `cfg(unix)`).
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

/// The Windows host agent door's pipe (gortyn/8.3, P8-17): the daemon pipe's
/// `-agent` twin — `\\.\pipe\proxenos` ⇒ `\\.\pipe\proxenos-agent`.
///
/// [`agent_door_socket_path`]'s rule applied to a pipe name, and the ONE
/// derivation on Windows: `proxd` binds it and `proxenos-ssh enable
/// --identity-agent` points OpenSSH at it, each from the pipe name the daemon
/// serves (`proxd`: its listener's; the client: `--pipe`, else the default).
/// The suffix is the socket's `-agent.sock` minus the extension, which a pipe
/// name does not have.
///
/// The twin's reach is the host pipe's by construction, as the socket's is the
/// IPC socket's: the daemon binds it through `Listener::bind_pipe`, the
/// host pipe's own call, so it carries the same scoped DACL. The daemon pipe's
/// name is not SID-namespaced (`default_pipe_name`), so neither is the twin:
/// a second user's daemon on one box refuses at the twin's bind, as it would at
/// the host pipe's.
///
/// `None` unless `pipe` is a local pipe path whose twin is one too (the
/// 256-unit name limit, [`is_local_pipe_path`]), and unless its name is one
/// Win32's open leaves as written ([`pipe_name_opens_as_written`]). Such a
/// name would be listed under one spelling and opened under another, so
/// proxd's early check, its bind and `enable` could each name a different
/// pipe. It is refused, never rewritten (gortyn/8.3 review, D4). Each caller
/// phrases its own refusal. Pure string arithmetic, so every lane compiles and
/// tables it.
pub fn agent_door_pipe_name(pipe: &Path) -> Option<PathBuf> {
    local_pipe_name_opened_as_written(pipe)?;
    let mut twin = pipe.as_os_str().to_os_string();
    twin.push("-agent");
    let twin = PathBuf::from(twin);
    is_local_pipe_path(&twin).then_some(twin)
}

/// Whether Win32's open leaves a pipe NAME as written: no `/` (turned into
/// `\`, with `.` and `..` resolved) and no trailing dot or space (dropped),
/// as proxenos-daemon's `the_door_pipe_refusal_agrees_with_what_the_os_opens`
/// measures on the Windows lane. The ONE predicate, and every caller reaches
/// it through [`local_pipe_name_opened_as_written`]: [`agent_door_pipe_name`]
/// applies it to the daemon pipe's name, and `enable` applies it again to the
/// door name it writes (gortyn/8.3 review, N3).
pub fn pipe_name_opens_as_written(name: &str) -> bool {
    !(name.contains('/') || name.ends_with(['.', ' ']))
}

/// The name of a local pipe path ([`local_pipe_name`], the prefix test) that
/// Win32's open leaves as written ([`pipe_name_opens_as_written`]), or `None`
/// (gortyn/phase-8 review, the #667 round): the prefix test reads the text and the open reads it
/// normalized, so a name that passes the first alone can open elsewhere —
/// `\\.\pipe\x/../../UNC/h/p/n` resolves to `\\.\UNC\h\p\n`, a remote pipe
/// (`GetFullPathNameW` on mjolnir, 2026-10-16). The ONE composition of the
/// two: every path proxd or a client dials, binds, or writes for OpenSSH to
/// open goes through it — `Connection::connect_pipe`,
/// [`agent_door_pipe_name`], the daemon's upstream checks, and
/// `proxenos-ssh`'s `--pipe` reading and `IdentityAgent` line — so a further
/// rewrite Win32 performs is refused at one place. Pure string arithmetic, so
/// every lane compiles and tables it.
pub fn local_pipe_name_opened_as_written(path: &Path) -> Option<&str> {
    local_pipe_name(path).filter(|name| pipe_name_opens_as_written(name))
}

/// The two local pipe-path prefixes, matched case-insensitively.
const LOCAL_PIPE_PREFIXES: [&[u8]; 2] = [br"\\.\pipe\", br"\\?\pipe\"];

/// A local named-pipe path (gortyn/8.1, P8-11; moved here from the daemon's
/// config at gortyn/8.3 so the door's derivation and every pipe-name check
/// share it): the `\\.\pipe\` or `\\?\pipe\` prefix, either case, then a
/// non-empty name with no further `\` or NUL, at most 256 UTF-16 units in all
/// (the Win32 limit on a pipe name). Byte-level and platform-independent, so
/// its table runs on every lane; the remote form (`\\server\pipe\…`) is not
/// local and is not accepted.
pub fn is_local_pipe_path(path: &Path) -> bool {
    local_pipe_name(path).is_some()
}

/// The name a local pipe path carries after its prefix — `proxenos-agent` for
/// `\\.\pipe\proxenos-agent` — or `None` for anything [`is_local_pipe_path`]
/// refuses. NPFS compares names case-insensitively, so callers that compare
/// two names do so too (`eq_ignore_ascii_case`).
pub fn local_pipe_name(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    let bytes = text.as_bytes();
    let prefix = bytes.get(..LOCAL_PIPE_PREFIXES[0].len())?;
    if !LOCAL_PIPE_PREFIXES
        .iter()
        .any(|local| prefix.eq_ignore_ascii_case(local))
    {
        return None;
    }
    let name = &text[prefix.len()..];
    (!name.is_empty()
        && !name.contains('\\')
        && !name.contains('\0')
        && text.encode_utf16().count() <= 256)
        .then_some(name)
}

/// Whether a local named pipe of this name EXISTS, judged without opening it
/// (gortyn/8.3, P8-20 and the daemon's early door check).
///
/// Opening a pipe is a connection: it takes one of the server's instances, and
/// at the host agent door it would raise a request on the owner's behalf —
/// the reason the Unix door's check is an `lstat` and never a connect. So this
/// lists the pipe namespace (`\\.\pipe\*`, which `read_dir` reaches through
/// `FindFirstFileW`, a directory query on the named-pipe file system) and
/// compares names; it opens no instance. A pipe whose every instance is busy
/// is still listed, so busy reads as present, never as absent.
///
/// What it cannot establish is WHOSE pipe it is: without a handle there is no
/// owner to read, so "a pipe of that name exists" is the whole answer (the
/// gortyn/phase-8 PRD's Q-2: the first-instance bind and the daemon's startup
/// refusal are the compensators). An `Err` is a listing that failed, which a
/// caller must not read as absent or as present.
#[cfg(windows)]
pub fn pipe_exists(pipe: &Path) -> std::io::Result<bool> {
    let name = local_pipe_name(pipe).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a local pipe path", pipe.display()),
        )
    })?;
    for entry in std::fs::read_dir(r"\\.\pipe\")? {
        if entry?
            .file_name()
            .to_str()
            .is_some_and(|listed| listed.eq_ignore_ascii_case(name))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every owner-authority listener the daemon binds in its runtime directory,
/// named from the IPC socket's path: the socket itself and the host agent door
/// beside it ([`agent_door_socket_path`]). This is the ONE list: the N12
/// runtime-dir hook warns on a sandbox bind naming any of these exactly, and a
/// real-daemon test enumerates the sockets `proxd` actually leaves in its
/// runtime directory and requires them to be this set, so a new listener that
/// lands there without joining the list fails that test rather than silently
/// escaping the hook (gortyn/4.6 review F-35).
///
/// On Windows (gortyn/8.3, P8-17) the daemon listens on a pipe and its
/// "runtime directory" is the pipe namespace: the list is the pipe and its
/// door twin ([`agent_door_pipe_name`]), chosen by the path's SHAPE so the
/// table runs on every lane. N12's create-time hook has nothing to warn about
/// there (no sandbox bind can name a pipe); the list serves the real-daemon
/// enumeration of `\\.\pipe\`.
pub fn runtime_dir_listeners(socket_path: &Path) -> Vec<PathBuf> {
    let mut listeners = vec![socket_path.to_path_buf()];
    if is_local_pipe_path(socket_path) {
        listeners.extend(agent_door_pipe_name(socket_path));
    } else {
        listeners.extend(agent_door_socket_path(socket_path));
    }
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

/// The environment variable a TEST build reads for the daemon's pipe name
/// ([`host_pipe_name`]).
#[cfg(all(windows, any(test, feature = "test-seams")))]
pub const TEST_PIPE_NAME_ENV: &str = "PROXENOS_TEST_PIPE_NAME";

/// The pipe THIS daemon serves: [`default_pipe_name`] — always, in a production
/// build, where the name is fixed and nothing can move it.
///
/// Under the dev-only `test-seams` feature alone (the `proxenos-sandbox`
/// precedent) a set `TEST_PIPE_NAME_ENV` names the pipe instead. Only
/// `proxenos-daemon`'s `[dev-dependencies]` turns that feature on, so a build
/// that compiles no test target links none of this — every shipped proxd is
/// one (the bundles, the release and selfhost run `cargo build --release -p
/// proxenos-daemon …`; `cargo tree -e features,normal` shows no `test-seams`).
/// A proxd built in a test-enabled invocation (`cargo nextest`, `cargo build
/// --all-targets`) does carry it, and such a binary is never a seat's. The
/// pipe name is machine-global and one fixed name allows one daemon per box,
/// so a hermetic real-daemon test on a box that already runs a seat (the
/// self-hosted Windows runner is one) cannot otherwise bind at all
/// (gortyn/8.3, operator ruling 2026-10-14: a test-only name, not a stopped
/// seat). The value must be a local pipe path; anything else refuses rather
/// than falling back, so a test that meant to move the pipe never silently
/// takes the seat's.
#[cfg(windows)]
pub fn host_pipe_name() -> std::io::Result<std::ffi::OsString> {
    #[cfg(any(test, feature = "test-seams"))]
    if let Some(name) = std::env::var_os(TEST_PIPE_NAME_ENV) {
        if !is_local_pipe_path(Path::new(&name)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{TEST_PIPE_NAME_ENV}={name:?} is not a local pipe path"),
            ));
        }
        return Ok(name);
    }
    Ok(default_pipe_name())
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

// gortyn/8.3 (P8-17, P8-20): the pipe-name arithmetic. Byte-level, so these
// tables run identically on every lane — Windows is not their only reader.
#[cfg(test)]
mod pipe_name_tests {
    use super::{
        UNATTRIBUTED_WARN_CAP, agent_door_pipe_name, first_unattributed, is_local_pipe_path,
        local_pipe_name, runtime_dir_listeners,
    };
    use std::path::{Path, PathBuf};

    /// P8-11 / gortyn/8.1 kickoff Q1 (moved with the predicate at 8.3): what
    /// counts as a local named-pipe path.
    #[test]
    fn pipe_paths_are_the_two_local_prefixes_and_a_plain_name_table() {
        let long_name = format!(r"\\.\pipe\{}", "a".repeat(256 - 9));
        let too_long = format!(r"\\.\pipe\{}", "a".repeat(256 - 9 + 1));
        let cases: &[(&str, &str, bool)] = &[
            (
                "the agent service's pipe",
                r"\\.\pipe\openssh-ssh-agent",
                true,
            ),
            ("the \\\\?\\ form", r"\\?\pipe\openssh-ssh-agent", true),
            (
                "the prefix in any case",
                r"\\.\PIPE\openssh-ssh-agent",
                true,
            ),
            ("a name in any case", r"\\.\pipe\OpenSSH-SSH-Agent", true),
            ("the 256-unit limit", &long_name, true),
            ("one past the limit", &too_long, false),
            ("an empty name", r"\\.\pipe\", false),
            ("a further backslash", r"\\.\pipe\a\b", false),
            ("a NUL in the name", "\\\\.\\pipe\\a\0b", false),
            ("a remote pipe", r"\\server\pipe\openssh-ssh-agent", false),
            ("a device that is not a pipe", r"\\.\COM1", false),
            ("forward slashes", "//./pipe/openssh-ssh-agent", false),
            ("a drive path", r"C:\Users\x\agent.sock", false),
            ("a Unix socket", "/run/user/501/agent.sock", false),
            (
                "Git Bash's MSYS socket",
                "/tmp/ssh-XXXXXXa1b2c3/agent.1234",
                false,
            ),
            ("a leading space", r" \\.\pipe\openssh-ssh-agent", false),
            ("empty", "", false),
        ];
        for (case, path, expected) in cases {
            assert_eq!(
                is_local_pipe_path(Path::new(path)),
                *expected,
                "{case}: {path:?}"
            );
        }
        assert_eq!(
            local_pipe_name(Path::new(r"\\?\PIPE\Proxenos-Agent")),
            Some("Proxenos-Agent"),
            "the name, as spelled, after either prefix"
        );
        assert_eq!(local_pipe_name(Path::new("/run/user/501/x.sock")), None);
    }

    /// gortyn/8.3 review, N4: the host IPC pipe WARNs once per anonymous pid —
    /// a repeat is silent, a NEW pid still WARNs — and past the cap every new
    /// pid logs at debug.
    #[test]
    fn the_unattributed_pipe_client_warnings_table() {
        let mut warned = std::collections::HashSet::new();
        assert!(first_unattributed(&mut warned, 20));
        assert!(!first_unattributed(&mut warned, 20), "a repeat of the pid");
        assert!(first_unattributed(&mut warned, 21), "a NEW anonymous pid");

        let mut full = std::collections::HashSet::new();
        for pid in 0..i32::try_from(UNATTRIBUTED_WARN_CAP).unwrap() {
            assert!(first_unattributed(&mut full, pid));
        }
        assert!(
            !first_unattributed(&mut full, -1),
            "past the cap a new pid logs at debug"
        );
    }

    /// P8-17: ONE derivation, the socket rule's pipe arm — the daemon pipe's
    /// `-agent` twin, spelled exactly as the input spells its prefix and name,
    /// and nothing for an input that is not a local pipe or a twin past the
    /// name limit.
    #[test]
    fn the_door_pipe_is_the_daemon_pipes_agent_twin_table() {
        let at_limit = format!(r"\\.\pipe\{}", "p".repeat(256 - 9 - "-agent".len()));
        let past_limit = format!(r"\\.\pipe\{}", "p".repeat(256 - 9 - "-agent".len() + 1));
        let cases: &[(&str, &str, Option<String>)] = &[
            (
                "the daemon's default pipe",
                r"\\.\pipe\proxenos",
                Some(r"\\.\pipe\proxenos-agent".into()),
            ),
            (
                "the \\\\?\\ form keeps its prefix",
                r"\\?\pipe\proxenos",
                Some(r"\\?\pipe\proxenos-agent".into()),
            ),
            (
                "case is kept, never folded",
                r"\\.\PIPE\Proxenos",
                Some(r"\\.\PIPE\Proxenos-agent".into()),
            ),
            (
                "a --pipe a test or a second seat chose",
                r"\\.\pipe\proxenos-e2e-7",
                Some(r"\\.\pipe\proxenos-e2e-7-agent".into()),
            ),
            (
                "a twin exactly at the limit",
                &at_limit,
                Some(format!("{at_limit}-agent")),
            ),
            ("a twin one past the limit", &past_limit, None),
            ("a `/` Win32's open rewrites", r"\\.\pipe\x/proxenos", None),
            (
                "a `..` segment, even verbatim",
                r"\\?\pipe\a/../proxenos",
                None,
            ),
            ("a trailing dot", r"\\.\pipe\proxenos.", None),
            ("a trailing space", r"\\.\pipe\proxenos ", None),
            (
                "an interior dot is no rewrite",
                r"\\.\pipe\pro.xenos",
                Some(r"\\.\pipe\pro.xenos-agent".into()),
            ),
            (
                "a Unix socket is the socket rule's",
                "/run/user/1000/proxenos-1000.sock",
                None,
            ),
            (
                "forward slashes are not a pipe path",
                "//./pipe/proxenos",
                None,
            ),
            ("a remote pipe", r"\\server\pipe\proxenos", None),
            ("an empty name", r"\\.\pipe\", None),
        ];
        for (case, pipe, expected) in cases {
            assert_eq!(
                agent_door_pipe_name(Path::new(pipe)),
                expected.as_ref().map(PathBuf::from),
                "{case}: {pipe:?}"
            );
        }
    }

    /// P8-17: the owner-authority list's pipe arm — chosen by the path's
    /// shape, so the Windows rows run on every lane — and the socket arm
    /// unchanged.
    #[test]
    fn the_listener_list_names_the_pipe_and_its_twin_or_the_socket_and_its_sibling() {
        assert_eq!(
            runtime_dir_listeners(Path::new(r"\\.\pipe\proxenos")),
            vec![
                PathBuf::from(r"\\.\pipe\proxenos"),
                PathBuf::from(r"\\.\pipe\proxenos-agent")
            ]
        );
        assert_eq!(
            runtime_dir_listeners(Path::new("/run/user/1000/proxenos-1000.sock")),
            vec![
                PathBuf::from("/run/user/1000/proxenos-1000.sock"),
                PathBuf::from("/run/user/1000/proxenos-1000-agent.sock")
            ]
        );
    }
}

// gortyn/phase-8 review W5 and W15: the create retry's decision logic (a pure
// helper, run here on every lane) and the Windows-only creator read as text, so
// every lane pins it too.
#[cfg(test)]
mod pipe_create_retry_tests {
    use super::create_until_ready;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    /// A create that fails `n` times is retried after a pause each time —
    /// never a spin, never an error handed to the caller's loop — and the
    /// listener's streak flag is clear once it succeeds. A short REAL clock:
    /// this crate's dev tokio has no `test-util`. The lower bound is the pin
    /// (a retry without the pause takes ~0); no upper bound, for a busy CI box.
    #[tokio::test]
    async fn an_empty_slot_create_that_fails_retries_after_a_pause_table() {
        const PAUSE: Duration = Duration::from_millis(20);
        // (case, failures before success, streak flag going in)
        let cases: &[(&str, u32, bool)] = &[
            ("succeeds at once", 0, false),
            ("fails once", 1, false),
            ("fails three times", 3, false),
            ("a streak from an earlier accept ends", 0, true),
            ("a streak from an earlier accept continues", 2, true),
        ];
        for (case, failures, failing_before) in cases {
            let failing = AtomicBool::new(*failing_before);
            let attempts = AtomicU32::new(0);
            let started = Instant::now();
            let got = create_until_ready(&failing, PAUSE, || {
                let n = attempts.fetch_add(1, Ordering::Relaxed);
                if n < *failures {
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                } else {
                    Ok(n)
                }
            })
            .await;
            assert_eq!(got, *failures, "{case}: the instance of the first success");
            assert_eq!(attempts.load(Ordering::Relaxed), failures + 1, "{case}");
            assert!(
                started.elapsed() >= PAUSE * *failures,
                "{case}: one pause per failure, got {:?}",
                started.elapsed()
            );
            assert!(
                !failing.load(Ordering::Relaxed),
                "{case}: a success ends the streak"
            );
        }
    }

    /// While the create keeps failing the accept stays PENDING (no error
    /// reaches the caller, whose loop would re-poll at once), and the streak
    /// flag is set for the next accept to continue.
    #[tokio::test]
    async fn a_create_that_keeps_failing_keeps_the_accept_pending() {
        let failing = AtomicBool::new(false);
        let attempts = AtomicU32::new(0);
        let pending = tokio::time::timeout(
            Duration::from_millis(250),
            create_until_ready(
                &failing,
                Duration::from_millis(100),
                || -> std::io::Result<()> {
                    attempts.fetch_add(1, Ordering::Relaxed);
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                },
            ),
        )
        .await;
        assert!(
            pending.is_err(),
            "a failing create never resolves the accept"
        );
        let made = attempts.load(Ordering::Relaxed);
        assert!(
            (1..=4).contains(&made),
            "~one attempt per pause, never a spin: {made}"
        );
        assert!(failing.load(Ordering::Relaxed), "the streak carries over");
    }

    /// W15: `PIPE_REJECT_REMOTE_CLIENTS` is set explicitly on every instance —
    /// in the ONE creator, before the create — and nothing in this file turns
    /// it off. W12: that creator takes a REQUIRED descriptor, so its one
    /// create is the security-attributes one; the OS-default `create(` is
    /// never reached.
    #[test]
    fn every_pipe_instance_rejects_remote_clients_explicitly() {
        // A Windows checkout is CRLF: the `\n}\n` end match below needs LF.
        let source = include_str!("listener.rs").replace("\r\n", "\n");
        let start = source
            .find("fn create_pipe_instance(")
            .expect("the one pipe-instance creator");
        let body = &source[start..start + source[start..].find("\n}\n").expect("its end")];
        let set = body
            .find("opts.reject_remote_clients(true);")
            .unwrap_or_else(|| panic!("the creator sets it explicitly: {body}"));
        let create = body
            .find("create_with_security_attributes_raw(")
            .expect("the scoped create");
        assert!(set < create, "set before the create");
        assert!(
            !body.contains("opts.create("),
            "no create without the scoped descriptor: {body}"
        );
        assert!(
            body.contains("security: &PipeSecurity,"),
            "the descriptor is required, never an Option: {body}"
        );
        assert!(
            !source.contains(concat!("reject_remote_clients(", "false")),
            "nothing turns remote rejection off"
        );
        // Production code ends where the first test module begins.
        let production = &source[..source
            .find("mod accept_fault_tests")
            .expect("the first test module")];
        assert_eq!(
            production
                .matches(concat!("ServerOptions", "::new()"))
                .count(),
            1,
            "every production pipe instance comes from the one creator"
        );
    }
}

// `docs/future/0262`: the accept step over stand-in instances, on every lane.
// `pipe_refill_tests` runs it over real pipes.
#[cfg(test)]
mod next_pipe_client_tests {
    use super::{HeldInstance, InstanceStage, next_pipe_client};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::Duration;

    const PAUSE: Duration = Duration::from_millis(5);
    /// Several pauses; then the accept is dropped.
    const CANCEL_AFTER: Duration = Duration::from_millis(60);
    /// More connects than pauses fit into [`CANCEL_AFTER`], many times over.
    const SPIN: usize = 200;

    struct Instance<'a> {
        id: u32,
        closed: &'a Mutex<Vec<u32>>,
    }

    impl Drop for Instance<'_> {
        fn drop(&mut self) {
            self.closed.lock().unwrap().push(self.id);
        }
    }

    /// A listener's state over stand-ins. The bind's instance is 0; the n-th
    /// create, if it succeeds, makes instance n.
    struct Rig<'a> {
        slot: Mutex<Option<HeldInstance<Instance<'a>>>>,
        closed: &'a Mutex<Vec<u32>>,
        create_failing: AtomicBool,
        connect_failing: AtomicBool,
        rejected: AtomicU64,
        /// This many further creates fail.
        failures: Mutex<u32>,
        /// `first`, per create.
        creates: Mutex<Vec<bool>>,
        /// The ids connected, in order.
        connects: Mutex<Vec<u32>>,
        /// This many further connects fail, at once.
        bad_connects: Mutex<u32>,
    }

    impl<'a> Rig<'a> {
        fn new(closed: &'a Mutex<Vec<u32>>, failures: u32, bad_connects: u32) -> Self {
            Self {
                slot: Mutex::new(Some(HeldInstance::listening(Instance { id: 0, closed }))),
                closed,
                create_failing: AtomicBool::new(false),
                connect_failing: AtomicBool::new(false),
                rejected: AtomicU64::new(0),
                failures: Mutex::new(failures),
                creates: Mutex::default(),
                connects: Mutex::default(),
                bad_connects: Mutex::new(bad_connects),
            }
        }

        async fn accept(&self) -> Instance<'a> {
            next_pipe_client(
                &self.slot,
                &self.create_failing,
                &self.connect_failing,
                PAUSE,
                &self.rejected,
                async |instance: &Instance<'a>| {
                    let mut connects = self.connects.lock().unwrap();
                    connects.push(instance.id);
                    // A spin never yields, so no timeout would end it.
                    assert!(
                        connects.len() < SPIN,
                        "the accept spins on a failing connect"
                    );
                    let mut bad_connects = self.bad_connects.lock().unwrap();
                    if *bad_connects > 0 {
                        *bad_connects -= 1;
                        Err(std::io::Error::other("the rig's failed connect"))
                    } else {
                        Ok(())
                    }
                },
                |first| self.create(first),
            )
            .await
        }

        fn create(&self, first: bool) -> std::io::Result<Instance<'a>> {
            if let Some(in_hand) = self.connects.lock().unwrap().last() {
                assert!(
                    !self.closed.lock().unwrap().contains(in_hand),
                    "instance {in_hand} closed before the next one stood: the name was free"
                );
            }
            let mut creates = self.creates.lock().unwrap();
            creates.push(first);
            let mut failures = self.failures.lock().unwrap();
            if *failures > 0 {
                *failures -= 1;
                return Err(std::io::Error::other("the rig's failed create"));
            }
            Ok(Instance {
                id: u32::try_from(creates.len()).unwrap(),
                closed: self.closed,
            })
        }

        /// An accept its caller drops while the rig still fails.
        async fn cancelled_accept(&self) {
            let accepted = tokio::time::timeout(CANCEL_AFTER, self.accept()).await;
            assert!(
                accepted.is_err(),
                "the accept stays pending while the rig fails"
            );
        }

        fn in_slot(&self) -> Option<(u32, InstanceStage)> {
            let slot = self.slot.lock().unwrap();
            slot.as_ref().map(|held| (held.instance.id, held.stage))
        }

        fn connects(&self) -> Vec<u32> {
            self.connects.lock().unwrap().clone()
        }
    }

    /// The instance in hand stays open across a create that keeps failing (the
    /// rig's create asserts it on every attempt). A connected one's client is
    /// then the client served, uncounted; one whose connect failed closes once
    /// its replacement stands, counted once.
    #[tokio::test]
    async fn the_instance_in_hand_outlives_a_failing_create_table() {
        // (case, bad connect, the instance served, closed, connects, rejected)
        type Row = (&'static str, bool, u32, &'static [u32], &'static [u32], u64);
        let cases: &[Row] = &[
            ("a connected client waits", false, 0, &[], &[0], 0),
            ("a failed connect is replaced", true, 4, &[0], &[0, 4], 1),
        ];
        for (case, bad_connect, served, closed_ids, connects, rejected) in cases {
            let closed = Mutex::default();
            let rig = Rig::new(&closed, 3, u32::from(*bad_connect));
            let client = rig.accept().await;
            assert_eq!(client.id, *served, "{case}");
            assert_eq!(*closed.lock().unwrap(), *closed_ids, "{case}");
            assert_eq!(rig.connects(), *connects, "{case}");
            assert_eq!(rig.rejected.load(Ordering::Relaxed), *rejected, "{case}");
            assert!(
                matches!(rig.in_slot(), Some((_, InstanceStage::Listening))),
                "{case}: the next instance is in the slot"
            );
            assert!(
                rig.creates.lock().unwrap().iter().all(|first| !first),
                "{case}: a successor joins the listener's own pipe"
            );
        }
    }

    /// A cancelled accept returns the instance in hand to the slot with its
    /// stage, open, whichever way its connect ended.
    #[tokio::test]
    async fn a_cancelled_refill_puts_the_held_instance_back_table() {
        for (case, bad_connect, stage) in [
            ("connected", false, InstanceStage::Connected),
            ("connect failed", true, InstanceStage::ConnectFailed),
        ] {
            let closed = Mutex::default();
            let rig = Rig::new(&closed, u32::MAX, u32::from(bad_connect));
            rig.cancelled_accept().await;
            assert_eq!(rig.in_slot(), Some((0, stage)), "{case}");
            assert_eq!(*closed.lock().unwrap(), Vec::<u32>::new(), "{case}");
        }
    }

    /// An instance that has had its connect never gets another: the accepts
    /// after a cancelled one go straight to the refill. A second connect could
    /// give a second client the first one's bytes.
    #[tokio::test]
    async fn an_instance_past_its_connect_is_never_connected_again_table() {
        for (case, bad_connect) in [("connected", false), ("connect failed", true)] {
            let closed = Mutex::default();
            let rig = Rig::new(&closed, u32::MAX, u32::from(bad_connect));
            for _ in 0..3 {
                rig.cancelled_accept().await;
            }
            assert_eq!(rig.connects(), [0], "{case}: while the create fails");
            *rig.failures.lock().unwrap() = 0;
            let client = rig.accept().await;
            assert_eq!(client.id == 0, !bad_connect, "{case}: who is served");
            assert_eq!(
                rig.connects().iter().filter(|id| **id == 0).count(),
                1,
                "{case}: after the create recovers"
            );
            assert_eq!(
                rig.rejected.load(Ordering::Relaxed),
                u64::from(bad_connect),
                "{case}: a failed connect is counted once"
            );
        }
    }

    /// Connects that keep failing at once, with creates that work: each retry
    /// waits, so the accept can be dropped, and the next instance is in the slot.
    /// The streak ends with the first client.
    #[tokio::test]
    async fn a_connect_that_keeps_failing_is_a_slow_retry() {
        let closed = Mutex::default();
        let rig = Rig::new(&closed, 0, u32::MAX);
        rig.cancelled_accept().await;
        assert!(rig.connects().len() > 1, "it tried again");
        assert!(matches!(rig.in_slot(), Some((_, InstanceStage::Listening))));
        assert!(rig.connect_failing.load(Ordering::Relaxed));
        assert!(!rig.create_failing.load(Ordering::Relaxed));

        *rig.bad_connects.lock().unwrap() = 0;
        rig.accept().await;
        assert!(!rig.connect_failing.load(Ordering::Relaxed));
    }

    /// An EMPTY slot claims the name as a FIRST instance on every attempt, so
    /// it never joins a pipe another account holds; only the refill after it,
    /// with this listener's own instance open, creates a successor.
    #[tokio::test]
    async fn an_empty_slot_claims_the_name_as_a_first_instance() {
        let closed = Mutex::default();
        let rig = Rig::new(&closed, 2, 0);
        drop(rig.slot.lock().unwrap().take());
        let client = rig.accept().await;
        assert_eq!(client.id, 3);
        assert_eq!(*rig.creates.lock().unwrap(), [true, true, true, false]);
    }
}

// `docs/future/0262` over real pipes, with a create that fails on demand: what
// Windows does with the name while the listener holds its last instance.
#[cfg(all(test, windows))]
mod pipe_refill_tests {
    use super::{Listener, ListenerInner, RawPipeClient, create_pipe_instance, pipe_exists};
    use crate::pipe_security::PipeSecurity;
    use std::collections::HashSet;
    use std::ffi::{OsStr, OsString};
    use std::path::Path;
    use std::sync::{LazyLock, Mutex};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    const ERROR_ACCESS_DENIED: i32 = 5;
    /// Long enough for several create retries.
    const WHILE_FAILING: Duration = Duration::from_millis(400);
    const PATIENCE: Duration = Duration::from_secs(5);

    /// The pipes whose creates fail, and every failure served.
    static FAILING: LazyLock<Mutex<HashSet<OsString>>> = LazyLock::new(Mutex::default);
    static FAILED: Mutex<Vec<OsString>> = Mutex::new(Vec::new());

    fn create_unless_failing(
        name: &OsStr,
        first: bool,
        security: &PipeSecurity,
    ) -> std::io::Result<NamedPipeServer> {
        if FAILING.lock().unwrap().contains(name) {
            FAILED.lock().unwrap().push(name.to_owned());
            return Err(std::io::Error::other("the rig's failed create"));
        }
        create_pipe_instance(name, first, security)
    }

    struct Rig {
        name: OsString,
        listener: Listener,
    }

    impl Rig {
        fn bind(tag: &str) -> Self {
            let name = OsString::from(format!(
                r"\\.\pipe\proxenos-refill-{tag}-{}",
                std::process::id()
            ));
            let mut listener = Listener::bind_pipe(name.clone()).expect("bind");
            let ListenerInner::NamedPipe(state) = &mut listener.inner;
            state.create = create_unless_failing;
            Self { name, listener }
        }

        fn fail_creates(&self) {
            FAILING.lock().unwrap().insert(self.name.clone());
        }

        fn heal(&self) {
            let failed = FAILED.lock().unwrap();
            assert!(
                failed.iter().filter(|name| **name == self.name).count() > 1,
                "the rig's create failed, and was retried"
            );
            FAILING.lock().unwrap().remove(&self.name);
        }

        /// Another process's attempt to take the name, made with more rights
        /// than another account has: this account's.
        fn assert_name_held(&self) {
            assert!(pipe_exists(Path::new(&self.name)).expect("listed"));
            let claim = claim(&self.name).expect_err("the name was free to take");
            assert_eq!(claim.raw_os_error(), Some(ERROR_ACCESS_DENIED), "{claim}");
        }

        async fn accept(&self) -> NamedPipeServer {
            match tokio::time::timeout(PATIENCE, self.listener.accept_raw_pipe())
                .await
                .expect("accepted in time")
                .expect("accept")
            {
                RawPipeClient::Attributed(peer, server) => {
                    assert_eq!(peer.pid, i32::try_from(std::process::id()).ok());
                    server
                }
                RawPipeClient::Unattributed { error, .. } => panic!("unattributed: {error}"),
            }
        }
    }

    fn claim(name: &OsStr) -> std::io::Result<NamedPipeServer> {
        ServerOptions::new().first_pipe_instance(true).create(name)
    }

    /// Claims `name` once its last handle has closed.
    async fn claim_when_free(name: &OsStr) -> NamedPipeServer {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            match claim(name) {
                Ok(server) => return server,
                Err(error) => assert!(tokio::time::Instant::now() < deadline, "{error}"),
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn read4(server: &mut NamedPipeServer) -> [u8; 4] {
        let mut got = [0u8; 4];
        tokio::time::timeout(PATIENCE, server.read_exact(&mut got))
            .await
            .expect("read in time")
            .expect("read");
        got
    }

    /// Owed release-readiness/t6/03: the accept that hands out the client's
    /// process attributes and frames as [`Listener::accept`] does.
    #[tokio::test]
    async fn an_accept_with_the_clients_process_serves_the_same_connection() {
        use crate::Connection;
        use proxenos_proto::ipc::PingRequest;

        let rig = Rig::bind("process");
        let name = rig.name.to_str().expect("utf-8").to_owned();
        let client = async {
            let mut client = Connection::connect_pipe(&name).await.expect("connect");
            client.send(&PingRequest {}).await.expect("send");
            client
        };
        let (accepted, _client) = tokio::time::timeout(PATIENCE, async {
            tokio::join!(rig.listener.accept_with_client_process(), client)
        })
        .await
        .expect("in time");
        let (peer, mut conn, process) = accepted.expect("accept");
        assert_eq!(peer.pid, i32::try_from(std::process::id()).ok());
        assert_eq!(conn.peer().sid, peer.sid);
        process.expect("the client is connected, so its process is held");
        let request: Option<PingRequest> = conn.recv().await.expect("recv");
        assert!(request.is_some(), "the request arrives");
    }

    /// While the refill fails, the connected instance keeps the name; when it
    /// recovers, the client that waited is served. The control: with every
    /// handle closed the same claim succeeds.
    #[tokio::test]
    async fn a_failing_refill_never_frees_the_name_and_then_serves_the_client() {
        let rig = Rig::bind("held");
        rig.fail_creates();
        let mut client = ClientOptions::new().open(&rig.name).expect("open");
        client.write_all(b"ping").await.expect("write");
        let mut server = {
            let mut accept = std::pin::pin!(rig.accept());
            assert!(
                tokio::time::timeout(WHILE_FAILING, accept.as_mut())
                    .await
                    .is_err(),
                "no accept while the refill fails"
            );
            rig.assert_name_held();
            rig.heal();
            accept.await
        };
        assert_eq!(&read4(&mut server).await, b"ping");
        let Rig { name, listener } = rig;
        drop((client, server, listener));
        claim_when_free(&name).await;
    }

    /// The same when that client has already gone: the server's own handle keeps
    /// the name, and the listener serves the next client after the recovery.
    #[tokio::test]
    async fn a_client_that_leaves_during_a_failing_refill_does_not_free_the_name() {
        let rig = Rig::bind("left");
        rig.fail_creates();
        let client = ClientOptions::new().open(&rig.name).expect("open");
        {
            let mut accept = std::pin::pin!(rig.listener.accept_raw_pipe());
            let pending = tokio::time::timeout(WHILE_FAILING, accept.as_mut()).await;
            assert!(pending.is_err(), "no accept while the refill fails");
            drop(client);
            let pending = tokio::time::timeout(WHILE_FAILING, accept.as_mut()).await;
            assert!(pending.is_err(), "nor once its client has gone");
            rig.assert_name_held();
        }
        rig.heal();
        // The client that left may be handed over, or dropped inside. A handed
        // over one reads as ended.
        let mut next = None;
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            if next.is_none()
                && let Ok(mut client) = ClientOptions::new().open(&rig.name)
            {
                client.write_all(b"next").await.expect("write");
                next = Some(client);
            }
            if let Ok(Ok(RawPipeClient::Attributed(_, mut server))) =
                tokio::time::timeout(Duration::from_millis(100), rig.listener.accept_raw_pipe())
                    .await
            {
                let mut got = [0u8; 4];
                if server.read_exact(&mut got).await.is_ok() {
                    assert_eq!(&got, b"next");
                    return;
                }
            }
            assert!(tokio::time::Instant::now() < deadline, "no client served");
        }
    }

    /// An accept cancelled while its refill fails: the name stays held, and the
    /// next accept hands over the same client with the bytes it had sent.
    #[tokio::test]
    async fn a_cancelled_failing_refill_hands_its_client_to_the_next_accept() {
        let rig = Rig::bind("cancelled");
        rig.fail_creates();
        let mut client = ClientOptions::new().open(&rig.name).expect("open");
        client.write_all(b"ping").await.expect("write");
        assert!(
            tokio::time::timeout(WHILE_FAILING, rig.listener.accept_raw_pipe())
                .await
                .is_err(),
            "no accept while the refill fails"
        );
        // A dropped instance closes once the I/O driver sees it.
        tokio::time::sleep(WHILE_FAILING).await;
        rig.assert_name_held();
        rig.heal();
        let mut server = rig.accept().await;
        assert_eq!(&read4(&mut server).await, b"ping");
    }

    /// A listener dropped with a client still in its slot (a shutdown while the
    /// refill fails) lets go of both: the client reads the end, and the name is
    /// free.
    #[tokio::test]
    async fn a_listener_dropped_with_a_waiting_client_closes_it_and_frees_the_name() {
        let rig = Rig::bind("dropped");
        rig.fail_creates();
        let mut client = ClientOptions::new().open(&rig.name).expect("open");
        client.write_all(b"ping").await.expect("write");
        assert!(
            tokio::time::timeout(WHILE_FAILING, rig.listener.accept_raw_pipe())
                .await
                .is_err(),
            "no accept while the refill fails"
        );
        let Rig { name, listener } = rig;
        assert_eq!(
            listener.rejected_count(),
            1,
            "a client left waiting when the accepts end is counted"
        );
        drop(listener);
        let end = tokio::time::timeout(PATIENCE, client.read(&mut [0u8; 1]))
            .await
            .expect("the waiting client was let go in time");
        assert!(matches!(end, Ok(0) | Err(_)), "{end:?}");
        drop(client);
        claim_when_free(&name).await;
    }

    /// An empty slot, which nothing is known to leave: with the name in another
    /// holder's hands, under a DACL that would let this listener join, the accept
    /// waits. Joining would put a second instance behind the name, so the second
    /// open would land instead of finding the one instance busy.
    #[tokio::test]
    async fn an_empty_slot_never_joins_a_pipe_that_is_already_there() {
        let rig = Rig::bind("empty");
        let ListenerInner::NamedPipe(state) = &rig.listener.inner;
        drop(state.server.lock().unwrap().take());
        let holder = claim_when_free(&rig.name).await;
        let mut accept = std::pin::pin!(rig.accept());
        assert!(
            tokio::time::timeout(WHILE_FAILING, accept.as_mut())
                .await
                .is_err()
        );
        let on_the_holder = ClientOptions::new().open(&rig.name).expect("the holder's");
        let second = ClientOptions::new().open(&rig.name);
        assert_eq!(
            second.expect_err("proxd joined the pipe").raw_os_error(),
            Some(crate::ERROR_PIPE_BUSY)
        );
        // The holder leaves, and the listener claims the name and serves.
        drop((on_the_holder, holder));
        let client = async {
            let deadline = tokio::time::Instant::now() + PATIENCE;
            loop {
                match ClientOptions::new().open(&rig.name) {
                    Ok(client) => return client,
                    Err(error) => assert!(tokio::time::Instant::now() < deadline, "{error}"),
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let (_server, _client) = tokio::join!(accept, client);
    }
}

// gortyn/8.3's round-2 pre-check: the daemon's IPC loop drops an in-flight
// pipe accept whenever reaping a finished connection wins its biased select.
// Against a real pipe: the cancelled accept keeps the name, and the next accept
// gets the client the cancelled one would have.
#[cfg(all(test, windows))]
mod accept_cancel_tests {
    use super::{Listener, pipe_exists};
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

    /// Drives `accept` exactly once, to its first await: it takes the only
    /// instance and waits in `connect`. A biased select against a ready
    /// branch, never a timer, so nothing races (review D8).
    async fn poll_once<F: std::future::Future + Unpin>(accept: &mut F) {
        let finished = tokio::select! {
            biased;
            _ = accept => true,
            () = std::future::ready(()) => false,
        };
        assert!(!finished, "nothing has connected yet");
    }

    /// Opens the pipe, retrying ERROR_PIPE_BUSY within a bound: one listening
    /// instance can be briefly busy on a loaded runner.
    async fn open(name: &Path) -> NamedPipeClient {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            match ClientOptions::new().open(name) {
                Ok(client) => return client,
                Err(error)
                    if error.raw_os_error() == Some(crate::ERROR_PIPE_BUSY)
                        && tokio::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Err(error) => panic!("open {}: {error}", name.display()),
            }
        }
    }

    #[tokio::test]
    async fn a_cancelled_pipe_accept_keeps_the_name_and_hands_its_client_to_the_next() {
        let name = PathBuf::from(format!(
            r"\\.\pipe\proxenos-canceltest-{}",
            std::process::id()
        ));
        let listener = Listener::bind_pipe(name.as_os_str().to_owned()).expect("bind");
        {
            // No client yet: the accept is dropped the way the daemon's select
            // drops it.
            let mut pending = std::pin::pin!(listener.accept());
            poll_once(&mut pending).await;
        }
        // A dropped instance closes once the I/O driver sees its cancelled
        // connect; give it that turn before looking.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(
            pipe_exists(&name).expect("listed"),
            "a cancelled accept freed the pipe's name"
        );
        let client = open(&name).await;
        let (peer, connection) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("accepted in time")
            .expect("accept");
        assert_eq!(peer.pid, i32::try_from(std::process::id()).ok());
        // The control: the same listing sees the name go once every handle
        // is closed, so the presence above is the guard's doing.
        drop((connection, client, listener));
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while pipe_exists(&name).expect("listed") {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the name outlived every handle"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The harder ordering: the client lands on the instance WHILE the accept
    /// that took it is pending, and that accept is dropped before it sees the
    /// client. The guard returns the connected instance to the slot, so the
    /// next accept hands the client over instead of the client being closed.
    #[tokio::test]
    async fn a_client_that_lands_before_the_cancel_reaches_the_next_accept() {
        let name = PathBuf::from(format!(
            r"\\.\pipe\proxenos-canceltest-landed-{}",
            std::process::id()
        ));
        let listener = Listener::bind_pipe(name.as_os_str().to_owned()).expect("bind");
        // Outlives the cancelled accept: a client that closed would be a
        // failed connect for the next one, not a hand-over.
        let client;
        {
            let mut pending = std::pin::pin!(listener.accept());
            poll_once(&mut pending).await;
            // The only instance is the pending accept's, so this lands on it.
            client = open(&name).await;
            // Dropped here, before it is polled again: the daemon's select
            // drops a pending accept the same way.
        }
        let (peer, _connection) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("the landed client is handed to the next accept")
            .expect("accept");
        assert_eq!(peer.pid, i32::try_from(std::process::id()).ok());
        drop(client);
    }
}

// gortyn/8.3 (P8-20): the existence check against REAL pipes. A pipe server
// that counts connects is the instrument: the check must leave the count at
// zero, and a real client open moves it — so the zero is the check's, not a
// counter that never counts.
#[cfg(all(test, windows))]
mod pipe_exists_tests {
    use super::pipe_exists;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn unique(tag: &str) -> PathBuf {
        PathBuf::from(format!(
            r"\\.\pipe\proxenos-exists-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ))
    }

    /// A server that stands up instance after instance and counts every
    /// completed connect.
    fn counting_server(name: &Path) -> (Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
        let first = ServerOptions::new()
            .first_pipe_instance(true)
            .create(name)
            .expect("the rig's pipe");
        let count = Arc::new(AtomicUsize::new(0));
        let counted = count.clone();
        let name = name.to_owned();
        let task = tokio::spawn(async move {
            let mut server = first;
            loop {
                if server.connect().await.is_ok() {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
                server = match ServerOptions::new().create(&name) {
                    Ok(next) => next,
                    Err(_) => return,
                };
            }
        });
        (count, task)
    }

    async fn settle_until(count: &AtomicUsize, at_least: usize) -> usize {
        for _ in 0..50 {
            let seen = count.load(Ordering::SeqCst);
            if seen >= at_least {
                return seen;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        count.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn the_existence_check_opens_nothing_and_a_client_open_is_counted() {
        let name = unique("idle");
        let (count, task) = counting_server(&name);
        assert!(
            pipe_exists(&name).expect("listed"),
            "an idle pipe is present"
        );
        let upper = PathBuf::from(name.to_str().unwrap().to_ascii_uppercase());
        assert!(
            pipe_exists(&upper).expect("listed"),
            "NPFS names compare case-insensitively"
        );
        // Give a connect the check might have made every chance to land.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            count.load(Ordering::SeqCst),
            0,
            "the existence check CONNECTED to the pipe — a request on the owner's behalf"
        );
        // The instrument fires: one real open is one count.
        let client = ClientOptions::new().open(&name).expect("a client open");
        assert_eq!(
            settle_until(&count, 1).await,
            1,
            "the rig counts a real open"
        );
        drop(client);
        task.abort();
    }

    #[tokio::test]
    async fn the_existence_check_reads_absent_busy_and_a_non_pipe_apart() {
        assert!(
            !pipe_exists(&unique("never-created")).expect("listed"),
            "a name no server holds is absent"
        );
        // ONE instance, held by a client: every open now fails busy, and the
        // name is still listed — busy is present, never absent.
        let busy = unique("busy");
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .max_instances(1)
            .create(&busy)
            .expect("the rig's pipe");
        let _client = ClientOptions::new()
            .open(&busy)
            .expect("takes the one instance");
        server.connect().await.expect("connected");
        assert!(
            pipe_exists(&busy).expect("listed"),
            "a busy pipe is present"
        );
        assert!(
            pipe_exists(Path::new("/run/user/1000/proxenos-agent.sock")).is_err(),
            "a non-pipe path is an error, never an answer"
        );
    }
}
