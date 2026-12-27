// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Kernel wiring layer: holds the identity and audit subsystems, and
//! drives the per-connection IPC state machine.
//!
//! Phase 1.6 introduces this crate: the daemon binary owns the
//! `proxenos_store::Store` directly and constructs a [`Kernel`]
//! around the identity and audit handles. Each accepted IPC connection
//! is handed to [`handle_connection`], which runs the OpenSession →
//! request loop → CloseSession lifecycle and returns when the client
//! disconnects, the session is closed, or the supplied
//! [`tokio_util::sync::CancellationToken`] fires.
#![deny(unsafe_code)]
#![deny(missing_docs)]

mod dispatch;
mod error;
pub mod error_codes;
pub mod grant_ledger;
pub mod grant_plane;
pub mod harness_folder;
pub mod jobs;
pub mod recipe_launch;
mod sandbox_create;
pub mod seat_states;
pub mod ssh;
pub mod ssh_egress;
pub mod stoa;

pub use dispatch::handle_connection;
pub use error::KernelError;
pub use grant_ledger::SqliteGrantLedger;
pub use grant_plane::{EnforcePosture, GrantPlane, GrantSetAgingReport, GrantSetDisposition};
pub use recipe_launch::{LaunchOutcome, RecipeLaunchError, recipe_launch, recipe_launch_until};
pub use sandbox_create::CreateRefusal;

use proxenos_audit::AuditLog;
use proxenos_backends::BackendAdapter;
use proxenos_capabilities::CapabilityEngine;
use proxenos_credentials::{Broker, CredentialResolver};
use proxenos_identity::IdentityStore;
use proxenos_pools::PoolRegistry;
use proxenos_recipes::RecipeRegistry;
use proxenos_routing::{PolicyPreset, RouteAliasRegistry, RouterState};
use proxenos_sandbox::SandboxRegistry;
use proxenos_types::NodeId;
use std::sync::Arc;

/// Shared state for every per-connection task.
///
/// `daemon_version` is `&'static str` because callers populate it from
/// `env!("CARGO_PKG_VERSION")` at the binary entry point.
pub struct Kernel {
    /// Identity store (users, sessions, role bindings).
    pub identity: Arc<dyn IdentityStore>,
    /// Hash-chained audit log.
    pub audit: Arc<dyn AuditLog>,
    /// Capability engine. Wraps the audit log internally for its
    /// own lifecycle audits; the dispatch layer uses it to
    /// instantiate session-bound capabilities at open and to revoke
    /// them at close.
    pub capabilities: Arc<dyn CapabilityEngine>,
    /// Credential broker (Phase 3 / workspace 0.0.2 onward). The
    /// dispatch layer's `cred_*` and `handle_*` arms delegate here.
    /// Wired through the kernel even where Phase 3 has no syscall
    /// consumer yet — the orchestration-layer addendum's
    /// "additive-not-refactor" forward-compat rule.
    pub broker: Arc<dyn Broker>,
    /// Sandbox registry (Phase 4 / 4.7 onward). The single supervisor
    /// surface for sandbox create/exec/signal/destroy/list and peer
    /// attribution. `None` on platforms without a native backend.
    /// Wired through the kernel ahead of its consumer — the
    /// sandbox-management IPC RPCs land at 4.8 — per the
    /// "additive-not-refactor" forward-compat rule the broker already
    /// follows.
    pub sandbox_registry: Option<Arc<dyn SandboxRegistry>>,
    /// Pool registry (v1.0/phase-1). The single management surface for
    /// backend/pool registration, enablement, and class overrides over IPC,
    /// gated on `PoolManage`. `None` only in kernel-level tests; the daemon
    /// constructs a `SqlitePoolRegistry` unconditionally (SQLite is always
    /// present) — the `Option` is parity with `sandbox_registry`.
    pub pool_registry: Option<Arc<dyn PoolRegistry>>,
    /// Recipe registry (v1.0/phase-4). Stores the harness-launch recipes
    /// `recipe_launch` resolves and the 4.5 management RPCs administer,
    /// gated on `RecipeManage`. `None` only in kernel-level tests; the
    /// daemon constructs a `SqliteRecipeRegistry` unconditionally — the
    /// `Option` is parity with `pool_registry`.
    pub recipe_registry: Option<Arc<dyn RecipeRegistry>>,
    /// Route-alias registry (v1.0/phase-6). The operator-editable named-target
    /// table (`proxenos/{small,mid,large,frontier}` + operator entries) that
    /// `route_dry_run` resolves over and the alias-CRUD RPCs (tags 87-90)
    /// administer, gated on `PoolManage` (routing needs no new grant — it is
    /// pool-registry-adjacent infrastructure). `None` only in kernel-level
    /// tests; the daemon constructs a `SqliteRouteAliasRegistry`
    /// unconditionally — the `Option` is parity with `pool_registry`.
    pub route_alias_registry: Option<Arc<dyn RouteAliasRegistry>>,
    /// Per-backend in-flight concurrency counters the routing scorer weighs
    /// headroom against (v1.0/phase-6; design-notes decision 4). Empty and
    /// read-only in v1.0/6.3 — `route_dry_run` reads it, nothing writes it yet,
    /// so every backend scores as fully idle. **Phase-7 swaps this wrapper**
    /// for shared-mutable access (live `increment`/`decrement` on dispatch) —
    /// likely `Arc<RwLock<…>>` or sharded atomics, a concurrency design that
    /// phase owns; a bare `Arc` here is the minimal read-only seam, not a guess
    /// at that design.
    pub router_state: Arc<RouterState>,
    /// The backend adapters, kind-dispatched (v1.0/6.4). The `calibrate_pool`
    /// handler resolves a pool's backend to the adapter matching its
    /// `BackendKind` and drives `trigger_bench` (the bench trigger — throughput's
    /// only writer). Shared (the same `Arc`) with the daemon's periodic reconcile
    /// task, which holds the identical set; the slice is kind-dispatched, so an
    /// empty set (kernel-level tests) simply yields a clean "no adapter for this
    /// backend" error from calibrate. Adapters are stateless beyond their HTTP
    /// client.
    pub backend_adapters: Arc<[Box<dyn BackendAdapter>]>,
    /// The daemon-internal credential resolver (v1.0/5.2; shared with the
    /// reconcile task). `calibrate_pool` resolves a backend's bind-time
    /// `BackendConfig.credential` through this layer when it has one — the only
    /// dispatch-reachable use of the resolver, and a deliberate narrowing of the
    /// `resolve_for_daemon`-never-from-dispatch invariant: the caller names a
    /// `pool_id` (never a credential id), so the only resolvable secret is the
    /// one an operator already bound via the `PoolManage`-gated register RPC, the
    /// plaintext flows only to the adapter and is never returned, and calibrate
    /// is itself `PoolManage`-gated — the bind-time authority model holds, so the
    /// "unauthenticated secret oracle" threat the invariant guards against does
    /// not arise (see `invariants.md`; the prose narrowing lands at 6.5).
    pub credential_resolver: Arc<CredentialResolver>,
    /// The daemon's default routing preset (`PROXENOS_ROUTE_POLICY`,
    /// default `PreferLocal`). The fallback `decide()` uses when neither the
    /// request (`route_dry_run`'s `--policy`) nor the resolved alias names one.
    pub default_route_preset: PolicyPreset,
    /// This daemon's pinned node identity (v1.0: typically `local`). The
    /// pool-management dispatch stamps it into every registered
    /// `BackendConfig.node` — clients never assert node identity — so the
    /// registry's `(node, endpoint_url)` natural key is daemon-authoritative.
    pub node: NodeId,
    /// Daemon build version, returned in `PingResponse.daemon_version`.
    pub daemon_version: &'static str,
    /// The factor-grant plane (gortyn/1.1, ADR 0029): the installed grant set,
    /// the seat-local use ledger, and the identity a grant is checked against.
    /// `None` only in kernel-level tests — the daemon constructs one
    /// unconditionally, on every seat, mesh or not (the `pool_registry` /
    /// `recipe_registry` `Option` parity).
    ///
    /// A plain constructor argument rather than a `OnceLock`, unlike the three
    /// mesh seams below. Those are late-wired because the supervisor produces
    /// them AFTER the kernel is built; the plane's inputs — the store pool, the
    /// daemon-owned membership handle, the transport endpoint id — all exist
    /// before `Kernel::new` is called. Late-wiring it would misstate its
    /// availability and leave an authorization surface that can silently be
    /// unset.
    pub grants: Option<Arc<grant_plane::GrantPlane>>,
    /// In-memory async-job registry (v1.0/8.2 — `future/0018`). The
    /// session-scoped submit/status/list bookkeeping over the two
    /// recorded long RPCs. Not a datastore: never `None`, never
    /// persisted, constructed internally by [`Kernel::new`] (no
    /// constructor churn).
    pub jobs: Arc<jobs::JobRegistry>,
    /// The outbound stoa seam (byzantion/3.2 — the mesh ingress's dial-out
    /// half). Set ONCE by the daemon after the mesh supervisor starts (the
    /// kernel is built first; the handler wraps it; the dialer lands here —
    /// no constructor churn, the `jobs` precedent); never set when mesh is
    /// off, and the `query_peer_audit` arm answers `unavailable` then. The
    /// kernel never sees iroh or the capability key — the dialer hides both
    /// behind this trait (dependency direction preserved).
    pub peer_audit: std::sync::OnceLock<Arc<dyn stoa::PeerAuditDialer>>,
    /// The RAM-only fleet view (byzantion/4.2). Set ONCE by the daemon at
    /// startup (the `peer_audit` idiom); the view is mesh-free and present
    /// on every daemon — empty when the puller is off — so the tag-97 read
    /// always answers; unset only in kernel-level tests, where the arm
    /// answers `unavailable`.
    pub fleet_view: std::sync::OnceLock<stoa::FleetViewHandle>,
    /// The mesh-status read's source (byzantion/6.1, ADR 0021). Set ONCE by
    /// the daemon after the mesh supervisor starts (the `peer_audit` idiom,
    /// and like it NOT gated on `use_fleet_inference`); never set when mesh
    /// is off — the tag-98 arm answers `enabled = false` then (a state, not
    /// an error). The kernel never sees iroh — the daemon's adapter hides
    /// the supervisor client behind this trait.
    pub mesh_status: std::sync::OnceLock<Arc<dyn stoa::MeshStatusSource>>,
    /// What the other seats of the mesh have (`future/0102`), for the tag-99 read. Set
    /// ONCE by the daemon when mesh is on; unset, that read names no members.
    pub seat_states: std::sync::OnceLock<Arc<seat_states::SeatStates>>,
    /// The outbound ssh dial seam (gortyn/2.1 P2-2). Set ONCE by the daemon
    /// after the mesh supervisor starts (the `peer_audit` idiom; NOT gated
    /// on `serve_ssh` — a dialer-only seat is legal by design); never set
    /// when mesh is off, and the 2.2 dispatch arm answers `unavailable`
    /// then. The kernel never sees iroh or an ALPN — the daemon's dialer
    /// hides both behind this trait, and no capability key exists anywhere
    /// on this path (admission authority lives on the TARGET).
    pub ssh_dialer: std::sync::OnceLock<Arc<dyn ssh::SshDialer>>,
    /// The ssh host-key pin store (gortyn/2.2 P2-11). Set ONCE by the daemon
    /// at startup on EVERY daemon, mesh or not (the `fleet_view` idiom: its
    /// only input is the state dir, and the tag-103 read must answer on a
    /// mesh-less seat); unset only in kernel-level tests, where BOTH ssh
    /// doors answer `unavailable` — fail-closed, never "dial without
    /// pinning". Not a constructor argument: an unset seam here cannot be
    /// bypassed, only refused, which is the property the `grants` argument
    /// protects, at zero constructor churn (the 2.2 plan's recorded call).
    pub ssh_pins: std::sync::OnceLock<Arc<ssh::SshPinStore>>,
    /// The daemon's state directory (gortyn/3.2 S9). Set ONCE by the daemon
    /// at startup (the `ssh_pins` idiom). Its only consumer is the advisory
    /// N12 hook-path warn at sandbox create, whose third hook is this
    /// directory: `sandbox-sockets/<id>/` under it holds every sandbox's
    /// control, inference and agent sockets, beside the audit database and
    /// the pin store, so any bind over it, read-only included, hands one
    /// sandbox every other's `agent.sock` (attributed by listener). Unset in kernel-level
    /// tests, where that hook is simply not checked — never a refusal.
    pub state_dir: std::sync::OnceLock<std::path::PathBuf>,
    /// The daemon's runtime directory (gortyn/4.4): the directory its IPC
    /// socket — and the host agent door beside it — is ACTUALLY bound in. Set
    /// ONCE by the daemon from the listener's own socket path, never
    /// re-derived from the environment (the `state_dir` idiom). Its only
    /// consumer is the advisory N12 warn at sandbox create, whose fourth hook
    /// is this directory: any bind over it, read-only included, hands a
    /// sandbox the owner-authority listeners themselves. Unset in kernel-level
    /// tests and on Windows (a named pipe has no directory), where that hook
    /// is simply not checked — never a refusal.
    ///
    /// A LIST, because the overlap rule is lexical: the daemon's own spelling
    /// and, when it differs, the canonical one (`/var/folders/…` is
    /// `/private/var/folders/…` on macOS; `/var/run` is `/run` on Linux). That
    /// closes the alias in the DAEMON's string; one in the BIND's own
    /// (`/var/run/user/<uid>`) is caught too, since the create core resolves
    /// each bind and the warn tests both its spellings.
    pub runtime_dir: std::sync::OnceLock<Vec<std::path::PathBuf>>,
    /// The IPC socket's FILE NAME inside [`Self::runtime_dir`] (gortyn/4.6
    /// review F-35), set ONCE by the daemon beside it from the same listener
    /// path. With it the N12 runtime hook names the two listeners exactly —
    /// the IPC socket and the host agent door derived from it — so a bind
    /// BELOW the runtime dir that names neither is not warned about. Unset
    /// (kernel-level rigs), the hook matches the directory and its ancestors
    /// only.
    pub ipc_socket_name: std::sync::OnceLock<std::ffi::OsString>,
    /// The managed harness folder collection (release-readiness `future/0141`
    /// B-lite): `~/.proxenos/recipes`, or `%LOCALAPPDATA%\proxenos-recipes`
    /// on Windows, or why the environment gives it no location. Set once by
    /// the daemon at startup; unset (kernel-level rigs) means no managed
    /// folder exists, so an omitted harness path is refused rather than ever
    /// creating one under the real home of whoever runs the tests.
    pub harness_collection: std::sync::OnceLock<
        Result<std::path::PathBuf, proxenos_recipes::harness_folder::CollectionUnavailable>,
    >,
    /// The collection's canonical spelling, when it differs from
    /// [`Self::harness_collection`]'s (release-readiness T13, Q5): the
    /// collection refusal tests both, so a collection-side alias (`/home` ↔
    /// `/var/home`) is caught. Set once by the daemon at startup
    /// ([`harness_folder::record_collection`]); unset means the configured
    /// spelling alone.
    pub harness_collection_canonical: std::sync::OnceLock<std::path::PathBuf>,
    /// The collection as the managed folder and, except on Windows, the harness
    /// image are bound by, when it differs from
    /// [`Self::harness_collection`]'s: the folders above it resolved, its own name
    /// kept, so that a link in the collection's place is not followed. Set once by
    /// the daemon at startup ([`harness_folder::record_collection`]).
    pub harness_collection_bound: std::sync::OnceLock<std::path::PathBuf>,
    /// The places for looks at host paths to share. A look keeps its place until
    /// the system has answered it, so paths that never answer cannot take the
    /// threads that the rest of the daemon needs.
    pub shared_path_looks: Arc<tokio::sync::Semaphore>,
    /// The container-tier opt-in (release-readiness T7f, ADR 0038), the same
    /// value the sandbox registry gates on, so `recipe_launch` can refuse a
    /// container-tier recipe before it mints anything: on Linux without the
    /// key, on macOS and Windows always. Set once by
    /// the daemon at startup; unset (kernel-level rigs) means the launch does
    /// not check it, and the registry's create gate still refuses.
    pub container_opt_in: std::sync::OnceLock<proxenos_sandbox::ContainerOptIn>,
    /// Who holds each managed harness folder on this daemon: one sandbox per
    /// folder per daemon (the operator's 2026-10-13 narrowing of CX-Q03).
    pub harness_folders: Arc<harness_folder::HarnessFolderHolds>,
}

impl Kernel {
    /// Construct a new kernel.
    // A constructor aggregating the daemon's subsystem handles; a builder would
    // be premature abstraction for the two call sites (daemon + handshake test)
    // — which are now four, and this is the fifteenth argument. Recording the
    // trigger rather than spending the refactor mid-chunk: a SIXTEENTH argument
    // is when this becomes a `KernelDeps` struct.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        identity: Arc<dyn IdentityStore>,
        audit: Arc<dyn AuditLog>,
        capabilities: Arc<dyn CapabilityEngine>,
        broker: Arc<dyn Broker>,
        sandbox_registry: Option<Arc<dyn SandboxRegistry>>,
        pool_registry: Option<Arc<dyn PoolRegistry>>,
        recipe_registry: Option<Arc<dyn RecipeRegistry>>,
        route_alias_registry: Option<Arc<dyn RouteAliasRegistry>>,
        router_state: Arc<RouterState>,
        backend_adapters: Arc<[Box<dyn BackendAdapter>]>,
        credential_resolver: Arc<CredentialResolver>,
        default_route_preset: PolicyPreset,
        node: NodeId,
        daemon_version: &'static str,
        grants: Option<Arc<grant_plane::GrantPlane>>,
    ) -> Self {
        Self {
            identity,
            audit,
            capabilities,
            broker,
            sandbox_registry,
            pool_registry,
            recipe_registry,
            route_alias_registry,
            router_state,
            backend_adapters,
            credential_resolver,
            default_route_preset,
            node,
            daemon_version,
            grants,
            jobs: Arc::new(jobs::JobRegistry::new()),
            peer_audit: std::sync::OnceLock::new(),
            fleet_view: std::sync::OnceLock::new(),
            mesh_status: std::sync::OnceLock::new(),
            seat_states: std::sync::OnceLock::new(),
            ssh_dialer: std::sync::OnceLock::new(),
            ssh_pins: std::sync::OnceLock::new(),
            state_dir: std::sync::OnceLock::new(),
            runtime_dir: std::sync::OnceLock::new(),
            ipc_socket_name: std::sync::OnceLock::new(),
            harness_collection: std::sync::OnceLock::new(),
            harness_collection_canonical: std::sync::OnceLock::new(),
            harness_collection_bound: std::sync::OnceLock::new(),
            shared_path_looks: Arc::new(tokio::sync::Semaphore::new(
                proxenos_ipc::SHARED_PATH_PLACES,
            )),
            container_opt_in: std::sync::OnceLock::new(),
            harness_folders: Arc::default(),
        }
    }
}
