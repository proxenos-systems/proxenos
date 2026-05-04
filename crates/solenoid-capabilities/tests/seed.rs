//! Integration tests for [`CapabilityEngineImpl::seed_default_templates`].
//!
//! Confirms (1) the Phase 2 template set is inserted on first call,
//! (2) a second call is a no-op, and (3) a future-phase template row
//! pre-existing in the database is left untouched.

use solenoid_audit::{AuditLog, SqliteAuditLog};
use solenoid_capabilities::engine::CapabilityEngineImpl;
use solenoid_capabilities::store::CapabilityStore;
use solenoid_capabilities::{BindingKind, CapabilityGrant, CapabilityTemplate, default_templates};
use solenoid_store::Store;
use solenoid_types::CapabilityTemplateId;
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
async fn first_seed_inserts_phase2_set() {
    let (_tmp, store, engine) = open_engine().await;

    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    let expected = default_templates().len() as u32; // 7
    assert_eq!(inserted, expected, "expected {expected} new rows");

    // Verify the per-role counts persisted.
    let cap_store = CapabilityStore::new(store.pool().clone());
    let owner_templates = cap_store.list_templates_for_role("owner").await.unwrap();
    assert_eq!(owner_templates.len(), 4);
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
async fn pre_existing_future_phase_template_is_left_untouched() {
    let (_tmp, store, engine) = open_engine().await;

    // Insert a synthetic "Phase 9 future" template directly via the
    // store, before the Phase 2 seed runs.
    let cap_store = CapabilityStore::new(store.pool().clone());
    let future_template = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::MemoryRead {
            namespace_prefix: "user/<self>".into(),
        },
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.memory_read.session.".into(),
    };
    cap_store
        .insert_template(
            &future_template,
            /* introduced_in_phase */ 9,
            time::OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();

    // Run the Phase 2 seed.
    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    let expected_phase2 = default_templates().len() as u32;
    assert_eq!(inserted, expected_phase2);

    // The pre-existing future row should still be there, unmodified.
    let owner_templates = cap_store.list_templates_for_role("owner").await.unwrap();
    let memory_reads: Vec<_> = owner_templates
        .iter()
        .filter(|t| matches!(t.grant, CapabilityGrant::MemoryRead { .. }))
        .collect();
    assert_eq!(memory_reads.len(), 1, "future-phase row must survive seed");
    assert_eq!(memory_reads[0].id, future_template.id);
}

#[tokio::test]
async fn collision_detection_uses_payload_bytes_not_label() {
    let (_tmp, store, engine) = open_engine().await;
    let cap_store = CapabilityStore::new(store.pool().clone());

    // Pre-insert a template with the same role/grant/binding as a
    // Phase 2 template but with a different label_prefix. The seeder
    // should treat this as a collision and skip the candidate.
    let same_grant = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "observer".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "different.label.prefix.".into(),
    };
    cap_store
        .insert_template(&same_grant, 2, time::OffsetDateTime::now_utc())
        .await
        .unwrap();

    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .unwrap();
    // Phase 2 set is 7 templates; observer+SystemMetadata+session is
    // already present, so only 6 new rows should land.
    let expected = default_templates().len() as u32 - 1;
    assert_eq!(inserted, expected);

    // Observer still has exactly one template (the pre-existing one).
    let observer = cap_store.list_templates_for_role("observer").await.unwrap();
    assert_eq!(observer.len(), 1);
    assert_eq!(observer[0].id, same_grant.id);
    assert_eq!(observer[0].label_prefix, "different.label.prefix.");
}
