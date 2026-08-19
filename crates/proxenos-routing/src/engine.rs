// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
//! 3. **Hard filters**, per pool, in order — target match, flavor,
//!    context-window fit, modality, peer presence, the fleet-use scope, then
//!    the hosted gate **last** so a hosted pool that clears the rest is
//!    attributed to [`FilterStage::HostedGate`] ("would have matched but for
//!    the flag"). The first failing stage is recorded as a [`NearMiss`].
//! 4. **Score** the survivors through the [`RouteScorer`], rank by `total`
//!    descending with a pool-id-lexicographic tie-break, and return the chain.
//!
//! ## Stage order (byzantion/4.1)
//!
//! The two fleet stages sit between the request-shape filters and the hosted
//! gate: the request-shape filters (target/flavor/context/modality) run first
//! because their attribution is the more informative one — "this pool
//! wouldn't serve your request regardless of where it lives";
//! [`FilterStage::PeerUnreachable`] runs before
//! [`FilterStage::CapabilityGate`] so a dead peer's pools are attributed to
//! absence rather than scope (presence is the more actionable near-miss for
//! an out-of-scope pool on a dead peer); [`FilterStage::HostedGate`] stays
//! literally last, preserving its documented "would have matched but for the
//! flag" contract. The two fleet stages fire only for remote pools and the
//! hosted gate only for hosted ones, so near-miss reports for no-mesh
//! candidate sets are byte-identical to the pre-fleet engine (the neutrality
//! property covers eliminations too, not just scores).

use std::collections::BTreeSet;

use proxenos_pools::{CapabilityClass, Pool, SovereigntyClass};

use crate::derive::derive_class;
use crate::scorer::{CandidateInput, CandidateOrigin, RouteScorer};
use crate::snapshot::{BackendRef, RegistrySnapshot};
use crate::state::RouterState;
use crate::types::{
    AliasTarget, FilterStage, NearMiss, NoEligiblePool, PolicyPreset, RemoteOrigin, Resolution,
    ResolvedKind, RouteCandidate, RouteDecision, RouteRequest, flavor_admits_kind, resolve,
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

    // 3. Hard filters: collect survivors as scorer inputs (with their remote
    //    origin, index-parallel), eliminations as near-misses (first failing
    //    stage).
    let mut survivors: Vec<CandidateInput> = Vec::new();
    let mut origins: Vec<Option<RemoteOrigin>> = Vec::new();
    let mut near_misses: Vec<NearMiss> = Vec::new();
    for pool in &snapshot.pools {
        // A pool whose backend is absent from BOTH snapshot maps cannot be
        // reasoned about (sovereignty / headroom unknown); drop it silently —
        // a well-formed kernel snapshot never produces this.
        let Some(backend) = snapshot.backend_ref_for(pool) else {
            continue;
        };
        let class = derive_class(
            snapshot
                .class_overrides
                .get(&pool.model_variant_id)
                .copied(),
            &pool.model_facts,
        );
        match evaluate_pool(
            pool,
            &backend,
            &target,
            request,
            allow_hosted,
            class,
            state,
            snapshot.fleet_use_patterns.as_deref(),
        ) {
            Ok(candidate) => {
                // Structural origin: which map the backend resolved in, never
                // a node-name comparison (a NodeId is not fleet-unique).
                origins.push(backend.remote().map(|r| RemoteOrigin {
                    device_uuid: r.origin_device_uuid.clone(),
                    node_name: r.view.node.to_string(),
                }));
                survivors.push(candidate);
            }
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
        .zip(origins)
        .map(|((c, explanation), origin)| RouteCandidate {
            pool_id: c.pool_id,
            score: explanation.total,
            explanation,
            origin,
        })
        .collect();
    chain.sort_by(|a, b| {
        rank_key(b.score)
            .total_cmp(&rank_key(a.score))
            .then_with(|| a.pool_id.to_string().cmp(&b.pool_id.to_string()))
    });

    RouteOutcome::Decided(RouteDecision {
        resolution: resolved_kind,
        preset,
        chain,
    })
}

/// The ranking sort key for a candidate's `total`: a NON-FINITE score ranks
/// BOTTOM, never first.
///
/// The chain is ordered with [`f64::total_cmp`], which is IEEE-754
/// `totalOrder` — a total order over BIT PATTERNS in which `+NaN` is the
/// maximum. A descending sort on raw totals therefore hands first place to any
/// score that went non-finite, and `chain[0]` is what dispatch dials. The
/// scorer sanitizes its own inputs (see `scorer::score`), so this is the
/// structural backstop rather than the primary guard: it makes ranking safe
/// for ANY [`RouteScorer`] — [`decide`] takes the scorer as a trait object and
/// cannot assume the sanitization holds. Finite scores are compared exactly as
/// before, so the neutrality pin is untouched; a bottom-ranked non-finite score
/// still resolves deterministically through the pool-id tie-break.
fn rank_key(score: f64) -> f64 {
    if score.is_finite() {
        score
    } else {
        f64::NEG_INFINITY
    }
}

/// Run the hard filters against one pool in order, returning the scorer input on
/// a full pass or the first stage that eliminated it (order rationale in the
/// module docs). The hosted gate is last so a hosted pool that otherwise
/// matches reports [`FilterStage::HostedGate`].
#[allow(clippy::too_many_arguments)] // the pure pipeline's full input set, called once
fn evaluate_pool(
    pool: &Pool,
    backend: &BackendRef<'_>,
    target: &AliasTarget,
    request: &RouteRequest,
    allow_hosted: bool,
    class: Option<CapabilityClass>,
    state: &RouterState,
    fleet_use_patterns: Option<&[String]>,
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
    if let Some(flavor) = request.api_flavor
        && !flavor_admits_kind(flavor, backend.kind())
    {
        return Err(FilterStage::Flavor);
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
    if let Some(m) = request.required_modality
        && !pool.model_facts.modality.contains(&m)
    {
        return Err(FilterStage::Modality);
    }

    // Stage 5 — peer presence (byzantion/4.1, remote pools only): candidacy,
    // never authorization. A Gone peer's pool stays visible and near-misses
    // here rather than vanishing.
    if let Some(remote) = backend.remote() {
        if !remote.present {
            return Err(FilterStage::PeerUnreachable);
        }

        // Stage 6 — the operator's fleet-use scope (byzantion/4.1, remote
        // pools only; the model_filter prefix idiom). Blanket default
        // (`None`) admits everything, so this never fires until an operator
        // scopes fleet use.
        if let Some(patterns) = fleet_use_patterns
            && !patterns
                .iter()
                .any(|p| pool.model_variant_id.starts_with(p.as_str()))
        {
            return Err(FilterStage::CapabilityGate);
        }
    }

    // Stage 7 — the fail-closed hosted gate (last: "would have matched but
    // for the flag").
    if backend.sovereignty() != SovereigntyClass::Local && !allow_hosted {
        return Err(FilterStage::HostedGate);
    }

    Ok(CandidateInput {
        pool_id: pool.id,
        residency: pool.residency,
        sovereignty: backend.sovereignty(),
        blended_cost: pool.cost_vector.input_usd_per_mtok + pool.cost_vector.output_usd_per_mtok,
        throughput: pool.effective_throughput.map(|t| t.tok_per_s),
        concurrency_budget: backend.concurrency_budget(),
        in_flight: state.in_flight(&pool.backend_instance),
        class,
        total_params: pool.model_facts.total_params,
        context_window: pool.model_facts.context_window,
        origin: match backend.remote() {
            None => CandidateOrigin::Local,
            Some(r) => CandidateOrigin::MeshPeer { rtt_ms: r.rtt_ms },
        },
        request_bytes: request.request_bytes,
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
