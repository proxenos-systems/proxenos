// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Synthetic registry fixtures for the 6.2 engine scenario/property/regression
//! tests. Composable builders so each scenario tailors exactly the pools,
//! backends, class overrides, and aliases it needs; deterministic
//! `Uuid::from_u128` ids whose canonical-string order equals their numeric
//! order (so the pool-id tie-break is predictable: `pid(1) < pid(2)`).

#![allow(dead_code)] // each test binary uses a different subset of these helpers.

use std::collections::{BTreeMap, HashMap};

use proxenos_pools::{
    Acceleration, BackendInstance, BackendKind, BackendManagement, BatchBehavior, CapabilityClass,
    ConcurrencyProfile, CostVector, Modality, ModelFacts, PagingPolicy, Pool, Reachability,
    Residency, SovereigntyClass, ThroughputSample, TrustClassIsolation,
};
use proxenos_routing::{AliasTarget, PolicyPreset, RegistrySnapshot, RouteAlias, RouteRequest};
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
    class_overrides: BTreeMap<String, CapabilityClass>,
    aliases: BTreeMap<String, RouteAlias>,
}

impl SnapshotBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn backend(mut self, b: BackendInstance) -> Self {
        self.backends.insert(b.id, b);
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

    pub fn build(self) -> RegistrySnapshot {
        RegistrySnapshot::new(
            self.pools,
            self.backends,
            self.class_overrides,
            self.aliases,
        )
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
    }
}

/// The four scoring presets, for `for preset in PRESETS` sweeps.
pub const PRESETS: [PolicyPreset; 4] = [
    PolicyPreset::PreferLocal,
    PolicyPreset::PreferFastest,
    PolicyPreset::PreferCheapest,
    PolicyPreset::PreferLargestModel,
];
