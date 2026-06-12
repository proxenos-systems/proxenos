// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The routing engine (v1.0/phase-6 milestone 6.2).
//!
//! [`decide`] is the pure pipeline the PRD §architecture describes: resolve the
//! target, run the hard filters, score the survivors, and emit a ranked
//! candidate chain — or a [`NoEligiblePool`] whose near-miss report names the
//! filter that eliminated each almost-candidate. It makes no I/O and emits no
//! audit; the kernel (6.3) snapshots the registry, calls [`decide`], and writes
//! `route.decided`.
//!
//! ## The pipeline
//!
//! 1. **Resolve** the request's target string: registered alias ▸ exact known
//!    model ▸ [`RouteOutcome::Unresolved`].
//! 2. **Resolve the preset and the gate:** preset = request override ▸ alias
//!    policy ▸ the daemon default; `allow_hosted` = the request's flag OR the
//!    resolved alias's flag.
//! 3. **Hard filters**, per pool, in order — target match, context-window fit,
//!    modality, then the hosted gate **last** so a hosted pool that clears the
//!    first three is attributed to [`FilterStage::HostedGate`] ("would have
//!    matched but for the flag"). The first failing stage is recorded as a
//!    [`NearMiss`].
//! 4. **Score** the survivors through the [`RouteScorer`], rank by `total`
//!    descending with a pool-id-lexicographic tie-break, and return the chain.

use std::collections::BTreeSet;

use proxenos_pools::{BackendInstance, CapabilityClass, Pool, SovereigntyClass};

use crate::derive::derive_class;
use crate::scorer::{CandidateInput, RouteScorer};
use crate::snapshot::RegistrySnapshot;
use crate::state::RouterState;
use crate::types::{
    AliasTarget, FilterStage, NearMiss, NoEligiblePool, PolicyPreset, Resolution, ResolvedKind,
    RouteCandidate, RouteDecision, RouteRequest, flavor_admits_kind, resolve,
};

/// The terminal outcome of a routing decision. All three are *normal* results
/// (none is an error): `route.decided` (6.3) fires on every one, including
/// [`RouteOutcome::Unresolved`].
#[derive(Debug, Clone, PartialEq)]
pub enum RouteOutcome {
    /// A ranked candidate chain was produced.
    Decided(RouteDecision),
    /// The target resolved, but no pool survived the hard filters.
    NoEligible(NoEligiblePool),
    /// The target string was neither a registered alias nor a known model.
    Unresolved,
}

/// Decide where a request routes, over an owned registry snapshot and the
/// current [`RouterState`], using `scorer` and falling back to `default_preset`
/// when neither the request nor the resolved alias names one.
///
/// Pure and deterministic: identical inputs yield an identical chain, with the
/// pool-id-lexicographic tie-break breaking equal scores.
pub fn decide(
    request: &RouteRequest,
    snapshot: &RegistrySnapshot,
    state: &RouterState,
    scorer: &dyn RouteScorer,
    default_preset: PolicyPreset,
) -> RouteOutcome {
    // 1. Resolve the target against the aliases and the routable model ids.
    let known_models: BTreeSet<String> = snapshot
        .pools
        .iter()
        .map(|p| p.model_variant_id.clone())
        .collect();
    let (resolved_kind, target, alias_policy, alias_allow_hosted) =
        match resolve(&snapshot.aliases, &request.target, &known_models) {
            Resolution::Alias(a) => (
                ResolvedKind::Alias(a.name.clone()),
                a.target.clone(),
                a.policy,
                a.allow_hosted,
            ),
            Resolution::ExactModel(id) => (
                ResolvedKind::ExactModel(id.clone()),
                AliasTarget::Model(id),
                None,
                false,
            ),
            Resolution::NotFound => return RouteOutcome::Unresolved,
        };

    // 2. Resolve the preset and the effective hosted gate.
    let preset = request
        .policy_override
        .or(alias_policy)
        .unwrap_or(default_preset);
    let allow_hosted = request.allow_hosted || alias_allow_hosted;

    // 3. Hard filters: collect survivors as scorer inputs, eliminations as
    //    near-misses (first failing stage).
    let mut survivors: Vec<CandidateInput> = Vec::new();
    let mut near_misses: Vec<NearMiss> = Vec::new();
    for pool in &snapshot.pools {
        // A pool whose backend is absent from the snapshot cannot be reasoned
        // about (sovereignty / headroom unknown); drop it silently — a
        // well-formed kernel snapshot never produces this.
        let Some(backend) = snapshot.backend_for(pool) else {
            continue;
        };
        let class = derive_class(
            snapshot
                .class_overrides
                .get(&pool.model_variant_id)
                .copied(),
            &pool.model_facts,
        );
        match evaluate_pool(pool, backend, &target, request, allow_hosted, class, state) {
            Ok(candidate) => survivors.push(candidate),
            Err(stage) => near_misses.push(NearMiss {
                pool_id: pool.id,
                eliminated_by: stage,
            }),
        }
    }

    // 4. No survivors ⇒ the no-eligible report (near-misses in a stable order).
    if survivors.is_empty() {
        near_misses.sort_by_key(|m| m.pool_id.to_string());
        return RouteOutcome::NoEligible(NoEligiblePool {
            resolution: resolved_kind,
            preset,
            near_misses,
        });
    }

    // Score, then rank: `total` descending, pool-id lexicographic to break ties
    // (boring and reproducible — the documented determinism contract).
    let explanations = scorer.score(&survivors, preset);
    let mut chain: Vec<RouteCandidate> = survivors
        .iter()
        .zip(explanations)
        .map(|(c, explanation)| RouteCandidate {
            pool_id: c.pool_id,
            score: explanation.total,
            explanation,
        })
        .collect();
    chain.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.pool_id.to_string().cmp(&b.pool_id.to_string()))
    });

    RouteOutcome::Decided(RouteDecision {
        resolution: resolved_kind,
        preset,
        chain,
    })
}

/// Run the hard filters against one pool in order, returning the scorer input on
/// a full pass or the first stage that eliminated it. The hosted gate is last so
/// a hosted pool that otherwise matches reports [`FilterStage::HostedGate`].
fn evaluate_pool(
    pool: &Pool,
    backend: &BackendInstance,
    target: &AliasTarget,
    request: &RouteRequest,
    allow_hosted: bool,
    class: Option<CapabilityClass>,
    state: &RouterState,
) -> Result<CandidateInput, FilterStage> {
    // Stage 1 — target match.
    match target {
        AliasTarget::Class(floor) => match class {
            // Unclassified never matches a class floor (Amendment 07, the
            // conservative default — a filtering rule, distinct from the
            // capability *scoring* floor in the scorer).
            None => return Err(FilterStage::TargetMatch),
            Some(c) if class_rank(c) < class_rank(*floor) => {
                return Err(FilterStage::TargetMatch);
            }
            Some(_) => {}
        },
        AliasTarget::Model(id) => {
            if &pool.model_variant_id != id {
                return Err(FilterStage::TargetMatch);
            }
        }
        // No floor declared ⇒ every pool target-matches, unclassified
        // included (v1.0/7.4: a policy statement, not a capability claim —
        // the Amendment 07 conservative rule governs class *floors*, and
        // `Any` has none). The remaining stages (flavor, context, modality,
        // the fail-closed hosted gate) still filter; the scorer still ranks
        // unclassified at the capability floor.
        AliasTarget::Any => {}
    }

    // Stage 2 — API flavor (v1.0/7.2). When the request names a flavor (the live
    // endpoint always does; the dry-run path does not), the pool's backend must
    // speak it. Checked early — a target-matched pool on a wrong-flavor backend
    // reports `Flavor`, not a later stage.
    if let Some(flavor) = request.api_flavor {
        if !flavor_admits_kind(flavor, backend.kind) {
            return Err(FilterStage::Flavor);
        }
    }

    // Stage 3 — context-window fit. A stated requirement against unknown facts
    // is a conservative miss; an unstated requirement always passes.
    if let Some(min) = request.min_context {
        match pool.model_facts.context_window {
            Some(cw) if cw >= min => {}
            _ => return Err(FilterStage::ContextWindow),
        }
    }

    // Stage 4 — modality.
    if let Some(m) = request.required_modality {
        if !pool.model_facts.modality.contains(&m) {
            return Err(FilterStage::Modality);
        }
    }

    // Stage 5 — the fail-closed hosted gate.
    if backend.sovereignty_default != SovereigntyClass::Local && !allow_hosted {
        return Err(FilterStage::HostedGate);
    }

    Ok(CandidateInput {
        pool_id: pool.id,
        residency: pool.residency,
        sovereignty: backend.sovereignty_default,
        blended_cost: pool.cost_vector.input_usd_per_mtok + pool.cost_vector.output_usd_per_mtok,
        throughput: pool.effective_throughput.map(|t| t.tok_per_s),
        concurrency_budget: backend.concurrency_budget,
        in_flight: state.in_flight(&pool.backend_instance),
        class,
        total_params: pool.model_facts.total_params,
        context_window: pool.model_facts.context_window,
    })
}

/// Capability-class ordering for the class-floor comparison
/// (`small < mid < large < frontier`). [`CapabilityClass`] derives neither
/// `Ord` nor a rank, so the engine owns this.
fn class_rank(c: CapabilityClass) -> u8 {
    match c {
        CapabilityClass::Small => 0,
        CapabilityClass::Mid => 1,
        CapabilityClass::Large => 2,
        CapabilityClass::Frontier => 3,
        // A future class is treated as the lowest rank for floor comparisons, so
        // it is never assumed to satisfy a higher floor (the conservative,
        // never-claim-capability-from-absent-info stance; `CapabilityClass` is
        // `#[non_exhaustive]`).
        _ => 0,
    }
}
