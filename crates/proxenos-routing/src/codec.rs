// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire codec for the routing IPC surface (v1.0/phase-6 milestone 6.3).
//!
//! Converts between the `proxenos.routing.v1` DESCRIPTOR protos and the routing
//! domain types, and builds the `route.decided` audit payload from a
//! [`RouteOutcome`]. The kernel (`proxenos-kernel`) owns the ipc.proto RPC
//! *wrappers* (`RouteDryRunRequest`, `SetRouteAliasRequest`, …) — it extracts
//! the descriptor / scalar fields and calls these helpers, exactly as the pool
//! and recipe codecs split domain↔descriptor from the ipc framing.
//!
//! The alias TARGET and the RESOLUTION travel as `(kind, value)` STRING pairs
//! that mirror the migration-0006 storage columns and the `route.alias_set`
//! audit payload, so the target round-trips through the existing
//! [`AliasTarget::from_storage`] / [`AliasTarget::kind_str`] /
//! [`AliasTarget::value_str`] with no parallel mapping. Modality reuses
//! [`proxenos_pools::codec::proto_to_modality`] — one canonical wire mapping,
//! never a forked routing-local enum.

use proxenos_pools::Modality;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::routing as proto;

use crate::engine::RouteOutcome;
use crate::error::RoutingError;
use crate::types::{
    AliasTarget, FilterStage, NearMiss, NoEligiblePool, PolicyPreset, ResolvedKind, RouteAlias,
    RouteCandidate, RouteDecision, RouteExplanation, policy_preset_str,
};

// =============================================================================
// Append-only audit vocabulary (the `route.decided` payload discriminant sets)
// =============================================================================

/// The append-only `outcome` discriminant set on `route.decided` (one per
/// [`RouteOutcome`] variant). Renaming or removing one is forbidden by the
/// audit-stability invariant; pinned by `outcome_vocab_is_append_only`.
pub const ROUTE_OUTCOMES: &[&str] = &["decided", "no_eligible", "unresolved"];

/// The append-only `resolution` discriminant set on `route.decided`:
/// [`ResolvedKind::kind_str`]'s `"alias"`/`"model"` plus `"unresolved"` (which
/// has no [`ResolvedKind`] — the engine returns before resolution). Pinned by
/// `resolution_vocab_is_append_only`.
pub const ROUTE_RESOLUTIONS: &[&str] = &["alias", "model", "unresolved"];

/// The `outcome` discriminant for a [`RouteOutcome`] (a member of
/// [`ROUTE_OUTCOMES`]).
pub fn route_outcome_str(outcome: &RouteOutcome) -> &'static str {
    match outcome {
        RouteOutcome::Decided(_) => "decided",
        RouteOutcome::NoEligible(_) => "no_eligible",
        RouteOutcome::Unresolved => "unresolved",
    }
}

/// Build the `route.decided` payload for an outcome. `scorer` is the installed
/// scorer's id ([`crate::DEFAULT_SCORER_ID`] in v1) and is recorded on EVERY
/// outcome — it names which scorer the daemon would consult, so it is always a
/// member of [`crate::ROUTE_SCORER_IDS`] (never empty). `preset` is empty only
/// for [`RouteOutcome::Unresolved`] (no preset is chosen before resolution).
/// The requestor session is NOT here — it rides the `AuditEvent` envelope;
/// `requestor_context` carries the v1.0/7.2 endpoint's STRUCTURAL attribution
/// (`"host-loopback"` / `"sandbox:<id>"`), and is `""` for the session-based
/// dry-run. The byzantion/4.1 remote-attribution pair mirrors the SELECTED
/// candidate's origin (both `""` for a local selection and for the
/// no-eligible/unresolved outcomes).
pub fn route_decided_payload(
    outcome: &RouteOutcome,
    target: &str,
    scorer: &str,
    requestor_context: &str,
) -> audit_proto::RouteDecidedPayload {
    let (resolution, selected_pool_id, preset, candidate_count, remote_origin) = match outcome {
        RouteOutcome::Decided(d) => (
            d.resolution.kind_str().to_string(),
            d.chain
                .first()
                .map(|c| c.pool_id.to_string())
                .unwrap_or_default(),
            policy_preset_str(d.preset).to_string(),
            d.chain.len() as u32,
            d.chain.first().and_then(|c| c.origin.clone()),
        ),
        RouteOutcome::NoEligible(n) => (
            n.resolution.kind_str().to_string(),
            String::new(),
            policy_preset_str(n.preset).to_string(),
            n.near_misses.len() as u32,
            None,
        ),
        RouteOutcome::Unresolved => (
            "unresolved".to_string(),
            String::new(),
            String::new(),
            0,
            None,
        ),
    };
    let (remote_device_uuid, remote_node_name) = remote_origin
        .map(|o| (o.device_uuid, o.node_name))
        .unwrap_or_default();
    audit_proto::RouteDecidedPayload {
        target: target.to_string(),
        resolution,
        outcome: route_outcome_str(outcome).to_string(),
        selected_pool_id,
        preset,
        candidate_count,
        scorer: scorer.to_string(),
        requestor_context: requestor_context.to_string(),
        remote_device_uuid,
        remote_node_name,
    }
}

// =============================================================================
// Scalar / enum converters
// =============================================================================

/// A concrete [`PolicyPreset`] → its proto enum (never `UNSPECIFIED`).
pub fn policy_preset_to_proto(p: PolicyPreset) -> proto::PolicyPresetProto {
    use proto::PolicyPresetProto as P;
    match p {
        PolicyPreset::PreferLocal => P::PolicyPresetPreferLocal,
        PolicyPreset::PreferFastest => P::PolicyPresetPreferFastest,
        PolicyPreset::PreferCheapest => P::PolicyPresetPreferCheapest,
        PolicyPreset::PreferLargestModel => P::PolicyPresetPreferLargestModel,
    }
}

/// An optional [`PolicyPreset`] → its proto enum, mapping `None` to
/// `UNSPECIFIED` (the "no preset named" sentinel).
pub fn policy_preset_opt_to_proto(p: Option<PolicyPreset>) -> proto::PolicyPresetProto {
    match p {
        None => proto::PolicyPresetProto::PolicyPresetUnspecified,
        Some(p) => policy_preset_to_proto(p),
    }
}

/// A proto policy-preset enum → an optional [`PolicyPreset`]: `UNSPECIFIED`
/// (and any unknown value a malformed client might send) decodes as `None` —
/// "defer to the alias/daemon default". A request/alias preset is a preference,
/// not a stored-discriminant integrity check, so this is total (no error path).
pub fn proto_to_policy_preset_opt(i: i32) -> Option<PolicyPreset> {
    use proto::PolicyPresetProto as P;
    match P::try_from(i).unwrap_or(P::PolicyPresetUnspecified) {
        P::PolicyPresetUnspecified => None,
        P::PolicyPresetPreferLocal => Some(PolicyPreset::PreferLocal),
        P::PolicyPresetPreferFastest => Some(PolicyPreset::PreferFastest),
        P::PolicyPresetPreferCheapest => Some(PolicyPreset::PreferCheapest),
        P::PolicyPresetPreferLargestModel => Some(PolicyPreset::PreferLargestModel),
    }
}

/// A dry-run request's `required_modality` field → an optional [`Modality`]:
/// `UNSPECIFIED` (0) is "no modality constraint" (`None`); any other value
/// reuses the canonical [`proxenos_pools::codec::proto_to_modality`] mapping. An
/// out-of-range value is a client error ([`RoutingError::InvalidEncoding`] →
/// `bad_request`).
pub fn proto_to_required_modality(i: i32) -> Result<Option<Modality>, RoutingError> {
    if i == 0 {
        return Ok(None);
    }
    proxenos_pools::codec::proto_to_modality(i)
        .map(Some)
        .map_err(|_| RoutingError::InvalidEncoding("unknown modality"))
}

/// A [`FilterStage`] → its proto enum.
pub fn filter_stage_to_proto(s: FilterStage) -> proto::FilterStageProto {
    use proto::FilterStageProto as P;
    match s {
        FilterStage::TargetMatch => P::FilterStageTargetMatch,
        FilterStage::Flavor => P::FilterStageFlavor,
        FilterStage::ContextWindow => P::FilterStageContextWindow,
        FilterStage::Modality => P::FilterStageModality,
        FilterStage::HostedGate => P::FilterStageHostedGate,
        FilterStage::PeerUnreachable => P::FilterStagePeerUnreachable,
        FilterStage::CapabilityGate => P::FilterStageCapabilityGate,
    }
}

/// A [`ResolvedKind`] → the `(kind, value)` proto pair.
pub fn resolution_to_proto(r: &ResolvedKind) -> proto::ResolutionProto {
    proto::ResolutionProto {
        kind: r.kind_str().to_string(),
        value: r.value().to_string(),
    }
}

// =============================================================================
// Decision / outcome converters
// =============================================================================

/// A [`RouteExplanation`] → its proto (field-for-field; the seven factors +
/// total).
pub fn route_explanation_to_proto(e: &RouteExplanation) -> proto::RouteExplanationProto {
    proto::RouteExplanationProto {
        residency: e.residency,
        locality: e.locality,
        cost: e.cost,
        throughput: e.throughput,
        headroom: e.headroom,
        capability: e.capability,
        network_distance: e.network_distance,
        total: e.total,
    }
}

/// A [`RouteCandidate`] → its proto. The byzantion/4.1 remote-attribution
/// pair is `""`/`""` for a local candidate (the wire `None` sentinel).
pub fn route_candidate_to_proto(c: &RouteCandidate) -> proto::RouteCandidateProto {
    let (remote_device_uuid, remote_node_name) = c
        .origin
        .as_ref()
        .map(|o| (o.device_uuid.clone(), o.node_name.clone()))
        .unwrap_or_default();
    proto::RouteCandidateProto {
        pool_id: c.pool_id.to_string(),
        score: c.score,
        explanation: Some(route_explanation_to_proto(&c.explanation)),
        remote_device_uuid,
        remote_node_name,
    }
}

/// A [`RouteDecision`] → its proto (the resolution, the scoring preset, and the
/// ranked chain — best first, as the engine ordered it).
pub fn route_decision_to_proto(d: &RouteDecision) -> proto::RouteDecisionProto {
    proto::RouteDecisionProto {
        resolution: Some(resolution_to_proto(&d.resolution)),
        preset: policy_preset_to_proto(d.preset) as i32,
        chain: d.chain.iter().map(route_candidate_to_proto).collect(),
    }
}

/// A [`NearMiss`] → its proto.
pub fn near_miss_to_proto(m: &NearMiss) -> proto::NearMissProto {
    proto::NearMissProto {
        pool_id: m.pool_id.to_string(),
        eliminated_by: filter_stage_to_proto(m.eliminated_by) as i32,
    }
}

/// A [`NoEligiblePool`] → its proto (the resolution, the preset that was in
/// force, and the near-miss report).
pub fn no_eligible_to_proto(n: &NoEligiblePool) -> proto::NoEligiblePoolProto {
    proto::NoEligiblePoolProto {
        resolution: Some(resolution_to_proto(&n.resolution)),
        preset: policy_preset_to_proto(n.preset) as i32,
        near_misses: n.near_misses.iter().map(near_miss_to_proto).collect(),
    }
}

/// The `UnresolvedProto` for a target string (the engine's `Unresolved` arm
/// carries no data, so the target comes from the request).
pub fn unresolved_to_proto(target: &str) -> proto::UnresolvedProto {
    proto::UnresolvedProto {
        target: target.to_string(),
    }
}

// =============================================================================
// Route-alias converters
// =============================================================================

/// A [`RouteAlias`] → its proto.
pub fn route_alias_to_proto(a: &RouteAlias) -> proto::RouteAliasProto {
    proto::RouteAliasProto {
        name: a.name.clone(),
        target_kind: a.target.kind_str().to_string(),
        target_value: a.target.value_str(),
        policy: policy_preset_opt_to_proto(a.policy) as i32,
        allow_hosted: a.allow_hosted,
    }
}

/// A `RouteAliasProto` → a [`RouteAlias`]. Structural decode only — the target
/// `(kind, value)` round-trips through [`AliasTarget::from_storage`] (which
/// errors on an unknown discriminant); semantic validation (non-empty name /
/// model) is the registry's `set_alias` (single source, the same call the
/// storage path uses).
pub fn proto_to_route_alias(p: &proto::RouteAliasProto) -> Result<RouteAlias, RoutingError> {
    let target = AliasTarget::from_storage(&p.target_kind, &p.target_value)?;
    Ok(RouteAlias {
        name: p.name.clone(),
        target,
        policy: proto_to_policy_preset_opt(p.policy),
        allow_hosted: p.allow_hosted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scorer::DEFAULT_SCORER_ID;
    use crate::types::RemoteOrigin;
    use proxenos_pools::CapabilityClass;
    use proxenos_types::PoolId;
    use uuid::Uuid;

    fn pool_id(n: u128) -> PoolId {
        PoolId(Uuid::from_u128(n))
    }

    #[test]
    fn outcome_vocab_is_append_only() {
        // Exact set: a new outcome string is a deliberate edit here AND in the
        // RouteOutcome match in `route_outcome_str`, never an accident.
        assert_eq!(ROUTE_OUTCOMES, &["decided", "no_eligible", "unresolved"]);
        assert_eq!(ROUTE_RESOLUTIONS, &["alias", "model", "unresolved"]);
    }

    #[test]
    fn route_outcome_str_members_are_in_the_set() {
        let decided = RouteOutcome::Decided(RouteDecision {
            resolution: ResolvedKind::Alias("proxenos/small".to_string()),
            preset: PolicyPreset::PreferLocal,
            chain: vec![],
        });
        let no_eligible = RouteOutcome::NoEligible(NoEligiblePool {
            resolution: ResolvedKind::ExactModel("m".to_string()),
            preset: PolicyPreset::PreferCheapest,
            near_misses: vec![],
        });
        for o in [decided, no_eligible, RouteOutcome::Unresolved] {
            assert!(ROUTE_OUTCOMES.contains(&route_outcome_str(&o)));
        }
    }

    #[test]
    fn policy_preset_round_trips_and_unspecified_is_none() {
        for p in [
            PolicyPreset::PreferLocal,
            PolicyPreset::PreferFastest,
            PolicyPreset::PreferCheapest,
            PolicyPreset::PreferLargestModel,
        ] {
            let i = policy_preset_to_proto(p) as i32;
            assert_eq!(proto_to_policy_preset_opt(i), Some(p));
        }
        // UNSPECIFIED (0) and an unknown value both decode as None.
        assert_eq!(proto_to_policy_preset_opt(0), None);
        assert_eq!(proto_to_policy_preset_opt(999), None);
    }

    #[test]
    fn required_modality_sentinel_and_reuse() {
        assert_eq!(proto_to_required_modality(0).unwrap(), None);
        // 1 == MODALITY_TEXT via the reused pools mapping.
        assert_eq!(proto_to_required_modality(1).unwrap(), Some(Modality::Text));
        // Out of range is a client error.
        assert!(proto_to_required_modality(999).is_err());
    }

    #[test]
    fn route_alias_round_trips_class_and_model() {
        for alias in [
            RouteAlias {
                name: "proxenos/mid".to_string(),
                target: AliasTarget::Class(CapabilityClass::Mid),
                policy: None,
                allow_hosted: false,
            },
            RouteAlias {
                name: "fast-local".to_string(),
                target: AliasTarget::Model("qwen3-32b".to_string()),
                policy: Some(PolicyPreset::PreferFastest),
                allow_hosted: true,
            },
        ] {
            let back = proto_to_route_alias(&route_alias_to_proto(&alias)).unwrap();
            assert_eq!(back, alias);
        }
    }

    #[test]
    fn route_decision_encodes_chain_and_factors() {
        // The rich-chain wire assertion (a backend-less daemon e2e can't make
        // routable pools, so this is where the Decided encoding is pinned).
        // The second candidate is remote — the byzantion/4.1 attribution pair
        // encodes; the first is local — both fields "".
        let explanation = RouteExplanation {
            residency: 0.25,
            locality: 0.20,
            cost: 0.05,
            throughput: 0.10,
            headroom: 0.15,
            capability: 0.05,
            network_distance: 0.20,
            total: 1.00,
        };
        let decision = RouteDecision {
            resolution: ResolvedKind::Alias("proxenos/large".to_string()),
            preset: PolicyPreset::PreferLargestModel,
            chain: vec![
                RouteCandidate {
                    pool_id: pool_id(1),
                    score: 1.00,
                    explanation,
                    origin: None,
                },
                RouteCandidate {
                    pool_id: pool_id(2),
                    score: 0.50,
                    explanation: RouteExplanation {
                        total: 0.50,
                        ..explanation
                    },
                    origin: Some(RemoteOrigin {
                        device_uuid: "b32a…odin-uuid".to_string(),
                        node_name: "odin".to_string(),
                    }),
                },
            ],
        };
        let p = route_decision_to_proto(&decision);
        assert_eq!(p.resolution.as_ref().unwrap().kind, "alias");
        assert_eq!(p.resolution.as_ref().unwrap().value, "proxenos/large");
        assert_eq!(
            p.preset,
            proto::PolicyPresetProto::PolicyPresetPreferLargestModel as i32
        );
        assert_eq!(p.chain.len(), 2);
        assert_eq!(p.chain[0].pool_id, pool_id(1).to_string());
        assert_eq!(p.chain[0].score, 1.00);
        let e = p.chain[0].explanation.as_ref().unwrap();
        assert_eq!(e.locality, 0.20);
        assert_eq!(e.network_distance, 0.20);
        assert_eq!(e.residency, 0.25);
        assert_eq!(e.total, 1.00);
        assert_eq!(p.chain[0].remote_device_uuid, "");
        assert_eq!(p.chain[0].remote_node_name, "");
        assert_eq!(p.chain[1].explanation.as_ref().unwrap().total, 0.50);
        assert_eq!(p.chain[1].remote_device_uuid, "b32a…odin-uuid");
        assert_eq!(p.chain[1].remote_node_name, "odin");
    }

    /// A zeroed explanation for payload-shape literals.
    fn zero_explanation(total: f64) -> RouteExplanation {
        RouteExplanation {
            residency: 0.0,
            locality: 0.0,
            cost: 0.0,
            throughput: 0.0,
            headroom: 0.0,
            capability: 0.0,
            network_distance: 0.0,
            total,
        }
    }

    #[test]
    fn route_decided_payload_per_outcome() {
        // Decided: records the selected pool, the preset, and the chain count.
        let decided = RouteOutcome::Decided(RouteDecision {
            resolution: ResolvedKind::Alias("proxenos/small".to_string()),
            preset: PolicyPreset::PreferLocal,
            chain: vec![RouteCandidate {
                pool_id: pool_id(7),
                score: 0.9,
                explanation: zero_explanation(0.9),
                origin: None,
            }],
        });
        let pd = route_decided_payload(
            &decided,
            "proxenos/small",
            DEFAULT_SCORER_ID,
            "host-loopback",
        );
        assert_eq!(pd.target, "proxenos/small");
        assert_eq!(pd.resolution, "alias");
        assert_eq!(pd.outcome, "decided");
        assert_eq!(pd.selected_pool_id, pool_id(7).to_string());
        assert_eq!(pd.preset, "prefer_local");
        assert_eq!(pd.candidate_count, 1);
        assert_eq!(pd.scorer, "default_v1");
        // v1.0/7.2: the endpoint's structural attribution rides this field.
        assert_eq!(pd.requestor_context, "host-loopback");
        // byzantion/4.1: a local selection carries empty remote attribution.
        assert_eq!(pd.remote_device_uuid, "");
        assert_eq!(pd.remote_node_name, "");

        // NoEligible: no selected pool, but the preset that was in force IS
        // recorded (the override e2e arm depends on this), and the near-miss
        // count rides candidate_count.
        let no_eligible = RouteOutcome::NoEligible(NoEligiblePool {
            resolution: ResolvedKind::Alias("proxenos/frontier".to_string()),
            preset: PolicyPreset::PreferCheapest,
            near_misses: vec![NearMiss {
                pool_id: pool_id(3),
                eliminated_by: FilterStage::TargetMatch,
            }],
        });
        let pn = route_decided_payload(&no_eligible, "proxenos/frontier", DEFAULT_SCORER_ID, "");
        assert_eq!(pn.outcome, "no_eligible");
        assert!(pn.selected_pool_id.is_empty());
        assert_eq!(pn.preset, "prefer_cheapest");
        assert_eq!(pn.candidate_count, 1);

        // Unresolved: no resolution/preset; scorer still names the installed one.
        let pu = route_decided_payload(&RouteOutcome::Unresolved, "bogus", DEFAULT_SCORER_ID, "");
        assert_eq!(pu.resolution, "unresolved");
        assert_eq!(pu.outcome, "unresolved");
        assert!(pu.preset.is_empty());
        assert_eq!(pu.scorer, "default_v1");
        // Every recorded discriminant is a member of its append-only set.
        for pd in [&pd, &pn, &pu] {
            assert!(ROUTE_OUTCOMES.contains(&pd.outcome.as_str()));
            assert!(ROUTE_RESOLUTIONS.contains(&pd.resolution.as_str()));
        }
    }

    #[test]
    fn route_decided_payload_carries_remote_attribution_of_the_selection() {
        // byzantion/4.1 payload shape: the appended pair mirrors the SELECTED
        // candidate (chain[0]) — a remote runner-up doesn't leak into it, and
        // a remote winner stamps both fields.
        let remote = RemoteOrigin {
            device_uuid: "0d3f-odin-device-uuid".to_string(),
            node_name: "odin".to_string(),
        };
        let remote_first = RouteOutcome::Decided(RouteDecision {
            resolution: ResolvedKind::ExactModel("odin-only-model".to_string()),
            preset: PolicyPreset::PreferLocal,
            chain: vec![
                RouteCandidate {
                    pool_id: pool_id(1),
                    score: 0.9,
                    explanation: zero_explanation(0.9),
                    origin: Some(remote.clone()),
                },
                RouteCandidate {
                    pool_id: pool_id(2),
                    score: 0.5,
                    explanation: zero_explanation(0.5),
                    origin: None,
                },
            ],
        });
        let p = route_decided_payload(&remote_first, "odin-only-model", DEFAULT_SCORER_ID, "");
        assert_eq!(p.remote_device_uuid, "0d3f-odin-device-uuid");
        assert_eq!(p.remote_node_name, "odin");

        // Local winner, remote runner-up: the payload stays local-empty.
        let local_first = RouteOutcome::Decided(RouteDecision {
            resolution: ResolvedKind::Alias("proxenos/default".to_string()),
            preset: PolicyPreset::PreferLocal,
            chain: vec![
                RouteCandidate {
                    pool_id: pool_id(1),
                    score: 0.9,
                    explanation: zero_explanation(0.9),
                    origin: None,
                },
                RouteCandidate {
                    pool_id: pool_id(2),
                    score: 0.5,
                    explanation: zero_explanation(0.5),
                    origin: Some(remote),
                },
            ],
        });
        let p = route_decided_payload(&local_first, "proxenos/default", DEFAULT_SCORER_ID, "");
        assert_eq!(p.remote_device_uuid, "");
        assert_eq!(p.remote_node_name, "");
    }
}
