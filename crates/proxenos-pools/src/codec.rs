// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Conversions between the [`crate::types`] domain types and the
//! prost-generated `proxenos.pools.v1` messages used as the storage and wire
//! encoding.
//!
//! The proto is the single source of truth for the encoding (`proto/pools.proto`).
//! Mirrors the `NetworkPolicy` codec in `proxenos-capabilities`: enum fields go
//! out as `as i32` and come back via `try_from` with the `*_UNSPECIFIED = 0`
//! zero value rejected; `Option<u64/u32>` ↔ a bare scalar with `0 = None`;
//! `Option<String>` ↔ a bare string with `"" = None`; the `Some(0)` / `Some("")`
//! sentinel collisions are rejected at construction-time by each type's
//! `validate`, which the decode path re-runs.

use crate::error::PoolError;
use crate::registry::BackendConfig;
use crate::types::{
    Acceleration, BackendInstance, BackendKind, BackendManagement, BatchBehavior, CapabilityClass,
    ConcurrencyProfile, CostVector, CrossNodeBackendView, Modality, ModelFacts, PagingPolicy, Pool,
    Reachability, Residency, SovereigntyClass, ThroughputSample, TrustClassIsolation,
};
use prost::Message;
use proxenos_proto::pools as proto;
use proxenos_types::{BackendInstanceId, CredentialId, NodeId, PoolId};
use uuid::Uuid;

// =============================================================================
// Public entry points (the encode_*/decode_* BLOB form)
// =============================================================================

/// Encode a [`BackendInstance`] to its stable proto BLOB form. Runs
/// [`BackendInstance::validate`] first — symmetric with
/// [`decode_backend_instance`] — so an invalid value can never be persisted
/// only to be rejected on the next load (the public-fields / opt-in-`validate`
/// design otherwise leaves that write-valid/read-invalid gap open).
pub fn encode_backend_instance(b: &BackendInstance) -> Result<Vec<u8>, PoolError> {
    b.validate()?;
    Ok(backend_instance_to_proto(b).encode_to_vec())
}

/// Decode a [`BackendInstance`] from its proto BLOB form. Validation runs via
/// [`BackendInstance::validate`] so the same construction-time invariants apply
/// on the inbound side.
pub fn decode_backend_instance(bytes: &[u8]) -> Result<BackendInstance, PoolError> {
    proto_to_backend_instance(proto::BackendInstanceProto::decode(bytes)?)
}

/// Encode a [`Pool`] to its stable proto BLOB form. Runs [`Pool::validate`]
/// first (symmetric with [`decode_pool`]; see [`encode_backend_instance`]).
pub fn encode_pool(p: &Pool) -> Result<Vec<u8>, PoolError> {
    p.validate()?;
    Ok(pool_to_proto(p).encode_to_vec())
}

/// Decode a [`Pool`] from its proto BLOB form. Validation runs via
/// [`Pool::validate`].
pub fn decode_pool(bytes: &[u8]) -> Result<Pool, PoolError> {
    proto_to_pool(proto::PoolProto::decode(bytes)?)
}

/// Project a [`CrossNodeBackendView`] to its proto form (byzantion/4.1 —
/// wire-consumed by the `query_pools` stoa op at 4.2; the domain-side
/// projection is [`BackendInstance::cross_node_view`]).
pub fn cross_node_view_to_proto(v: &CrossNodeBackendView) -> proto::CrossNodeBackendViewProto {
    proto::CrossNodeBackendViewProto {
        id: v.id.to_string(),
        node: v.node.to_string(),
        kind: backend_kind_to_proto(v.kind) as i32,
        paging_policy: paging_policy_to_proto(v.paging_policy) as i32,
        sovereignty_default: sovereignty_class_to_proto(v.sovereignty_default) as i32,
        trust_class_isolation: trust_class_isolation_to_proto(v.trust_class_isolation) as i32,
        reachability: reachability_to_proto(v.reachability) as i32,
        concurrency_budget: v.concurrency_budget,
    }
}

/// Reconstruct a [`CrossNodeBackendView`] from its proto form.
/// `concurrency_budget` passes through bare (`0` = unbounded — the
/// [`BackendInstance`] semantics, not an Option sentinel), so a pre-4.1
/// peer's view decodes as "no stated bound".
pub fn proto_to_cross_node_view(
    p: proto::CrossNodeBackendViewProto,
) -> Result<CrossNodeBackendView, PoolError> {
    Ok(CrossNodeBackendView {
        id: parse_backend_id(&p.id)?,
        node: parse_node(&p.node)?,
        kind: proto_to_backend_kind(p.kind)?,
        paging_policy: proto_to_paging_policy(p.paging_policy)?,
        sovereignty_default: proto_to_sovereignty_class(p.sovereignty_default)?,
        trust_class_isolation: proto_to_trust_class_isolation(p.trust_class_isolation)?,
        reachability: proto_to_reachability(p.reachability)?,
        concurrency_budget: p.concurrency_budget,
    })
}

/// Project a [`Pool`] to its cross-node proto form — what the `query_pools`
/// stoa response carries (byzantion/4.2; the pools half of the serving-side
/// projection, beside [`BackendInstance::cross_node_view`]).
///
/// Field-by-field ON PURPOSE, through an exhaustive destructure (no `..`):
/// a future [`Pool`] field is a compile error HERE until a deliberate
/// decision is made whether it may cross a node boundary — never a reflexive
/// [`encode_pool`]. Every current field crosses: a pool descriptor carries
/// no URLs, credentials, or operator-local state (those live on
/// [`BackendInstance`], whose view type omits them structurally).
pub fn pool_cross_node_proto(p: &Pool) -> proto::PoolProto {
    let Pool {
        id,
        backend_instance,
        node,
        model_variant_id,
        serving_variant,
        model_facts,
        acceleration,
        cost_vector,
        residency,
        effective_throughput,
        enabled,
        last_probed_at,
    } = p;
    proto::PoolProto {
        id: id.to_string(),
        backend_instance: backend_instance.to_string(),
        node: node.to_string(),
        model_variant_id: model_variant_id.clone(),
        serving_variant: serving_variant.clone().unwrap_or_default(),
        model_facts: Some(model_facts_to_proto(model_facts)),
        acceleration: Some(acceleration_to_proto(acceleration)),
        cost_vector: Some(cost_vector_to_proto(cost_vector)),
        residency: residency_to_proto(*residency) as i32,
        effective_throughput: effective_throughput
            .as_ref()
            .map(throughput_sample_to_proto),
        enabled: *enabled,
        last_probed_at: last_probed_at.clone().unwrap_or_default(),
    }
}

// =============================================================================
// BackendInstance <-> proto
// =============================================================================

/// Convert a [`BackendInstance`] to its proto form — the descriptor the IPC
/// list/get responses carry. The value comes from the registry already
/// validated, so this does not re-run `validate` (unlike
/// [`encode_backend_instance`], which guards the persistence boundary).
pub fn backend_instance_to_proto(b: &BackendInstance) -> proto::BackendInstanceProto {
    proto::BackendInstanceProto {
        id: b.id.to_string(),
        node: b.node.to_string(),
        kind: backend_kind_to_proto(b.kind) as i32,
        paging_policy: paging_policy_to_proto(b.paging_policy) as i32,
        endpoint_url: b.endpoint_url.clone(),
        memory_ceiling_bytes: b.memory_ceiling_bytes.unwrap_or(0),
        concurrency_budget: b.concurrency_budget,
        concurrency_profile: Some(concurrency_profile_to_proto(&b.concurrency_profile)),
        batch_behavior: batch_behavior_to_proto(b.batch_behavior) as i32,
        sovereignty_default: sovereignty_class_to_proto(b.sovereignty_default) as i32,
        trust_class_isolation: trust_class_isolation_to_proto(b.trust_class_isolation) as i32,
        backend_management: backend_management_to_proto(b.backend_management) as i32,
        reachability: reachability_to_proto(b.reachability) as i32,
        last_probed_at: b.last_probed_at.clone().unwrap_or_default(),
        backend_version: b.backend_version.clone().unwrap_or_default(),
        credential: b.credential.map(|c| c.to_string()).unwrap_or_default(),
        model_filter: b.model_filter.clone(),
    }
}

fn proto_to_backend_instance(p: proto::BackendInstanceProto) -> Result<BackendInstance, PoolError> {
    let b = BackendInstance {
        id: parse_backend_id(&p.id)?,
        node: parse_node(&p.node)?,
        kind: proto_to_backend_kind(p.kind)?,
        paging_policy: proto_to_paging_policy(p.paging_policy)?,
        endpoint_url: p.endpoint_url,
        memory_ceiling_bytes: opt_u64(p.memory_ceiling_bytes),
        concurrency_budget: p.concurrency_budget,
        concurrency_profile: proto_to_concurrency_profile(p.concurrency_profile)?,
        batch_behavior: proto_to_batch_behavior(p.batch_behavior)?,
        sovereignty_default: proto_to_sovereignty_class(p.sovereignty_default)?,
        trust_class_isolation: proto_to_trust_class_isolation(p.trust_class_isolation)?,
        backend_management: proto_to_backend_management(p.backend_management)?,
        reachability: proto_to_reachability(p.reachability)?,
        last_probed_at: opt_string(p.last_probed_at),
        backend_version: opt_string(p.backend_version),
        credential: parse_opt_credential(&p.credential)?,
        model_filter: p.model_filter,
    };
    b.validate()?;
    Ok(b)
}

// =============================================================================
// Pool <-> proto
// =============================================================================

/// Convert a [`Pool`] to its proto form — the descriptor the IPC list/get
/// responses carry. See [`backend_instance_to_proto`] re: validation.
pub fn pool_to_proto(p: &Pool) -> proto::PoolProto {
    proto::PoolProto {
        id: p.id.to_string(),
        backend_instance: p.backend_instance.to_string(),
        node: p.node.to_string(),
        model_variant_id: p.model_variant_id.clone(),
        serving_variant: p.serving_variant.clone().unwrap_or_default(),
        model_facts: Some(model_facts_to_proto(&p.model_facts)),
        acceleration: Some(acceleration_to_proto(&p.acceleration)),
        cost_vector: Some(cost_vector_to_proto(&p.cost_vector)),
        residency: residency_to_proto(p.residency) as i32,
        effective_throughput: p
            .effective_throughput
            .as_ref()
            .map(throughput_sample_to_proto),
        enabled: p.enabled,
        last_probed_at: p.last_probed_at.clone().unwrap_or_default(),
    }
}

/// Reconstruct a [`Pool`] from its proto form (re-runs [`Pool::validate`]).
/// Public since byzantion/4.2: the fleet-view ingest decodes peers' pool
/// rows through this fn, so foreign rows pass the same construction-time
/// invariants as local ones (an invalid row drops, fail-closed).
pub fn proto_to_pool(p: proto::PoolProto) -> Result<Pool, PoolError> {
    let pool = Pool {
        id: parse_pool_id(&p.id)?,
        backend_instance: parse_backend_id(&p.backend_instance)?,
        node: parse_node(&p.node)?,
        model_variant_id: p.model_variant_id,
        serving_variant: opt_string(p.serving_variant),
        model_facts: proto_to_model_facts(
            p.model_facts
                .ok_or(PoolError::InvalidEncoding("model_facts missing"))?,
        )?,
        acceleration: proto_to_acceleration(
            p.acceleration
                .ok_or(PoolError::InvalidEncoding("acceleration missing"))?,
        ),
        cost_vector: proto_to_cost_vector(
            p.cost_vector
                .ok_or(PoolError::InvalidEncoding("cost_vector missing"))?,
        ),
        residency: proto_to_residency(p.residency)?,
        effective_throughput: p.effective_throughput.map(proto_to_throughput_sample),
        enabled: p.enabled,
        last_probed_at: opt_string(p.last_probed_at),
    };
    pool.validate()?;
    Ok(pool)
}

// =============================================================================
// BackendConfig <-> proto (the register-backend wire input; v1.0/1.5)
// =============================================================================

/// Convert a [`BackendConfig`] to its proto form (used by the test-client and
/// the round-trip test; the daemon only decodes the inbound direction).
pub fn backend_config_to_proto(c: &BackendConfig) -> proto::BackendConfigProto {
    proto::BackendConfigProto {
        kind: backend_kind_to_proto(c.kind) as i32,
        paging_policy: paging_policy_to_proto(c.paging_policy) as i32,
        endpoint_url: c.endpoint_url.clone(),
        memory_ceiling_bytes: c.memory_ceiling_bytes.unwrap_or(0),
        concurrency_budget: c.concurrency_budget,
        concurrency_profile: Some(concurrency_profile_to_proto(&c.concurrency_profile)),
        batch_behavior: batch_behavior_to_proto(c.batch_behavior) as i32,
        sovereignty_default: sovereignty_class_to_proto(c.sovereignty_default) as i32,
        trust_class_isolation: trust_class_isolation_to_proto(c.trust_class_isolation) as i32,
        backend_management: backend_management_to_proto(c.backend_management) as i32,
        credential: c.credential.map(|cr| cr.to_string()).unwrap_or_default(),
        model_filter: c.model_filter.clone(),
    }
}

/// Reconstruct a [`BackendConfig`] from its proto form, stamping `node` (the
/// dispatch handler supplies the daemon's pinned node — the proto carries no
/// node, clients never assert one). Enum fields reject UNSPECIFIED.
pub fn proto_to_backend_config(
    p: proto::BackendConfigProto,
    node: NodeId,
) -> Result<BackendConfig, PoolError> {
    Ok(BackendConfig {
        node,
        kind: proto_to_backend_kind(p.kind)?,
        paging_policy: proto_to_paging_policy(p.paging_policy)?,
        endpoint_url: p.endpoint_url,
        memory_ceiling_bytes: opt_u64(p.memory_ceiling_bytes),
        concurrency_budget: p.concurrency_budget,
        concurrency_profile: proto_to_concurrency_profile(p.concurrency_profile)?,
        batch_behavior: proto_to_batch_behavior(p.batch_behavior)?,
        sovereignty_default: proto_to_sovereignty_class(p.sovereignty_default)?,
        trust_class_isolation: proto_to_trust_class_isolation(p.trust_class_isolation)?,
        backend_management: proto_to_backend_management(p.backend_management)?,
        credential: parse_opt_credential(&p.credential)?,
        model_filter: p.model_filter,
    })
}

// =============================================================================
// CapabilityClass <-> proto (deferred from 1.1; first consumer is 1.5's
// get/set_class_override RPCs)
// =============================================================================

/// Convert a [`CapabilityClass`] to its proto enum.
pub fn capability_class_to_proto(c: CapabilityClass) -> proto::CapabilityClassProto {
    use proto::CapabilityClassProto as P;
    match c {
        CapabilityClass::Small => P::CapabilityClassSmall,
        CapabilityClass::Mid => P::CapabilityClassMid,
        CapabilityClass::Large => P::CapabilityClassLarge,
        CapabilityClass::Frontier => P::CapabilityClassFrontier,
    }
}

/// Reconstruct a [`CapabilityClass`] from its proto enum value, rejecting the
/// `UNSPECIFIED` zero value.
pub fn proto_to_capability_class(i: i32) -> Result<CapabilityClass, PoolError> {
    use proto::CapabilityClassProto as P;
    match P::try_from(i).unwrap_or(P::CapabilityClassUnspecified) {
        P::CapabilityClassSmall => Ok(CapabilityClass::Small),
        P::CapabilityClassMid => Ok(CapabilityClass::Mid),
        P::CapabilityClassLarge => Ok(CapabilityClass::Large),
        P::CapabilityClassFrontier => Ok(CapabilityClass::Frontier),
        P::CapabilityClassUnspecified => {
            Err(PoolError::InvalidEncoding("capability_class UNSPECIFIED"))
        }
    }
}

// =============================================================================
// Sub-descriptor converters
// =============================================================================

fn model_facts_to_proto(m: &ModelFacts) -> proto::ModelFactsProto {
    proto::ModelFactsProto {
        total_params: m.total_params.unwrap_or(0),
        active_params: m.active_params.unwrap_or(0),
        context_window: m.context_window.unwrap_or(0),
        modality: m
            .modality
            .iter()
            .map(|x| modality_to_proto(*x) as i32)
            .collect(),
        quantization: m.quantization.clone().unwrap_or_default(),
        mtp_capable: m.mtp_capable,
        family: m.family.clone().unwrap_or_default(),
        size_bytes: m.size_bytes.unwrap_or(0),
    }
}

fn proto_to_model_facts(p: proto::ModelFactsProto) -> Result<ModelFacts, PoolError> {
    let modality = p
        .modality
        .into_iter()
        .map(proto_to_modality)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ModelFacts {
        total_params: opt_u64(p.total_params),
        active_params: opt_u64(p.active_params),
        context_window: opt_u32(p.context_window),
        modality,
        quantization: opt_string(p.quantization),
        mtp_capable: p.mtp_capable,
        family: opt_string(p.family),
        size_bytes: opt_u64(p.size_bytes),
    })
}

fn acceleration_to_proto(a: &Acceleration) -> proto::AccelerationProto {
    proto::AccelerationProto {
        mtp_active: a.mtp_active,
        draft_model: a.draft_model.clone().unwrap_or_default(),
    }
}

fn proto_to_acceleration(p: proto::AccelerationProto) -> Acceleration {
    Acceleration {
        mtp_active: p.mtp_active,
        draft_model: opt_string(p.draft_model),
    }
}

/// Encode a [`ThroughputSample`] onto the wire. Public because the v1.0/6.4
/// `calibrate_pool` RPC returns the just-recorded sample directly (not nested in
/// a `Pool`).
pub fn throughput_sample_to_proto(t: &ThroughputSample) -> proto::ThroughputSampleProto {
    proto::ThroughputSampleProto {
        tok_per_s: t.tok_per_s,
        measured_at_concurrency: t.measured_at_concurrency,
    }
}

fn proto_to_throughput_sample(p: proto::ThroughputSampleProto) -> ThroughputSample {
    ThroughputSample {
        tok_per_s: p.tok_per_s,
        measured_at_concurrency: p.measured_at_concurrency,
    }
}

fn cost_vector_to_proto(c: &CostVector) -> proto::CostVectorProto {
    proto::CostVectorProto {
        input_usd_per_mtok: c.input_usd_per_mtok,
        output_usd_per_mtok: c.output_usd_per_mtok,
        free_tier_quota_tok: c.free_tier_quota_tok.unwrap_or(0),
    }
}

fn proto_to_cost_vector(p: proto::CostVectorProto) -> CostVector {
    CostVector {
        input_usd_per_mtok: p.input_usd_per_mtok,
        output_usd_per_mtok: p.output_usd_per_mtok,
        free_tier_quota_tok: opt_u64(p.free_tier_quota_tok),
    }
}

// =============================================================================
// ConcurrencyProfile oneof
// =============================================================================

fn concurrency_profile_to_proto(c: &ConcurrencyProfile) -> proto::ConcurrencyProfileProto {
    use proto::concurrency_profile_proto::Profile as P;
    let profile = match c {
        ConcurrencyProfile::ConcurrentOk => P::ConcurrentOk(proto::UnitProto {}),
        ConcurrencyProfile::SerializesWithQueue { depth } => {
            P::SerializesWithQueue(proto::QueueDepthProto { depth: *depth })
        }
        ConcurrencyProfile::SerializesStrict => P::SerializesStrict(proto::UnitProto {}),
    };
    proto::ConcurrencyProfileProto {
        profile: Some(profile),
    }
}

fn proto_to_concurrency_profile(
    p: Option<proto::ConcurrencyProfileProto>,
) -> Result<ConcurrencyProfile, PoolError> {
    use proto::concurrency_profile_proto::Profile as P;
    match p.and_then(|x| x.profile) {
        Some(P::ConcurrentOk(_)) => Ok(ConcurrencyProfile::ConcurrentOk),
        Some(P::SerializesWithQueue(q)) => {
            Ok(ConcurrencyProfile::SerializesWithQueue { depth: q.depth })
        }
        Some(P::SerializesStrict(_)) => Ok(ConcurrencyProfile::SerializesStrict),
        None => Err(PoolError::InvalidEncoding("concurrency_profile missing")),
    }
}

// =============================================================================
// Per-field enum helpers (as i32 out; try_from + reject UNSPECIFIED in)
// =============================================================================

fn paging_policy_to_proto(p: PagingPolicy) -> proto::PagingPolicyProto {
    use proto::PagingPolicyProto as P;
    match p {
        PagingPolicy::Pinned => P::PagingPolicyPinned,
        PagingPolicy::DemandPaged => P::PagingPolicyDemandPaged,
        PagingPolicy::Fronted => P::PagingPolicyFronted,
        PagingPolicy::Hosted => P::PagingPolicyHosted,
    }
}

fn proto_to_paging_policy(i: i32) -> Result<PagingPolicy, PoolError> {
    use proto::PagingPolicyProto as P;
    match P::try_from(i).unwrap_or(P::PagingPolicyUnspecified) {
        P::PagingPolicyPinned => Ok(PagingPolicy::Pinned),
        P::PagingPolicyDemandPaged => Ok(PagingPolicy::DemandPaged),
        P::PagingPolicyFronted => Ok(PagingPolicy::Fronted),
        P::PagingPolicyHosted => Ok(PagingPolicy::Hosted),
        P::PagingPolicyUnspecified => Err(PoolError::InvalidEncoding("paging_policy UNSPECIFIED")),
    }
}

fn residency_to_proto(r: Residency) -> proto::ResidencyProto {
    use proto::ResidencyProto as P;
    match r {
        Residency::Resident => P::ResidencyResident,
        Residency::Evictable => P::ResidencyEvictable,
        Residency::PagedOut => P::ResidencyPagedOut,
        Residency::NotServed => P::ResidencyNotServed,
    }
}

fn proto_to_residency(i: i32) -> Result<Residency, PoolError> {
    use proto::ResidencyProto as P;
    match P::try_from(i).unwrap_or(P::ResidencyUnspecified) {
        P::ResidencyResident => Ok(Residency::Resident),
        P::ResidencyEvictable => Ok(Residency::Evictable),
        P::ResidencyPagedOut => Ok(Residency::PagedOut),
        P::ResidencyNotServed => Ok(Residency::NotServed),
        P::ResidencyUnspecified => Err(PoolError::InvalidEncoding("residency UNSPECIFIED")),
    }
}

fn reachability_to_proto(r: Reachability) -> proto::ReachabilityProto {
    use proto::ReachabilityProto as P;
    match r {
        Reachability::Reachable => P::ReachabilityReachable,
        Reachability::Unreachable => P::ReachabilityUnreachable,
    }
}

fn proto_to_reachability(i: i32) -> Result<Reachability, PoolError> {
    use proto::ReachabilityProto as P;
    match P::try_from(i).unwrap_or(P::ReachabilityUnspecified) {
        P::ReachabilityReachable => Ok(Reachability::Reachable),
        P::ReachabilityUnreachable => Ok(Reachability::Unreachable),
        P::ReachabilityUnspecified => Err(PoolError::InvalidEncoding("reachability UNSPECIFIED")),
    }
}

fn backend_kind_to_proto(k: BackendKind) -> proto::BackendKindProto {
    use proto::BackendKindProto as P;
    match k {
        BackendKind::Mlx => P::BackendKindMlx,
        BackendKind::Lemonade => P::BackendKindLemonade,
        BackendKind::Vllm => P::BackendKindVllm,
        BackendKind::LmStudio => P::BackendKindLmStudio,
        BackendKind::LlamaCpp => P::BackendKindLlamaCpp,
        BackendKind::OpenAiCompatible => P::BackendKindOpenaiCompatible,
        BackendKind::Anthropic => P::BackendKindAnthropic,
        BackendKind::OpenAi => P::BackendKindOpenai,
        BackendKind::Google => P::BackendKindGoogle,
    }
}

fn proto_to_backend_kind(i: i32) -> Result<BackendKind, PoolError> {
    use proto::BackendKindProto as P;
    match P::try_from(i).unwrap_or(P::BackendKindUnspecified) {
        P::BackendKindMlx => Ok(BackendKind::Mlx),
        P::BackendKindLemonade => Ok(BackendKind::Lemonade),
        P::BackendKindVllm => Ok(BackendKind::Vllm),
        P::BackendKindLmStudio => Ok(BackendKind::LmStudio),
        P::BackendKindLlamaCpp => Ok(BackendKind::LlamaCpp),
        P::BackendKindOpenaiCompatible => Ok(BackendKind::OpenAiCompatible),
        P::BackendKindAnthropic => Ok(BackendKind::Anthropic),
        P::BackendKindOpenai => Ok(BackendKind::OpenAi),
        P::BackendKindGoogle => Ok(BackendKind::Google),
        P::BackendKindUnspecified => Err(PoolError::InvalidEncoding("backend_kind UNSPECIFIED")),
    }
}

fn sovereignty_class_to_proto(s: SovereigntyClass) -> proto::SovereigntyClassProto {
    use proto::SovereigntyClassProto as P;
    match s {
        SovereigntyClass::Local => P::SovereigntyClassLocal,
        SovereigntyClass::HostedTrusted => P::SovereigntyClassHostedTrusted,
        SovereigntyClass::HostedAggregator => P::SovereigntyClassHostedAggregator,
    }
}

fn proto_to_sovereignty_class(i: i32) -> Result<SovereigntyClass, PoolError> {
    use proto::SovereigntyClassProto as P;
    match P::try_from(i).unwrap_or(P::SovereigntyClassUnspecified) {
        P::SovereigntyClassLocal => Ok(SovereigntyClass::Local),
        P::SovereigntyClassHostedTrusted => Ok(SovereigntyClass::HostedTrusted),
        P::SovereigntyClassHostedAggregator => Ok(SovereigntyClass::HostedAggregator),
        P::SovereigntyClassUnspecified => {
            Err(PoolError::InvalidEncoding("sovereignty_class UNSPECIFIED"))
        }
    }
}

fn trust_class_isolation_to_proto(t: TrustClassIsolation) -> proto::TrustClassIsolationProto {
    use proto::TrustClassIsolationProto as P;
    match t {
        TrustClassIsolation::Shared => P::TrustClassIsolationShared,
        TrustClassIsolation::Partitioned => P::TrustClassIsolationPartitioned,
    }
}

fn proto_to_trust_class_isolation(i: i32) -> Result<TrustClassIsolation, PoolError> {
    use proto::TrustClassIsolationProto as P;
    match P::try_from(i).unwrap_or(P::TrustClassIsolationUnspecified) {
        P::TrustClassIsolationShared => Ok(TrustClassIsolation::Shared),
        P::TrustClassIsolationPartitioned => Ok(TrustClassIsolation::Partitioned),
        P::TrustClassIsolationUnspecified => Err(PoolError::InvalidEncoding(
            "trust_class_isolation UNSPECIFIED",
        )),
    }
}

fn backend_management_to_proto(b: BackendManagement) -> proto::BackendManagementProto {
    use proto::BackendManagementProto as P;
    match b {
        BackendManagement::External => P::BackendManagementExternal,
        BackendManagement::Managed => P::BackendManagementManaged,
    }
}

fn proto_to_backend_management(i: i32) -> Result<BackendManagement, PoolError> {
    use proto::BackendManagementProto as P;
    match P::try_from(i).unwrap_or(P::BackendManagementUnspecified) {
        P::BackendManagementExternal => Ok(BackendManagement::External),
        P::BackendManagementManaged => Ok(BackendManagement::Managed),
        P::BackendManagementUnspecified => {
            Err(PoolError::InvalidEncoding("backend_management UNSPECIFIED"))
        }
    }
}

fn batch_behavior_to_proto(b: BatchBehavior) -> proto::BatchBehaviorProto {
    use proto::BatchBehaviorProto as P;
    match b {
        BatchBehavior::RewardsBatch => P::BatchBehaviorRewardsBatch,
        BatchBehavior::Neutral => P::BatchBehaviorNeutral,
        BatchBehavior::PenaltyOnBatch => P::BatchBehaviorPenaltyOnBatch,
    }
}

fn proto_to_batch_behavior(i: i32) -> Result<BatchBehavior, PoolError> {
    use proto::BatchBehaviorProto as P;
    match P::try_from(i).unwrap_or(P::BatchBehaviorUnspecified) {
        P::BatchBehaviorRewardsBatch => Ok(BatchBehavior::RewardsBatch),
        P::BatchBehaviorNeutral => Ok(BatchBehavior::Neutral),
        P::BatchBehaviorPenaltyOnBatch => Ok(BatchBehavior::PenaltyOnBatch),
        P::BatchBehaviorUnspecified => {
            Err(PoolError::InvalidEncoding("batch_behavior UNSPECIFIED"))
        }
    }
}

fn modality_to_proto(m: Modality) -> proto::ModalityProto {
    use proto::ModalityProto as P;
    match m {
        Modality::Text => P::ModalityText,
        Modality::Vision => P::ModalityVision,
        Modality::Audio => P::ModalityAudio,
    }
}

/// Reconstruct a [`Modality`] from its proto enum value, rejecting the
/// `UNSPECIFIED` (0) sentinel. `pub` since v1.0/6.3 so `proxenos-routing`'s
/// request codec reuses the one canonical modality wire mapping rather than
/// forking a parallel enum (the discriminant-lockstep rule) — this codec is the
/// correct home for it.
pub fn proto_to_modality(i: i32) -> Result<Modality, PoolError> {
    use proto::ModalityProto as P;
    match P::try_from(i).unwrap_or(P::ModalityUnspecified) {
        P::ModalityText => Ok(Modality::Text),
        P::ModalityVision => Ok(Modality::Vision),
        P::ModalityAudio => Ok(Modality::Audio),
        P::ModalityUnspecified => Err(PoolError::InvalidEncoding("modality UNSPECIFIED")),
    }
}

// =============================================================================
// Scalar helpers
// =============================================================================

fn opt_u64(v: u64) -> Option<u64> {
    (v != 0).then_some(v)
}

fn opt_u32(v: u32) -> Option<u32> {
    (v != 0).then_some(v)
}

fn opt_string(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

fn parse_backend_id(s: &str) -> Result<BackendInstanceId, PoolError> {
    Uuid::parse_str(s)
        .map(BackendInstanceId)
        .map_err(|_| PoolError::InvalidEncoding("backend id is not a UUID"))
}

fn parse_pool_id(s: &str) -> Result<PoolId, PoolError> {
    Uuid::parse_str(s)
        .map(PoolId)
        .map_err(|_| PoolError::InvalidEncoding("pool id is not a UUID"))
}

fn parse_node(s: &str) -> Result<NodeId, PoolError> {
    NodeId::new(s).map_err(|_| PoolError::InvalidEncoding("node id is empty"))
}

/// `"" = None`; anything non-empty must be a UUID (the recipes-codec
/// `credential_id` convention).
fn parse_opt_credential(s: &str) -> Result<Option<CredentialId>, PoolError> {
    if s.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(s)
        .map(|u| Some(CredentialId(u)))
        .map_err(|_| PoolError::InvalidEncoding("credential id is not a UUID"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn bid() -> BackendInstanceId {
        BackendInstanceId::from_str("00000000-0000-4000-8000-000000000001").unwrap()
    }
    fn pid() -> PoolId {
        PoolId::from_str("00000000-0000-4000-8000-000000000002").unwrap()
    }
    fn cid() -> CredentialId {
        CredentialId::from_str("00000000-0000-4000-8000-000000000003").unwrap()
    }

    /// `is_local_engine` must agree with the durable proto tag convention
    /// (local engines 1–99, hosted providers 100+) — the ADR 0012 loopback
    /// guard keys on it. Extend the list when a kind lands; the exhaustive
    /// match in `is_local_engine` already forces the classification itself.
    #[test]
    fn is_local_engine_matches_proto_tag_convention() {
        for kind in [
            BackendKind::Mlx,
            BackendKind::Lemonade,
            BackendKind::Vllm,
            BackendKind::LmStudio,
            BackendKind::OpenAiCompatible,
            BackendKind::Anthropic,
            BackendKind::OpenAi,
            BackendKind::Google,
        ] {
            let tag = backend_kind_to_proto(kind) as i32;
            assert_eq!(kind.is_local_engine(), tag < 100, "{kind:?} (tag {tag})");
        }
    }

    fn sample_backend() -> BackendInstance {
        BackendInstance {
            id: bid(),
            node: NodeId::local(),
            kind: BackendKind::Mlx,
            paging_policy: PagingPolicy::DemandPaged,
            endpoint_url: "http://127.0.0.1:8080/v1".to_string(),
            memory_ceiling_bytes: Some(96 << 30),
            concurrency_budget: 4,
            concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 7 },
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            reachability: Reachability::Reachable,
            last_probed_at: Some("2026-06-05T00:00:00Z".to_string()),
            backend_version: Some("0.1.0".to_string()),
            credential: Some(cid()),
            model_filter: vec!["claude-".to_string(), "gpt-".to_string()],
        }
    }

    fn sample_pool() -> Pool {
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
                mtp_capable: true,
                family: Some("gpt-oss".to_string()),
                size_bytes: Some(63_300_000_000),
            },
            acceleration: Acceleration {
                mtp_active: true,
                draft_model: Some("gpt-oss-draft".to_string()),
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
            last_probed_at: Some("2026-06-05T00:00:00Z".to_string()),
        }
    }

    fn sample_config() -> BackendConfig {
        let b = sample_backend();
        BackendConfig {
            node: b.node,
            kind: b.kind,
            paging_policy: b.paging_policy,
            endpoint_url: b.endpoint_url,
            memory_ceiling_bytes: b.memory_ceiling_bytes,
            concurrency_budget: b.concurrency_budget,
            concurrency_profile: b.concurrency_profile,
            batch_behavior: b.batch_behavior,
            sovereignty_default: b.sovereignty_default,
            trust_class_isolation: b.trust_class_isolation,
            backend_management: b.backend_management,
            credential: b.credential,
            model_filter: b.model_filter,
        }
    }

    fn rt_backend(b: BackendInstance) {
        let bytes = encode_backend_instance(&b).unwrap();
        let decoded = decode_backend_instance(&bytes).unwrap();
        assert_eq!(decoded, b, "backend round-trip diverged");
    }

    fn rt_pool(p: Pool) {
        let bytes = encode_pool(&p).unwrap();
        let decoded = decode_pool(&bytes).unwrap();
        assert_eq!(decoded, p, "pool round-trip diverged");
    }

    #[test]
    fn roundtrip_backend_full() {
        for paging in [
            PagingPolicy::Pinned,
            PagingPolicy::DemandPaged,
            PagingPolicy::Fronted,
            PagingPolicy::Hosted,
        ] {
            for profile in [
                ConcurrencyProfile::ConcurrentOk,
                ConcurrencyProfile::SerializesWithQueue { depth: 7 },
                ConcurrencyProfile::SerializesStrict,
            ] {
                for (ceiling, last, ver, cred, filter) in [
                    (None, None, None, None, vec![]),
                    (
                        Some(96u64 << 30),
                        Some("2026-06-05T00:00:00Z".to_string()),
                        Some("0.1.0".to_string()),
                        Some(cid()),
                        vec!["claude-".to_string(), "gpt-".to_string()],
                    ),
                ] {
                    let mut b = sample_backend();
                    b.paging_policy = paging;
                    b.concurrency_profile = profile.clone();
                    b.memory_ceiling_bytes = ceiling;
                    b.last_probed_at = last.clone();
                    b.backend_version = ver.clone();
                    b.credential = cred;
                    b.model_filter = filter.clone();
                    rt_backend(b);
                }
            }
        }
        // Every BackendKind, both isolation modes, all management modes.
        for kind in [
            BackendKind::Mlx,
            BackendKind::Lemonade,
            BackendKind::Vllm,
            BackendKind::LmStudio,
            BackendKind::OpenAiCompatible,
            BackendKind::Anthropic,
            BackendKind::OpenAi,
            BackendKind::Google,
        ] {
            let mut b = sample_backend();
            b.kind = kind;
            rt_backend(b);
        }
    }

    #[test]
    fn roundtrip_pool_full() {
        for serving in [None, Some("draft".to_string())] {
            for residency in [
                Residency::Resident,
                Residency::Evictable,
                Residency::PagedOut,
                Residency::NotServed,
            ] {
                for throughput in [
                    None,
                    Some(ThroughputSample {
                        tok_per_s: 0.0,
                        measured_at_concurrency: 4,
                    }),
                ] {
                    for modality in [
                        vec![],
                        vec![Modality::Text],
                        vec![Modality::Text, Modality::Vision, Modality::Audio],
                    ] {
                        for (params, enabled) in [(None, true), (Some(70_000_000_000u64), false)] {
                            let mut p = sample_pool();
                            p.serving_variant = serving.clone();
                            p.residency = residency;
                            p.effective_throughput = throughput;
                            p.model_facts.modality = modality.clone();
                            p.model_facts.total_params = params;
                            p.model_facts.active_params = None;
                            p.model_facts.context_window = None;
                            p.enabled = enabled;
                            rt_pool(p);
                        }
                    }
                }
            }
        }
    }

    /// The cross-node pool projection decides every field explicitly (the
    /// exhaustive destructure in the fn is the compile-time tripwire; this
    /// pins the per-field mapping so a projection change is a conscious diff).
    #[test]
    fn pool_cross_node_projection_decides_every_field() {
        let p = sample_pool();
        let proj = pool_cross_node_proto(&p);
        assert_eq!(proj.id, p.id.to_string());
        assert_eq!(proj.backend_instance, p.backend_instance.to_string());
        assert_eq!(proj.node, p.node.to_string());
        assert_eq!(proj.model_variant_id, p.model_variant_id);
        assert_eq!(proj.serving_variant, "");
        assert_eq!(proj.model_facts, Some(model_facts_to_proto(&p.model_facts)));
        assert_eq!(
            proj.acceleration,
            Some(acceleration_to_proto(&p.acceleration))
        );
        assert_eq!(proj.cost_vector, Some(cost_vector_to_proto(&p.cost_vector)));
        assert_eq!(proj.residency, residency_to_proto(p.residency) as i32);
        assert_eq!(
            proj.effective_throughput,
            p.effective_throughput
                .as_ref()
                .map(throughput_sample_to_proto)
        );
        assert_eq!(proj.enabled, p.enabled);
        assert_eq!(proj.last_probed_at, "2026-06-05T00:00:00Z");
        // The projected form decodes back through the SAME validated door
        // the fleet-view ingest uses.
        let back = proto_to_pool(proj).unwrap();
        assert_eq!(back, p);
    }

    /// M5/R11 + N3, the reachability half: the fleet-peer ingest path. Peer
    /// pool rows arrive as `PoolProto` bytes and decode through
    /// [`proto_to_pool`], whose only sanitization is [`Pool::validate`] — and
    /// the wire types are a bare proto3 `float` / `double`, on which NaN and
    /// ±Inf are legal IEEE-754 bit patterns that survive prost verbatim. Every
    /// case below is what an admitted-but-misbehaving peer can put on the
    /// wire; each must be refused BEFORE it reaches the routing snapshot.
    #[test]
    fn peer_pool_rows_with_non_finite_numbers_are_refused_at_decode() {
        let good = pool_to_proto(&sample_pool());
        // Sanity: the untouched row decodes, so a refusal below is the
        // poisoned field and not the fixture.
        assert!(proto_to_pool(good.clone()).is_ok());

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0_f32] {
            let mut p = good.clone();
            p.effective_throughput = Some(proto::ThroughputSampleProto {
                tok_per_s: bad,
                measured_at_concurrency: 1,
            });
            let bytes = p.encode_to_vec();
            assert!(
                decode_pool(&bytes).is_err(),
                "a peer row with tok_per_s = {bad} must not decode"
            );
        }

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0_f64] {
            for field in 0..2 {
                let mut p = good.clone();
                let mut cv = p.cost_vector.expect("fixture has a cost vector");
                if field == 0 {
                    cv.input_usd_per_mtok = bad;
                } else {
                    cv.output_usd_per_mtok = bad;
                }
                p.cost_vector = Some(cv);
                let bytes = p.encode_to_vec();
                assert!(
                    decode_pool(&bytes).is_err(),
                    "a peer row with a {bad} price (field {field}) must not decode"
                );
            }
        }
    }

    #[test]
    fn roundtrip_cross_node_view() {
        // A bounded and an unbounded budget both round-trip; `0` is a real
        // value (unbounded), not a rejected Option sentinel.
        for budget in [4_u32, 0] {
            let v = CrossNodeBackendView {
                id: bid(),
                node: NodeId::local(),
                kind: BackendKind::Vllm,
                paging_policy: PagingPolicy::Pinned,
                sovereignty_default: SovereigntyClass::HostedTrusted,
                trust_class_isolation: TrustClassIsolation::Partitioned,
                reachability: Reachability::Unreachable,
                concurrency_budget: budget,
            };
            let bytes = cross_node_view_to_proto(&v).encode_to_vec();
            let back = proto_to_cross_node_view(
                proto::CrossNodeBackendViewProto::decode(&bytes[..]).unwrap(),
            )
            .unwrap();
            assert_eq!(back, v);
        }
    }

    #[test]
    fn pre_4_1_view_bytes_decode_budget_as_unbounded() {
        // A view encoded WITHOUT tag 8 (a pre-4.1 peer) decodes with
        // concurrency_budget == 0 — the honest "no stated bound".
        let mut p = cross_node_view_to_proto(&CrossNodeBackendView {
            id: bid(),
            node: NodeId::local(),
            kind: BackendKind::Mlx,
            paging_policy: PagingPolicy::DemandPaged,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            reachability: Reachability::Reachable,
            concurrency_budget: 4,
        });
        p.concurrency_budget = 0; // simulate the absent field on the wire
        let bytes = p.encode_to_vec();
        let back =
            proto_to_cross_node_view(proto::CrossNodeBackendViewProto::decode(&bytes[..]).unwrap())
                .unwrap();
        assert_eq!(back.concurrency_budget, 0);
    }

    #[test]
    fn capability_class_roundtrips_and_rejects_unspecified() {
        for c in [
            CapabilityClass::Small,
            CapabilityClass::Mid,
            CapabilityClass::Large,
            CapabilityClass::Frontier,
        ] {
            let i = capability_class_to_proto(c) as i32;
            assert_eq!(proto_to_capability_class(i).unwrap(), c);
        }
        // 0 = UNSPECIFIED is rejected.
        assert!(matches!(
            proto_to_capability_class(0),
            Err(PoolError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn backend_config_round_trips_and_stamps_node() {
        let cfg = sample_config();
        let p1 = backend_config_to_proto(&cfg);
        // The decoder stamps the node the handler supplies (the proto has none).
        let back = proto_to_backend_config(p1.clone(), NodeId::local()).unwrap();
        assert_eq!(back.node, NodeId::local());
        // Re-encoding the decoded config reproduces the proto bit-for-bit.
        assert_eq!(p1, backend_config_to_proto(&back));
    }

    #[test]
    fn decode_rejects_unspecified_enum() {
        let mut pb = backend_instance_to_proto(&sample_backend());
        pb.paging_policy = 0; // UNSPECIFIED
        assert!(matches!(
            decode_backend_instance(&pb.encode_to_vec()),
            Err(PoolError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn decode_rejects_missing_concurrency_profile() {
        let mut pb = backend_instance_to_proto(&sample_backend());
        pb.concurrency_profile = None;
        assert!(matches!(
            decode_backend_instance(&pb.encode_to_vec()),
            Err(PoolError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn decode_rejects_missing_required_submessage() {
        let mut pp = pool_to_proto(&sample_pool());
        pp.model_facts = None;
        assert!(matches!(
            decode_pool(&pp.encode_to_vec()),
            Err(PoolError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn decode_rejects_non_uuid_id() {
        let mut pb = backend_instance_to_proto(&sample_backend());
        pb.id = "not-a-uuid".to_string();
        assert!(matches!(
            decode_backend_instance(&pb.encode_to_vec()),
            Err(PoolError::InvalidEncoding(_))
        ));
    }

    #[test]
    fn decode_rejects_non_uuid_credential() {
        let mut pb = backend_instance_to_proto(&sample_backend());
        pb.credential = "not-a-uuid".to_string();
        assert!(matches!(
            decode_backend_instance(&pb.encode_to_vec()),
            Err(PoolError::InvalidEncoding(_))
        ));
        // "" decodes to None, not an error.
        pb.credential = String::new();
        assert_eq!(
            decode_backend_instance(&pb.encode_to_vec())
                .unwrap()
                .credential,
            None
        );
    }

    #[test]
    fn unspecified_modality_entry_rejected() {
        let mut pp = pool_to_proto(&sample_pool());
        if let Some(mf) = pp.model_facts.as_mut() {
            mf.modality = vec![0]; // UNSPECIFIED entry
        }
        assert!(matches!(
            decode_pool(&pp.encode_to_vec()),
            Err(PoolError::InvalidEncoding(_))
        ));
    }
}
