// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Synthetic registry fixtures for the 6.2 engine scenario/property/regression
//! tests. Composable builders so each scenario tailors exactly the pools,
//! backends, class overrides, and aliases it needs; deterministic
//! `Uuid::from_u128` ids whose canonical-string order equals their numeric
//! order (so the pool-id tie-break is predictable: `pid(1) < pid(2)`).

#![allow(dead_code)] // each test binary uses a different subset of these helpers.

use std::collections::{BTreeMap, HashMap};

use proxenos_pools::{
    Acceleration, BackendInstance, BackendKind, BackendManagement, BatchBehavior, CapabilityClass,
    ConcurrencyProfile, CostVector, CrossNodeBackendView, Modality, ModelFacts, PagingPolicy, Pool,
    Reachability, Residency, SovereigntyClass, ThroughputSample, TrustClassIsolation,
};
use proxenos_routing::{
    AliasTarget, CandidateInput, PolicyPreset, RegistrySnapshot, RemoteBackendEntry, RouteAlias,
    RouteExplanation, RouteRequest, RouteScorer,
};
use proxenos_types::{BackendInstanceId, NodeId, PoolId, Requestor, SessionId};
use uuid::Uuid;

/// A deterministic backend id (`00000000-…-<n>`).
pub fn bid(n: u128) -> BackendInstanceId {
    BackendInstanceId(Uuid::from_u128(n))
}

/// A deterministic pool id.
pub fn pid(n: u128) -> PoolId {
    PoolId(Uuid::from_u128(n))
}

/// A deterministic requestor session id.
pub fn sid(n: u128) -> SessionId {
    SessionId(Uuid::from_u128(n))
}

/// A backend builder over sane defaults (reachable, external, neutral batching).
pub struct BackendBuilder {
    backend: BackendInstance,
}

impl BackendBuilder {
    pub fn new(id: BackendInstanceId, kind: BackendKind, paging: PagingPolicy) -> Self {
        Self {
            backend: BackendInstance {
                id,
                node: NodeId::local(),
                kind,
                paging_policy: paging,
                endpoint_url: "http://127.0.0.1:8080/v1".to_string(),
                memory_ceiling_bytes: None,
                concurrency_budget: 4,
                concurrency_profile: ConcurrencyProfile::ConcurrentOk,
                batch_behavior: BatchBehavior::Neutral,
                sovereignty_default: SovereigntyClass::Local,
                trust_class_isolation: TrustClassIsolation::Shared,
                backend_management: BackendManagement::External,
                reachability: Reachability::Reachable,
                last_probed_at: None,
                backend_version: None,
                credential: None,
                model_filter: vec![],
            },
        }
    }

    /// A local oMLX-shaped backend (DemandPaged, Local sovereignty).
    pub fn local(id: BackendInstanceId) -> Self {
        Self::new(id, BackendKind::Mlx, PagingPolicy::DemandPaged)
    }

    /// A local LM-Studio-shaped backend (DemandPaged, Local sovereignty,
    /// dual-flavor like oMLX).
    pub fn lm_studio(id: BackendInstanceId) -> Self {
        Self::new(id, BackendKind::LmStudio, PagingPolicy::DemandPaged)
    }

    /// A local vLLM-shaped backend (Pinned — one model per process, no
    /// eviction; Local sovereignty; dual-flavor like oMLX and LM Studio).
    pub fn vllm(id: BackendInstanceId) -> Self {
        Self::new(id, BackendKind::Vllm, PagingPolicy::Pinned)
    }

    /// A hosted Anthropic-shaped backend (Hosted paging, HostedTrusted).
    pub fn anthropic(id: BackendInstanceId) -> Self {
        Self::new(id, BackendKind::Anthropic, PagingPolicy::Hosted)
            .sovereignty(SovereigntyClass::HostedTrusted)
    }

    /// A hosted OpenRouter-shaped backend (Hosted paging, HostedAggregator).
    pub fn openrouter(id: BackendInstanceId) -> Self {
        Self::new(id, BackendKind::OpenAiCompatible, PagingPolicy::Hosted)
            .sovereignty(SovereigntyClass::HostedAggregator)
    }

    pub fn sovereignty(mut self, s: SovereigntyClass) -> Self {
        self.backend.sovereignty_default = s;
        self
    }

    pub fn budget(mut self, n: u32) -> Self {
        self.backend.concurrency_budget = n;
        self
    }

    pub fn build(self) -> BackendInstance {
        self.backend
    }
}

/// A remote-backend builder (byzantion/4.1): a mesh peer's
/// [`CrossNodeBackendView`] plus the advisory candidacy inputs, over sane
/// defaults (oMLX-shaped, Local sovereignty, reachable, budget 4, present,
/// RTT unmeasured).
pub struct RemoteBackendBuilder {
    entry: RemoteBackendEntry,
}

impl RemoteBackendBuilder {
    /// A peer backend on node `node_name`, owned by `device_uuid`.
    pub fn new(id: BackendInstanceId, node_name: &str, device_uuid: &str) -> Self {
        Self {
            entry: RemoteBackendEntry {
                view: CrossNodeBackendView {
                    id,
                    node: NodeId::new(node_name).expect("valid test node name"),
                    kind: BackendKind::Mlx,
                    paging_policy: PagingPolicy::DemandPaged,
                    sovereignty_default: SovereigntyClass::Local,
                    trust_class_isolation: TrustClassIsolation::Shared,
                    reachability: Reachability::Reachable,
                    concurrency_budget: 4,
                },
                origin_device_uuid: device_uuid.to_string(),
                rtt_ms: None,
                present: true,
            },
        }
    }

    pub fn kind(mut self, k: BackendKind) -> Self {
        self.entry.view.kind = k;
        self
    }

    /// A non-Local sovereignty view — what a REQUESTER must never accept from
    /// ingest; tests use it to prove the engine-side belt half.
    pub fn sovereignty(mut self, s: SovereigntyClass) -> Self {
        self.entry.view.sovereignty_default = s;
        self
    }

    pub fn budget(mut self, n: u32) -> Self {
        self.entry.view.concurrency_budget = n;
        self
    }

    pub fn rtt_ms(mut self, ms: u32) -> Self {
        self.entry.rtt_ms = Some(ms);
        self
    }

    pub fn gone(mut self) -> Self {
        self.entry.present = false;
        self
    }

    pub fn build(self) -> RemoteBackendEntry {
        self.entry
    }
}

/// A pool builder over sane defaults (resident, text-only, free, uncalibrated).
pub struct PoolBuilder {
    pool: Pool,
}

impl PoolBuilder {
    pub fn new(id: PoolId, backend: BackendInstanceId, model: &str) -> Self {
        Self {
            pool: Pool {
                id,
                backend_instance: backend,
                node: NodeId::local(),
                model_variant_id: model.to_string(),
                serving_variant: None,
                model_facts: ModelFacts {
                    total_params: None,
                    active_params: None,
                    context_window: Some(32_768),
                    modality: vec![Modality::Text],
                    quantization: None,
                    mtp_capable: false,
                    family: None,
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
                effective_throughput: None,
                enabled: true,
                last_probed_at: None,
            },
        }
    }

    pub fn residency(mut self, r: Residency) -> Self {
        self.pool.residency = r;
        self
    }

    /// Stamp the pool onto node `node_name` (a remote pool carries its peer's
    /// node, byzantion/4.1 — the engine resolves its backend structurally,
    /// never by this display name).
    pub fn on_node(mut self, node_name: &str) -> Self {
        self.pool.node = NodeId::new(node_name).expect("valid test node name");
        self
    }

    pub fn cost(mut self, input: f64, output: f64) -> Self {
        self.pool.cost_vector.input_usd_per_mtok = input;
        self.pool.cost_vector.output_usd_per_mtok = output;
        self
    }

    pub fn throughput(mut self, tok_per_s: f32) -> Self {
        self.pool.effective_throughput = Some(ThroughputSample {
            tok_per_s,
            measured_at_concurrency: 1,
        });
        self
    }

    pub fn context_window(mut self, cw: u32) -> Self {
        self.pool.model_facts.context_window = Some(cw);
        self
    }

    pub fn no_context_window(mut self) -> Self {
        self.pool.model_facts.context_window = None;
        self
    }

    pub fn total_params(mut self, p: u64) -> Self {
        self.pool.model_facts.total_params = Some(p);
        self
    }

    pub fn modality(mut self, m: Vec<Modality>) -> Self {
        self.pool.model_facts.modality = m;
        self
    }

    pub fn build(self) -> Pool {
        self.pool
    }
}

/// A snapshot builder. Backends and pools are added explicitly; class overrides
/// and aliases are set per `model` / by `RouteAlias`.
#[derive(Default)]
pub struct SnapshotBuilder {
    pools: Vec<Pool>,
    backends: HashMap<BackendInstanceId, BackendInstance>,
    remote_backends: HashMap<BackendInstanceId, RemoteBackendEntry>,
    class_overrides: BTreeMap<String, CapabilityClass>,
    aliases: BTreeMap<String, RouteAlias>,
    fleet_use_patterns: Option<Vec<String>>,
}

impl SnapshotBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn backend(mut self, b: BackendInstance) -> Self {
        self.backends.insert(b.id, b);
        self
    }

    /// A mesh peer's backend in the snapshot's remote map (byzantion/4.1).
    pub fn remote_backend(mut self, r: RemoteBackendEntry) -> Self {
        self.remote_backends.insert(r.view.id, r);
        self
    }

    pub fn pool(mut self, p: Pool) -> Self {
        self.pools.push(p);
        self
    }

    /// Set a model's operator class override (the path real classification
    /// flows through, since `total_params` is `None` for current adapters).
    pub fn class(mut self, model: &str, class: CapabilityClass) -> Self {
        self.class_overrides.insert(model.to_string(), class);
        self
    }

    pub fn alias(mut self, a: RouteAlias) -> Self {
        self.aliases.insert(a.name.clone(), a);
        self
    }

    /// Scope fleet use to models matching these prefixes (byzantion/4.1 —
    /// the `CapabilityGate` input; unset = the blanket default).
    pub fn fleet_use_patterns(mut self, patterns: &[&str]) -> Self {
        self.fleet_use_patterns = Some(patterns.iter().map(|p| p.to_string()).collect());
        self
    }

    pub fn build(self) -> RegistrySnapshot {
        let mut snap = RegistrySnapshot::new(
            self.pools,
            self.backends,
            self.class_overrides,
            self.aliases,
        );
        snap.remote_backends = self.remote_backends;
        snap.fleet_use_patterns = self.fleet_use_patterns;
        snap
    }
}

/// A class-floor alias (`name → Class(class)`, no policy, gate closed).
pub fn class_alias(name: &str, class: CapabilityClass) -> RouteAlias {
    RouteAlias {
        name: name.to_string(),
        target: AliasTarget::Class(class),
        policy: None,
        allow_hosted: false,
    }
}

/// A request over sane defaults: gate closed, no requirements, no override.
pub fn request(target: &str) -> RouteRequest {
    RouteRequest {
        target: target.to_string(),
        allow_hosted: false,
        min_context: None,
        required_modality: None,
        api_flavor: None,
        policy_override: None,
        requestor: Requestor::Session(sid(1)),
        prefill_decode_ratio: None,
        latency_budget_ms: None,
        request_bytes: None,
    }
}

/// The four scoring presets, for `for preset in PRESETS` sweeps.
pub const PRESETS: [PolicyPreset; 4] = [
    PolicyPreset::PreferLocal,
    PolicyPreset::PreferFastest,
    PolicyPreset::PreferCheapest,
    PolicyPreset::PreferLargestModel,
];

// =============================================================================
// The pre-byzantion/4.1 reference scorer (the neutrality suite's "old engine")
// =============================================================================

/// The PRE-byzantion/4.1 `DefaultScorer`, reimplemented verbatim: the six
/// factors, the original weight tables (locality unsplit), and the original
/// left-to-right total summation. Installed through the [`RouteScorer`] seam,
/// `decide()` over it IS the pre-fleet engine for any no-mesh candidate set —
/// the neutrality suite compares the live engine against it bit-for-bit
/// (`f64::to_bits` on totals; identical ranking and near-miss reports). The
/// appended `network_distance` explanation field is 0.0 here (the old engine
/// had no such factor); comparisons go through totals/ranking, never through
/// the split per-factor fields.
///
/// Deliberately duplicated code: this is a frozen reference, not a shared
/// implementation — it must NOT drift when the live scorer is re-tuned.
pub struct OldReferenceScorer;

impl RouteScorer for OldReferenceScorer {
    fn id(&self) -> &'static str {
        "default_v1"
    }

    fn score(&self, candidates: &[CandidateInput], preset: PolicyPreset) -> Vec<RouteExplanation> {
        let w = old_weights(preset);
        let min_cost = candidates
            .iter()
            .map(|c| c.blended_cost)
            .fold(f64::INFINITY, f64::min);
        let max_tput = candidates
            .iter()
            .filter_map(|c| c.throughput)
            .fold(0.0_f32, f32::max);
        let size = OldSizeMetric::choose(candidates);

        candidates
            .iter()
            .map(|c| {
                let residency = w.residency * old_residency_score(c.residency);
                let locality = w.locality * old_locality_score(c.sovereignty);
                let cost = w.cost * old_cost_score(c.blended_cost, min_cost);
                let throughput = w.throughput * old_throughput_score(c.throughput, max_tput);
                let headroom = w.headroom * old_headroom_score(c.concurrency_budget, c.in_flight);
                let capability = w.capability * old_capability_score(c, size);
                let total = residency + locality + cost + throughput + headroom + capability;
                RouteExplanation {
                    residency,
                    locality,
                    cost,
                    throughput,
                    headroom,
                    capability,
                    network_distance: 0.0,
                    total,
                }
            })
            .collect()
    }
}

struct OldWeights {
    locality: f64,
    residency: f64,
    headroom: f64,
    throughput: f64,
    cost: f64,
    capability: f64,
}

fn old_weights(preset: PolicyPreset) -> OldWeights {
    match preset {
        PolicyPreset::PreferLocal => OldWeights {
            locality: 0.40,
            residency: 0.25,
            headroom: 0.15,
            throughput: 0.10,
            cost: 0.05,
            capability: 0.05,
        },
        PolicyPreset::PreferFastest => OldWeights {
            locality: 0.05,
            residency: 0.30,
            headroom: 0.20,
            throughput: 0.40,
            cost: 0.00,
            capability: 0.05,
        },
        PolicyPreset::PreferCheapest => OldWeights {
            locality: 0.20,
            residency: 0.15,
            headroom: 0.10,
            throughput: 0.00,
            cost: 0.50,
            capability: 0.05,
        },
        PolicyPreset::PreferLargestModel => OldWeights {
            locality: 0.10,
            residency: 0.15,
            headroom: 0.10,
            throughput: 0.05,
            cost: 0.05,
            capability: 0.55,
        },
        _ => unreachable!("PolicyPreset is exhaustive in the reference era"),
    }
}

fn old_residency_score(r: Residency) -> f64 {
    match r {
        Residency::Resident => 1.0,
        Residency::Evictable => 0.75,
        Residency::PagedOut => 0.25,
        Residency::NotServed => 0.0,
        _ => 0.0,
    }
}

fn old_locality_score(s: SovereigntyClass) -> f64 {
    match s {
        SovereigntyClass::Local => 1.0,
        SovereigntyClass::HostedTrusted => 0.5,
        SovereigntyClass::HostedAggregator => 0.25,
        _ => 0.0,
    }
}

fn old_cost_score(blended: f64, min_cost: f64) -> f64 {
    if blended <= 0.0 {
        1.0
    } else if min_cost <= 0.0 {
        0.0
    } else {
        (min_cost / blended).clamp(0.0, 1.0)
    }
}

fn old_throughput_score(throughput: Option<f32>, max_tput: f32) -> f64 {
    match throughput {
        None => 0.5,
        Some(v) if max_tput > 0.0 => f64::from((v / max_tput).clamp(0.0, 1.0)),
        Some(_) => 0.5,
    }
}

fn old_headroom_score(budget: u32, in_flight: u32) -> f64 {
    if budget == 0 {
        return 1.0;
    }
    (f64::from(budget.saturating_sub(in_flight)) / f64::from(budget)).clamp(0.0, 1.0)
}

fn old_class_base(class: Option<CapabilityClass>) -> f64 {
    match class {
        Some(CapabilityClass::Frontier) => 0.8,
        Some(CapabilityClass::Large) => 0.6,
        Some(CapabilityClass::Mid) => 0.4,
        Some(CapabilityClass::Small) => 0.2,
        Some(_) => 0.2,
        None => 0.1,
    }
}

fn old_capability_score(c: &CandidateInput, size: OldSizeMetric) -> f64 {
    (old_class_base(c.class) + size.bonus(c)).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy)]
enum OldSizeMetric {
    Params { max: f64 },
    Context { max: f64 },
    None,
}

impl OldSizeMetric {
    fn choose(candidates: &[CandidateInput]) -> Self {
        if let Some(max) = candidates
            .iter()
            .filter_map(|c| c.total_params)
            .max()
            .filter(|&m| m > 0)
        {
            return OldSizeMetric::Params { max: max as f64 };
        }
        if let Some(max) = candidates
            .iter()
            .filter_map(|c| c.context_window)
            .max()
            .filter(|&m| m > 0)
        {
            return OldSizeMetric::Context {
                max: f64::from(max),
            };
        }
        OldSizeMetric::None
    }

    fn bonus(self, c: &CandidateInput) -> f64 {
        let (value, max) = match self {
            OldSizeMetric::Params { max } => (c.total_params.map(|v| v as f64), max),
            OldSizeMetric::Context { max } => (c.context_window.map(f64::from), max),
            OldSizeMetric::None => return 0.0,
        };
        match value {
            Some(v) if max > 0.0 => 0.2 * (v / max).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}
