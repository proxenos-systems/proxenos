// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Pool-registry domain types (v1.0/phase-1; design basis Amendment 07).
//!
//! The model layers as node → backend instance → pool. A [`BackendInstance`]
//! is operator-configured and owns the facts shared across every model it
//! serves (paging policy, memory ceiling, concurrency, reachability,
//! endpoint); a [`Pool`] is probe-derived and owns one model-variant's
//! per-model state (residency, throughput, model facts).
//!
//! **Liveness is advisory.** `reachability`, `residency`,
//! `effective_throughput`, and `last_probed_at` are point-in-time hints
//! written by a coarse probe, never authoritative ground truth — routing must
//! treat an expected-resident-but-cold pool as a latency miss, not an error.
//!
//! **Validation and the codec.** Fields are public; the codec-safety
//! invariants live in each type's `validate(&self)` method, which the codec
//! runs on both encode and decode. The invariants reject inputs that would not
//! round-trip through the proto encoding: `Some(0)` for a numeric `Option` (proto3 `0` is
//! the `None` sentinel) and `Some("")`/whitespace for a string `Option`
//! (proto3 `""` is the `None` sentinel). Construct a value, then call
//! `validate` (or let `encode_*` / `decode_*` do it).

use crate::error::PoolError;
use proxenos_types::{BackendInstanceId, CredentialId, NodeId, PoolId};

// =============================================================================
// Enums
// =============================================================================

/// How a backend manages the set of models it can serve (Amendment 07 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PagingPolicy {
    /// One model per process, no fault-in, no eviction (vLLM). Pools are only
    /// ever [`Residency::Resident`] or [`Residency::NotServed`].
    Pinned,
    /// Faults models in and out automatically under memory pressure (oMLX).
    DemandPaged,
    /// Multiple engines behind one endpoint, load semantics between the other
    /// two (Lemonade).
    Fronted,
    /// A hosted API provider keeps its whole catalog resident; nothing is
    /// faulted in or evicted by anyone in this system (v1.0/phase-5). Pools
    /// are always [`Residency::Resident`].
    Hosted,
}

/// A model's current serving state on its pool. Advisory (Amendment 07 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Residency {
    /// Loaded and ready to serve now.
    Resident,
    /// Loaded but may be paged out under pressure ([`PagingPolicy::DemandPaged`]
    /// only).
    Evictable,
    /// Known to the backend, not in memory, faultable in on demand
    /// ([`PagingPolicy::DemandPaged`] / [`PagingPolicy::Fronted`] only);
    /// routing here incurs load latency.
    PagedOut,
    /// No process/slot exists for this model on this backend — the only
    /// non-resident state a [`PagingPolicy::Pinned`] backend ever shows.
    NotServed,
}

/// Whether a backend process is up and answering. Orthogonal to residency and
/// to the operator `enabled` flag. Advisory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reachability {
    /// The backend answered its most recent probe.
    Reachable,
    /// The backend did not answer its most recent probe.
    Unreachable,
}

/// The backend engine / provider that serves a pool's model.
///
/// The proto encoding ([`proxenos_proto::pools::BackendKindProto`]) follows a
/// durable tag convention: node-local inference engines occupy tags 1–99
/// (there will not be many); hosted / remote API providers occupy tags 100+
/// (there may be a hundred-plus). The split lets a future router tell local
/// from hosted cheaply by the encoded tag. A backend instance's authoritative
/// trust/locality is carried separately by [`SovereigntyClass`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackendKind {
    /// oMLX on Apple Silicon.
    Mlx,
    /// Lemonade on AMD (fronts ROCm / Vulkan / FastFlowLM).
    Lemonade,
    /// vLLM on Nvidia.
    Vllm,
    /// LM Studio — a cross-platform local engine that serves BOTH the OpenAI
    /// (`/v1/chat/completions`) and the native Anthropic (`/v1/messages`) wire
    /// flavors, like oMLX. Probed via its native `/api/v1/models` REST API.
    LmStudio,
    /// The `llama.cpp` server — a cross-platform local engine that, like LM
    /// Studio and oMLX, serves BOTH the OpenAI (`/v1/chat/completions`) and the
    /// native Anthropic (`/v1/messages`) wire flavors, so Claude Code reaches it
    /// with no translation. Probed via `GET /v1/models`, whose `data[].meta`
    /// block carries real context/params/size/quantization facts.
    LlamaCpp,
    /// A generic hosted OpenAI-compatible API (Cerebras, Groq, Together,
    /// OpenRouter, …), distinguished from its peers by `endpoint_url`.
    OpenAiCompatible,
    /// Anthropic's native API.
    Anthropic,
    /// OpenAI's native API.
    OpenAi,
    /// Google's native API.
    Google,
}

impl BackendKind {
    /// True for node-local inference engines (the proto tag 1–99 convention),
    /// false for hosted / remote API providers (tags 100+). One input to the
    /// ADR 0012 registration-time loopback guard. The match is deliberately
    /// exhaustive: a new kind must be classified here at compile time, never
    /// defaulted past the guard.
    pub fn is_local_engine(self) -> bool {
        match self {
            BackendKind::Mlx
            | BackendKind::Lemonade
            | BackendKind::Vllm
            | BackendKind::LmStudio
            | BackendKind::LlamaCpp => true,
            BackendKind::OpenAiCompatible
            | BackendKind::Anthropic
            | BackendKind::OpenAi
            | BackendKind::Google => false,
        }
    }
}

/// The trust / sovereignty domain a backend serves (Amendment 02). This is the
/// authoritative locality signal (see [`BackendKind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SovereigntyClass {
    /// On-box; data never leaves the node.
    Local,
    /// A hosted provider treated as trusted (a direct per-provider adapter).
    HostedTrusted,
    /// A hosted aggregator / multi-provider router (weaker trust).
    HostedAggregator,
}

/// Whether a pool may mix sovereignty-required and routine traffic
/// (Amendment 02). Default [`TrustClassIsolation::Shared`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrustClassIsolation {
    /// Routine and sovereignty-required tasks may share the pool.
    Shared,
    /// The router refuses to mix sovereignty-required with routine tasks here.
    Partitioned,
}

/// Who owns the backend's process lifecycle (Amendment 02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackendManagement {
    /// The operator starts/stops the backend; the daemon only probes it (v1).
    External,
    /// The daemon owns the backend lifecycle — reserved for v2+ (see
    /// `docs/future/0014` §2, orchestrated multiplexing).
    Managed,
}

/// How a backend tolerates concurrent requests (Amendment 02).
///
/// Deliberately not `Copy`: a future non-`Copy` variant may land under
/// `#[non_exhaustive]`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConcurrencyProfile {
    /// Runs many concurrent requests without contention (hosted
    /// fast-inference).
    ConcurrentOk,
    /// A bounded internal queue (e.g. vLLM continuous batching).
    SerializesWithQueue {
        /// Maximum queue depth before the backend degrades.
        depth: u32,
    },
    /// Effectively one-at-a-time (oMLX at memory-bandwidth saturation).
    SerializesStrict,
}

/// How batching affects a backend's value (Amendment 01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BatchBehavior {
    /// Throughput improves with batched requests.
    RewardsBatch,
    /// Batching is neither helped nor harmed.
    Neutral,
    /// Batching erodes the per-request latency that is the backend's value
    /// (e.g. Cerebras).
    PenaltyOnBatch,
}

/// A coarse capability tier for a model — a labeling layer over model facts,
/// never inferred to be high from missing information (Amendment 07 §4). The
/// operator override table that carries it lands in milestone 1.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CapabilityClass {
    /// Small models.
    Small,
    /// Mid-tier models.
    Mid,
    /// Large models.
    Large,
    /// Frontier-tier models.
    Frontier,
}

/// An input/output modality a model supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Modality {
    /// Text.
    Text,
    /// Images / vision.
    Vision,
    /// Audio.
    Audio,
}

// =============================================================================
// Sub-descriptors
// =============================================================================

/// Intrinsic model attributes — facts, not judgments (Amendment 07 §4).
/// Denormalized into the pool descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFacts {
    /// Total parameter count. `None` = unknown.
    pub total_params: Option<u64>,
    /// MoE active-parameter count. `None` = unknown / not applicable.
    pub active_params: Option<u64>,
    /// Context window in tokens. `None` = unknown.
    pub context_window: Option<u32>,
    /// Supported modalities.
    pub modality: Vec<Modality>,
    /// Quantization label (e.g. `mxfp4`, `q4_k_m`). `None` = unknown.
    pub quantization: Option<String>,
    /// Whether the model has MTP heads (a fact about the model itself).
    pub mtp_capable: bool,
    /// Model family (e.g. `llama-3.3`, `gpt-oss`). `None` = unknown.
    pub family: Option<String>,
    /// On-device weight size in bytes (the memory a load consumes —
    /// measured when the backend reports it, else its estimate).
    /// `None` = unknown. Feeds the memory view (v1.0/8.4).
    pub size_bytes: Option<u64>,
}

impl ModelFacts {
    /// Reject inputs that would not round-trip through the proto encoding.
    pub fn validate(&self) -> Result<(), PoolError> {
        reject_zero(
            self.total_params == Some(0),
            "total_params Some(0); use None",
        )?;
        reject_zero(
            self.active_params == Some(0),
            "active_params Some(0); use None",
        )?;
        reject_zero(
            self.context_window == Some(0),
            "context_window Some(0); use None",
        )?;
        reject_blank(
            self.quantization.as_deref(),
            "quantization Some(\"\"); use None",
        )?;
        reject_blank(self.family.as_deref(), "family Some(\"\"); use None")?;
        reject_zero(self.size_bytes == Some(0), "size_bytes Some(0); use None")?;
        Ok(())
    }
}

/// Acceleration realized on a pool — whether MTP is active and whether a draft
/// model is loaded (Amendment 01); distinct from the [`ModelFacts::mtp_capable`]
/// fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acceleration {
    /// Whether multi-token prediction is active on this pool.
    pub mtp_active: bool,
    /// The loaded draft model for speculative decoding. `None` = none loaded.
    pub draft_model: Option<String>,
}

impl Acceleration {
    /// Reject `Some("")`/whitespace for `draft_model` (`""` is the `None`
    /// sentinel on the wire).
    pub fn validate(&self) -> Result<(), PoolError> {
        reject_blank(
            self.draft_model.as_deref(),
            "draft_model Some(\"\"); use None",
        )
    }
}

/// A measured throughput sample with its measurement condition, so values are
/// only compared within-condition.
///
/// Not `Eq`: `tok_per_s` is an `f32`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThroughputSample {
    /// Tokens per second measured.
    pub tok_per_s: f32,
    /// The concurrency level at which it was measured (`1` = idle calibration).
    pub measured_at_concurrency: u32,
}

impl ThroughputSample {
    /// Reject a sample that cannot describe a measurement: a non-finite or
    /// negative `tok_per_s`, or a zero `measured_at_concurrency` (`0` is the
    /// proto sentinel).
    ///
    /// The finiteness arm is a routing-safety guard, not a tidiness one. The
    /// wire type is a bare proto3 `float` (`ThroughputSampleProto.tok_per_s`),
    /// so NaN and ±Inf are legal IEEE-754 bit patterns a fleet peer may send;
    /// and a JSON bench result above `f32::MAX` becomes `+Inf` under serde's
    /// `as` cast. Neither is caught downstream: `f32::clamp` returns `self`
    /// when both comparisons are false, so a NaN survives normalization into
    /// `RouteExplanation::total`, and `f64::total_cmp` — the ranking
    /// comparator — is a totalOrder in which `+NaN` is the MAXIMUM. This is
    /// the ingest half of the two-sided fix (the scorer holds the other).
    pub fn validate(&self) -> Result<(), PoolError> {
        if !self.tok_per_s.is_finite() || self.tok_per_s < 0.0 {
            return Err(PoolError::InvalidDescriptor(
                "effective_throughput.tok_per_s must be finite and >= 0",
            ));
        }
        if self.measured_at_concurrency == 0 {
            return Err(PoolError::InvalidDescriptor(
                "effective_throughput.measured_at_concurrency must be >= 1",
            ));
        }
        Ok(())
    }
}

/// A pool's cost vector. Local backends are ≈ free; hosted pricing lands in
/// v1.0/phase-5.
///
/// Not `Eq`: the prices are `f64`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostVector {
    /// Input price in USD per million tokens.
    pub input_usd_per_mtok: f64,
    /// Output price in USD per million tokens.
    pub output_usd_per_mtok: f64,
    /// Free-tier token quota. `None` = no free tier.
    pub free_tier_quota_tok: Option<u64>,
}

impl CostVector {
    /// Reject a non-finite or negative price, and `Some(0)` for
    /// `free_tier_quota_tok` (`0` is the `None` sentinel on the wire).
    ///
    /// The price arms exist for the same reason as
    /// [`ThroughputSample::validate`]'s finiteness arm and close the SECOND
    /// non-finite inlet on the same wire path: the proto fields are bare
    /// `double`s, `blended_cost` folds them into the scorer, `min_cost` is
    /// folded with `f64::min` (which IGNORES NaN, exactly as `f32::max` does
    /// for throughput), and `cost_score`'s `clamp` returns `self` on a NaN.
    /// Sanitizing throughput alone leaves the poisoning reachable.
    pub fn validate(&self) -> Result<(), PoolError> {
        if !self.input_usd_per_mtok.is_finite() || self.input_usd_per_mtok < 0.0 {
            return Err(PoolError::InvalidDescriptor(
                "input_usd_per_mtok must be finite and >= 0",
            ));
        }
        if !self.output_usd_per_mtok.is_finite() || self.output_usd_per_mtok < 0.0 {
            return Err(PoolError::InvalidDescriptor(
                "output_usd_per_mtok must be finite and >= 0",
            ));
        }
        reject_zero(
            self.free_tier_quota_tok == Some(0),
            "free_tier_quota_tok Some(0); use None",
        )
    }
}

// =============================================================================
// BackendInstance
// =============================================================================

/// An operator-configured backend instance — durable, owns the facts shared
/// across every model it serves (Amendment 07 §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendInstance {
    /// Stable identifier.
    pub id: BackendInstanceId,
    /// The node this backend runs on (`local` in v1.0).
    pub node: NodeId,
    /// The engine / provider.
    pub kind: BackendKind,
    /// How the backend manages its model set.
    pub paging_policy: PagingPolicy,
    /// Node-local endpoint URL. NEVER included in a cross-node projection (see
    /// [`CrossNodeBackendView`]). For local backends,
    /// `http://127.0.0.1:<port>/v1`.
    pub endpoint_url: String,
    /// Hard memory ceiling in bytes. `None` = unknown / unbounded (hosted).
    pub memory_ceiling_bytes: Option<u64>,
    /// Concurrent requests the backend tolerates before degrading.
    pub concurrency_budget: u32,
    /// How the backend tolerates concurrency.
    pub concurrency_profile: ConcurrencyProfile,
    /// How batching affects this backend.
    pub batch_behavior: BatchBehavior,
    /// Default sovereignty class for pools on this backend (the authoritative
    /// locality signal).
    pub sovereignty_default: SovereigntyClass,
    /// Whether routing may mix trust classes on this backend's pools.
    pub trust_class_isolation: TrustClassIsolation,
    /// Who owns the backend's process lifecycle.
    pub backend_management: BackendManagement,
    /// Advisory reachability; written by the v1.0/phase-2 probe.
    pub reachability: Reachability,
    /// RFC 3339 'Z' timestamp of the last probe. `None` = never probed.
    pub last_probed_at: Option<String>,
    /// Backend software version. `None` = unknown.
    pub backend_version: Option<String>,
    /// The credential the probe authenticates with (v1.0/phase-5). `None` =
    /// keyless (local backends). Secret bytes never live here — the
    /// daemon-internal resolver reads them through the broker at probe time.
    pub credential: Option<CredentialId>,
    /// Case-sensitive prefix filters against `model_variant_id` (v1.0/phase-5,
    /// design-notes decision 4). Empty = no filter. Applied by the reconcile,
    /// never by the adapter; a filtered-out model is unserved.
    pub model_filter: Vec<String>,
}

impl BackendInstance {
    /// Reject values that can't describe a real backend: an empty
    /// `endpoint_url`, a `SerializesWithQueue` whose `depth` is 0 (use
    /// `SerializesStrict` for no queue), a blank `model_filter` entry, plus
    /// the proto-round-trip guards (a `Some(0)` `memory_ceiling_bytes`,
    /// `Some("")` optional strings).
    pub fn validate(&self) -> Result<(), PoolError> {
        if self.endpoint_url.trim().is_empty() {
            return Err(PoolError::InvalidDescriptor("endpoint_url is empty"));
        }
        if matches!(
            self.concurrency_profile,
            ConcurrencyProfile::SerializesWithQueue { depth: 0 }
        ) {
            return Err(PoolError::InvalidDescriptor(
                "SerializesWithQueue depth must be >= 1; use SerializesStrict for no queue",
            ));
        }
        reject_zero(
            self.memory_ceiling_bytes == Some(0),
            "memory_ceiling_bytes Some(0); use None",
        )?;
        reject_blank(
            self.last_probed_at.as_deref(),
            "last_probed_at Some(\"\"); use None",
        )?;
        reject_blank(
            self.backend_version.as_deref(),
            "backend_version Some(\"\"); use None",
        )?;
        if self.model_filter.iter().any(|f| f.trim().is_empty()) {
            return Err(PoolError::InvalidDescriptor(
                "model_filter entry is empty; omit it for no filter",
            ));
        }
        Ok(())
    }

    /// The serving-side projection to what a remote node is allowed to see
    /// (byzantion/4.1; wire-consumed by the `query_pools` stoa op at 4.2).
    ///
    /// Field-by-field on purpose — never a reflexive encode — so a future
    /// `BackendInstance` field requires a deliberate decision here before it
    /// can cross a node boundary. `endpoint_url` and `memory_ceiling_bytes`
    /// have no destination field (the [`CrossNodeBackendView`] omission is
    /// structural); `credential` / `model_filter` / `backend_management` /
    /// probe bookkeeping are node-local operator state and do not project.
    ///
    /// Returns `None` for any non-[`SovereigntyClass::Local`] backend: hosted
    /// pools are never offered cross-node (serving one would spend this
    /// seat's provider credential on a peer's behalf — fail-closed on both
    /// sides; the requester's ingest independently rejects non-`Local` rows).
    pub fn cross_node_view(&self) -> Option<CrossNodeBackendView> {
        if self.sovereignty_default != SovereigntyClass::Local {
            return None;
        }
        Some(CrossNodeBackendView {
            id: self.id,
            node: self.node.clone(),
            kind: self.kind,
            paging_policy: self.paging_policy,
            sovereignty_default: self.sovereignty_default,
            trust_class_isolation: self.trust_class_isolation,
            reachability: self.reachability,
            concurrency_budget: self.concurrency_budget,
        })
    }
}

// =============================================================================
// Pool
// =============================================================================

/// A probe-derived pool — one `(backend instance × model-variant ×
/// serving-variant)`, owning the per-model state.
///
/// Not `Eq`: it carries a [`CostVector`] and an optional [`ThroughputSample`],
/// both `f`-typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    /// Stable identifier.
    pub id: PoolId,
    /// The backend instance serving this pool.
    pub backend_instance: BackendInstanceId,
    /// The node (denormalized from the backend for the routing query).
    pub node: NodeId,
    /// The backend-reported model identity (the `/v1/models` string in v1).
    pub model_variant_id: String,
    /// Discriminates pools that share a `(backend, model)` but differ in
    /// serving config (a draft-mode pool, a partitioned pool, …). `None` for
    /// the plain case — which is why `(backend × model)` is NOT a unique key.
    pub serving_variant: Option<String>,
    /// Denormalized intrinsic model facts.
    pub model_facts: ModelFacts,
    /// Acceleration realized on this pool.
    pub acceleration: Acceleration,
    /// Cost vector (local ≈ free; hosted priced in v1.0/phase-5).
    pub cost_vector: CostVector,
    /// Advisory residency; written by the v1.0/phase-2 probe.
    pub residency: Residency,
    /// Last measured effective throughput. `None` = not yet calibrated.
    pub effective_throughput: Option<ThroughputSample>,
    /// Operator enable/disable — the third orthogonal axis. A disabled pool is
    /// excluded from routing regardless of residency / reachability.
    pub enabled: bool,
    /// RFC 3339 'Z' timestamp of the last probe. `None` = never probed.
    pub last_probed_at: Option<String>,
}

impl Pool {
    /// Reject values that can't describe a real pool: an empty
    /// `model_variant_id`, a `Some("")`/whitespace `serving_variant` (it must
    /// be `None` for the plain pool so the proto mapping round-trips), an
    /// `effective_throughput` that is not a measurement (non-finite/negative
    /// `tok_per_s`, or zero concurrency); then cascade validation into the
    /// sub-descriptors.
    pub fn validate(&self) -> Result<(), PoolError> {
        if self.model_variant_id.trim().is_empty() {
            return Err(PoolError::InvalidDescriptor("model_variant_id is empty"));
        }
        if let Some(sv) = &self.serving_variant
            && sv.trim().is_empty()
        {
            return Err(PoolError::InvalidDescriptor(
                "serving_variant Some(\"\"); use None for the plain pool",
            ));
        }
        if let Some(ts) = &self.effective_throughput {
            ts.validate()?;
        }
        reject_blank(
            self.last_probed_at.as_deref(),
            "last_probed_at Some(\"\"); use None",
        )?;
        self.model_facts.validate()?;
        self.acceleration.validate()?;
        self.cost_vector.validate()?;
        Ok(())
    }
}

// =============================================================================
// CrossNodeBackendView
// =============================================================================

/// The projection a remote node is allowed to see. STRUCTURALLY omits
/// `endpoint_url` and the memory ceiling — there is no URL field to leak, so a
/// remote node can never dial the owning node's loopback. Dormant through
/// v1.0 (single node); byzantion/4.1 makes it live: the routing engine ranks
/// remote candidates through this type, and the serving seat constructs it
/// via [`BackendInstance::cross_node_view`] — the ONE sanctioned projection
/// path (an explicit fn, deliberately not a `From` impl, so a future
/// `BackendInstance` field requires a deliberate projection decision to
/// cross a node boundary). A view is never widened back into a
/// [`BackendInstance`] — there is no `endpoint_url` to invent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossNodeBackendView {
    /// Stable identifier.
    pub id: BackendInstanceId,
    /// The owning node. Display-only across a node boundary (a `NodeId` is a
    /// hostname-derived pin, NOT fleet-unique — mesh identity is the peer's
    /// `device_uuid`).
    pub node: NodeId,
    /// The engine / provider.
    pub kind: BackendKind,
    /// How the backend manages its model set.
    pub paging_policy: PagingPolicy,
    /// Default sovereignty class.
    pub sovereignty_default: SovereigntyClass,
    /// Whether routing may mix trust classes.
    pub trust_class_isolation: TrustClassIsolation,
    /// Advisory reachability.
    pub reachability: Reachability,
    /// Concurrent requests the backend tolerates before degrading
    /// (byzantion/4.1). `0` = unbounded, the [`BackendInstance`] semantics —
    /// NOT an Option sentinel; a pre-4.1 peer's view decodes as `0` and
    /// honestly means "no stated bound".
    pub concurrency_budget: u32,
}

// =============================================================================
// Validation helpers
// =============================================================================

/// Reject a numeric `Option` that is `Some(0)` — `0` is the `None` sentinel on
/// the wire, so allowing `Some(0)` would silently become `None` on round-trip.
fn reject_zero(is_zero: bool, msg: &'static str) -> Result<(), PoolError> {
    if is_zero {
        Err(PoolError::InvalidDescriptor(msg))
    } else {
        Ok(())
    }
}

/// Reject a string `Option` that is `Some("")` or whitespace-only — `""` is the
/// `None` sentinel on the wire.
fn reject_blank(s: Option<&str>, msg: &'static str) -> Result<(), PoolError> {
    match s {
        Some(v) if v.trim().is_empty() => Err(PoolError::InvalidDescriptor(msg)),
        _ => Ok(()),
    }
}

// =============================================================================
// Capability-class string discriminants
// =============================================================================

/// The stable string discriminant for a [`CapabilityClass`]. This is the
/// representation stored in the `model_class_overrides.capability_class` column
/// (milestone 1.3) and carried as the class string in the `pool.override_set`
/// audit payload. The set is **append-only**: a new [`CapabilityClass`] variant
/// adds a discriminant, but renaming or removing one breaks stored rows /
/// audit history (the `grant_kind_str` discipline). The wire-proto encoding of
/// `CapabilityClass` ([`proxenos_proto::pools::CapabilityClassProto`]) is a
/// separate representation whose codec lands with its IPC consumer in 1.5.
pub fn capability_class_str(class: CapabilityClass) -> &'static str {
    match class {
        CapabilityClass::Small => "small",
        CapabilityClass::Mid => "mid",
        CapabilityClass::Large => "large",
        CapabilityClass::Frontier => "frontier",
    }
}

/// Parse a [`CapabilityClass`] from its [`capability_class_str`] discriminant,
/// rejecting any unknown string (a corrupt row or schema drift).
pub fn capability_class_from_str(s: &str) -> Result<CapabilityClass, PoolError> {
    match s {
        "small" => Ok(CapabilityClass::Small),
        "mid" => Ok(CapabilityClass::Mid),
        "large" => Ok(CapabilityClass::Large),
        "frontier" => Ok(CapabilityClass::Frontier),
        _ => Err(PoolError::InvalidEncoding(
            "unknown capability_class discriminant",
        )),
    }
}

/// The stable string discriminant for a [`Reachability`]. Stored in the
/// `backend_instances.reachability` mirror column (for the routable JOIN) and
/// carried in the `backend.reachability_changed` audit payload. Append-only —
/// the column and the audit history both pin these strings.
pub fn reachability_str(r: Reachability) -> &'static str {
    match r {
        Reachability::Reachable => "reachable",
        Reachability::Unreachable => "unreachable",
    }
}

/// The stable string discriminant for a [`Residency`]. Stored in the
/// `pools.residency` mirror column. Append-only.
pub fn residency_str(r: Residency) -> &'static str {
    match r {
        Residency::Resident => "resident",
        Residency::Evictable => "evictable",
        Residency::PagedOut => "paged_out",
        Residency::NotServed => "not_served",
    }
}

/// The stable string discriminant for a [`BackendKind`], carried in the
/// `backend.registered` audit payload — a self-contained forensic record of
/// what was registered, recoverable after the backend row is removed.
/// Append-only.
pub fn backend_kind_str(k: BackendKind) -> &'static str {
    match k {
        BackendKind::Mlx => "mlx",
        BackendKind::Lemonade => "lemonade",
        BackendKind::Vllm => "vllm",
        BackendKind::LmStudio => "lm_studio",
        BackendKind::LlamaCpp => "llama_cpp",
        BackendKind::OpenAiCompatible => "openai_compatible",
        BackendKind::Anthropic => "anthropic",
        BackendKind::OpenAi => "openai",
        BackendKind::Google => "google",
    }
}

/// The stable string discriminant for a [`PagingPolicy`], carried in the
/// `backend.registered` audit payload. Append-only.
pub fn paging_policy_str(p: PagingPolicy) -> &'static str {
    match p {
        PagingPolicy::Pinned => "pinned",
        PagingPolicy::DemandPaged => "demand_paged",
        PagingPolicy::Fronted => "fronted",
        PagingPolicy::Hosted => "hosted",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_types::{BackendInstanceId, PoolId};
    use uuid::Uuid;

    fn bid() -> BackendInstanceId {
        BackendInstanceId(Uuid::from_u128(1))
    }
    fn pid() -> PoolId {
        PoolId(Uuid::from_u128(2))
    }

    fn valid_backend() -> BackendInstance {
        BackendInstance {
            id: bid(),
            node: NodeId::local(),
            kind: BackendKind::Mlx,
            paging_policy: PagingPolicy::DemandPaged,
            endpoint_url: "http://127.0.0.1:8080/v1".to_string(),
            memory_ceiling_bytes: Some(96 << 30),
            concurrency_budget: 4,
            concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 8 },
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            reachability: Reachability::Reachable,
            last_probed_at: Some("2026-06-05T00:00:00Z".to_string()),
            backend_version: Some("0.1.0".to_string()),
            credential: None,
            model_filter: vec![],
        }
    }

    fn valid_pool() -> Pool {
        Pool {
            id: pid(),
            backend_instance: bid(),
            node: NodeId::local(),
            model_variant_id: "gpt-oss-120b-mxfp4".to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: Some(120_000_000_000),
                active_params: Some(5_000_000_000),
                context_window: Some(131_072),
                modality: vec![Modality::Text],
                quantization: Some("mxfp4".to_string()),
                mtp_capable: false,
                family: Some("gpt-oss".to_string()),
                size_bytes: None,
            },
            acceleration: Acceleration {
                mtp_active: false,
                draft_model: None,
            },
            cost_vector: CostVector {
                input_usd_per_mtok: 0.0,
                output_usd_per_mtok: 0.0,
                free_tier_quota_tok: None,
            },
            residency: Residency::Resident,
            effective_throughput: Some(ThroughputSample {
                tok_per_s: 123.5,
                measured_at_concurrency: 1,
            }),
            enabled: true,
            last_probed_at: None,
        }
    }

    #[test]
    fn valid_descriptors_pass() {
        valid_backend().validate().unwrap();
        valid_pool().validate().unwrap();
    }

    #[test]
    fn backend_rejects_some_zero_memory_ceiling() {
        let mut b = valid_backend();
        b.memory_ceiling_bytes = Some(0);
        assert!(b.validate().is_err());
    }

    #[test]
    fn backend_rejects_empty_endpoint() {
        let mut b = valid_backend();
        b.endpoint_url = "   ".to_string();
        assert!(b.validate().is_err());
    }

    #[test]
    fn backend_rejects_blank_model_filter_entry() {
        let mut b = valid_backend();
        b.model_filter = vec!["claude-".to_string(), "  ".to_string()];
        assert!(b.validate().is_err());
        b.model_filter = vec!["claude-".to_string()];
        b.validate().unwrap();
    }

    #[test]
    fn backend_rejects_blank_optional_strings() {
        let mut b = valid_backend();
        b.backend_version = Some(String::new());
        assert!(b.validate().is_err());
        let mut b = valid_backend();
        b.last_probed_at = Some("  ".to_string());
        assert!(b.validate().is_err());
    }

    #[test]
    fn pool_rejects_blank_serving_variant() {
        let mut p = valid_pool();
        p.serving_variant = Some(String::new());
        assert!(p.validate().is_err());
        let mut p = valid_pool();
        p.serving_variant = Some("draft".to_string());
        p.validate().unwrap(); // a real serving variant is fine
    }

    #[test]
    fn pool_cascades_into_sub_descriptors() {
        let mut p = valid_pool();
        p.model_facts.total_params = Some(0);
        assert!(p.validate().is_err());
        let mut p = valid_pool();
        p.cost_vector.free_tier_quota_tok = Some(0);
        assert!(p.validate().is_err());
        let mut p = valid_pool();
        p.acceleration.draft_model = Some(String::new());
        assert!(p.validate().is_err());
    }

    #[test]
    fn model_facts_rejects_some_zero_counts() {
        for mutate in [
            |m: &mut ModelFacts| m.total_params = Some(0),
            |m: &mut ModelFacts| m.active_params = Some(0),
            |m: &mut ModelFacts| m.context_window = Some(0),
        ] {
            let mut p = valid_pool();
            mutate(&mut p.model_facts);
            assert!(p.model_facts.validate().is_err());
        }
    }

    #[test]
    fn pool_rejects_empty_model_variant_id() {
        let mut p = valid_pool();
        p.model_variant_id = "  ".to_string();
        assert!(p.validate().is_err());
    }

    #[test]
    fn backend_rejects_zero_queue_depth() {
        let mut b = valid_backend();
        b.concurrency_profile = ConcurrencyProfile::SerializesWithQueue { depth: 0 };
        assert!(b.validate().is_err());
    }

    #[test]
    fn pool_rejects_zero_measured_concurrency() {
        let mut p = valid_pool();
        p.effective_throughput = Some(ThroughputSample {
            tok_per_s: 100.0,
            measured_at_concurrency: 0,
        });
        assert!(p.validate().is_err());
    }

    /// M5/R11 — the ingest half. The wire type is a bare proto3 `float`, so a
    /// fleet peer can put any IEEE-754 bit pattern in `tok_per_s`; every one
    /// of these survives `f32::clamp` in the scorer (it returns `self` when
    /// both comparisons are false) and poisons the ranking comparator.
    #[test]
    fn pool_rejects_non_finite_or_negative_throughput() {
        for tok_per_s in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            let mut p = valid_pool();
            p.effective_throughput = Some(ThroughputSample {
                tok_per_s,
                measured_at_concurrency: 1,
            });
            assert!(
                p.validate().is_err(),
                "tok_per_s = {tok_per_s} must be refused at ingest"
            );
        }
    }

    /// M5/N3 — the SECOND non-finite inlet on the same wire path. `min_cost`
    /// is folded with `f64::min`, which ignores NaN exactly as `f32::max` does
    /// for throughput, and `cost_score`'s `clamp` passes a NaN through.
    #[test]
    fn cost_vector_rejects_non_finite_or_negative_prices() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.5] {
            let mut p = valid_pool();
            p.cost_vector.input_usd_per_mtok = bad;
            assert!(
                p.validate().is_err(),
                "input_usd_per_mtok = {bad} must be refused at ingest"
            );

            let mut p = valid_pool();
            p.cost_vector.output_usd_per_mtok = bad;
            assert!(
                p.validate().is_err(),
                "output_usd_per_mtok = {bad} must be refused at ingest"
            );
        }
    }

    #[test]
    fn cross_node_view_projects_local_field_by_field() {
        let b = valid_backend();
        let v = b.cross_node_view().expect("Local backend projects");
        assert_eq!(v.id, b.id);
        assert_eq!(v.node, b.node);
        assert_eq!(v.kind, b.kind);
        assert_eq!(v.paging_policy, b.paging_policy);
        assert_eq!(v.sovereignty_default, b.sovereignty_default);
        assert_eq!(v.trust_class_isolation, b.trust_class_isolation);
        assert_eq!(v.reachability, b.reachability);
        assert_eq!(v.concurrency_budget, b.concurrency_budget);
    }

    #[test]
    fn cross_node_view_excludes_hosted_structurally() {
        // Ledger entry 6 (byzantion/phase-4): hosted pools are never offered
        // cross-node — the projection is the serving-side half of the
        // fail-closed pair.
        for s in [
            SovereigntyClass::HostedTrusted,
            SovereigntyClass::HostedAggregator,
        ] {
            let mut b = valid_backend();
            b.sovereignty_default = s;
            assert!(b.cross_node_view().is_none(), "{s:?} must not project");
        }
    }

    #[test]
    fn capability_class_string_round_trips() {
        for class in [
            CapabilityClass::Small,
            CapabilityClass::Mid,
            CapabilityClass::Large,
            CapabilityClass::Frontier,
        ] {
            assert_eq!(
                capability_class_from_str(capability_class_str(class)).unwrap(),
                class
            );
        }
        assert!(capability_class_from_str("frontier-plus").is_err());
    }
}
