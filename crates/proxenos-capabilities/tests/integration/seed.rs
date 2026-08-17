// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`CapabilityEngineImpl::seed_default_templates`].
//!
//! Confirms (1) the baseline template set is inserted on first call,
//! (2) a second call is a no-op, and (3) a future-version template
//! row pre-existing in the database is left untouched.

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::engine::CapabilityEngineImpl;
use proxenos_capabilities::store::CapabilityStore;
use proxenos_capabilities::{BindingKind, CapabilityGrant, CapabilityTemplate, default_templates};
use proxenos_store::Store;
use proxenos_types::CapabilityTemplateId;
use std::sync::Arc;
use tempfile::TempDir;
use uuid::Uuid;

async fn open_engine() -> (TempDir, Store, CapabilityEngineImpl) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit);
    (tmp, store, engine)
}

#[tokio::test]
async fn first_seed_inserts_baseline_set() {
    let (_tmp, store, engine) = open_engine().await;

    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    let expected = default_templates().len() as u32; // 11 (owner gained RecipeManage at 4.1)
    assert_eq!(inserted, expected, "expected {expected} new rows");

    // Verify the per-role counts persisted.
    let cap_store = CapabilityStore::new(store.pool().clone());
    let owner_templates = cap_store.list_templates_for_role("owner").await.unwrap();
    assert_eq!(owner_templates.len(), 8);
    let operator_templates = cap_store.list_templates_for_role("operator").await.unwrap();
    assert_eq!(operator_templates.len(), 2);
    let observer_templates = cap_store.list_templates_for_role("observer").await.unwrap();
    assert_eq!(observer_templates.len(), 1);
    let agent_admin_templates = cap_store
        .list_templates_for_role("agent_admin")
        .await
        .unwrap();
    assert_eq!(agent_admin_templates.len(), 0);
}

#[tokio::test]
async fn second_seed_is_a_noop() {
    let (_tmp, _store, engine) = open_engine().await;

    let first = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    assert!(first > 0);

    let second = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    assert_eq!(second, 0, "idempotent: second seed inserts nothing");
}

#[tokio::test]
async fn pre_existing_future_version_template_is_left_untouched() {
    let (_tmp, store, engine) = open_engine().await;

    // Insert a synthetic "far-future-version" template directly via
    // the store, before the default seed runs.
    let cap_store = CapabilityStore::new(store.pool().clone());
    let future_template = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::MemoryRead {
            namespace_prefix: "user/<self>".into(),
        },
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.memory_read.session.".into(),
        introduced_in_version: "99.0.0".into(),
    };
    cap_store
        .insert_template(&future_template, time::OffsetDateTime::now_utc())
        .await
        .unwrap();

    // Run the default seed.
    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    let expected_baseline = default_templates().len() as u32;
    assert_eq!(inserted, expected_baseline);

    // The pre-existing future row should still be there, unmodified.
    let owner_templates = cap_store.list_templates_for_role("owner").await.unwrap();
    let memory_reads: Vec<_> = owner_templates
        .iter()
        .filter(|t| matches!(t.grant, CapabilityGrant::MemoryRead { .. }))
        .collect();
    assert_eq!(
        memory_reads.len(),
        1,
        "future-version row must survive seed"
    );
    assert_eq!(memory_reads[0].id, future_template.id);
    assert_eq!(memory_reads[0].introduced_in_version, "99.0.0");
}

#[tokio::test]
async fn collision_detection_uses_payload_bytes_not_label() {
    let (_tmp, store, engine) = open_engine().await;
    let cap_store = CapabilityStore::new(store.pool().clone());

    // Pre-insert a template with the same role/grant/binding as a
    // baseline template but with a different label_prefix. The seeder
    // should treat this as a collision and skip the candidate.
    let same_grant = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "observer".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "different.label.prefix.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store
        .insert_template(&same_grant, time::OffsetDateTime::now_utc())
        .await
        .unwrap();

    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    // Baseline set is N templates; observer+SystemMetadata+session is
    // already present, so only N-1 new rows should land.
    let expected = default_templates().len() as u32 - 1;
    assert_eq!(inserted, expected);

    // Observer still has exactly one template (the pre-existing one).
    let observer = cap_store.list_templates_for_role("observer").await.unwrap();
    assert_eq!(observer.len(), 1);
    assert_eq!(observer[0].id, same_grant.id);
    assert_eq!(observer[0].label_prefix, "different.label.prefix.");
}

#[tokio::test]
async fn same_kind_but_different_payload_is_not_a_collision() {
    // The collision check is `grant_kind_str matches AND encode_grant
    // matches` — this pins the AND: a pre-existing row with the SAME
    // grant_kind but a genuinely DIFFERENT payload (a different
    // MemoryRead namespace) must not suppress the candidate.
    let (_tmp, store, engine) = open_engine().await;
    let cap_store = CapabilityStore::new(store.pool().clone());

    let pre_existing = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::MemoryRead {
            namespace_prefix: "team-a".into(),
        },
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.memory_read.team_a.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store
        .insert_template(&pre_existing, time::OffsetDateTime::now_utc())
        .await
        .unwrap();

    let candidate = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::MemoryRead {
            namespace_prefix: "team-b".into(),
        },
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.memory_read.team_b.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    let inserted = engine
        .seed_default_templates(vec![candidate])
        .await
        .unwrap();
    assert_eq!(
        inserted, 1,
        "same grant_kind but different payload must not collide"
    );
}
