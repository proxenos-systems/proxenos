// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the pool-registry + calibrate dispatch handlers
//! (IPC tags 70–79 + 86) over the shared harness with a REAL
//! `SqlitePoolRegistry` seam and a fake `BackendAdapter` — the in-crate
//! mirror of `proxenos-daemon`'s `pools_e2e.rs`. Pools are created through
//! the registry's own probe write surface (`upsert_pool_from_probe`), never
//! raw-inserted — the pool-registry invariant holds in fixtures too.

#![cfg(unix)]

use crate::handshake::{
    Harness, HarnessSeams, expect_error, find_seeded_cap, open_session, recv_frame,
};
use proxenos_backends::{AdapterError, BackendAdapter, ProbeResult};
use proxenos_credentials::Secret;
use proxenos_kernel::error_codes;
use proxenos_pools::codec::backend_config_to_proto;
use proxenos_pools::{
    Acceleration, BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile,
    CostVector, ModelFacts, PagingPolicy, ProbedPool, Residency, SovereigntyClass,
    ThroughputSample, TrustClassIsolation,
};
use proxenos_proto::ipc as proto;
use proxenos_types::{BackendInstanceId, PoolId};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

// =============================================================================
// The fake adapter (calibrate's seam)
// =============================================================================

/// Answers `trigger_bench` with a fixed sample and records the model asked
/// for. `probe` is never driven by the calibrate path.
struct FakeAdapter {
    kind: BackendKind,
    benches: Mutex<Vec<String>>,
}

// Test double (the recipe_launch.rs FakeSandboxRegistry precedent):
// integration binaries have no cfg(test), so the workspace
// `clippy::unimplemented` warn needs this scoped allow.
#[allow(clippy::unimplemented)]
#[async_trait::async_trait]
impl BackendAdapter for FakeAdapter {
    fn kind(&self) -> BackendKind {
        self.kind
    }

    async fn probe(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        unimplemented!("calibrate never probes")
    }

    async fn trigger_bench(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
        model_variant_id: &str,
    ) -> Result<ThroughputSample, AdapterError> {
        self.benches
            .lock()
            .unwrap()
            .push(model_variant_id.to_string());
        Ok(ThroughputSample {
            tok_per_s: 42.5,
            measured_at_concurrency: 1,
        })
    }
}

// =============================================================================
// Fixtures
// =============================================================================

fn config(kind: BackendKind, endpoint: &str) -> proxenos_proto::pools::BackendConfigProto {
    backend_config_to_proto(&BackendConfig {
        // Dropped by the codec — the handler stamps kernel.node.
        node: proxenos_pools::NodeId::local(),
        kind,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint.to_string(),
        memory_ceiling_bytes: Some(96 << 30),
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 8 },
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter: vec![],
    })
}

fn register_frame(
    req_id: u64,
    cap: &str,
    cfg: proxenos_proto::pools::BackendConfigProto,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RegisterBackend(
            proto::RegisterBackendRequest {
                capability_id: cap.into(),
                config: Some(cfg),
            },
        )),
    }
}

fn probed(backend: BackendInstanceId, model: &str) -> ProbedPool {
    ProbedPool {
        backend_instance: backend,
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
    }
}

/// Register a loopback Mlx backend over the wire, mark it reachable via the
/// registry's own probe stamp, and upsert `models` as pools. Returns
/// (backend_id, pool_ids).
async fn seed_backend_with_pools(
    h: &Harness,
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    cap: &str,
    kind: BackendKind,
    endpoint: &str,
    models: &[&str],
) -> (BackendInstanceId, Vec<PoolId>) {
    conn.send(&register_frame(req_id, cap, config(kind, endpoint)))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    let backend_id = match frame.body {
        Some(proto::server_frame::Body::RegisterBackend(r)) => {
            BackendInstanceId(Uuid::parse_str(&r.backend_id).unwrap())
        }
        other => panic!("expected RegisterBackend, got {other:?}"),
    };
    let registry = h.kernel.pool_registry.as_ref().expect("seamed registry");
    registry
        .record_backend_probe(&backend_id, true, None, None)
        .await
        .unwrap();
    let mut pool_ids = Vec::new();
    for model in models {
        pool_ids.push(
            registry
                .upsert_pool_from_probe(probed(backend_id, model))
                .await
                .unwrap(),
        );
    }
    (backend_id, pool_ids)
}

fn pool_seams() -> HarnessSeams {
    HarnessSeams {
        pool_registry: true,
        ..Default::default()
    }
}

// =============================================================================
// Tests
// =============================================================================

/// The registry-absent arm: the seeded `PoolManage` passes the gate, then
/// the kernel with no pool registry answers `unavailable` by name.
#[tokio::test]
async fn reads_are_unavailable_without_a_registry() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest { capability_id: cap },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "pool registry not available");

    drop(conn);
    h.shutdown().await;
}

/// Both gate wrappers refuse before anything else: an unknown capability id
/// reads `not_found` (opacity), and a held-but-wrong grant is the engine's
/// `permission_denied` — on a read handler and a manage handler alike.
#[tokio::test]
async fn gate_denials_on_read_and_manage_doors() {
    let h = Harness::start_with_seams(pool_seams()).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let unknown = Uuid::new_v4().to_string();
    conn.send(&proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest {
                capability_id: unknown.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    conn.send(&register_frame(
        3,
        &unknown,
        config(BackendKind::Mlx, "http://127.0.0.1:8080"),
    ))
    .await
    .unwrap();
    expect_error(&mut conn, 3, error_codes::NOT_FOUND).await;

    // A held capability of the WRONG grant kind: the engine refuses.
    let wrong = crate::handshake::issue_capability_frame(
        4,
        &proxenos_capabilities::CapabilityGrant::SystemMetadata,
        "session",
        "",
        "wrong-kind",
    );
    conn.send(&wrong).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    let wrong_id = match frame.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
        other => panic!("expected IssueCapability, got {other:?}"),
    };
    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest {
                capability_id: wrong_id,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::PERMISSION_DENIED).await;
    assert_eq!(msg, "requested grant exceeds capability");

    drop(conn);
    h.shutdown().await;
}

/// Register → list → get → remove, plus the two parse/absent refusals — the
/// backend half of the registry surface.
#[tokio::test]
async fn backend_register_list_get_remove_round_trip() {
    let h = Harness::start_with_seams(pool_seams()).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    conn.send(&register_frame(
        3,
        &cap,
        config(BackendKind::Mlx, "http://127.0.0.1:8080"),
    ))
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    let backend_id = match frame.body {
        Some(proto::server_frame::Body::RegisterBackend(r)) => r.backend_id,
        other => panic!("expected RegisterBackend, got {other:?}"),
    };

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest {
                capability_id: cap.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListBackends(r)) => {
            assert_eq!(r.backends.len(), 1);
            assert_eq!(r.backends[0].id, backend_id);
            // The registry canonicalizes the URL (trailing slash).
            assert_eq!(r.backends[0].endpoint_url, "http://127.0.0.1:8080/");
        }
        other => panic!("expected ListBackends, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::GetBackend(
            proto::GetBackendRequest {
                capability_id: cap.clone(),
                backend_id: backend_id.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetBackend(r)) => {
            assert_eq!(r.backend.expect("present").id, backend_id);
        }
        other => panic!("expected GetBackend, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::GetBackend(
            proto::GetBackendRequest {
                capability_id: cap.clone(),
                backend_id: Uuid::new_v4().to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "backend not found");

    conn.send(&proto::ClientFrame {
        request_id: 7,
        body: Some(proto::client_frame::Body::GetBackend(
            proto::GetBackendRequest {
                capability_id: cap.clone(),
                backend_id: "not-a-uuid".into(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "backend_id is not a UUID");

    conn.send(&proto::ClientFrame {
        request_id: 8,
        body: Some(proto::client_frame::Body::RemoveBackend(
            proto::RemoveBackendRequest {
                capability_id: cap.clone(),
                backend_id: backend_id.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::RemoveBackend(_))
    ));

    conn.send(&proto::ClientFrame {
        request_id: 9,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest { capability_id: cap },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListBackends(r)) => assert!(r.backends.is_empty()),
        other => panic!("expected ListBackends, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// ADR 0012: a LOCAL backend with a non-loopback endpoint is refused at
/// registration (the env hatch unset — the shipped posture), through the
/// pool-error mapper, and nothing lands in the registry.
#[tokio::test]
async fn nonlocal_local_backend_is_refused() {
    let h = Harness::start_with_seams(pool_seams()).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    conn.send(&register_frame(
        3,
        &cap,
        config(BackendKind::Mlx, "http://192.168.1.9:8080"),
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(
        msg.contains("endpoint_url must be loopback"),
        "the refusal names the rule: {msg}"
    );

    let registry = h.kernel.pool_registry.as_ref().unwrap();
    assert!(
        registry.list_backends().await.unwrap().is_empty(),
        "the refused registration wrote nothing"
    );

    drop(conn);
    h.shutdown().await;
}

/// Pools: list, get, the enablement axis (routable excludes a disabled
/// pool; the plain list still shows it), the routable filters, and the two
/// pool-side refusals.
#[tokio::test]
async fn pool_reads_enablement_and_routability() {
    let h = Harness::start_with_seams(pool_seams()).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;
    let (_backend, pool_ids) = seed_backend_with_pools(
        &h,
        &mut conn,
        3,
        &cap,
        BackendKind::Mlx,
        "http://127.0.0.1:8080",
        &["model-a", "model-b"],
    )
    .await;

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::ListPools(
            proto::ListPoolsRequest {
                capability_id: cap.clone(),
                include_disabled: false,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListPools(r)) => assert_eq!(r.pools.len(), 2),
        other => panic!("expected ListPools, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::GetPool(proto::GetPoolRequest {
            capability_id: cap.clone(),
            pool_id: pool_ids[0].0.to_string(),
        })),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetPool(r)) => {
            assert_eq!(r.pool.expect("present").model_variant_id, "model-a");
        }
        other => panic!("expected GetPool, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::GetPool(proto::GetPoolRequest {
            capability_id: cap.clone(),
            pool_id: "nope".into(),
        })),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "pool_id is not a UUID");

    // Disable model-a: the routable set shrinks to model-b, the plain list
    // (include_disabled) still shows both.
    conn.send(&proto::ClientFrame {
        request_id: 7,
        body: Some(proto::client_frame::Body::SetPoolEnablement(
            proto::SetPoolEnablementRequest {
                capability_id: cap.clone(),
                pool_id: pool_ids[0].0.to_string(),
                enabled: false,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SetPoolEnablement(_))
    ));

    conn.send(&proto::ClientFrame {
        request_id: 8,
        body: Some(proto::client_frame::Body::ListRoutablePools(
            proto::ListRoutablePoolsRequest {
                capability_id: cap.clone(),
                model_variant_id: String::new(),
                node: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListRoutablePools(r)) => {
            assert_eq!(r.pools.len(), 1);
            assert_eq!(r.pools[0].model_variant_id, "model-b");
        }
        other => panic!("expected ListRoutablePools, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 9,
        body: Some(proto::client_frame::Body::ListPools(
            proto::ListPoolsRequest {
                capability_id: cap.clone(),
                include_disabled: true,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListPools(r)) => assert_eq!(r.pools.len(), 2),
        other => panic!("expected ListPools, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 10,
        body: Some(proto::client_frame::Body::ListRoutablePools(
            proto::ListRoutablePoolsRequest {
                capability_id: cap,
                model_variant_id: String::new(),
                node: "not a valid node name!".into(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 10, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "node is not a valid node name");

    drop(conn);
    h.shutdown().await;
}

/// The class-override explicit-bool encoding: absent → set → present →
/// clear → absent, plus both malformed-encoding refusals.
#[tokio::test]
async fn class_override_set_get_clear_round_trip() {
    let h = Harness::start_with_seams(pool_seams()).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    let get = |req_id: u64, cap: String| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetClassOverride(
            proto::GetClassOverrideRequest {
                capability_id: cap,
                model_variant_id: "some-model".into(),
            },
        )),
    };

    conn.send(&get(3, cap.clone())).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetClassOverride(r)) => {
            assert!(!r.present, "no override yet");
            assert_eq!(r.class, 0);
        }
        other => panic!("expected GetClassOverride, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id: cap.clone(),
                model_variant_id: "some-model".into(),
                clear: false,
                class: 2, // MID
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SetClassOverride(_))
    ));

    conn.send(&get(5, cap.clone())).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetClassOverride(r)) => {
            assert!(r.present);
            assert_eq!(r.class, 2);
        }
        other => panic!("expected GetClassOverride, got {other:?}"),
    }

    // clear=true demands class UNSPECIFIED…
    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id: cap.clone(),
                model_variant_id: "some-model".into(),
                clear: true,
                class: 2,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "clear=true requires class=UNSPECIFIED");

    // …and clear=false demands a valid class.
    conn.send(&proto::ClientFrame {
        request_id: 7,
        body: Some(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id: cap.clone(),
                model_variant_id: "some-model".into(),
                clear: false,
                class: 99,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "clear=false requires a valid capability class");

    conn.send(&proto::ClientFrame {
        request_id: 8,
        body: Some(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id: cap.clone(),
                model_variant_id: "some-model".into(),
                clear: true,
                class: 0,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SetClassOverride(_))
    ));

    conn.send(&get(9, cap)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetClassOverride(r)) => assert!(!r.present),
        other => panic!("expected GetClassOverride, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

fn calibrate_frame(req_id: u64, cap: &str, pool_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::CalibratePool(
            proto::CalibratePoolRequest {
                capability_id: cap.into(),
                pool_id: pool_id.into(),
            },
        )),
    }
}

/// Calibrate: the KIND-matched adapter runs the bench, the sample lands in
/// the response AND on the pool (throughput's only writer stamps it); a
/// pool whose backend kind has no adapter answers `unavailable`; the two
/// request refusals hold.
#[tokio::test]
async fn calibrate_benches_records_and_matches_the_adapter_kind() {
    let fake = Arc::new(FakeAdapter {
        kind: BackendKind::Mlx,
        benches: Mutex::new(Vec::new()),
    });
    // The adapter list holds ONLY the Mlx fake: the LmStudio-backed pool
    // below must answer "no adapter", which discriminates a flipped
    // kind-equality in the adapter finder.
    struct FakeHandle(Arc<FakeAdapter>);
    #[async_trait::async_trait]
    impl BackendAdapter for FakeHandle {
        fn kind(&self) -> BackendKind {
            self.0.kind()
        }
        async fn probe(
            &self,
            url: &str,
            cred: Option<&Secret>,
        ) -> Result<ProbeResult, AdapterError> {
            self.0.probe(url, cred).await
        }
        async fn trigger_bench(
            &self,
            url: &str,
            cred: Option<&Secret>,
            model: &str,
        ) -> Result<ThroughputSample, AdapterError> {
            self.0.trigger_bench(url, cred, model).await
        }
    }
    let h = Harness::start_with_seams(HarnessSeams {
        pool_registry: true,
        backend_adapters: vec![Box::new(FakeHandle(fake.clone()))],
        ..Default::default()
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    let (_mlx, mlx_pools) = seed_backend_with_pools(
        &h,
        &mut conn,
        3,
        &cap,
        BackendKind::Mlx,
        "http://127.0.0.1:8080",
        &["bench-model"],
    )
    .await;

    conn.send(&calibrate_frame(4, &cap, &mlx_pools[0].0.to_string()))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::CalibratePool(r)) => {
            let s = r.sample.expect("sample present");
            assert_eq!(s.tok_per_s, 42.5);
            assert_eq!(s.measured_at_concurrency, 1);
        }
        other => panic!("expected CalibratePool, got {other:?}"),
    }
    assert_eq!(
        *fake.benches.lock().unwrap(),
        vec!["bench-model".to_string()],
        "the bench ran against the pool's model"
    );
    let registry = h.kernel.pool_registry.as_ref().unwrap();
    let pool = registry.get_pool(&mlx_pools[0]).await.unwrap().unwrap();
    let recorded = pool.effective_throughput.expect("throughput recorded");
    assert_eq!(recorded.tok_per_s, 42.5);
    assert!(
        pool.last_probed_at.is_some(),
        "the registry stamped the write"
    );

    // A pool on a backend kind with NO adapter in the set.
    let (_lm, lm_pools) = seed_backend_with_pools(
        &h,
        &mut conn,
        5,
        &cap,
        BackendKind::LmStudio,
        "http://127.0.0.1:1234",
        &["other-model"],
    )
    .await;
    conn.send(&calibrate_frame(6, &cap, &lm_pools[0].0.to_string()))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "no backend adapter for this pool's backend kind");

    conn.send(&calibrate_frame(7, &cap, "not-a-uuid"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "pool_id is not a UUID");

    conn.send(&calibrate_frame(8, &cap, &Uuid::new_v4().to_string()))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 8, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "pool not found");

    drop(conn);
    h.shutdown().await;
}
