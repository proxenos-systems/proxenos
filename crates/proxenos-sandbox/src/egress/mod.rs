// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Daemon-side egress proxy (v1.0/3.3).
//!
//! A sandbox in [`NetworkingMode::DnsAllowList`] has no ambient network
//! (an empty network namespace on Linux, a NIC-less AVF guest on macOS);
//! its only outbound path is this proxy, reached over a bind-mounted Unix
//! socket (Linux) or vsock 52001 (macOS). The proxy mediates every
//! connection: it identifies the originating sandbox (peer credentials on
//! the UDS path; the per-VM listener on vsock), parses the `CONNECT
//! host:port` line, matches the destination against the sandbox's
//! [`NetworkPolicy`], re-checks the authorizing capability, audits the
//! decision, and (on allow) splices an end-to-end-encrypted tunnel to the
//! real destination. A declared fleet seat (`<uuid>.mesh`, gortyn/phase-5)
//! is never resolved: it is handed to the mesh dial seam ([`mesh`]), the
//! host's fleet-SSH dialer, and every refusal on that path fails closed.
//!
//! DNS needs no in-guest resolver: a proxy-aware client never resolves
//! in-guest (the daemon resolves the `CONNECT` host, except a declared
//! `.mesh` seat, which is dialed over the mesh), and the empty netns
//! leaves the sandbox no off-box DNS route, so allow-listing is enforced
//! here, by hostname. v1.0/3.6 reconciled the originally-planned veth +
//! nftables + daemon-side resolver away; a DNS-based transparent proxy for
//! non-proxy-aware clients is reserved for v1.x (see
//! `docs/architecture/invariants.md`).
//!
//! [`NetworkingMode::DnsAllowList`]: crate::spec::NetworkingMode::DnsAllowList
//! [`NetworkPolicy`]: proxenos_capabilities::NetworkPolicy

pub mod connect_parser;
#[cfg(test)]
mod duration_tests;
pub mod mesh;
#[cfg(test)]
mod mesh_tests;
pub mod notice;
#[cfg(all(test, unix))]
mod notice_tests;
pub mod policy_registry;
mod proxy;
#[cfg(test)]
mod stop_tests;

/// The egress refusal notice's file name inside a sandbox's `/run/proxenos`
/// (`future/0214`): the container tier's control directory holds it on the
/// host, bound read-only; a VM guest's entrypoint writes it from a tag-21
/// frame. Never the SSH notice's [`crate::agent::AGENT_REFUSAL_FILENAME`].
pub const EGRESS_REFUSAL_FILENAME: &str = "egress-refusal";

pub use connect_parser::{ConnectParseError, ConnectTarget, parse_connect};
pub use mesh::{
    MESH_DIAL_PHRASE_TOKENS, MESH_STREAM_LIMIT, MESH_TARGET_STREAM_LIMIT, MeshDialActor,
    MeshDialFailure, MeshDialSeam, MeshDialSlot, MeshPrecheckRefusal, MeshStreamSlot, MeshTunnel,
};
pub use notice::{EgressNotice, EgressNoticeSlot};
pub use policy_registry::{PolicyRegistry, RegisteredPolicy};

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
// `Path`/`JoinHandle` are used only by the Unix-only `bind_uds` accept loop.
#[cfg(unix)]
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use proxenos_audit::AuditLog;
use proxenos_capabilities::{CapabilityEngine, NetworkPolicy};
use proxenos_types::{SandboxId, SessionId, UserId};
#[cfg(unix)]
use tokio::net::UnixListener;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
#[cfg(unix)]
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::attribution::Attribution;
use crate::registry::EgressCapabilities;

/// In-sandbox address the entrypoint's egress relay binds, and the
/// value the harness's `http(s)_proxy` env vars point at. Loopback
/// inside the sandbox (which has only `lo` and no route off-box);
/// `127.0.0.2` avoids colliding with a harness's own `127.0.0.1:3128`.
///
/// The single source of truth shared by both backends' egress env
/// injection — the Linux OCI process env (`backend::oci_spec`) and the
/// macOS AVF kernel cmdline (`backend::native_macos_vm`, v1.0/3.5) — so
/// the address the entrypoint relay binds can never drift between them.
/// Lives here (the egress module is compiled on every target) because
/// `oci_spec` is `cfg(target_os = "linux")` and unreachable from the
/// macOS backend (`docs/prds/v1.0/phase-3-design-notes.md` §4).
// Both consumers (`oci_spec` linux, `native_macos_vm` macos) are absent on
// Windows; the M12.4 HvSocket egress data-plane will reference it then.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) const EGRESS_RELAY_ADDR: &str = "127.0.0.2:3128";

#[cfg(test)]
mod relay_addr_tests {
    /// The entrypoint's `--egress-connect` ProxyCommand mode dials the
    /// relay by its own all-targets constant (it cannot depend on this
    /// crate); this pins the two values together (gortyn/3.2, ADR 0037).
    #[test]
    fn relay_address_matches_the_entrypoint_helper() {
        assert_eq!(
            proxenos_agent_entrypoint::EGRESS_RELAY_ADDR,
            super::EGRESS_RELAY_ADDR
        );
    }
}

/// Wall-clock budget for reading a client's entire `CONNECT` head.
///
/// `MAX_HEAD_BYTES` bounds the head's SIZE but not the time spent
/// collecting it: a client that connects and sends nothing (or one byte an
/// hour) never trips the size check and pins its fd plus a task for the
/// daemon's lifetime. ONE budget covers the whole head read rather than each
/// `read`, so a slow drip cannot renew it. Generous enough that no real
/// proxy-aware client can hit it — the in-guest relay writes the `CONNECT`
/// line as soon as it has one.
const HEAD_READ_DEADLINE: Duration = Duration::from_secs(30);

/// Wall-clock budget for resolving a non-`.mesh` name before `allowed`
/// (row 6f, future/0158).
///
/// The system resolver's own budget is the OS's, not ours, and it varies by
/// host: measured 2026-11-03 on odin, glibc's `dns` module gives up after
/// 10 s per query name × the search list (20 s there), systemd-resolved's
/// nss-resolve client after 120 s. Past this deadline the connection is
/// refused `dns_resolution_failed` (a `502`, like any resolution failure),
/// so the DECISION is bounded whatever the host. The lookup itself cannot be
/// cancelled (`getaddrinfo` blocks a thread): it keeps the connection's
/// `MAX_INFLIGHT_EGRESS` permit until the OS resolver gives up, so the
/// lookups in flight never exceed that cap. They are not the pool's only
/// tenant on this path: since `future/0214` a container-tier refusal also
/// takes a blocking thread to publish its notice line, but only ONE at a time
/// for each sandbox (the notice's lock is taken first), so one sandbox's flood
/// of stalled names holds at most `MAX_INFLIGHT_EGRESS` + 1 = 257 of the
/// runtime's 512 blocking threads, which the VM backends share. Each further
/// sandbox refused at the same time adds one, so 256 container sandboxes at
/// once can still hold all 512. The value is `HEAD_READ_DEADLINE`'s (the #786
/// review's F6; the operator's ruling rr-main-findings-2).
const RESOLVE_DEADLINE: Duration = Duration::from_secs(30);

/// Upper bound on egress connections served concurrently across every
/// sandbox on this daemon.
///
/// The Linux UDS listener is SHARED by every container sandbox, so without a
/// cap one sandbox's connection flood exhausts the daemon's whole descriptor
/// table — and the first thing to break is the IPC accept loop, not egress.
/// Shape borrowed from `proxenos-ipc`'s `MAX_INFLIGHT_HANDSHAKES`; the number
/// is larger because an egress connection is a long-lived tunnel rather than
/// a handshake: 256 tunnels cost ~512 descriptors (client + upstream).
///
/// The number is a FAIR-SHARE bound, not a descriptor-exhaustion one, and that
/// is why it does not track `RLIMIT_NOFILE`. It was originally justified as
/// "leaves headroom under a 1024 soft limit"; on a Linux host that reaches the
/// Firecracker tier, `fc_shares::raise_nofile_soft_limit` now asks for
/// `NOFILE_TARGET` instead — but the raise is Linux-AND-tier-conditional, so
/// no host is guaranteed either number and coupling the two would be a lie in
/// both directions. What 256 buys is that one sandbox's flood cannot starve
/// the shared IPC accept loop; raise it against a MEASUREMENT, never against a
/// descriptor budget. (`future/0083`.) Also the AVF transport's accept
/// backlog on the egress port (`NativeMacOsVmBackend::listener_backlog`):
/// the transport holds at most what this gate can admit at once.
pub(crate) const MAX_INFLIGHT_EGRESS: usize = 256;

/// How long proxd's stop waits for its egress connections' closing records.
///
/// The writes take milliseconds once the stop has ended the tunnels. The bound
/// is for one that hangs, and is short because it comes on top of the stop's
/// 30 s drain, inside the 50 s that proxd's launchd plists allow for the whole
/// stop (`ExitTimeOut`). An install registered before that has 5 s, until it is
/// registered again: there launchd can kill proxd before this wait is reached.
pub const CLOSING_RECORDS_WAIT: Duration = Duration::from_secs(2);

/// proxd's stop, before it closes the store: wait until every connection
/// counted on `work` has written its closing records (the
/// `network.connection_closed` event and the end of its `network_connections`
/// row), at most `within`. Records still unwritten then are lost, and the WARN
/// says of how many connections.
///
/// Cancel the proxies' shutdown token first. It ends the tunnels, and a
/// connection that sees it is never allowed, so none starts behind this wait.
pub async fn wait_for_closing_records(work: &TaskTracker, within: Duration) {
    work.close();
    if tokio::time::timeout(within, work.wait()).await.is_err() {
        tracing::warn!(
            connections = work.len(),
            waited_ms = within.as_millis() as u64,
            "egress connections did not write their closing records before proxd's stop went on; \
             those records may be lost"
        );
    }
}

/// Errors from binding or running the egress proxy.
#[derive(Debug, thiserror::Error)]
pub enum EgressError {
    /// The Unix listener could not be bound at the given path.
    #[error("failed to bind egress socket at {path}: {source}")]
    Bind {
        /// The socket path that failed to bind.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// The socket was bound but its permissions could not be tightened.
    #[error("failed to set egress socket permissions: {0}")]
    Permissions(std::io::Error),
}

/// The daemon-side egress proxy.
///
/// Holds the shared capability engine and audit log (for per-connection
/// re-checks and audit emission), the [`Attribution`] map (peer pid →
/// [`SandboxId`]), the per-sandbox [`PolicyRegistry`], and the
/// [`SandboxStore`](crate::store::SandboxStore) it writes the queryable
/// `network_connections` mirror to (v1.0/3.8). Construct once at daemon
/// startup and `bind_uds` the Linux listener; backends
/// call [`register_sandbox_policy`](Self::register_sandbox_policy) as
/// sandboxes start and stop.
pub struct EgressProxy {
    capabilities: Arc<dyn CapabilityEngine>,
    audit: Arc<dyn AuditLog>,
    // Read only by the Unix-only `handle_uds_connection` (peer-PID attribution);
    // on Windows the HvSocket data-plane attributes by `VmId`, so this is unread
    // until/unless the M12.4 egress path uses it. Inert on macOS/Linux.
    #[cfg_attr(not(unix), allow(dead_code))]
    attribution: Arc<Attribution>,
    registry: PolicyRegistry,
    store: Arc<crate::store::SandboxStore>,
    /// Wall-clock budget for one connection's `CONNECT` head read. A field
    /// rather than a bare constant so a test can drive the elapsed path in
    /// milliseconds; production always gets [`HEAD_READ_DEADLINE`].
    pub(super) head_read_deadline: Duration,
    /// Wall-clock budget for a name's resolution (row 6f). A field for the
    /// same reason as `head_read_deadline`; production always gets
    /// [`RESOLVE_DEADLINE`].
    pub(super) resolve_deadline: Duration,
    /// Permits for concurrently-served connections (`MAX_INFLIGHT_EGRESS`).
    /// Acquired by each transport immediately after `accept`, before
    /// attribution, stream wrapping, or task spawn, and held through the
    /// connection's whole life.
    pub(super) inflight: Arc<Semaphore>,
    /// The `.mesh` branch's dial seam (gortyn/5.3 P5-2c), late-bound: empty
    /// until the daemon's mesh dialer exists, and forever on a seat without
    /// mesh — row 6b's `mesh_unavailable`.
    pub(super) mesh_dial: MeshDialSlot,
    /// Ends every live tunnel, and every connect, dial or status line still in
    /// progress, when cancelled: proxd's stop. They run on detached
    /// per-connection tasks nothing else stops. Without it a plain tunnel would
    /// never write its close, and an open ssh session from a sandbox would hold
    /// proxd's exit forever: a `.mesh` stream's dialed guard is a producer on
    /// the daemon's flow-audit pump, which shutdown drains only once every
    /// producer is gone.
    pub(super) shutdown: CancellationToken,
    /// Counts each connection from just before its `allowed` row until its
    /// closing records are written, so proxd's stop can wait for them
    /// ([`wait_for_closing_records`]).
    pub(super) work: TaskTracker,
    /// Lets a resolved LOOPBACK address past the address floor
    /// (future/0158) — and nothing else the floor forbids. `false` in every
    /// production proxy; only [`with_loopback_upstream_for_tests`](Self::with_loopback_upstream_for_tests)
    /// sets it, so an in-process test can tunnel to a `127.0.0.1` echo.
    pub(super) loopback_upstream: bool,
    /// Replaces the system resolver for this proxy; `None` in every
    /// production proxy (see
    /// [`with_resolver_for_tests`](Self::with_resolver_for_tests)).
    pub(super) resolver: Option<TestResolver>,
}

/// A test's stand-in for the system resolver: the addresses `(host, port)`
/// resolves to, or the resolution error.
pub(super) type TestResolver = Arc<
    dyn Fn(String, u16) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<SocketAddr>>> + Send>>
        + Send
        + Sync,
>;

impl std::fmt::Debug for EgressProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The trait-object fields are not `Debug`; expose the shape
        // without them.
        f.debug_struct("EgressProxy").finish_non_exhaustive()
    }
}

impl EgressProxy {
    /// Construct the proxy over the shared engine, audit log,
    /// attribution map, and sandbox store. The policy registry starts
    /// empty. `store` is the same `SandboxStore` (over the shared pool)
    /// the backend uses; the proxy writes each connection's decision and
    /// close to its `network_connections` table (v1.0/3.8).
    pub fn new(
        capabilities: Arc<dyn CapabilityEngine>,
        audit: Arc<dyn AuditLog>,
        attribution: Arc<Attribution>,
        store: Arc<crate::store::SandboxStore>,
    ) -> Self {
        Self {
            capabilities,
            audit,
            attribution,
            registry: PolicyRegistry::new(),
            store,
            head_read_deadline: HEAD_READ_DEADLINE,
            resolve_deadline: RESOLVE_DEADLINE,
            inflight: Arc::new(Semaphore::new(MAX_INFLIGHT_EGRESS)),
            mesh_dial: MeshDialSlot::default(),
            shutdown: CancellationToken::new(),
            work: TaskTracker::new(),
            loopback_upstream: false,
            resolver: None,
        }
    }

    /// Share `slot` as this proxy's `.mesh` dial seam (gortyn/5.3 P5-2c). The
    /// daemon builds its proxies before the mesh supervisor starts, hands each
    /// the same slot here, and fills it once the dialer exists. `shutdown`
    /// ends every live tunnel, `.mesh` or not and with mesh on or off. `work`
    /// counts this proxy's connections, for proxd's stop to hand to
    /// [`wait_for_closing_records`]; it comes with `shutdown` so that no proxy
    /// gets the one without the other. Call immediately after
    /// [`new`](Self::new), before the proxy is shared.
    pub fn with_mesh_dial(
        mut self,
        slot: MeshDialSlot,
        shutdown: CancellationToken,
        work: TaskTracker,
    ) -> Self {
        self.mesh_dial = slot;
        self.shutdown = shutdown;
        self.work = work;
        self
    }

    /// Replace the connection limits with test-sized ones.
    ///
    /// A deliberate injection seam, not configuration: the production limits
    /// are measured in seconds and hundreds of connections, and a test that
    /// waited them out would be a 30-second sleep or a 257-socket fixture.
    /// Deliberately NOT an environment variable — the limits are a resource
    /// boundary, and a production-reachable override of a boundary is the
    /// boundary's bypass. Call immediately after [`new`](Self::new), before
    /// the proxy is shared.
    #[doc(hidden)]
    pub fn with_limits_for_tests(mut self, head_read_deadline: Duration, inflight: usize) -> Self {
        self.head_read_deadline = head_read_deadline;
        self.inflight = Arc::new(Semaphore::new(inflight));
        self
    }

    /// Let a resolved loopback address (`127/8`, `::1`, and their mapped
    /// forms) past the address floor for this proxy, so an in-process test
    /// can tunnel to an echo server on `127.0.0.1`.
    ///
    /// The `with_limits_for_tests` shape: a deliberate test seam, never
    /// configuration — no environment variable, file or flag reaches it, and
    /// no production path calls it (a source-grep test pins that). Every other
    /// forbidden address stays forbidden, and a test that pins the floor
    /// itself never calls it. Call immediately after [`new`](Self::new).
    #[doc(hidden)]
    pub fn with_loopback_upstream_for_tests(mut self) -> Self {
        self.loopback_upstream = true;
        self
    }

    /// Replace the resolve deadline ([`RESOLVE_DEADLINE`]) with a
    /// test-sized one. Same shape and rules as
    /// [`with_limits_for_tests`](Self::with_limits_for_tests).
    #[doc(hidden)]
    pub fn with_resolve_deadline_for_tests(mut self, resolve_deadline: Duration) -> Self {
        self.resolve_deadline = resolve_deadline;
        self
    }

    /// Replace the system resolver for this proxy with `resolve`, so a test
    /// can make an admitted name answer with any address (the floor's
    /// metadata-address pin) or fail (NXDOMAIN), or hold the answer while it
    /// revokes. Same shape and rules as
    /// [`with_loopback_upstream_for_tests`](Self::with_loopback_upstream_for_tests).
    #[doc(hidden)]
    pub fn with_resolver_for_tests<F, Fut>(mut self, resolve: F) -> Self
    where
        F: Fn(String, u16) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = std::io::Result<Vec<SocketAddr>>> + Send + 'static,
    {
        self.resolver = Some(Arc::new(move |host, port| Box::pin(resolve(host, port))));
        self
    }

    /// Register a sandbox's egress policy.
    ///
    /// Called by every backend's create path when a `DnsAllowList` sandbox
    /// starts — the ONE registration, so the entry's shape cannot drift per
    /// tier. `session` is the session the capabilities are bound to; the
    /// proxy supplies it to the per-connection capability re-checks so the
    /// binding check passes (and so the connection is denied once that
    /// session closes). `owner` and `egress.ssh_dial` ride along for the
    /// `.mesh` branch (gortyn/5.1). `notice` is where every refusal that
    /// writes a denied row publishes its notice line (`future/0214`): the
    /// sandbox's control directory on the container tier, a tag-21 slot on a
    /// VM tier — built by the backend, the one party that knows the tier.
    ///
    /// # Panics
    ///
    /// When `egress.network_policy` is `None`: the create gate guarantees
    /// `Some` whenever `networking` is `DnsAllowList`, so an absent cap here
    /// is a gate bug, not a runtime condition.
    #[allow(clippy::too_many_arguments)]
    pub async fn register_sandbox_policy(
        &self,
        sandbox_id: SandboxId,
        policy: NetworkPolicy,
        egress: EgressCapabilities,
        owner: UserId,
        session: SessionId,
        recipe_id: Option<String>,
        notice: EgressNotice,
    ) {
        let capability_id = egress
            .network_policy
            .expect("DnsAllowList sandbox reached create without a network-policy capability");
        self.registry
            .register(
                sandbox_id,
                RegisteredPolicy {
                    policy,
                    capability_id,
                    session,
                    recipe_id,
                    owner,
                    ssh_dial_capability_id: egress.ssh_dial,
                    mesh_streams: Arc::new(Semaphore::new(MESH_STREAM_LIMIT)),
                    policy_revoked_warned: Arc::default(),
                    ssh_dial_revoked_warned: Arc::default(),
                    notice,
                },
            )
            .await;
    }

    /// The policy map itself, for a test that parks a `create` on it.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn registry_for_test(&self) -> &PolicyRegistry {
        &self.registry
    }

    /// The registered entry for `sandbox_id`, if any — a read for tests and
    /// diagnostics (the proxy reads its own registry directly).
    #[doc(hidden)]
    pub async fn registered_policy(&self, sandbox_id: SandboxId) -> Option<RegisteredPolicy> {
        self.registry.get(sandbox_id).await
    }

    /// Drop a sandbox's egress policy at destroy time. Idempotent. On the
    /// container tier the call that drops the entry also ends the sandbox's
    /// refusal notice: no write of it starts any more, and this waits, 5 s at
    /// most, for one that has started. That caller removes the control
    /// directory next (owed/release-readiness/t13/54). A call that finds no
    /// entry does not wait.
    pub async fn unregister_sandbox_policy(&self, sandbox_id: SandboxId) {
        if let Some(entry) = self.registry.unregister(sandbox_id).await {
            entry.notice.close().await;
        }
    }

    /// Whether `sandbox_id` currently has a registered egress policy.
    /// For diagnostics and tests (the create/destroy paths register
    /// and unregister; this lets a caller confirm the lifecycle).
    pub async fn is_registered(&self, sandbox_id: SandboxId) -> bool {
        self.registry.get(sandbox_id).await.is_some()
    }

    /// Bind the Linux UDS listener at `path` and spawn the accept loop.
    ///
    /// The socket is created `0600` (owner-only). Each accepted
    /// connection is handled on its own task; a handler error is logged
    /// and that connection dropped without disturbing the loop. A
    /// transient accept fault or descriptor exhaustion is absorbed by the
    /// shared IPC accept support (spare descriptor, classification,
    /// backoff); only a FATAL accept fault ends the loop, at ERROR —
    /// nothing restarts it, so container-tier egress is down until the
    /// daemon restarts (future/0089). The returned [`JoinHandle`] owns the
    /// accept loop — drop or `abort` it to stop accepting.
    ///
    /// Unix-only: the UDS transport (`UnixListener` + `0600` perms) has no
    /// Windows analogue. The Windows backend (v1.0/phase-12) uses per-VM
    /// HvSocket listeners, not a shared UDS, so it never calls this.
    #[cfg(unix)]
    pub async fn bind_uds(self: &Arc<Self>, path: &Path) -> Result<JoinHandle<()>, EgressError> {
        let listener = match UnixListener::bind(path) {
            Ok(listener) => listener,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // Clear a stale socket left by a previous run, then retry
                // once. Mirrors the IPC listener's stale-socket handling.
                let _ = std::fs::remove_file(path);
                UnixListener::bind(path).map_err(|source| EgressError::Bind {
                    path: path.display().to_string(),
                    source,
                })?
            }
            Err(source) => {
                return Err(EgressError::Bind {
                    path: path.display().to_string(),
                    source,
                });
            }
        };

        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(EgressError::Permissions)?;

        Ok(self.spawn_accept_loop(listener))
    }

    /// Spawn the accept loop over an already-bound listener — the body of
    /// [`Self::bind_uds`], split out so a test can hand it a listener that
    /// faults (the hermetic fatal-accept injection, future/0089).
    #[cfg(unix)]
    pub fn spawn_accept_loop(self: &Arc<Self>, listener: UnixListener) -> JoinHandle<()> {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            let accepting = proxenos_ipc::UnixAcceptSupport::new();
            loop {
                match accepting.accept(&listener).await {
                    Ok((stream, _addr)) => {
                        let Some(permit) = me.try_acquire_connection() else {
                            drop(stream);
                            continue;
                        };
                        let conn_proxy = Arc::clone(&me);
                        tokio::spawn(async move {
                            proxy::handle_uds_connection(&conn_proxy, stream, permit).await;
                        });
                    }
                    Err(e) => {
                        // Pre-0089 this arm re-polled ANY error with no
                        // backoff: under a sustained EMFILE it spun at
                        // arrival rate, one WARN per iteration. Now only a
                        // fault retrying cannot repair reaches here.
                        tracing::error!(
                            error = %e,
                            "egress accept loop closed on a fatal accept fault; \
                             container-tier egress is down until daemon restart"
                        );
                        return;
                    }
                }
            }
        })
    }

    /// Serve one accepted per-VM **data-plane** egress connection (macOS vsock
    /// 52001, v1.0/3.5; Windows HvSocket 52001, M12.5a; Linux Firecracker
    /// hybrid-vsock mux `v.sock_52001`, byzantion/8.4).
    ///
    /// The per-VM egress listener resolves the originating `sandbox_id` from the
    /// VM identity (the listener is per-VM, so no per-connection peer-cred lookup
    /// is needed — unlike the UDS path), then hands the raw byte stream here.
    /// Delegates to the same transport-neutral [`proxy::serve`] the Linux UDS path
    /// uses, so policy matching, the per-connection capability re-check, and audit
    /// emission are identical across backends.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub(crate) async fn serve_vsock_connection<S>(
        &self,
        sandbox_id: SandboxId,
        stream: S,
        permit: OwnedSemaphorePermit,
    ) where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        proxy::serve(self, sandbox_id, stream, permit).await;
    }

    /// Try to admit one newly accepted connection without queueing. Callers
    /// must do this synchronously in their accept loop before spawning work.
    pub(crate) fn try_acquire_connection(&self) -> Option<OwnedSemaphorePermit> {
        match Arc::clone(&self.inflight).try_acquire_owned() {
            Ok(permit) => Some(permit),
            Err(_) => {
                tracing::warn!("egress connection refused: in-flight cap reached; dropping");
                None
            }
        }
    }
}
