// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`SqliteRouteAliasRegistry`] over a tempdir-backed
//! [`proxenos_store::Store`] (migration `0006`) composed with a real
//! [`SqliteAuditLog`]. No daemon, IPC, or engine — the registry is exercised by
//! calling its methods directly, exactly how 6.3's kernel dispatch will drive
//! it. Covers CRUD round-trip, the upsert/insert-if-absent split, seed
//! idempotency, validation, and the `route.alias_*` audit emission.

use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_pools::CapabilityClass;
use proxenos_proto::audit as audit_proto;
use proxenos_routing::{
    AliasTarget, RouteAlias, RouteAliasRegistry, RoutingError, SqliteRouteAliasRegistry,
    default_aliases,
};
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
    SqliteRouteAliasRegistry,
    SessionId,
) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    // audit_entries.actor_session has an FK to sessions(id), so seed a real
    // session (production passes an authenticated one through the kernel).
    let actor = seed_session(store.pool()).await;
    let registry = SqliteRouteAliasRegistry::new(store.pool().clone(), audit.clone());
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
    .bind("Routing Fixture")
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
         VALUES (?, ?, ?, 'routing-fixture', '0.0.0', 'localhost', ?, ?)",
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

fn class_alias(name: &str, class: CapabilityClass) -> RouteAlias {
    RouteAlias {
        name: name.to_string(),
        target: AliasTarget::Class(class),
        policy: None,
        allow_hosted: false,
    }
}

// =============================================================================
// CRUD
// =============================================================================

#[tokio::test]
async fn set_get_list_round_trip() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let a = class_alias("proxenos/mid", CapabilityClass::Mid);

    reg.set_alias(a.clone(), actor).await.unwrap();
    assert_eq!(
        reg.get_alias("proxenos/mid").await.unwrap(),
        Some(a.clone())
    );
    assert_eq!(reg.list_aliases().await.unwrap(), vec![a]);
    assert_eq!(reg.get_alias("absent").await.unwrap(), None);
}

#[tokio::test]
async fn set_alias_upserts_in_place() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.set_alias(class_alias("proxenos/small", CapabilityClass::Small), actor)
        .await
        .unwrap();

    // Re-set the same name with a different target — an upsert, not a second row.
    let updated = RouteAlias {
        name: "proxenos/small".to_string(),
        target: AliasTarget::Model("qwen3-7b".to_string()),
        policy: None,
        allow_hosted: false,
    };
    reg.set_alias(updated.clone(), actor).await.unwrap();

    assert_eq!(reg.list_aliases().await.unwrap().len(), 1);
    assert_eq!(
        reg.get_alias("proxenos/small").await.unwrap(),
        Some(updated)
    );
}

#[tokio::test]
async fn remove_returns_existed_and_is_idempotent() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.set_alias(class_alias("proxenos/large", CapabilityClass::Large), actor)
        .await
        .unwrap();

    assert!(reg.remove_alias("proxenos/large", actor).await.unwrap());
    assert_eq!(reg.get_alias("proxenos/large").await.unwrap(), None);
    // Removing an absent alias is not an error — returns false.
    assert!(!reg.remove_alias("proxenos/large", actor).await.unwrap());
}

// =============================================================================
// Seeding
// =============================================================================

#[tokio::test]
async fn seed_is_idempotent_and_seeds_the_four() {
    let (_tmp, _store, _audit, reg, _actor) = open_registry().await;

    assert_eq!(reg.seed_default_aliases().await.unwrap(), 4);
    // Second call inserts nothing.
    assert_eq!(reg.seed_default_aliases().await.unwrap(), 0);

    let mut listed = reg.list_aliases().await.unwrap();
    let mut expected = default_aliases();
    listed.sort_by(|a, b| a.name.cmp(&b.name));
    expected.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(listed, expected);

    // Spot-check the names + class targets.
    assert_eq!(
        reg.get_alias("proxenos/frontier").await.unwrap(),
        Some(class_alias("proxenos/frontier", CapabilityClass::Frontier))
    );
}

#[tokio::test]
async fn seed_does_not_clobber_an_operator_edit() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;

    // The operator repoints proxenos/small at an exact model before seeding.
    let edited = RouteAlias {
        name: "proxenos/small".to_string(),
        target: AliasTarget::Model("qwen3-1.7b".to_string()),
        policy: None,
        allow_hosted: false,
    };
    reg.set_alias(edited.clone(), actor).await.unwrap();

    // Seeding inserts only the other three; the edit survives.
    assert_eq!(reg.seed_default_aliases().await.unwrap(), 3);
    assert_eq!(reg.get_alias("proxenos/small").await.unwrap(), Some(edited));
}

// =============================================================================
// Validation
// =============================================================================

#[tokio::test]
async fn invalid_aliases_are_rejected() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;

    let empty_name = RouteAlias {
        name: "  ".to_string(),
        target: AliasTarget::Class(CapabilityClass::Small),
        policy: None,
        allow_hosted: false,
    };
    assert!(matches!(
        reg.set_alias(empty_name, actor).await,
        Err(RoutingError::InvalidAlias(_))
    ));

    let empty_model = RouteAlias {
        name: "broken".to_string(),
        target: AliasTarget::Model(String::new()),
        policy: None,
        allow_hosted: false,
    };
    assert!(matches!(
        reg.set_alias(empty_model, actor).await,
        Err(RoutingError::InvalidAlias(_))
    ));

    // Nothing was written.
    assert!(reg.list_aliases().await.unwrap().is_empty());
}

// =============================================================================
// Audit emission
// =============================================================================

#[tokio::test]
async fn mutations_emit_audited_events() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;

    let a = RouteAlias {
        name: "fast-local".to_string(),
        target: AliasTarget::Class(CapabilityClass::Mid),
        policy: Some(proxenos_routing::PolicyPreset::PreferFastest),
        allow_hosted: true,
    };
    reg.set_alias(a, actor).await.unwrap();

    let set_events = audit
        .query(AuditQuery {
            event_kind: Some("route.alias_set".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(set_events.len(), 1);
    assert_eq!(set_events[0].actor_session, Some(actor));
    let payload =
        audit_proto::RouteAliasSetPayload::decode(set_events[0].payload.as_slice()).unwrap();
    assert_eq!(payload.name, "fast-local");
    assert_eq!(payload.target_kind, "class");
    assert_eq!(payload.target_value, "mid");
    assert_eq!(payload.policy, "prefer_fastest");
    assert!(payload.allow_hosted);

    // Removing an absent alias emits nothing; removing a present one emits one.
    assert!(!reg.remove_alias("nope", actor).await.unwrap());
    assert!(reg.remove_alias("fast-local", actor).await.unwrap());
    let rm_events = audit
        .query(AuditQuery {
            event_kind: Some("route.alias_removed".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(rm_events.len(), 1);
    let rm =
        audit_proto::RouteAliasRemovedPayload::decode(rm_events[0].payload.as_slice()).unwrap();
    assert_eq!(rm.name, "fast-local");
}
