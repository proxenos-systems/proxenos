// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Round-trip tests for the Phase 4.2 `SandboxStore`.
//!
//! Covers the PRD acceptance criterion verbatim:
//! > Round-trip sandboxes and modules through the store.
//!
//! Each test creates a fresh `tempfile::TempDir`, opens
//! `proxenos_store::Store` (which applies migrations 0001 and
//! 0002), seeds the identity and capability rows we need to
//! satisfy the `sandboxes` table's FK constraints, and exercises
//! one CRUD path.

use proxenos_capabilities::{
    AllowedDestination, CredentialOperation, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_sandbox::codec::{
    encode_features, encode_limits, encode_network_policy_blob, encode_spec,
};
use proxenos_sandbox::{
    EnvEntry, EnvValue, Mount, NetworkingMode, ResourceLimits, Sandbox, SandboxKind,
    SandboxKindRequest, SandboxRecord, SandboxSpec, SandboxStore, TerminationReason, WasiFeatures,
    WasmModuleRecord,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, HandleId, SandboxId, SessionId, UserId, WasmModuleId};
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixture helpers (mirror proxenos-credentials/tests/store.rs)
// =============================================================================

async fn open_store() -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    // A new folder: on Windows the TempDir itself can be refused (owed t9/79).
    let store = Store::open(tmp.path().join("state")).await.unwrap();
    (tmp, store)
}

async fn seed_identity(pool: &SqlitePool) -> (UserId, SessionId) {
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
    .bind("Fixture User")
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
         VALUES (?, ?, ?, 'fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();

    (UserId(user_id), SessionId(session_id))
}

async fn seed_capability(pool: &SqlitePool, owner: UserId, session: SessionId) -> CapabilityId {
    let cap_id = Uuid::new_v4();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO capabilities (\
            id, parent_id, grant_kind, grant_payload, owner_user, \
            bound_to_task, bound_to_session, issued_by_session, \
            issued_at, expires_at, revoked_at, revoke_reason, label) \
         VALUES (?, NULL, 'sandbox_lifecycle', X'00', ?, NULL, ?, ?, ?, NULL, NULL, NULL, 'fixture-cap')",
    )
    .bind(cap_id.to_string())
    .bind(owner.0.to_string())
    .bind(session.0.to_string())
    .bind(session.0.to_string())
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    CapabilityId(cap_id)
}

fn make_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            memory_bytes: 256 * 1024 * 1024,
            cpu_millicores: 500,
            pids_max: Some(100),
            wall_time: Duration::from_secs(60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mounts: vec![
            Mount::Bind {
                host: PathBuf::from("/etc/resolv.conf"),
                guest: PathBuf::from("/etc/resolv.conf"),
                readonly: true,
            },
            Mount::Tmpfs {
                guest: PathBuf::from("/tmp"),
                size_bytes: 8 * 1024 * 1024,
            },
            Mount::DaemonSocket,
        ],
        env: vec![
            EnvEntry {
                name: "GIT_TERMINAL_PROMPT".into(),
                value: EnvValue::Literal("0".into()),
            },
            EnvEntry {
                name: "GH_TOKEN".into(),
                value: EnvValue::Credential {
                    handle_id: HandleId(Uuid::new_v4()),
                    operation: CredentialOperation::EnvInject("GH_TOKEN".into()),
                },
            },
        ],
        networking: NetworkingMode::DaemonOnly,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "fixture-sandbox".into(),
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: "task-fixture-agent-0".into(),
    }
}

fn make_record(
    owner: UserId,
    session: SessionId,
    cap: CapabilityId,
    spec: &SandboxSpec,
) -> SandboxRecord {
    let sandbox = Sandbox {
        recipe_content_hash: spec.recipe_content_hash.clone(),
        id: SandboxId(Uuid::new_v4()),
        kind: SandboxKind::NativeLinuxVm,
        name: "task-abc-agent-0".into(),
        owner_user: owner,
        owning_task: None,
        created_by_session: session,
        authorizing_capability: cap,
        created_at: OffsetDateTime::now_utc(),
        terminated_at: None,
        termination_reason: None,
        limits: spec.limits,
    };
    SandboxRecord {
        sandbox,
        spec_payload: encode_spec(spec),
        limits_payload: encode_limits(&spec.limits),
        wasm_module_id: None,
        backend_handle: Some("12345".into()),
        effective_cpu_millicores: 500,
        label: spec.label.clone(),
        network_policy_capability_id: None,
        network_policy_blob: encode_network_policy_blob(&spec.networking),
    }
}

// =============================================================================
// network_connections paging (v1.0/3.8)
// =============================================================================

#[tokio::test]
async fn network_events_paging_is_owner_scoped() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let sstore = SandboxStore::new(pool.clone());
    let spec = make_spec();

    // User A: one sandbox, three egress events at distinct timestamps
    // (t0 < t1 < t2) so newest-first ordering is deterministic.
    let (owner_a, session_a) = seed_identity(&pool).await;
    let cap_a = seed_capability(&pool, owner_a, session_a).await;
    let rec_a = make_record(owner_a, session_a, cap_a, &spec);
    let sandbox_a = rec_a.sandbox.id;
    sstore.insert_sandbox(&rec_a).await.unwrap();

    let base = OffsetDateTime::now_utc();
    let ev = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
    for (id, host, secs) in [
        (ev(1), "a-oldest.example", 0),
        (ev(2), "a-middle.example", 1),
        (ev(3), "a-newest.example", 2),
    ] {
        sstore
            .insert_network_connection(
                &id,
                sandbox_a,
                None,
                host,
                443,
                "https",
                "allowed",
                None,
                base + time::Duration::seconds(secs),
            )
            .await
            .unwrap();
    }

    // User B: an independent sandbox + one event, to prove owner-scoping.
    let (owner_b, session_b) = seed_identity(&pool).await;
    let cap_b = seed_capability(&pool, owner_b, session_b).await;
    let rec_b = make_record(owner_b, session_b, cap_b, &spec);
    let sandbox_b = rec_b.sandbox.id;
    sstore.insert_sandbox(&rec_b).await.unwrap();
    let ev_b = "00000000-0000-0000-0000-0000000000ff".to_string();
    sstore
        .insert_network_connection(
            &ev_b,
            sandbox_b,
            None,
            "b-secret.example",
            443,
            "https",
            "allowed",
            None,
            base + time::Duration::seconds(1),
        )
        .await
        .unwrap();

    // A sees only A's three, newest-first (B's event excluded).
    let all = sstore
        .list_recent_network_events(owner_a, None, None, 100)
        .await
        .unwrap();
    assert_eq!(
        all.iter()
            .map(|r| r.destination_host.as_str())
            .collect::<Vec<_>>(),
        vec!["a-newest.example", "a-middle.example", "a-oldest.example"]
    );

    // `limit` caps the page to the newest two.
    let page1 = sstore
        .list_recent_network_events(owner_a, None, None, 2)
        .await
        .unwrap();
    assert_eq!(
        page1
            .iter()
            .map(|r| r.event_id.as_str())
            .collect::<Vec<_>>(),
        vec![ev(3), ev(2)]
    );

    // Paging after the middle event yields the oldest.
    let page2 = sstore
        .list_recent_network_events(owner_a, None, Some(&ev(2)), 100)
        .await
        .unwrap();
    assert_eq!(page2.len(), 1);
    assert_eq!(page2[0].event_id, ev(1));

    // Defense-in-depth (3.8 review nit 1): paging off ANOTHER owner's
    // event_id resolves nothing (the cursor lookup is owner-scoped) and
    // yields an empty page — never B's `started_at` as a boundary into A's
    // rows.
    let cross = sstore
        .list_recent_network_events(owner_a, None, Some(&ev_b), 100)
        .await
        .unwrap();
    assert!(
        cross.is_empty(),
        "foreign cursor must yield an empty page, got {cross:?}"
    );

    // An unknown (never-inserted) cursor is likewise an empty page.
    let unknown = sstore
        .list_recent_network_events(owner_a, None, Some(&Uuid::new_v4().to_string()), 100)
        .await
        .unwrap();
    assert!(unknown.is_empty());
}

// =============================================================================
// Listings in the order of time (owed release-readiness/t13/174)
// =============================================================================

/// Ascending instants of one second whose stored texts differ in length.
const ONE_SECOND: [&str; 4] = [
    "2026-12-24T10:00:05Z",
    "2026-12-24T10:00:05.12Z",
    "2026-12-24T10:00:05.123456Z",
    "2026-12-24T10:00:05.9Z",
];

fn at(text: &str) -> OffsetDateTime {
    OffsetDateTime::parse(text, &Rfc3339).unwrap()
}

/// Sandboxes and modules list in the order in which they were created, also
/// inside one second.
#[tokio::test]
async fn sandboxes_and_modules_list_in_the_order_of_their_time_not_of_its_text() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());
    let spec = make_spec();

    let mut wrong = Vec::new();
    let mut check = |listing: String, listed: Vec<OffsetDateTime>| {
        if listed != ONE_SECOND.map(at) {
            wrong.push((listing, listed));
        }
    };
    for kind in [
        SandboxKind::NativeLinux,
        SandboxKind::NativeLinuxVm,
        SandboxKind::NativeMacOsVm,
        SandboxKind::NativeWindowsVm,
    ] {
        // Newest first, so the order of the rows is not it.
        for text in ONE_SECOND.iter().rev() {
            let mut record = make_record(owner, session, cap, &spec);
            record.sandbox.kind = kind;
            record.sandbox.created_at = at(text);
            sstore.insert_sandbox(&record).await.unwrap();
        }
        let active = match kind {
            SandboxKind::NativeLinux => sstore.list_active_native().await,
            SandboxKind::NativeLinuxVm => sstore.list_active_native_linux_vm().await,
            SandboxKind::NativeMacOsVm => sstore.list_active_native_macos().await,
            _ => sstore.list_active_native_windows().await,
        }
        .unwrap();
        let times = active.iter().map(|r| r.sandbox.created_at);
        check(format!("active {kind:?}"), times.collect());
        if kind == SandboxKind::NativeLinux {
            for all in [true, false] {
                let listed = sstore.list_sandboxes(owner, all).await.unwrap();
                let times = listed.iter().map(|r| r.sandbox.created_at);
                check(format!("sandboxes, terminated too: {all}"), times.collect());
            }
        }
    }
    for text in ONE_SECOND.iter().rev() {
        let mut module = make_module_record(owner, session, text);
        module.loaded_at = at(text);
        sstore.insert_module(&module).await.unwrap();
    }
    for all in [true, false] {
        let listed = sstore.list_modules(owner, all).await.unwrap();
        let times = listed.iter().map(|m| m.loaded_at);
        check(format!("modules, unloaded too: {all}"), times.collect());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Network events page newest first through one second: each page size shows
/// every event once, in order. Two events of the same instant go by their id.
#[tokio::test]
async fn network_events_page_in_the_order_of_their_time_not_of_its_text() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());
    let record = make_record(owner, session, cap, &make_spec());
    sstore.insert_sandbox(&record).await.unwrap();

    // The ids ascend against the time, but for the two of one instant.
    let events = [
        ("e5", ONE_SECOND[0]),
        ("e4", ONE_SECOND[1]),
        ("e2", ONE_SECOND[2]),
        ("e3", ONE_SECOND[2]),
        ("e1", ONE_SECOND[3]),
    ];
    for (id, text) in events {
        sstore
            .insert_network_connection(
                id,
                record.sandbox.id,
                None,
                "example.com",
                443,
                "https",
                "allowed",
                None,
                at(text),
            )
            .await
            .unwrap();
    }
    let newest_first: Vec<&str> = events.iter().rev().map(|(id, _)| *id).collect();
    for size in [100, 1, 2, 3] {
        let mut seen: Vec<String> = Vec::new();
        // One page more than there are events: a repeated row cannot loop on.
        for _ in 0..=events.len() {
            let page = sstore
                .list_recent_network_events(owner, None, seen.last().map(String::as_str), size)
                .await
                .unwrap();
            seen.extend(page.into_iter().map(|row| row.event_id));
        }
        assert_eq!(seen, newest_first, "pages of {size}");
    }
}

// =============================================================================
// Sandbox round-trip
// =============================================================================

#[tokio::test]
async fn sandbox_round_trip() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());

    let mut spec = make_spec();
    spec.wasi_features.env_vars = vec![("WASI_NAME".into(), "a wasi value".into())];
    let record = make_record(owner, session, cap, &spec);

    sstore.insert_sandbox(&record).await.unwrap();

    let got = sstore
        .get_sandbox(record.sandbox.id)
        .await
        .unwrap()
        .expect("inserted sandbox should be retrievable");
    assert_eq!(got.sandbox.id, record.sandbox.id);
    assert_eq!(got.sandbox.kind, SandboxKind::NativeLinuxVm);
    assert_eq!(got.sandbox.owner_user, owner);
    assert_eq!(got.sandbox.created_by_session, session);
    assert_eq!(got.sandbox.authorizing_capability, cap);
    assert_eq!(got.sandbox.terminated_at, None);
    assert_eq!(got.sandbox.termination_reason, None);
    // All of the spec but its literals, neither name nor value.
    let mut expected = spec;
    expected
        .env
        .retain(|e| matches!(e.value, EnvValue::Credential { .. }));
    assert_eq!(expected.env.len(), 1, "the credential entry stays");
    expected.wasi_features.env_vars.clear();
    assert_ne!(record.spec_payload, encode_spec(&expected));
    assert_eq!(got.spec_payload, encode_spec(&expected));
    assert_eq!(got.limits_payload, record.limits_payload);
    assert_eq!(got.backend_handle.as_deref(), Some("12345"));
    assert_eq!(got.effective_cpu_millicores, 500);
    assert_eq!(got.label, "fixture-sandbox");
    assert_eq!(got.sandbox.limits.memory_bytes, 256 * 1024 * 1024);
    // A non-DnsAllowList spec persists NULL network-policy columns.
    assert_eq!(got.network_policy_capability_id, None);
    assert_eq!(got.network_policy_blob, None);
}

/// gortyn/3.2 (PRD decision 9): `Sandbox.recipe_content_hash` is a
/// read-time projection of the spec BLOB's field 11 — a launched
/// sandbox reads its hash back, a raw/legacy one reads empty — with no
/// column of its own.
#[tokio::test]
async fn recipe_hash_is_projected_from_the_spec_payload() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());

    let mut launched = make_spec();
    launched.recipe_content_hash = "a".repeat(64);
    let raw = make_spec();
    assert!(
        raw.recipe_content_hash.is_empty(),
        "fixture: a raw spec carries no hash"
    );
    let launched_record = make_record(owner, session, cap, &launched);
    let raw_record = make_record(owner, session, cap, &raw);
    sstore.insert_sandbox(&launched_record).await.unwrap();
    sstore.insert_sandbox(&raw_record).await.unwrap();

    let got = sstore
        .get_sandbox(launched_record.sandbox.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.sandbox.recipe_content_hash, "a".repeat(64));
    let got = sstore
        .get_sandbox(raw_record.sandbox.id)
        .await
        .unwrap()
        .unwrap();
    assert!(got.sandbox.recipe_content_hash.is_empty());
    let listed = sstore.list_sandboxes(owner, false).await.unwrap();
    let hashes: std::collections::BTreeSet<String> = listed
        .iter()
        .map(|r| r.sandbox.recipe_content_hash.clone())
        .collect();
    assert_eq!(
        hashes,
        ["".to_string(), "a".repeat(64)].into_iter().collect()
    );
}

#[tokio::test]
async fn sandbox_round_trip_network_policy() {
    // v1.0/3.7: a DnsAllowList sandbox persists both migration-0003
    // columns — the authorizing NetworkPolicy capability id and the
    // prost-encoded policy blob.
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());

    let policy = NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("api.github.com").unwrap(),
                vec![443],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap();
    let mut spec = make_spec();
    spec.networking = NetworkingMode::DnsAllowList(policy);

    let mut record = make_record(owner, session, cap, &spec);
    // The FK references capabilities(id); reuse the seeded cap row.
    record.network_policy_capability_id = Some(cap);

    sstore.insert_sandbox(&record).await.unwrap();

    let got = sstore
        .get_sandbox(record.sandbox.id)
        .await
        .unwrap()
        .expect("inserted sandbox should be retrievable");
    assert_eq!(got.network_policy_capability_id, Some(cap));
    assert_eq!(got.network_policy_blob, record.network_policy_blob);
    assert!(
        got.network_policy_blob.is_some(),
        "DnsAllowList spec must persist a non-NULL policy blob"
    );
}

#[tokio::test]
async fn get_unknown_sandbox_returns_none() {
    let (_tmp, store) = open_store().await;
    let sstore = SandboxStore::new(store.pool().clone());
    let got = sstore.get_sandbox(SandboxId(Uuid::new_v4())).await.unwrap();
    assert!(got.is_none());
}

#[tokio::test]
async fn list_sandboxes_filters_terminated() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());

    // Insert two sandboxes; terminate one.
    let spec = make_spec();
    let live = make_record(owner, session, cap, &spec);
    let mut dead = make_record(owner, session, cap, &spec);
    dead.sandbox.id = SandboxId(Uuid::new_v4());
    dead.sandbox.name = "task-dead-agent-0".into();
    sstore.insert_sandbox(&live).await.unwrap();
    sstore.insert_sandbox(&dead).await.unwrap();

    sstore
        .mark_sandbox_terminated(
            dead.sandbox.id,
            OffsetDateTime::now_utc(),
            TerminationReason::Graceful,
        )
        .await
        .unwrap();

    let active = sstore.list_sandboxes(owner, false).await.unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].sandbox.id, live.sandbox.id);

    let all = sstore.list_sandboxes(owner, true).await.unwrap();
    assert_eq!(all.len(), 2);

    let dead_now = sstore.get_sandbox(dead.sandbox.id).await.unwrap().unwrap();
    assert!(dead_now.sandbox.terminated_at.is_some());
    assert_eq!(
        dead_now.sandbox.termination_reason,
        Some(TerminationReason::Graceful)
    );
}

#[tokio::test]
async fn mark_terminated_is_idempotent() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());

    let spec = make_spec();
    let record = make_record(owner, session, cap, &spec);
    sstore.insert_sandbox(&record).await.unwrap();

    let first_when = OffsetDateTime::now_utc();
    sstore
        .mark_sandbox_terminated(
            record.sandbox.id,
            first_when,
            TerminationReason::WallClockExceeded,
        )
        .await
        .unwrap();
    let after_first = sstore
        .get_sandbox(record.sandbox.id)
        .await
        .unwrap()
        .unwrap();

    // Second mark should silently no-op (matches mark_credential_revoked).
    sstore
        .mark_sandbox_terminated(
            record.sandbox.id,
            OffsetDateTime::now_utc() + time::Duration::seconds(60),
            TerminationReason::Killed { signal: 9 },
        )
        .await
        .unwrap();
    let after_second = sstore
        .get_sandbox(record.sandbox.id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        after_first.sandbox.terminated_at,
        after_second.sandbox.terminated_at
    );
    assert_eq!(
        after_second.sandbox.termination_reason,
        Some(TerminationReason::WallClockExceeded)
    );
}

#[tokio::test]
async fn killed_signal_round_trips_through_text_column() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, owner, session).await;
    let sstore = SandboxStore::new(pool.clone());

    let spec = make_spec();
    let record = make_record(owner, session, cap, &spec);
    sstore.insert_sandbox(&record).await.unwrap();

    sstore
        .mark_sandbox_terminated(
            record.sandbox.id,
            OffsetDateTime::now_utc(),
            TerminationReason::Killed { signal: 15 },
        )
        .await
        .unwrap();

    let got = sstore
        .get_sandbox(record.sandbox.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        got.sandbox.termination_reason,
        Some(TerminationReason::Killed { signal: 15 })
    );
}

// =============================================================================
// WASM module round-trip
// =============================================================================

fn make_module_record(owner: UserId, session: SessionId, name: &str) -> WasmModuleRecord {
    let features = WasiFeatures {
        preopened_dirs: vec![(PathBuf::from("/host"), PathBuf::from("/guest"))],
        env_vars: vec![("MODE".into(), "test".into())],
        allow_wasi_threads: false,
        allow_network: false,
        daemon_host_functions: true,
    };
    WasmModuleRecord {
        id: WasmModuleId(Uuid::new_v4()),
        owner_user: owner,
        name: name.into(),
        bytes_hash: [0xAB; 32],
        bytes_size: 4096,
        features_payload: encode_features(&features),
        imports_summary: r#"[{"module":"wasi_snapshot_preview1","name":"fd_write"}]"#.into(),
        exports_summary: r#"[{"name":"_start"}]"#.into(),
        loaded_by_session: session,
        loaded_at: OffsetDateTime::now_utc(),
        unloaded_at: None,
    }
}

#[tokio::test]
async fn wasm_module_round_trip() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let sstore = SandboxStore::new(pool.clone());

    let record = make_module_record(owner, session, "search-agent.wasm");
    sstore.insert_module(&record).await.unwrap();

    let got = sstore.get_module(record.id).await.unwrap().unwrap();
    assert_eq!(got.id, record.id);
    assert_eq!(got.owner_user, owner);
    assert_eq!(got.name, "search-agent.wasm");
    assert_eq!(got.bytes_hash, [0xAB; 32]);
    assert_eq!(got.bytes_size, 4096);
    assert_eq!(got.features_payload, record.features_payload);
    assert!(got.unloaded_at.is_none());
}

#[tokio::test]
async fn duplicate_module_name_under_same_owner_violates_unique() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let sstore = SandboxStore::new(pool.clone());

    let first = make_module_record(owner, session, "shared.wasm");
    sstore.insert_module(&first).await.unwrap();

    let mut second = make_module_record(owner, session, "shared.wasm");
    second.id = WasmModuleId(Uuid::new_v4());
    let err = sstore
        .insert_module(&second)
        .await
        .expect_err("UNIQUE(owner_user, name) should reject");
    assert!(matches!(err, proxenos_sandbox::SandboxError::Storage(_)));
}

#[tokio::test]
async fn list_modules_filters_unloaded() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let sstore = SandboxStore::new(pool.clone());

    let live = make_module_record(owner, session, "live.wasm");
    let dead = make_module_record(owner, session, "dead.wasm");
    sstore.insert_module(&live).await.unwrap();
    sstore.insert_module(&dead).await.unwrap();

    sstore
        .mark_module_unloaded(dead.id, OffsetDateTime::now_utc())
        .await
        .unwrap();

    let active = sstore.list_modules(owner, false).await.unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, live.id);

    let all = sstore.list_modules(owner, true).await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn mark_module_unloaded_is_idempotent() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let (owner, session) = seed_identity(&pool).await;
    let sstore = SandboxStore::new(pool.clone());

    let record = make_module_record(owner, session, "once.wasm");
    sstore.insert_module(&record).await.unwrap();

    let first = OffsetDateTime::now_utc();
    sstore.mark_module_unloaded(record.id, first).await.unwrap();
    let after_first = sstore.get_module(record.id).await.unwrap().unwrap();

    sstore
        .mark_module_unloaded(record.id, first + time::Duration::seconds(60))
        .await
        .unwrap();
    let after_second = sstore.get_module(record.id).await.unwrap().unwrap();

    assert_eq!(after_first.unloaded_at, after_second.unloaded_at);
}
