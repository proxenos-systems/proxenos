// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The [`PoolRegistry`] trait — the durable, observable surface the inference
//! pipeline routes over (v1.0/phase-1 milestone 1.3) — and its operator/probe
//! input types.
//!
//! Three method groups: **read** (v1.0/phase-6 routing + management observability),
//! **write** (the v1.0/phase-2 probe drives these; the audit-emission code lives in
//! the impl), and **management** (operator-initiated; 1.5's kernel dispatch
//! gates these on `PoolManage` and passes the acting `actor` for audit
//! attribution — the trait itself is capability-unaware).

use crate::error::PoolError;
use crate::types::{
    Acceleration, BackendInstance, BackendKind, BackendManagement, BatchBehavior, CapabilityClass,
    ConcurrencyProfile, CostVector, ModelFacts, PagingPolicy, Pool, Residency, SovereigntyClass,
    ThroughputSample, TrustClassIsolation,
};
use async_trait::async_trait;
use proxenos_types::{BackendInstanceId, CredentialId, NodeId, PoolId, SessionId};

/// Operator-supplied configuration to register a backend instance. The registry
/// generates the [`BackendInstanceId`] and sets `reachability = Unreachable` /
/// `last_probed_at = None` (the v1.0/phase-2 probe fills those in later).
pub struct BackendConfig {
    /// The node this backend runs on (`local` in v1.0).
    pub node: NodeId,
    /// The engine / provider.
    pub kind: BackendKind,
    /// How the backend manages its model set.
    pub paging_policy: PagingPolicy,
    /// Node-local endpoint URL (never leaves the node).
    pub endpoint_url: String,
    /// Hard memory ceiling in bytes. `None` = unknown / unbounded.
    pub memory_ceiling_bytes: Option<u64>,
    /// Concurrent requests the backend tolerates before degrading.
    pub concurrency_budget: u32,
    /// How the backend tolerates concurrency.
    pub concurrency_profile: ConcurrencyProfile,
    /// How batching affects this backend.
    pub batch_behavior: BatchBehavior,
    /// Default sovereignty class for pools on this backend.
    pub sovereignty_default: SovereigntyClass,
    /// Whether routing may mix trust classes on this backend's pools.
    pub trust_class_isolation: TrustClassIsolation,
    /// Who owns the backend's process lifecycle.
    pub backend_management: BackendManagement,
    /// The credential the probe authenticates with (v1.0/phase-5). `None` =
    /// keyless (local backends).
    pub credential: Option<CredentialId>,
    /// Case-sensitive prefix filters against `model_variant_id`
    /// (v1.0/phase-5). Empty = no filter.
    pub model_filter: Vec<String>,
}

impl BackendConfig {
    /// ADR 0012 (registration-enforcement addendum): local backends are
    /// loopback-only — the mesh is the only supported off-box inference path,
    /// so a plaintext LAN endpoint must be refused at registration, not
    /// discovered in an audit later.
    ///
    /// True when this config is local by EITHER signal — a local-engine
    /// [`BackendKind`] or `sovereignty_default == Local` (each alone is
    /// evadable by mis-declaring the other) — AND `endpoint_url` parses to a
    /// non-loopback host (`localhost`, 127.0.0.0/8, `::1` pass). Malformed or
    /// host-less URLs return false: insert-time normalization already refuses
    /// those with the right message.
    pub fn violates_loopback_rule(&self) -> bool {
        is_local_backend(self.kind, self.sovereignty_default)
            && names_loopback(&self.endpoint_url) == Some(false)
    }
}

/// Whether a backend is local by EITHER signal: a local-engine [`BackendKind`], or
/// `Local` sovereignty. The loopback rule and the choice of the dispatch client
/// both ask here.
pub fn is_local_backend(kind: BackendKind, sovereignty: SovereigntyClass) -> bool {
    kind.is_local_engine() || sovereignty == SovereigntyClass::Local
}

/// Whether `endpoint_url` names this computer: `localhost`, 127.0.0.0/8 or `::1`.
/// One that cannot be read or has no host does not.
pub fn is_loopback_url(endpoint_url: &str) -> bool {
    names_loopback(endpoint_url) == Some(true)
}

/// `None`: the address cannot be read, or has no host.
fn names_loopback(endpoint_url: &str) -> Option<bool> {
    let parsed = url::Url::parse(endpoint_url).ok()?;
    Some(match parsed.host()? {
        url::Host::Domain(d) => d.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    })
}

/// Whether `endpoint_url` is Anthropic's own API: `https`, the host exactly
/// `api.anthropic.com`, the default port. A subdomain, a proxy or a gateway in
/// front of it is not. The probe and the inference forward both ask here, so
/// they agree on who is sent Anthropic's version header in the OpenAI form.
pub fn is_anthropic_api(endpoint_url: &str) -> bool {
    url::Url::parse(endpoint_url).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str() == Some("api.anthropic.com") && u.port().is_none()
    })
}

/// What a v1.0/phase-2 probe discovered about one model on a backend. The registry
/// upserts this into a [`Pool`], generating the [`PoolId`] on first sight and
/// preserving the operator `enabled` flag on a repeat sight.
pub struct ProbedPool {
    /// The backend serving this pool.
    pub backend_instance: BackendInstanceId,
    /// The backend-reported model identity.
    pub model_variant_id: String,
    /// Serving-variant discriminant; `None` for the plain pool.
    pub serving_variant: Option<String>,
    /// Intrinsic model facts.
    pub model_facts: ModelFacts,
    /// Acceleration realized on this pool.
    pub acceleration: Acceleration,
    /// Cost vector.
    pub cost_vector: CostVector,
    /// Advisory residency at probe time.
    pub residency: Residency,
    /// Measured effective throughput, if calibrated.
    pub effective_throughput: Option<ThroughputSample>,
}

/// Filter for [`PoolRegistry::list_routable_pools`]. All-`None` selects every
/// routable pool.
#[derive(Default)]
pub struct PoolFilter {
    /// Restrict to one model variant.
    pub model_variant_id: Option<String>,
    /// Restrict to one node.
    pub node: Option<NodeId>,
}

/// The pool registry: backend instances and the pools they serve, plus the
/// model-keyed capability-class override layer.
///
/// The registry is **global system infrastructure**, not per-user state — there
/// is no owner-scoping, and 1.5 gates every RPC (reads included) on
/// `PoolManage`. It is capability-unaware here: management methods take an
/// `actor: SessionId` solely for audit attribution.
#[async_trait]
pub trait PoolRegistry: Send + Sync {
    // ---- READ (v1.0/phase-6 routing; also management observability) --------------

    /// Routable pools (enabled, on a reachable backend), optionally narrowed.
    /// Includes `paged_out` pools — the router weights residency; the registry
    /// does not hide it.
    async fn list_routable_pools(&self, filter: PoolFilter) -> Result<Vec<Pool>, PoolError>;

    /// Fetch a pool by id.
    async fn get_pool(&self, id: &PoolId) -> Result<Option<Pool>, PoolError>;

    /// Fetch a backend instance by id.
    async fn get_backend(
        &self,
        id: &BackendInstanceId,
    ) -> Result<Option<BackendInstance>, PoolError>;

    /// All pools; `include_disabled = false` excludes operator-disabled pools.
    async fn list_pools(&self, include_disabled: bool) -> Result<Vec<Pool>, PoolError>;

    /// All backend instances.
    async fn list_backends(&self) -> Result<Vec<BackendInstance>, PoolError>;

    // ---- WRITE (the v1.0/phase-2 probe drives these; emission code is in the impl)

    /// Upsert a probe result, returning the pool's id. Emits `pool.discovered`
    /// only on first sight; a repeat sight preserves the operator `enabled`
    /// flag and emits nothing.
    async fn upsert_pool_from_probe(&self, probed: ProbedPool) -> Result<PoolId, PoolError>;

    /// Record a backend probe's observations in one write: advisory reachability
    /// (emits `backend.reachability_changed` only on an actual transition), the
    /// observed `backend_version` and `memory_ceiling_bytes` when the probe
    /// determined them (`None` = leave the last-known value, so an unreachable
    /// probe never clobbers the facts), and always a fresh `last_probed_at`
    /// stamp. The registry owns the timestamp — the probe never supplies one.
    async fn record_backend_probe(
        &self,
        id: &BackendInstanceId,
        reachable: bool,
        backend_version: Option<String>,
        observed_ceiling: Option<u64>,
    ) -> Result<(), PoolError>;

    /// Set a pool's advisory residency. Not audited (advisory state).
    async fn set_pool_residency(&self, id: &PoolId, residency: Residency) -> Result<(), PoolError>;

    /// Record a pool's latest throughput sample. Not audited (advisory state).
    async fn record_pool_throughput(
        &self,
        id: &PoolId,
        sample: ThroughputSample,
    ) -> Result<(), PoolError>;

    /// Remove a pool (the probe no longer sees the model). Emits `pool.removed`
    /// with reason `probe_unserved`.
    async fn remove_pool(&self, id: &PoolId) -> Result<(), PoolError>;

    // ---- MANAGEMENT (1.5 gates on PoolManage; the impl records `actor`) ------

    /// Register a backend instance, returning its generated id. Emits
    /// `backend.registered`.
    async fn register_backend(
        &self,
        config: BackendConfig,
        actor: SessionId,
    ) -> Result<BackendInstanceId, PoolError>;

    /// Remove a backend instance, cascading its pools. Emits one
    /// `backend.removed` carrying the cascaded-pool count.
    async fn remove_backend(
        &self,
        id: &BackendInstanceId,
        actor: SessionId,
    ) -> Result<(), PoolError>;

    /// Enable or disable a pool. Emits `pool.enablement_changed`.
    async fn set_pool_enablement(
        &self,
        id: &PoolId,
        enabled: bool,
        actor: SessionId,
    ) -> Result<(), PoolError>;

    /// The capability-class override for a model, if any.
    async fn get_class_override(
        &self,
        model_variant_id: &str,
    ) -> Result<Option<CapabilityClass>, PoolError>;

    /// Set (`Some`) or clear (`None`) a model's capability-class override. Emits
    /// `pool.override_set`.
    async fn set_class_override(
        &self,
        model_variant_id: &str,
        class: Option<CapabilityClass>,
        actor: SessionId,
    ) -> Result<(), PoolError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(kind: BackendKind, sovereignty: SovereigntyClass, endpoint: &str) -> BackendConfig {
        BackendConfig {
            node: NodeId::local(),
            kind,
            paging_policy: PagingPolicy::DemandPaged,
            endpoint_url: endpoint.to_string(),
            memory_ceiling_bytes: None,
            concurrency_budget: 1,
            concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 1 },
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: sovereignty,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            credential: None,
            model_filter: vec![],
        }
    }

    /// The ADR 0012 loopback-guard table. Loopback in every spelling passes;
    /// a non-loopback host on a backend that is local by EITHER signal (kind
    /// or sovereignty) violates; hosted-by-both-signals is exempt; malformed
    /// and host-less URLs fall through to insert-time normalization.
    #[test]
    fn loopback_rule_table() {
        use BackendKind::*;
        use SovereigntyClass::*;
        let cases: &[(BackendKind, SovereigntyClass, &str, bool)] = &[
            // Local engine + non-loopback host -> violation.
            (Mlx, Local, "http://192.0.2.107:8000/v1", true),
            (Vllm, Local, "http://10.0.0.5:8000/v1", true), // private-address: fixture
            (LmStudio, Local, "http://odin.lan:1234/v1", true),
            // Loopback in every spelling passes.
            (Mlx, Local, "http://127.0.0.1:8000/v1", false),
            (Vllm, Local, "http://127.1.2.3:8000/v1", false),
            (LmStudio, Local, "http://localhost:1234/v1", false),
            (LmStudio, Local, "HTTP://LocalHost:1234/v1", false),
            (Vllm, Local, "http://[::1]:8000/v1", false),
            // Hosted by both signals: remote endpoints are their nature.
            (Anthropic, HostedTrusted, "https://api.anthropic.com", false),
            (
                OpenAiCompatible,
                HostedAggregator,
                "https://openrouter.ai/api/v1",
                false,
            ),
            // Either-signal: a hosted kind declared sovereignty-Local, or a
            // local engine declared hosted, is still guarded.
            (OpenAiCompatible, Local, "http://192.0.2.34:8000/v1", true),
            (Mlx, HostedTrusted, "http://192.0.2.34:8000/v1", true),
            // Malformed / host-less URLs are normalization's job, not ours.
            (Mlx, Local, "not a url", false),
            (Mlx, Local, "unix:/tmp/backend.sock", false),
        ];
        for (kind, sovereignty, endpoint, expect) in cases {
            assert_eq!(
                config(*kind, *sovereignty, endpoint).violates_loopback_rule(),
                *expect,
                "{kind:?} / {sovereignty:?} / {endpoint}"
            );
        }
    }

    #[test]
    fn local_backend_and_loopback_url_tables() {
        use BackendKind::*;
        use SovereigntyClass::*;
        for (kind, sovereignty, expect) in [
            (Mlx, Local, true),
            (Mlx, HostedTrusted, true),
            (OpenAiCompatible, Local, true),
            (OpenAiCompatible, HostedTrusted, false),
            (Anthropic, HostedAggregator, false),
        ] {
            let local = is_local_backend(kind, sovereignty);
            assert_eq!(local, expect, "{kind:?} / {sovereignty:?}");
        }
        for (endpoint, expect) in [
            ("http://127.0.0.1:8000/v1", true),
            ("http://127.1.2.3:8000/v1", true),
            ("HTTP://LocalHost:1234/v1", true),
            ("https://localhost/v1", true),
            ("http://[::1]:8000/v1", true),
            ("http://192.0.2.107:8000/v1", false),
            ("http://localhost.example/v1", false),
            ("http://localhost@models.example/v1", false),
            ("https://api.anthropic.com", false),
            ("not a url", false),
            ("unix:/tmp/backend.sock", false),
        ] {
            assert_eq!(is_loopback_url(endpoint), expect, "{endpoint}");
        }
    }

    /// Only Anthropic's own address counts. Anywhere else, however close it looks,
    /// the OpenAI form adds no version header.
    #[test]
    fn anthropic_api_table() {
        for (endpoint, expect) in [
            ("https://api.anthropic.com", true),
            ("https://api.anthropic.com/v1", true),
            ("https://api.anthropic.com/v1/chat/completions", true),
            ("HTTPS://API.Anthropic.COM/v1", true),
            ("https://api.anthropic.com:443/v1", true),
            ("http://api.anthropic.com/v1", false),
            ("https://api.anthropic.com:8443/v1", false),
            ("https://eu.api.anthropic.com/v1", false),
            ("https://anthropic.com/v1", false),
            ("https://api.anthropic.com.evil.example/v1", false),
            ("https://api.anthropic.com@evil.example/v1", false),
            ("https://evil.example/api.anthropic.com/v1", false),
            ("https://openrouter.ai/api/v1", false),
            ("http://127.0.0.1:8000/v1", false),
            ("api.anthropic.com/v1", false),
            ("not a url", false),
        ] {
            assert_eq!(is_anthropic_api(endpoint), expect, "{endpoint}");
        }
    }
}
