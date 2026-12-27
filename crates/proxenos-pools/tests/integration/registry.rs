// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`SqlitePoolRegistry`] over a tempdir-backed
//! [`proxenos_store::Store`] (migration `0004`) composed with a real
//! [`SqliteAuditLog`]. No daemon, IPC, or probe — the registry is exercised by
//! calling its methods directly, exactly how the v1.0/phase-2 probe and 1.5 dispatch
//! will drive it.

use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_pools::{
    Acceleration, BackendConfig, BackendInstanceId, BackendKind, BackendManagement, BatchBehavior,
    CapabilityClass, ConcurrencyProfile, CostVector, Modality, ModelFacts, NodeId, PagingPolicy,
    Pool, PoolError, PoolFilter, PoolId, PoolRegistry, ProbedPool, Reachability, Residency,
    SovereigntyClass, SqlitePoolRegistry, ThroughputSample, TrustClassIsolation,
};
use proxenos_proto::audit as audit_proto;
use proxenos_store::Store;
use proxenos_types::SessionId;
use std::sync::Arc;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures
// =============================================================================

async fn open_registry() -> (
    TempDir,
    Store,
    Arc<dyn AuditLog>,
    SqlitePoolRegistry,
    SessionId,
) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    // Operator-attributed audit events carry a session id, and
    // `audit_entries.actor_session` has an FK to `sessions(id)` — so seed a real
    // session (production passes an authenticated one through the kernel).
    let actor = seed_session(store.pool()).await;
    let registry = SqlitePoolRegistry::new(store.pool().clone(), audit.clone());
    (tmp, store, audit, registry, actor)
}

async fn seed_session(pool: &sqlx::SqlitePool) -> SessionId {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind(format!("user-{}", &user_id.to_string()[..8]))
    .bind("Pool Fixture")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, opened_at, expires_at) \
         VALUES (?, ?, ?, 'pool-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();
    SessionId(session_id)
}

fn sample_config(node: &str) -> BackendConfig {
    BackendConfig {
        node: NodeId::new(node).unwrap(),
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
        credential: None,
        model_filter: vec![],
    }
}

fn sample_probe(
    backend: BackendInstanceId,
    model: &str,
    serving: Option<&str>,
    residency: Residency,
) -> ProbedPool {
    ProbedPool {
        backend_instance: backend,
        model_variant_id: model.to_string(),
        serving_variant: serving.map(str::to_string),
        model_facts: ModelFacts {
            total_params: Some(120_000_000_000),
            active_params: None,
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
        residency,
        effective_throughput: None,
    }
}

async fn event_kinds(audit: &Arc<dyn AuditLog>) -> Vec<String> {
    audit
        .query(AuditQuery::default())
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.event_kind)
        .collect()
}

async fn count_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> usize {
    audit
        .query(AuditQuery {
            event_kind: Some(kind.to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
        .len()
}

/// Parse a `last_probed_at` value as an [`OffsetDateTime`] for ordering
/// comparisons (lexical compare of RFC 3339 strings is wrong across mixed
/// fractional-second precision, so always parse).
fn parse_ts(s: &Option<String>) -> OffsetDateTime {
    OffsetDateTime::parse(s.as_deref().expect("last_probed_at is Some"), &Rfc3339)
        .expect("last_probed_at is valid RFC 3339")
}

// =============================================================================
// Management round-trips
// =============================================================================

#[tokio::test]
async fn register_then_get_round_trips_and_emits() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let id = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();

    let b = reg
        .get_backend(&id)
        .await
        .unwrap()
        .expect("backend present");
    assert_eq!(b.id, id);
    assert_eq!(b.node.as_str(), "local");
    assert_eq!(b.kind, BackendKind::Mlx);
    assert_eq!(b.endpoint_url, "http://127.0.0.1:8080/v1");
    assert_eq!(b.memory_ceiling_bytes, Some(96 << 30));
    // The probe fills these; registration leaves them unset.
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert_eq!(b.last_probed_at, None);

    assert_eq!(count_kind(&audit, "backend.registered").await, 1);
}

#[tokio::test]
async fn upsert_inserts_then_updates_preserving_enabled() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();

    // First sight -> insert -> pool.discovered.
    let pid = reg
        .upsert_pool_from_probe(sample_probe(
            backend,
            "gpt-oss-120b",
            None,
            Residency::Resident,
        ))
        .await
        .unwrap();
    assert!(reg.get_pool(&pid).await.unwrap().unwrap().enabled);

    // Operator disables it.
    reg.set_pool_enablement(&pid, false, actor).await.unwrap();

    // Second sight of the same (backend, model, plain) -> update, NOT a new
    // pool; the operator `enabled = false` is preserved across the probe.
    let pid2 = reg
        .upsert_pool_from_probe(sample_probe(
            backend,
            "gpt-oss-120b",
            None,
            Residency::Evictable,
        ))
        .await
        .unwrap();
    assert_eq!(pid, pid2, "same tuple upserts the same pool");
    let p = reg.get_pool(&pid).await.unwrap().unwrap();
    assert!(
        !p.enabled,
        "operator enabled flag survived the probe update"
    );
    assert_eq!(
        p.residency,
        Residency::Evictable,
        "probe refreshed residency"
    );

    // pool.discovered fired exactly once (insert only).
    assert_eq!(count_kind(&audit, "pool.discovered").await, 1);
}

#[tokio::test]
async fn upsert_preserves_calibrated_throughput_when_probe_carries_none() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let pid = reg
        .upsert_pool_from_probe(sample_probe(
            backend,
            "gpt-oss-120b",
            None,
            Residency::Resident,
        ))
        .await
        .unwrap();

    // The operator calibrates (6.4: trigger_bench -> record_pool_throughput,
    // throughput's only writer).
    let sample = ThroughputSample {
        tok_per_s: 125.0,
        measured_at_concurrency: 1,
    };
    reg.record_pool_throughput(&pid, sample).await.unwrap();

    // The next reconcile pass re-sights the pool. The probe never benches,
    // so its ProbedPool carries None — the calibration must survive.
    // (Live-found at v1.0/8.4: every pass wiped every calibration.)
    reg.upsert_pool_from_probe(sample_probe(
        backend,
        "gpt-oss-120b",
        None,
        Residency::Evictable,
    ))
    .await
    .unwrap();
    let p = reg.get_pool(&pid).await.unwrap().unwrap();
    assert_eq!(
        p.effective_throughput,
        Some(sample),
        "calibrated sample survived a sample-less probe upsert"
    );

    // A probe that DOES carry a sample (a backend exposing its own prior
    // bench) updates it — probe-supplied wins over stored.
    let mut probe = sample_probe(backend, "gpt-oss-120b", None, Residency::Resident);
    probe.effective_throughput = Some(ThroughputSample {
        tok_per_s: 200.0,
        measured_at_concurrency: 2,
    });
    reg.upsert_pool_from_probe(probe).await.unwrap();
    let p = reg.get_pool(&pid).await.unwrap().unwrap();
    assert_eq!(
        p.effective_throughput,
        Some(ThroughputSample {
            tok_per_s: 200.0,
            measured_at_concurrency: 2,
        }),
        "probe-supplied sample replaced the stored one"
    );
}

#[tokio::test]
async fn reachability_emits_only_on_transition() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();

    // Unreachable -> Reachable: a transition.
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();
    // Reachable -> Reachable: a no-op, emits nothing.
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();

    assert_eq!(count_kind(&audit, "backend.reachability_changed").await, 1);
    assert_eq!(
        reg.get_backend(&backend)
            .await
            .unwrap()
            .unwrap()
            .reachability,
        Reachability::Reachable
    );
}

#[tokio::test]
async fn advisory_writes_are_silent_and_keep_blob_and_column_in_sync() {
    let (_tmp, store, audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let pid = reg
        .upsert_pool_from_probe(sample_probe(backend, "m", None, Residency::Resident))
        .await
        .unwrap();
    let before = event_kinds(&audit).await.len();

    reg.set_pool_residency(&pid, Residency::PagedOut)
        .await
        .unwrap();
    reg.record_pool_throughput(
        &pid,
        ThroughputSample {
            tok_per_s: 42.0,
            measured_at_concurrency: 1,
        },
    )
    .await
    .unwrap();

    // Advisory writes emit nothing.
    assert_eq!(event_kinds(&audit).await.len(), before);

    // The blob reflects both writes...
    let p = reg.get_pool(&pid).await.unwrap().unwrap();
    assert_eq!(p.residency, Residency::PagedOut);
    assert_eq!(p.effective_throughput.unwrap().tok_per_s, 42.0);

    // ...and the denormalized residency column agrees with the blob.
    let (col,): (String,) = sqlx::query_as("SELECT residency FROM pools WHERE id = ?")
        .bind(pid.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(col, "paged_out");
}

// =============================================================================
// Probe-write observations (v1.0/phase-2 milestone 2.2)
// =============================================================================

#[tokio::test]
async fn record_backend_probe_stamps_version_ceiling_and_timestamp() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();

    // Registration leaves the probe-owned fields unset; the ceiling is the
    // operator-supplied one.
    let before = reg.get_backend(&backend).await.unwrap().unwrap();
    assert_eq!(before.last_probed_at, None);
    assert_eq!(before.backend_version, None);
    assert_eq!(before.memory_ceiling_bytes, Some(96 << 30));

    // A reachable probe reports a version and a (larger) observed ceiling.
    reg.record_backend_probe(&backend, true, Some("0.4.2".to_string()), Some(107 << 30))
        .await
        .unwrap();

    let after = reg.get_backend(&backend).await.unwrap().unwrap();
    assert_eq!(after.reachability, Reachability::Reachable);
    assert_eq!(after.backend_version.as_deref(), Some("0.4.2"));
    assert_eq!(
        after.memory_ceiling_bytes,
        Some(107 << 30),
        "the observed ceiling overrides the registered one"
    );
    assert!(
        after.last_probed_at.is_some(),
        "the probe stamps last_probed_at"
    );
}

#[tokio::test]
async fn unreachable_probe_keeps_last_known_version_and_ceiling() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();

    // A reachable probe records the facts.
    reg.record_backend_probe(&backend, true, Some("0.4.2".to_string()), Some(107 << 30))
        .await
        .unwrap();

    // A later unreachable probe (None version/ceiling) flips reachability but must
    // NOT clobber the last-known facts.
    reg.record_backend_probe(&backend, false, None, None)
        .await
        .unwrap();

    let b = reg.get_backend(&backend).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert_eq!(
        b.backend_version.as_deref(),
        Some("0.4.2"),
        "version survives an unreachable probe"
    );
    assert_eq!(
        b.memory_ceiling_bytes,
        Some(107 << 30),
        "ceiling survives an unreachable probe"
    );
    assert!(
        b.last_probed_at.is_some(),
        "the unreachable probe still stamps last_probed_at"
    );
}

/// The phase-2 `None`-boundary watch-item, verified for the hosted shape
/// (phase-5 design-notes decision 5): a hosted backend registers with a `None`
/// ceiling, its probe legitimately reports `None` version/ceiling while
/// REACHABLE, and `record_backend_probe`'s leave-intact semantics must
/// preserve `None` = `None` — not invent a value, not error. Confirms the
/// `backends.md` (né `omlx-adapter.md`) watch-item language stands unamended.
#[tokio::test]
async fn reachable_probe_with_none_facts_preserves_hosted_nones() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let mut config = sample_config("local");
    config.kind = BackendKind::Anthropic;
    config.paging_policy = PagingPolicy::Hosted;
    config.endpoint_url = "https://api.anthropic.com".to_string();
    config.memory_ceiling_bytes = None;
    config.sovereignty_default = SovereigntyClass::HostedTrusted;
    let backend = reg.register_backend(config, actor).await.unwrap();

    // A reachable probe that reports no version and no ceiling — the hosted
    // steady state, not a failure.
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();

    let b = reg.get_backend(&backend).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
    assert_eq!(b.backend_version, None, "None stays None while reachable");
    assert_eq!(
        b.memory_ceiling_bytes, None,
        "None stays None while reachable"
    );
    assert!(
        b.last_probed_at.is_some(),
        "the probe still stamps last_probed_at"
    );
}

#[tokio::test]
async fn probe_writes_restamp_last_probed_at() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let pid = reg
        .upsert_pool_from_probe(sample_probe(backend, "m", None, Residency::Resident))
        .await
        .unwrap();
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();

    let pool_t0 = parse_ts(&reg.get_pool(&pid).await.unwrap().unwrap().last_probed_at);
    let backend_t0 = parse_ts(
        &reg.get_backend(&backend)
            .await
            .unwrap()
            .unwrap()
            .last_probed_at,
    );

    // Cross a wall-clock second so even a second-resolution stamp must differ: a
    // *re-stamp* yields a strictly later value, while a (regressed) *preserve*
    // would still equal t0.
    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;

    // The upsert UPDATE branch re-stamps (it must not preserve prev.last_probed_at).
    reg.upsert_pool_from_probe(sample_probe(backend, "m", None, Residency::Evictable))
        .await
        .unwrap();
    assert!(
        parse_ts(&reg.get_pool(&pid).await.unwrap().unwrap().last_probed_at) > pool_t0,
        "upsert update re-stamps last_probed_at"
    );

    reg.set_pool_residency(&pid, Residency::PagedOut)
        .await
        .unwrap();
    assert!(
        parse_ts(&reg.get_pool(&pid).await.unwrap().unwrap().last_probed_at) > pool_t0,
        "set_pool_residency re-stamps last_probed_at"
    );

    reg.record_pool_throughput(
        &pid,
        ThroughputSample {
            tok_per_s: 10.0,
            measured_at_concurrency: 1,
        },
    )
    .await
    .unwrap();
    assert!(
        parse_ts(&reg.get_pool(&pid).await.unwrap().unwrap().last_probed_at) > pool_t0,
        "record_pool_throughput re-stamps last_probed_at"
    );

    // A no-op reachability probe still advances the backend timestamp.
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();
    assert!(
        parse_ts(
            &reg.get_backend(&backend)
                .await
                .unwrap()
                .unwrap()
                .last_probed_at
        ) > backend_t0,
        "record_backend_probe re-stamps last_probed_at even on a no-op reachability write"
    );
}

// =============================================================================
// Read surface
// =============================================================================

#[tokio::test]
async fn list_routable_filters_disabled_unreachable_and_honors_filter() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;

    // A reachable backend on `local`, and an unreachable one on `other`.
    let live = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    reg.record_backend_probe(&live, true, None, None)
        .await
        .unwrap();
    let dead = reg
        .register_backend(sample_config("other"), actor)
        .await
        .unwrap();
    // `dead` stays Unreachable.

    // On the live backend: an enabled resident pool, an enabled paged_out pool,
    // and a disabled pool.
    let resident = reg
        .upsert_pool_from_probe(sample_probe(live, "resident", None, Residency::Resident))
        .await
        .unwrap();
    let paged = reg
        .upsert_pool_from_probe(sample_probe(live, "paged", None, Residency::PagedOut))
        .await
        .unwrap();
    let disabled = reg
        .upsert_pool_from_probe(sample_probe(live, "disabled", None, Residency::Resident))
        .await
        .unwrap();
    reg.set_pool_enablement(&disabled, false, actor)
        .await
        .unwrap();

    // On the dead backend: an enabled resident pool (excluded — unreachable).
    reg.upsert_pool_from_probe(sample_probe(dead, "orphan", None, Residency::Resident))
        .await
        .unwrap();

    let routable: Vec<PoolId> = reg
        .list_routable_pools(PoolFilter::default())
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert!(routable.contains(&resident));
    assert!(routable.contains(&paged), "paged_out is still routable");
    assert!(!routable.contains(&disabled), "disabled excluded");
    assert_eq!(
        routable.len(),
        2,
        "the unreachable-backend pool is excluded"
    );

    // Model filter narrows to one.
    let only_resident = reg
        .list_routable_pools(PoolFilter {
            model_variant_id: Some("resident".to_string()),
            node: None,
        })
        .await
        .unwrap();
    assert_eq!(only_resident.len(), 1);
    assert_eq!(only_resident[0].id, resident);

    // Node filter on `other` yields nothing routable (that backend is down).
    let on_other = reg
        .list_routable_pools(PoolFilter {
            model_variant_id: None,
            node: Some(NodeId::new("other").unwrap()),
        })
        .await
        .unwrap();
    assert!(on_other.is_empty());
}

/// Backends and pools list in the order in which they were created, also inside
/// one second, where the stored texts differ in length (owed
/// release-readiness/t13/174).
#[tokio::test]
async fn backends_and_pools_list_in_the_order_of_their_time_not_of_its_text() {
    let (_tmp, store, _audit, reg, actor) = open_registry().await;
    // Written in the opposite order, so the order of the rows is not it.
    let times = [
        ("2026-12-24T10:00:05.123456Z", "third"),
        ("2026-12-24T10:00:05.12Z", "second"),
        ("2026-12-24T10:00:05Z", "first"),
    ];
    let mut backend = None;
    for (at, name) in times {
        let id = reg
            .register_backend(sample_config(name), actor)
            .await
            .unwrap();
        sqlx::query("UPDATE backend_instances SET created_at = ? WHERE id = ?")
            .bind(at)
            .bind(id.0.to_string())
            .execute(store.pool())
            .await
            .unwrap();
        backend = Some(id);
    }
    let backend = backend.unwrap();
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();
    for (at, model) in times {
        let id = reg
            .upsert_pool_from_probe(sample_probe(backend, model, None, Residency::Resident))
            .await
            .unwrap();
        sqlx::query("UPDATE pools SET created_at = ? WHERE id = ?")
            .bind(at)
            .bind(id.0.to_string())
            .execute(store.pool())
            .await
            .unwrap();
    }

    let models = |pools: Vec<Pool>| -> Vec<String> {
        pools.into_iter().map(|p| p.model_variant_id).collect()
    };
    let listings = [
        (
            "backends",
            reg.list_backends()
                .await
                .unwrap()
                .into_iter()
                .map(|b| b.node.as_str().to_string())
                .collect(),
        ),
        ("all pools", models(reg.list_pools(true).await.unwrap())),
        (
            "enabled pools",
            models(reg.list_pools(false).await.unwrap()),
        ),
        (
            "routable pools",
            models(
                reg.list_routable_pools(PoolFilter::default())
                    .await
                    .unwrap(),
            ),
        ),
    ];
    let wrong: Vec<_> = listings
        .iter()
        .filter(|(_, names)| names != &["first", "second", "third"])
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// =============================================================================
// Removal + cascade
// =============================================================================

#[tokio::test]
async fn remove_backend_cascades_and_emits_one_event() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let p1 = reg
        .upsert_pool_from_probe(sample_probe(backend, "a", None, Residency::Resident))
        .await
        .unwrap();
    let p2 = reg
        .upsert_pool_from_probe(sample_probe(backend, "b", None, Residency::Resident))
        .await
        .unwrap();

    reg.remove_backend(&backend, actor).await.unwrap();

    // Backend and both pools are gone (FK cascade).
    assert!(reg.get_backend(&backend).await.unwrap().is_none());
    assert!(reg.get_pool(&p1).await.unwrap().is_none());
    assert!(reg.get_pool(&p2).await.unwrap().is_none());

    // Exactly one backend.removed, carrying the cascaded-pool count.
    let removed = audit
        .query(AuditQuery {
            event_kind: Some("backend.removed".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(removed.len(), 1);
    let payload =
        audit_proto::BackendRemovedPayload::decode(removed[0].payload.as_slice()).unwrap();
    assert_eq!(payload.pools_removed, 2);
    // No per-pool pool.removed for the cascade.
    assert_eq!(count_kind(&audit, "pool.removed").await, 0);
}

#[tokio::test]
async fn remove_pool_emits_probe_unserved() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let pid = reg
        .upsert_pool_from_probe(sample_probe(backend, "m", None, Residency::Resident))
        .await
        .unwrap();

    reg.remove_pool(&pid).await.unwrap();
    assert!(reg.get_pool(&pid).await.unwrap().is_none());

    let removed = audit
        .query(AuditQuery {
            event_kind: Some("pool.removed".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(removed.len(), 1);
    let payload = audit_proto::PoolRemovedPayload::decode(removed[0].payload.as_slice()).unwrap();
    assert_eq!(payload.reason, "probe_unserved");
}

// =============================================================================
// Class overrides
// =============================================================================

#[tokio::test]
async fn class_override_upsert_clear_and_get() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;

    assert_eq!(reg.get_class_override("gpt-oss-120b").await.unwrap(), None);

    reg.set_class_override("gpt-oss-120b", Some(CapabilityClass::Large), actor)
        .await
        .unwrap();
    assert_eq!(
        reg.get_class_override("gpt-oss-120b").await.unwrap(),
        Some(CapabilityClass::Large)
    );

    // Upsert to a new value.
    reg.set_class_override("gpt-oss-120b", Some(CapabilityClass::Frontier), actor)
        .await
        .unwrap();
    assert_eq!(
        reg.get_class_override("gpt-oss-120b").await.unwrap(),
        Some(CapabilityClass::Frontier)
    );

    // Clear.
    reg.set_class_override("gpt-oss-120b", None, actor)
        .await
        .unwrap();
    assert_eq!(reg.get_class_override("gpt-oss-120b").await.unwrap(), None);

    // Three pool.override_set events; the last carries an empty value (cleared).
    let events = audit
        .query(AuditQuery {
            event_kind: Some("pool.override_set".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(events.len(), 3);
    let first = audit_proto::PoolOverrideSetPayload::decode(events[0].payload.as_slice()).unwrap();
    assert_eq!(first.override_kind, "class");
    assert_eq!(first.value, "large");
    let last = audit_proto::PoolOverrideSetPayload::decode(events[2].payload.as_slice()).unwrap();
    assert_eq!(last.value, "");
}

// =============================================================================
// Error paths
// =============================================================================

#[tokio::test]
async fn missing_rows_yield_none_or_not_found() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let no_backend = BackendInstanceId(Uuid::new_v4());
    let no_pool = PoolId(Uuid::new_v4());

    // Gets return Ok(None).
    assert!(reg.get_backend(&no_backend).await.unwrap().is_none());
    assert!(reg.get_pool(&no_pool).await.unwrap().is_none());

    // Mutations of a missing row are NotFound.
    assert!(matches!(
        reg.record_backend_probe(&no_backend, true, None, None)
            .await,
        Err(PoolError::NotFound(_))
    ));
    assert!(matches!(
        reg.set_pool_residency(&no_pool, Residency::PagedOut).await,
        Err(PoolError::NotFound(_))
    ));
    assert!(matches!(
        reg.remove_pool(&no_pool).await,
        Err(PoolError::NotFound(_))
    ));
    assert!(matches!(
        reg.remove_backend(&no_backend, actor).await,
        Err(PoolError::NotFound(_))
    ));
    // A probe for a non-existent backend is NotFound.
    assert!(matches!(
        reg.upsert_pool_from_probe(sample_probe(no_backend, "m", None, Residency::Resident))
            .await,
        Err(PoolError::NotFound(_))
    ));
}

// =============================================================================
// Migration-level constraint (the '' serving-variant sentinel + UNIQUE)
// =============================================================================

#[tokio::test]
async fn unique_serving_variant_sentinel_bites() {
    let (_tmp, store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();

    // Raw-insert two "plain" pools (serving_variant = '') for the same
    // (backend, model). The '' sentinel (NOT NULL) makes them collide on the
    // UNIQUE; a NULL sentinel would not (SQLite treats NULLs as distinct).
    let insert = |id: String| {
        sqlx::query(
            "INSERT INTO pools \
                (id, backend_instance_id, node_id, model_variant_id, serving_variant, \
                 residency, enabled, descriptor_blob, created_at, updated_at) \
             VALUES (?, ?, 'local', 'm', '', 'resident', 1, ?, ?, ?)",
        )
        .bind(id)
        .bind(backend.to_string())
        .bind(vec![1u8])
        .bind(now.clone())
        .bind(now.clone())
        .execute(store.pool())
    };
    insert(Uuid::new_v4().to_string()).await.unwrap();
    let second = insert(Uuid::new_v4().to_string()).await;
    assert!(
        second.is_err(),
        "the '' sentinel makes the UNIQUE constraint bite"
    );
}

// =============================================================================
// Audit chain
// =============================================================================

#[tokio::test]
async fn audit_chain_stays_valid_and_records_kinds_in_order() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let pid = reg
        .upsert_pool_from_probe(sample_probe(backend, "m", None, Residency::Resident))
        .await
        .unwrap();
    reg.set_pool_enablement(&pid, false, actor).await.unwrap();
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();

    // The log opens with a `genesis` entry (sequence 0); the registry's events
    // follow in emission order.
    let kinds: Vec<String> = event_kinds(&audit)
        .await
        .into_iter()
        .filter(|k| k != "genesis")
        .collect();
    assert_eq!(
        kinds,
        vec![
            "backend.registered",
            "pool.discovered",
            "pool.enablement_changed",
            "backend.reachability_changed",
        ]
    );

    let verification = audit.verify_chain(false).await.unwrap();
    assert!(verification.valid);
    assert_eq!(verification.first_invalid_sequence, None);
}

// =============================================================================
// Serving-variant discrimination (v1.0/1.3 review rider)
// =============================================================================

#[tokio::test]
async fn serving_variant_discriminates_pools_through_the_write_path() {
    // The '' sentinel is proven at the raw-SQL level by
    // `unique_serving_variant_sentinel_bites`; this pins the discriminator
    // through the real upsert path — a plain pool and a serving-variant pool
    // for the same (backend, model) are two distinct, independently routable
    // pools.
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    reg.record_backend_probe(&backend, true, None, None)
        .await
        .unwrap();

    let plain = reg
        .upsert_pool_from_probe(sample_probe(backend, "m", None, Residency::Resident))
        .await
        .unwrap();
    let draft = reg
        .upsert_pool_from_probe(sample_probe(
            backend,
            "m",
            Some("draft"),
            Residency::Resident,
        ))
        .await
        .unwrap();
    assert_ne!(
        plain, draft,
        "the serving variant discriminates the natural key"
    );

    let routable: Vec<PoolId> = reg
        .list_routable_pools(PoolFilter::default())
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert!(routable.contains(&plain));
    assert!(routable.contains(&draft));
    assert_eq!(
        routable.len(),
        2,
        "both variants are independently routable"
    );
}

// =============================================================================
// Register-time hardening (v1.0/1.5): (node, endpoint_url) natural key,
// URL normalization, model_variant_id trim
// =============================================================================

#[tokio::test]
async fn duplicate_endpoint_same_node_conflicts() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    // Same (node, endpoint_url) — the registry's natural key — is rejected:
    // the first live caller of PoolError::Conflict.
    let err = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap_err();
    assert!(matches!(err, PoolError::Conflict(_)), "got {err:?}");
}

#[tokio::test]
async fn same_endpoint_different_node_is_allowed() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    // Same endpoint URL but a different node is a different key — allowed.
    reg.register_backend(sample_config("other"), actor)
        .await
        .unwrap();
    assert_eq!(reg.list_backends().await.unwrap().len(), 2);
}

#[tokio::test]
async fn endpoint_url_is_normalized_and_collides_case_insensitively() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let mut cfg = sample_config("local");
    cfg.endpoint_url = "HTTP://LocalHost:80/v1".to_string();
    let id = reg.register_backend(cfg, actor).await.unwrap();
    // Stored canonical form: lowercased host, scheme-default port dropped.
    let stored = reg.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(stored.endpoint_url, "http://localhost/v1");
    // A differently-spelled but normalize-equal URL on the same node collides.
    let mut dup = sample_config("local");
    dup.endpoint_url = "http://localhost/v1".to_string();
    let err = reg.register_backend(dup, actor).await.unwrap_err();
    assert!(matches!(err, PoolError::Conflict(_)), "got {err:?}");
}

#[tokio::test]
async fn malformed_endpoint_url_is_rejected() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let mut not_a_url = sample_config("local");
    not_a_url.endpoint_url = "not a url".to_string();
    assert!(matches!(
        reg.register_backend(not_a_url, actor).await.unwrap_err(),
        PoolError::InvalidDescriptor(_)
    ));
    let mut bad_scheme = sample_config("local");
    bad_scheme.endpoint_url = "ftp://host/v1".to_string();
    assert!(matches!(
        reg.register_backend(bad_scheme, actor).await.unwrap_err(),
        PoolError::InvalidDescriptor(_)
    ));
}

#[tokio::test]
async fn class_override_rejects_blank_model_variant_id() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    assert!(matches!(
        reg.set_class_override("  ", Some(CapabilityClass::Mid), actor)
            .await
            .unwrap_err(),
        PoolError::InvalidDescriptor(_)
    ));
    assert!(matches!(
        reg.get_class_override("").await.unwrap_err(),
        PoolError::InvalidDescriptor(_)
    ));
}

/// M5/R11 — the calibrate write door. `record_pool_throughput` is throughput's
/// ONLY writer, so it is the one place that has to refuse a non-measurement:
/// `calibrate_pool` (tag 86) hands it the adapter's bench result verbatim, and
/// a JSON `gen_tps` above `f32::MAX` deserializes to `+Inf` under serde's `as`
/// cast. Refused here, the stored descriptor stays a measurement — accepted, it
/// would be re-encoded into the blob and read back by every routing snapshot.
#[tokio::test]
async fn record_pool_throughput_refuses_a_non_finite_sample() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let backend = reg
        .register_backend(sample_config("local"), actor)
        .await
        .unwrap();
    let pid = reg
        .upsert_pool_from_probe(sample_probe(
            backend,
            "gpt-oss-120b",
            None,
            Residency::Resident,
        ))
        .await
        .unwrap();

    let good = ThroughputSample {
        tok_per_s: 125.0,
        measured_at_concurrency: 1,
    };
    reg.record_pool_throughput(&pid, good).await.unwrap();

    for tok_per_s in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        let err = reg
            .record_pool_throughput(
                &pid,
                ThroughputSample {
                    tok_per_s,
                    measured_at_concurrency: 1,
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, PoolError::InvalidDescriptor(_)),
            "tok_per_s = {tok_per_s} must be refused, got {err:?}"
        );
    }

    // The refusals left the last good calibration in place — a poisoned bench
    // costs one calibration, never the stored descriptor.
    assert_eq!(
        reg.get_pool(&pid)
            .await
            .unwrap()
            .unwrap()
            .effective_throughput,
        Some(good)
    );
}
