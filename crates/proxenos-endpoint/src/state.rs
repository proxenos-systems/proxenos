// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The shared state every endpoint handler reads.

use std::sync::Arc;

use proxenos_audit::AuditLog;
use proxenos_backends::BackendAdapter;
use proxenos_credentials::CredentialResolver;
use proxenos_pools::{BackendInstance, PoolRegistry, is_local_backend, is_loopback_url};
use proxenos_routing::{PolicyPreset, RouteAliasRegistry, RouterState};

/// The shared state every endpoint handler reads (an `axum` `State`).
///
/// 7.1 held only the two registries `/v1/models` needs; 7.2 adds the live
/// dispatch dependencies (the router state it feeds, the credential resolver for
/// backend auth, the audit log for `route.decided`, the default preset, and the
/// forwarding HTTP clients). Cheap to [`Clone`] — `Arc` handles + the cloneable
/// [`DispatchClients`] — as `axum` `State` requires.
#[derive(Clone)]
pub struct EndpointState {
    /// Routable pools — `/v1/models`' routable ids + the dispatch snapshot.
    pub pool_registry: Arc<dyn PoolRegistry>,
    /// Route aliases — the recommended `/v1/models` names + the dispatch snapshot.
    pub alias_registry: Arc<dyn RouteAliasRegistry>,
    /// Per-backend in-flight counters, fed by live dispatch (7.2).
    pub router_state: Arc<RouterState>,
    /// Resolves a selected backend's bind-time credential (consumer
    /// `endpoint_dispatch`); the client's own key never reaches it.
    pub credential_resolver: Arc<CredentialResolver>,
    /// The audit log `route.decided` is appended to, per request.
    pub audit: Arc<dyn AuditLog>,
    /// The daemon's default routing preset (the `decide()` fallback).
    pub default_preset: PolicyPreset,
    /// The HTTP clients used to forward requests to backends.
    pub http: DispatchClients,
    /// The backend adapters (by kind), shared with the kernel/reconcile. Used by
    /// dispatch to `ensure_loaded` a `PagedOut` target before forwarding
    /// (v1.0/0.10.5 Item 3); a no-op for backends without a load API.
    pub adapters: Arc<[Box<dyn BackendAdapter>]>,
    /// The RAM-only fleet view (byzantion/4.2). `Some` IFF the operator
    /// opted in (`[mesh].use_fleet_inference`) — the dispatch snapshot then
    /// merges peers' pools; `None` keeps `build_snapshot` byte-identical to
    /// the pre-fleet one.
    pub fleet_view: Option<Arc<proxenos_pools::FleetView>>,
    /// The outbound mesh-inference seam (byzantion/4.3). `Some` IFF the
    /// daemon runs mesh with `use_fleet_inference` — the same condition that
    /// lets remote candidates into the snapshot, so `None` makes the
    /// `forward_chain` divert arm structurally dead. Installed via
    /// [`EndpointState::with_mesh_dialer`] (the constructor stays
    /// dialer-free — every pre-4.3 call site is untouched).
    pub mesh_dialer: Option<Arc<dyn crate::mesh_dialer::MeshInferenceDialer>>,
    /// The hosted-egress authorization seam (gortyn/1.1, ADR 0029). `Some` IFF
    /// the daemon resolved a `[grants]` posture that EVALUATES (`audit` or
    /// `on`) — so an absent or `off` table leaves the gate structurally dead
    /// and hosted handling byte-identical to a pre-plane daemon. Installed via
    /// [`EndpointState::with_egress_authorizer`] (the
    /// [`EndpointState::with_mesh_dialer`] builder twin — the constructor stays
    /// authorizer-free, so every pre-gortyn call site is untouched).
    pub egress_authorizer: Option<Arc<dyn crate::egress_grant::EgressAuthorizer>>,
    /// Which down backends have already been warned about in their current
    /// outage (owed/release-readiness/t13/28). Every clone shares it, so an
    /// outage warns once across the host listener and every sandbox channel.
    pub down_warned: Arc<crate::down_warned::DownWarned>,
    /// Who may use the host listener (`future/0179`). Read on the
    /// `HostLoopback` path only; until [`EndpointState::with_host_access`] says
    /// otherwise, that path refuses every caller.
    pub host_access: crate::HostAccess,
}

/// Build the HTTP clients dispatch forwards with: a short connect timeout so a
/// dead backend fails over quickly, no overall timeout (a long generation is
/// normal), and — the load-bearing part — **no redirect following**.
///
/// `reqwest`'s default is `Policy::limited(10)`. Dispatch is a POST carrying
/// the client's prompt AND, for a hosted candidate, the operator's backend
/// credential (`x-api-key` for Anthropic, which is not in `reqwest`'s
/// cross-host strip set). A backend answering `307`/`308` would therefore make
/// `proxd` replay the whole request — body and key — to a host the operator
/// never registered, walking around ADR 0012's loopback rule for a local
/// backend and leaving no trace: the endpoint is not on the CONNECT egress
/// proxy and `route.decided` names only the original pool.
///
/// With the policy set, [`crate::serve_target`]'s existing "a response began
/// (any status) → pass it through verbatim" arm returns the `3xx` and its
/// `Location` header unchanged — which IS the correct forwarding-proxy
/// semantics, and restores the byte-for-byte pass-through claim a consumed
/// redirect broke.
///
/// This is the ONE constructor; the daemon and both test rigs call it so the
/// tests exercise the production policy rather than their own.
pub fn dispatch_clients() -> Result<DispatchClients, reqwest::Error> {
    let builder = || {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
    };
    Ok(DispatchClients {
        direct: builder().no_proxy().build()?,
        hosted: builder().build()?,
    })
}

/// What [`dispatch_clients`] builds.
#[derive(Clone)]
pub struct DispatchClients {
    /// Never uses a proxy: for a model server on this computer.
    pub direct: reqwest::Client,
    /// Uses the proxy that proxd's environment names, if any: for a hosted provider.
    pub hosted: reqwest::Client,
}

impl DispatchClients {
    /// The client for a request to `backend`. One that is local by its kind, its
    /// sovereignty or its address is never reached through a proxy.
    pub(crate) fn for_backend(&self, backend: &BackendInstance) -> &reqwest::Client {
        if is_local_backend(backend.kind, backend.sovereignty_default)
            || is_loopback_url(&backend.endpoint_url)
        {
            &self.direct
        } else {
            &self.hosted
        }
    }
}

impl EndpointState {
    /// Construct the dispatch state from the handles the daemon already holds
    /// (built from the kernel's fields).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool_registry: Arc<dyn PoolRegistry>,
        alias_registry: Arc<dyn RouteAliasRegistry>,
        router_state: Arc<RouterState>,
        credential_resolver: Arc<CredentialResolver>,
        audit: Arc<dyn AuditLog>,
        default_preset: PolicyPreset,
        http: DispatchClients,
        adapters: Arc<[Box<dyn BackendAdapter>]>,
        fleet_view: Option<Arc<proxenos_pools::FleetView>>,
    ) -> Self {
        Self {
            pool_registry,
            alias_registry,
            router_state,
            credential_resolver,
            audit,
            default_preset,
            http,
            adapters,
            fleet_view,
            mesh_dialer: None,
            egress_authorizer: None,
            down_warned: Arc::default(),
            host_access: crate::HostAccess::default(),
        }
    }

    /// Say who may use the host listener (`future/0179`). Builder style, for
    /// the reason [`Self::with_mesh_dialer`] is.
    pub fn with_host_access(mut self, access: crate::HostAccess) -> Self {
        self.host_access = access;
        self
    }

    /// Install the outbound mesh-inference dialer (byzantion/4.3). Builder
    /// style so [`EndpointState::new`]'s signature — and every mesh-less
    /// call site — stays untouched.
    pub fn with_mesh_dialer(
        mut self,
        dialer: Arc<dyn crate::mesh_dialer::MeshInferenceDialer>,
    ) -> Self {
        self.mesh_dialer = Some(dialer);
        self
    }

    /// Install the hosted-egress authorizer (gortyn/1.1). Builder style, for
    /// the same reason as [`Self::with_mesh_dialer`]: the daemon calls it iff
    /// its resolved `[grants]` posture evaluates, and no other construction
    /// site changes at all.
    pub fn with_egress_authorizer(
        mut self,
        authorizer: Arc<dyn crate::egress_grant::EgressAuthorizer>,
    ) -> Self {
        self.egress_authorizer = Some(authorizer);
        self
    }
}
