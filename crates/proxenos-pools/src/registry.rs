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
