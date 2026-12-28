// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the routing dispatch handlers (IPC tags 85 +
//! 87–90) over the shared harness — real `SqlitePoolRegistry` +
//! `SqliteRouteAliasRegistry` seams, mirroring `proxenos-daemon`'s
//! `routing_e2e.rs`. The gates are `pools.rs`'s wrappers (covered there);
//! here the work is the alias CRUD, the dry-run outcomes, and the
//! byzantion/4.2 fleet-merge branch nothing else in the repo exercises.

#![cfg(unix)]

use crate::handshake::{
    Harness, HarnessSeams, expect_error, find_seeded_cap, open_session, recv_frame,
};
use proxenos_audit::AuditQuery;
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_proto::routing as routing_proto;
use uuid::Uuid;

fn dry_run_frame(req_id: u64, cap: &str, target: &str, min_context: u32) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RouteDryRun(
            proto::RouteDryRunRequest {
                capability_id: cap.into(),
                target: target.into(),
                allow_hosted: false,
                min_context,
                required_modality: 0,
                policy_override: 0,
            },
        )),
    }
}

fn set_alias_frame(req_id: u64, cap: &str, name: &str, model: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SetRouteAlias(
            proto::SetRouteAliasRequest {
                capability_id: cap.into(),
                alias: Some(routing_proto::RouteAliasProto {
                    name: name.into(),
                    target_kind: "model".into(),
                    target_value: model.into(),
                    policy: 0,
                    allow_hosted: false,
                }),
            },
        )),
    }
}

/// A class-FLOOR alias (the shape of the four seeded `proxenos/*` aliases),
/// as opposed to [`set_alias_frame`]'s exact-model one.
fn set_class_alias_frame(req_id: u64, cap: &str, name: &str, class: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SetRouteAlias(
            proto::SetRouteAliasRequest {
                capability_id: cap.into(),
                alias: Some(routing_proto::RouteAliasProto {
                    name: name.into(),
                    target_kind: "class".into(),
                    target_value: class.into(),
                    policy: 0,
                    allow_hosted: false,
                }),
            },
        )),
    }
}

fn set_class_override_frame(
    req_id: u64,
    cap: &str,
    model: &str,
    class: proxenos_proto::pools::CapabilityClassProto,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id: cap.into(),
                model_variant_id: model.into(),
                clear: false,
                class: class as i32,
            },
        )),
    }
}

async fn dry_run_outcome(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    cap: &str,
    target: &str,
    min_context: u32,
) -> proto::route_dry_run_response::Outcome {
    conn.send(&dry_run_frame(req_id, cap, target, min_context))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::RouteDryRun(r)) => r.outcome.expect("one arm set"),
        other => panic!("expected RouteDryRun, got {other:?}"),
    }
}

/// The registries-absent arm: dry-run needs BOTH registries, the alias CRUD
/// needs the alias one — a plain harness answers `unavailable` by name.
#[tokio::test]
async fn routing_is_unavailable_without_registries() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    conn.send(&dry_run_frame(3, &cap, "anything", 0))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "routing registry not available");

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::ListRouteAliases(
            proto::ListRouteAliasesRequest { capability_id: cap },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "routing registry not available");

    drop(conn);
    h.shutdown().await;
}

/// The alias CRUD: set → get → list → remove (idempotent `existed`), plus a
/// validation refusal through the route-error mapper.
#[tokio::test]
async fn alias_crud_round_trip_and_validation() {
    let h = Harness::start_with_seams(HarnessSeams {
        route_alias_registry: true,
        ..Default::default()
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    conn.send(&set_alias_frame(3, &cap, "fast", "qwen-35b"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SetRouteAlias(_))
    ));

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::GetRouteAlias(
            proto::GetRouteAliasRequest {
                capability_id: cap.clone(),
                name: "fast".into(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetRouteAlias(r)) => {
            assert!(r.present);
            let a = r.alias.expect("present alias carried");
            assert_eq!(a.name, "fast");
            assert_eq!(a.target_kind, "model");
            assert_eq!(a.target_value, "qwen-35b");
        }
        other => panic!("expected GetRouteAlias, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::ListRouteAliases(
            proto::ListRouteAliasesRequest {
                capability_id: cap.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListRouteAliases(r)) => {
            assert_eq!(r.aliases.len(), 1);
            assert_eq!(r.aliases[0].name, "fast");
        }
        other => panic!("expected ListRouteAliases, got {other:?}"),
    }

    let remove = |req_id: u64, cap: String| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RemoveRouteAlias(
            proto::RemoveRouteAliasRequest {
                capability_id: cap,
                name: "fast".into(),
            },
        )),
    };
    conn.send(&remove(6, cap.clone())).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::RemoveRouteAlias(r)) => {
            assert!(r.existed, "the first remove saw the row");
        }
        other => panic!("expected RemoveRouteAlias, got {other:?}"),
    }
    conn.send(&remove(7, cap.clone())).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::RemoveRouteAlias(r)) => {
            assert!(!r.existed, "the second remove is an idempotent no-op");
        }
        other => panic!("expected RemoveRouteAlias, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 8,
        body: Some(proto::client_frame::Body::GetRouteAlias(
            proto::GetRouteAliasRequest {
                capability_id: cap.clone(),
                name: "fast".into(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetRouteAlias(r)) => assert!(!r.present),
        other => panic!("expected GetRouteAlias, got {other:?}"),
    }

    // An invalid alias (empty name) maps through the route-error table.
    conn.send(&set_alias_frame(9, &cap, "", "qwen-35b"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 9, error_codes::BAD_REQUEST).await;
    assert!(
        msg.contains("name"),
        "the validation names the offending field: {msg}"
    );

    drop(conn);
    h.shutdown().await;
}

/// Seed one routable local pool (`model`): register the backend over the
/// wire (the audit append needs a REAL session), then stamp reachability +
/// upsert the pool through the registry's own probe write surface.
async fn seed_routable_pool(
    h: &Harness,
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    cap: &str,
    model: &str,
) {
    use proxenos_pools::codec::backend_config_to_proto;
    use proxenos_pools::{
        Acceleration, BackendConfig, BackendKind, BackendManagement, BatchBehavior,
        ConcurrencyProfile, CostVector, ModelFacts, PagingPolicy, ProbedPool, Residency,
        SovereigntyClass, TrustClassIsolation,
    };
    conn.send(&proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RegisterBackend(
            proto::RegisterBackendRequest {
                capability_id: cap.into(),
                config: Some(backend_config_to_proto(&BackendConfig {
                    node: proxenos_pools::NodeId::local(),
                    kind: BackendKind::Mlx,
                    paging_policy: PagingPolicy::DemandPaged,
                    endpoint_url: "http://127.0.0.1:8080".into(),
                    memory_ceiling_bytes: Some(96 << 30),
                    concurrency_budget: 4,
                    concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 8 },
                    batch_behavior: BatchBehavior::Neutral,
                    sovereignty_default: SovereigntyClass::Local,
                    trust_class_isolation: TrustClassIsolation::Shared,
                    backend_management: BackendManagement::External,
                    credential: None,
                    model_filter: vec![],
                })),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(conn).await;
    let backend_id = match frame.body {
        Some(proto::server_frame::Body::RegisterBackend(r)) => {
            proxenos_types::BackendInstanceId(Uuid::parse_str(&r.backend_id).unwrap())
        }
        other => panic!("expected RegisterBackend, got {other:?}"),
    };
    let registry = h.kernel.pool_registry.as_ref().expect("seamed registry");
    registry
        .record_backend_probe(&backend_id, true, None, None)
        .await
        .unwrap();
    registry
        .upsert_pool_from_probe(ProbedPool {
            backend_instance: backend_id,
            model_variant_id: model.to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: None,
                active_params: None,
                context_window: Some(32_768),
                modality: vec![],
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
        })
        .await
        .unwrap();
}

/// The three dry-run outcomes over one routable pool: a known model
/// decides; an over-sized `min_context` yields no-eligible (a dropped
/// constraint would decide instead); an unknown target is unresolved; and
/// an alias resolves to its model.
#[tokio::test]
async fn dry_run_decides_filters_and_resolves_aliases() {
    let h = Harness::start_with_seams(HarnessSeams {
        pool_registry: true,
        route_alias_registry: true,
        ..Default::default()
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;
    seed_routable_pool(&h, &mut conn, 20, &cap, "m-local").await;

    match dry_run_outcome(&mut conn, 3, &cap, "m-local", 0).await {
        proto::route_dry_run_response::Outcome::Decided(d) => {
            assert!(!d.chain.is_empty(), "a ranked chain came back");
        }
        other => panic!("expected Decided, got {other:?}"),
    }

    match dry_run_outcome(&mut conn, 4, &cap, "m-local", 999_999).await {
        proto::route_dry_run_response::Outcome::NoEligible(_) => {}
        other => panic!("a 999999-token context floor must eliminate the pool: {other:?}"),
    }

    match dry_run_outcome(&mut conn, 5, &cap, "no-such-model", 0).await {
        proto::route_dry_run_response::Outcome::Unresolved(u) => {
            assert_eq!(u.target, "no-such-model");
        }
        other => panic!("expected Unresolved, got {other:?}"),
    }

    conn.send(&set_alias_frame(6, &cap, "fast", "m-local"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SetRouteAlias(_))
    ));
    match dry_run_outcome(&mut conn, 7, &cap, "fast", 0).await {
        proto::route_dry_run_response::Outcome::Decided(_) => {}
        other => panic!("the alias resolves to its model: {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// The dry run has the endpoint's limit on a model name: 4,096 bytes are routed and
/// logged, one more is a `bad_request` without a row, in wide characters too.
#[tokio::test]
async fn dry_run_refuses_a_model_name_over_the_limit() {
    let h = Harness::start_with_seams(HarnessSeams {
        pool_registry: true,
        route_alias_registry: true,
        ..Default::default()
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;
    let rows = async || {
        let query = AuditQuery {
            event_kind: Some("route.decided".into()),
            ..Default::default()
        };
        h.kernel.audit.query(query).await.unwrap().len()
    };

    let longest = "m".repeat(4096);
    match dry_run_outcome(&mut conn, 3, &cap, &longest, 0).await {
        proto::route_dry_run_response::Outcome::Unresolved(u) => assert_eq!(u.target, longest),
        other => panic!("expected Unresolved, got {other:?}"),
    }
    assert_eq!(rows().await, 1);

    for (id, over) in [(4, "m".repeat(4097)), (5, "\u{e9}".repeat(2049))] {
        let over = dry_run_frame(id, &cap, &over, 0);
        conn.send(&over).await.unwrap();
        let msg = expect_error(&mut conn, id, error_codes::BAD_REQUEST).await;
        assert_eq!(msg, "the model name is longer than 4096 bytes");
        assert_eq!(rows().await, 1);
    }

    drop(conn);
    h.shutdown().await;
}

/// byzantion/4.2, the branch nothing else in the repo exercises: with a
/// NON-empty fleet view and `route_merge: true`, a model only a PEER serves
/// becomes routable, and the decision carries the peer's attribution. A
/// deleted merge block leaves the target unresolved.
#[tokio::test]
async fn dry_run_merges_the_fleet_view_when_opted_in() {
    use proxenos_pools::{
        Acceleration, BackendKind, CostVector, CrossNodeBackendView, ModelFacts, PagingPolicy,
        Pool, Reachability, Residency, SovereigntyClass, TrustClassIsolation,
    };
    use std::str::FromStr as _;

    let h = Harness::start_with_seams(HarnessSeams {
        pool_registry: true,
        route_alias_registry: true,
        ..Default::default()
    })
    .await;

    let bid = proxenos_types::BackendInstanceId::from_str("00000000-0000-4000-8000-0000000000aa")
        .unwrap();
    let view = std::sync::Arc::new(proxenos_pools::FleetView::new(
        std::time::Duration::from_secs(30),
    ));
    view.ingest(
        "dev-odin",
        vec![CrossNodeBackendView {
            id: bid,
            node: proxenos_types::NodeId::from_str("odin").unwrap(),
            kind: BackendKind::LmStudio,
            paging_policy: PagingPolicy::DemandPaged,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            reachability: Reachability::Reachable,
            concurrency_budget: 2,
        }],
        vec![Pool {
            id: proxenos_types::PoolId::from_str("00000000-0000-4000-8000-0000000000bb").unwrap(),
            backend_instance: bid,
            node: proxenos_types::NodeId::from_str("odin").unwrap(),
            model_variant_id: "m-remote".to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: None,
                active_params: None,
                context_window: Some(32_768),
                modality: vec![],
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
            residency: Residency::Evictable,
            effective_throughput: None,
            enabled: true,
            last_probed_at: None,
        }],
        Some(12),
        time::OffsetDateTime::now_utc(),
    );
    assert!(
        h.kernel
            .fleet_view
            .set(proxenos_kernel::stoa::FleetViewHandle {
                view,
                route_merge: true,
            })
            .is_ok()
    );

    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    match dry_run_outcome(&mut conn, 3, &cap, "m-remote", 0).await {
        proto::route_dry_run_response::Outcome::Decided(d) => {
            assert!(!d.chain.is_empty());
            assert_eq!(
                d.chain[0].remote_device_uuid, "dev-odin",
                "the merged candidate carries the peer's attribution"
            );
        }
        other => panic!("the merged fleet pool must decide: {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// Repo-correctness hardening R12, the kernel twin of the endpoint's
/// `build_snapshot` fix. `class_overrides` was populated from the LOCAL pool
/// list BEFORE `merge_fleet` appended the peers' pools, so a remote-only model
/// never had an entry — and `derive.rs` documents that `total_params` is `None`
/// for every current adapter, so the facts fallback classifies nothing. With
/// `evaluate_pool`'s `AliasTarget::Class(floor)` arm rejecting `None`
/// unconditionally, the four seeded class aliases could never select a fleet
/// pool from a dry run either.
#[tokio::test]
async fn dry_run_applies_a_class_override_to_a_remote_only_model() {
    use proxenos_pools::{
        Acceleration, BackendKind, CostVector, CrossNodeBackendView, ModelFacts, PagingPolicy,
        Pool, Reachability, Residency, SovereigntyClass, TrustClassIsolation,
    };
    use std::str::FromStr as _;

    let h = Harness::start_with_seams(HarnessSeams {
        pool_registry: true,
        route_alias_registry: true,
        ..Default::default()
    })
    .await;

    let bid = proxenos_types::BackendInstanceId::from_str("00000000-0000-4000-8000-0000000000ac")
        .unwrap();
    let view = std::sync::Arc::new(proxenos_pools::FleetView::new(
        std::time::Duration::from_secs(30),
    ));
    view.ingest(
        "dev-odin",
        vec![CrossNodeBackendView {
            id: bid,
            node: proxenos_types::NodeId::from_str("odin").unwrap(),
            kind: BackendKind::LmStudio,
            paging_policy: PagingPolicy::DemandPaged,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            reachability: Reachability::Reachable,
            concurrency_budget: 2,
        }],
        vec![Pool {
            id: proxenos_types::PoolId::from_str("00000000-0000-4000-8000-0000000000bc").unwrap(),
            backend_instance: bid,
            node: proxenos_types::NodeId::from_str("odin").unwrap(),
            model_variant_id: "m-remote-classed".to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                // The real-world shape: no adapter reports params, so the
                // override table is the ONLY classifier.
                total_params: None,
                active_params: None,
                context_window: Some(32_768),
                modality: vec![],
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
            residency: Residency::Evictable,
            effective_throughput: None,
            enabled: true,
            last_probed_at: None,
        }],
        Some(12),
        time::OffsetDateTime::now_utc(),
    );
    assert!(
        h.kernel
            .fleet_view
            .set(proxenos_kernel::stoa::FleetViewHandle {
                view,
                route_merge: true,
            })
            .is_ok()
    );

    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    // The operator classifies the peer's model, then routes through a class
    // FLOOR — the two halves R12 kept from meeting.
    conn.send(&set_class_override_frame(
        3,
        &cap,
        "m-remote-classed",
        proxenos_proto::pools::CapabilityClassProto::CapabilityClassLarge,
    ))
    .await
    .unwrap();
    assert!(matches!(
        recv_frame(&mut conn).await.body,
        Some(proto::server_frame::Body::SetClassOverride(_))
    ));
    conn.send(&set_class_alias_frame(4, &cap, "big", "large"))
        .await
        .unwrap();
    assert!(matches!(
        recv_frame(&mut conn).await.body,
        Some(proto::server_frame::Body::SetRouteAlias(_))
    ));

    match dry_run_outcome(&mut conn, 5, &cap, "big", 0).await {
        proto::route_dry_run_response::Outcome::Decided(d) => {
            assert!(
                !d.chain.is_empty(),
                "the class floor must admit the classified remote-only model"
            );
            assert_eq!(d.chain[0].remote_device_uuid, "dev-odin");
        }
        other => panic!("a class floor must select the classified remote pool: {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}
