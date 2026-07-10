// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Routing commands (v1.0/8.4) — the alias editor's CRUD (tags
//! 87/88/89) and the dry-run explain view (tag 85), projected to the
//! pane DTOs.
//!
//! Preset and class discriminants round-trip through the canonical
//! `proxenos-routing` conversions (`policy_preset_from_str` /
//! `policy_preset_str` / `proto_to_policy_preset_opt`) — never a
//! second string table. The daemon default preset is deliberately NOT
//! settable here: it is daemon boot configuration
//! (`--route-policy` / `PROXENOS_ROUTE_POLICY`); the operator-editable
//! layer is the alias table, per the phase-6 design.

use crate::daemon::DaemonState;
use crate::types::{
    AppError, DryRunOutcome, NearMissView, RouteAlias, RouteCandidateView, RouteFactors,
};
use proxenos_proto::ipc as proto;
use proxenos_proto::routing as routingproto;
use proxenos_routing::codec::proto_to_policy_preset_opt;
use proxenos_routing::types::{policy_preset_from_str, policy_preset_str};

/// Wire preset (`0` = unset) → discriminant string.
fn preset_opt_str(i: i32) -> Option<String> {
    proto_to_policy_preset_opt(i).map(|p| policy_preset_str(p).to_string())
}

/// Discriminant string → wire preset (`0` = unset / daemon default).
fn preset_opt_i32(s: Option<&str>) -> Result<i32, AppError> {
    match s {
        None => Ok(0),
        Some(s) => {
            let p = policy_preset_from_str(s)
                .map_err(|e| AppError::local("bad_request", format!("unknown preset: {e}")))?;
            Ok(proxenos_routing::codec::policy_preset_to_proto(p) as i32)
        }
    }
}

fn filter_stage_str(i: i32) -> String {
    use routingproto::FilterStageProto as F;
    match F::try_from(i).unwrap_or(F::FilterStageUnspecified) {
        F::FilterStageTargetMatch => "target_match",
        F::FilterStageContextWindow => "context_window",
        F::FilterStageModality => "modality",
        F::FilterStageHostedGate => "hosted_gate",
        F::FilterStageFlavor => "flavor",
        F::FilterStagePeerUnreachable => "peer_unreachable",
        F::FilterStageCapabilityGate => "capability_gate",
        F::FilterStageUnspecified => "unspecified",
    }
    .to_string()
}

fn alias_view(a: &routingproto::RouteAliasProto) -> RouteAlias {
    RouteAlias {
        name: a.name.clone(),
        target_kind: a.target_kind.clone(),
        target_value: a.target_value.clone(),
        policy: preset_opt_str(a.policy),
        allow_hosted: a.allow_hosted,
    }
}

fn resolution_parts(r: Option<&routingproto::ResolutionProto>) -> (String, String) {
    match r {
        Some(r) => (r.kind.clone(), r.value.clone()),
        None => (String::new(), String::new()),
    }
}

fn outcome_view(resp: &proto::RouteDryRunResponse) -> DryRunOutcome {
    use proto::route_dry_run_response::Outcome;
    match &resp.outcome {
        Some(Outcome::Decided(d)) => {
            let (resolution_kind, resolution_value) = resolution_parts(d.resolution.as_ref());
            DryRunOutcome::Decided {
                resolution_kind,
                resolution_value,
                preset: preset_opt_str(d.preset).unwrap_or_default(),
                chain: d
                    .chain
                    .iter()
                    .map(|c| RouteCandidateView {
                        pool_id: c.pool_id.clone(),
                        score: c.score,
                        factors: c.explanation.as_ref().map(|e| RouteFactors {
                            residency: e.residency,
                            locality: e.locality,
                            cost: e.cost,
                            throughput: e.throughput,
                            headroom: e.headroom,
                            capability: e.capability,
                            network_distance: e.network_distance,
                            total: e.total,
                        }),
                    })
                    .collect(),
            }
        }
        Some(Outcome::NoEligible(n)) => {
            let (resolution_kind, resolution_value) = resolution_parts(n.resolution.as_ref());
            DryRunOutcome::NoEligible {
                resolution_kind,
                resolution_value,
                preset: preset_opt_str(n.preset).unwrap_or_default(),
                near_misses: n
                    .near_misses
                    .iter()
                    .map(|m| NearMissView {
                        pool_id: m.pool_id.clone(),
                        eliminated_by: filter_stage_str(m.eliminated_by),
                    })
                    .collect(),
            }
        }
        Some(Outcome::Unresolved(u)) => DryRunOutcome::Unresolved {
            target: u.target.clone(),
        },
        // The daemon always sets exactly one arm; an empty oneof reads
        // as an unresolvable response.
        None => DryRunOutcome::Unresolved {
            target: String::new(),
        },
    }
}

/// The alias table, name-ordered (tag 89).
#[tauri::command]
pub async fn route_aliases_list(
    state: tauri::State<'_, DaemonState>,
) -> Result<Vec<RouteAlias>, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::ListRouteAliases(
            proto::ListRouteAliasesRequest { capability_id },
        ))
        .await?;
    let proto::server_frame::Body::ListRouteAliases(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to ListRouteAliases",
        ));
    };
    Ok(resp.aliases.iter().map(alias_view).collect())
}

/// Create or replace an alias (tag 87 — upsert by name; audited as
/// `route.alias_set`).
#[tauri::command]
pub async fn route_alias_set(
    state: tauri::State<'_, DaemonState>,
    alias: RouteAlias,
) -> Result<(), AppError> {
    let policy = preset_opt_i32(alias.policy.as_deref())?;
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::SetRouteAlias(
            proto::SetRouteAliasRequest {
                capability_id,
                alias: Some(routingproto::RouteAliasProto {
                    name: alias.name,
                    target_kind: alias.target_kind,
                    target_value: alias.target_value,
                    policy,
                    allow_hosted: alias.allow_hosted,
                }),
            },
        ))
        .await?;
    let proto::server_frame::Body::SetRouteAlias(_) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to SetRouteAlias",
        ));
    };
    Ok(())
}

/// Remove an alias (tag 88; audited as `route.alias_removed`). Returns
/// whether it existed.
#[tauri::command]
pub async fn route_alias_remove(
    state: tauri::State<'_, DaemonState>,
    name: String,
) -> Result<bool, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::RemoveRouteAlias(
            proto::RemoveRouteAliasRequest {
                capability_id,
                name,
            },
        ))
        .await?;
    let proto::server_frame::Body::RemoveRouteAlias(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to RemoveRouteAlias",
        ));
    };
    Ok(resp.existed)
}

/// Dry-run the routing engine (tag 85) — the explain view. Always
/// audited daemon-side (`route.decided` with the dry-run attribution),
/// so the feed shows these too.
#[tauri::command]
pub async fn route_dry_run(
    state: tauri::State<'_, DaemonState>,
    target: String,
    allow_hosted: bool,
    min_context: u32,
    required_modality: Option<String>,
    policy_override: Option<String>,
) -> Result<DryRunOutcome, AppError> {
    let modality = match required_modality.as_deref() {
        None => 0,
        Some("text") => proxenos_proto::pools::ModalityProto::ModalityText as i32,
        Some("vision") => proxenos_proto::pools::ModalityProto::ModalityVision as i32,
        Some("audio") => proxenos_proto::pools::ModalityProto::ModalityAudio as i32,
        Some(other) => {
            return Err(AppError::local(
                "bad_request",
                format!("unknown modality {other:?}"),
            ));
        }
    };
    let policy_override = preset_opt_i32(policy_override.as_deref())?;
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::RouteDryRun(
            proto::RouteDryRunRequest {
                capability_id,
                target,
                allow_hosted,
                min_context,
                required_modality: modality,
                policy_override,
            },
        ))
        .await?;
    let proto::server_frame::Body::RouteDryRun(resp) = resp else {
        return Err(AppError::local("io", "unexpected response to RouteDryRun"));
    };
    Ok(outcome_view(&resp))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_round_trips_and_zero_is_daemon_default() {
        assert_eq!(preset_opt_str(0), None);
        for s in [
            "prefer_local",
            "prefer_fastest",
            "prefer_cheapest",
            "prefer_largest_model",
        ] {
            let i = preset_opt_i32(Some(s)).unwrap();
            assert_eq!(preset_opt_str(i).as_deref(), Some(s));
        }
        assert_eq!(preset_opt_i32(None).unwrap(), 0);
        assert!(preset_opt_i32(Some("fastest")).is_err());
    }

    #[test]
    fn dry_run_outcome_maps_all_three_arms() {
        use proto::route_dry_run_response::Outcome;
        let decided = proto::RouteDryRunResponse {
            outcome: Some(Outcome::Decided(routingproto::RouteDecisionProto {
                resolution: Some(routingproto::ResolutionProto {
                    kind: "alias".into(),
                    value: "proxenos/small".into(),
                }),
                preset: 1,
                chain: vec![routingproto::RouteCandidateProto {
                    pool_id: "p1".into(),
                    score: 0.93,
                    explanation: Some(routingproto::RouteExplanationProto {
                        residency: 0.25,
                        locality: 0.2,
                        cost: 0.05,
                        throughput: 0.05,
                        headroom: 0.15,
                        capability: 0.03,
                        network_distance: 0.2,
                        total: 0.93,
                    }),
                    remote_device_uuid: String::new(),
                    remote_node_name: String::new(),
                }],
            })),
        };
        match outcome_view(&decided) {
            DryRunOutcome::Decided { preset, chain, .. } => {
                assert_eq!(preset, "prefer_local");
                assert_eq!(chain.len(), 1);
                assert_eq!(chain[0].factors.unwrap().total, 0.93);
            }
            other => panic!("expected Decided, got {other:?}"),
        }

        let no_eligible = proto::RouteDryRunResponse {
            outcome: Some(Outcome::NoEligible(routingproto::NoEligiblePoolProto {
                resolution: Some(routingproto::ResolutionProto {
                    kind: "alias".into(),
                    value: "proxenos/frontier".into(),
                }),
                preset: 1,
                near_misses: vec![routingproto::NearMissProto {
                    pool_id: "p2".into(),
                    eliminated_by: 1,
                }],
            })),
        };
        match outcome_view(&no_eligible) {
            DryRunOutcome::NoEligible { near_misses, .. } => {
                assert_eq!(near_misses[0].eliminated_by, "target_match");
            }
            other => panic!("expected NoEligible, got {other:?}"),
        }

        let unresolved = proto::RouteDryRunResponse {
            outcome: Some(Outcome::Unresolved(routingproto::UnresolvedProto {
                target: "nope".into(),
            })),
        };
        match outcome_view(&unresolved) {
            DryRunOutcome::Unresolved { target } => assert_eq!(target, "nope"),
            other => panic!("expected Unresolved, got {other:?}"),
        }
    }
}
