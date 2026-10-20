// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`SqliteRecipeRegistry`] over a tempdir-backed
//! [`proxenos_store::Store`] (migration `0005`) composed with a real
//! [`SqliteAuditLog`]. No daemon, IPC, or launch — the registry is exercised
//! by calling its methods directly, exactly how the 4.5 dispatch and the
//! 4.3 `recipe_launch` will drive it (the `proxenos-pools` test shape).

use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CredentialOperation, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_proto::audit as audit_proto;
use proxenos_recipes::{
    ApiFlavor, CredentialHandleRef, EndpointConfig, HarnessRecipe, Lifetime, MountRole,
    RecipeEnvEntry, RecipeError, RecipeId, RecipeMount, RecipeRegistry, SqliteRecipeRegistry,
};
use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
use proxenos_store::Store;
use proxenos_types::{CredentialId, SessionId};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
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
    SqliteRecipeRegistry,
    SessionId,
) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    // Operator-attributed audit events carry a session id, and
    // `audit_entries.actor_session` has an FK to `sessions(id)` — so seed a
    // real session (production passes an authenticated one through the
    // kernel).
    let actor = seed_session(store.pool()).await;
    let registry = SqliteRecipeRegistry::new(store.pool().clone(), audit.clone());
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
    .bind("Recipe Fixture")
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
         VALUES (?, ?, ?, 'recipe-fixture', '0.0.0', 'localhost', ?, ?)",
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

fn policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("registry.npmjs.org").unwrap(),
                vec![443],
                vec![Protocol::Https],
            )
            .unwrap(),
            AllowedDestination::new(
                DnsHostPattern::parse("github.com").unwrap(),
                vec![],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap()
}

fn sample_recipe(name: &str) -> HarnessRecipe {
    HarnessRecipe {
        // Deliberately a recognizable non-nil id: the registry must IGNORE
        // it and assign its own.
        id: RecipeId(Uuid::from_u128(0xDEAD_BEEF)),
        name: name.to_string(),
        recipe_version: "1".into(),
        setup_command: Some(vec![
            "npm".into(),
            "install".into(),
            "-g".into(),
            "@anthropic-ai/claude-code".into(),
        ]),
        entrypoint: vec!["claude".into()],
        kind_requested: SandboxKindRequest::Native,
        limits: ResourceLimits {
            memory_bytes: 4 << 30,
            cpu_millicores: 2000,
            pids_max: Some(512),
            wall_time: Duration::from_secs(4 * 60 * 60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mount_spec: vec![
            RecipeMount {
                role: MountRole::Workspace,
                guest_path: PathBuf::from("/workspace"),
                read_write: true,
            },
            RecipeMount {
                role: MountRole::Harness,
                guest_path: PathBuf::from("/harness"),
                read_write: true,
            },
        ],
        network_policy: policy(),
        agent_brokering: false,
        agent_forward_target: None,
        agent_approval: proxenos_capabilities::AgentApproval::Deny,
        credential_handles: vec![CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(0x22)),
            operation: CredentialOperation::EnvInject("GIT_TOKEN".into()),
            env_name: "GIT_TOKEN".into(),
        }],
        endpoint_config: EndpointConfig {
            base_url: "http://127.0.0.1:8080/v1".into(),
            api_flavor: ApiFlavor::Anthropic,
            model_override: Some("Qwen3.6-35B-A3B-OptiQ-4bit".into()),
        },
        lifetime: Lifetime::Session,
        extra_env: vec![RecipeEnvEntry {
            name: "NO_COLOR".into(),
            value: "1".into(),
        }],
        enabled: true,
    }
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

// =============================================================================
// Management round-trips
// =============================================================================

#[tokio::test]
async fn register_then_get_round_trips_and_emits() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let descriptor = sample_recipe("claude-code");
    let id = reg
        .register_recipe(descriptor.clone(), actor)
        .await
        .unwrap();

    // The id is server-assigned; everything else round-trips verbatim.
    assert_ne!(id, descriptor.id, "registry must assign its own id");
    let got = reg.get_recipe(&id).await.unwrap().expect("recipe present");
    assert_eq!(
        got,
        HarnessRecipe {
            id,
            ..descriptor.clone()
        }
    );

    let registered = audit
        .query(AuditQuery {
            event_kind: Some("recipe.registered".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(registered.len(), 1);
    let payload =
        audit_proto::RecipeRegisteredPayload::decode(registered[0].payload.as_slice()).unwrap();
    assert_eq!(payload.recipe_id, id.0.to_string());
    assert_eq!(payload.name, "claude-code");
    assert_eq!(payload.recipe_version, "1");
    // release-readiness T13: the registered revision and its declared kind.
    assert_eq!(
        payload.recipe_content_hash,
        proxenos_recipes::content_hash(&got).unwrap()
    );
    assert_eq!(payload.kind_requested, "native");
}

#[tokio::test]
async fn register_rejects_invalid_descriptor() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let mut bad = sample_recipe("bad");
    bad.entrypoint = vec![];
    let err = reg.register_recipe(bad, actor).await.unwrap_err();
    assert!(matches!(err, RecipeError::InvalidDescriptor(_)), "{err}");
    // Nothing persisted, nothing audited.
    assert!(reg.list_recipes(true).await.unwrap().is_empty());
    assert_eq!(count_kind(&audit, "recipe.registered").await, 0);
}

#[tokio::test]
async fn enabled_name_is_unique_but_disabled_frees_it() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.register_recipe(sample_recipe("claude-code"), actor)
        .await
        .unwrap();

    // A second ENABLED recipe with the same name conflicts.
    let err = reg
        .register_recipe(sample_recipe("claude-code"), actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::Conflict(_)), "{err}");

    // A DISABLED duplicate is fine (the partial unique index covers
    // enabled rows only)...
    let mut disabled = sample_recipe("claude-code");
    disabled.enabled = false;
    reg.register_recipe(disabled, actor).await.unwrap();

    // ...and a different name is fine too.
    reg.register_recipe(sample_recipe("aider"), actor)
        .await
        .unwrap();
    assert_eq!(reg.list_recipes(true).await.unwrap().len(), 3);
}

#[tokio::test]
async fn list_filters_disabled() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.register_recipe(sample_recipe("claude-code"), actor)
        .await
        .unwrap();
    let mut disabled = sample_recipe("staged");
    disabled.enabled = false;
    reg.register_recipe(disabled, actor).await.unwrap();

    let enabled_only = reg.list_recipes(false).await.unwrap();
    assert_eq!(enabled_only.len(), 1);
    assert_eq!(enabled_only[0].name, "claude-code");

    let all = reg.list_recipes(true).await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn remove_deletes_frees_name_and_emits() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let id = reg
        .register_recipe(sample_recipe("claude-code"), actor)
        .await
        .unwrap();
    let final_hash =
        proxenos_recipes::content_hash(&reg.get_recipe(&id).await.unwrap().unwrap()).unwrap();

    reg.remove_recipe(&id, actor).await.unwrap();
    assert!(reg.get_recipe(&id).await.unwrap().is_none());

    let removed = audit
        .query(AuditQuery {
            event_kind: Some("recipe.removed".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(removed.len(), 1);
    let payload = audit_proto::RecipeRemovedPayload::decode(removed[0].payload.as_slice()).unwrap();
    assert_eq!(payload.recipe_id, id.0.to_string());
    assert_eq!(payload.name, "claude-code");
    // release-readiness T13 (R-8): the final revision removed.
    assert_eq!(payload.recipe_content_hash, final_hash);

    // Removal frees the enabled name for re-registration.
    reg.register_recipe(sample_recipe("claude-code"), actor)
        .await
        .unwrap();
}

#[tokio::test]
async fn remove_unknown_is_not_found_and_emits_nothing() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let err = reg
        .remove_recipe(&RecipeId(Uuid::new_v4()), actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::NotFound(_)), "{err}");
    assert_eq!(count_kind(&audit, "recipe.removed").await, 0);
}

#[tokio::test]
async fn get_unknown_is_none() {
    let (_tmp, _store, _audit, reg, _actor) = open_registry().await;
    assert!(
        reg.get_recipe(&RecipeId(Uuid::new_v4()))
            .await
            .unwrap()
            .is_none()
    );
}

// =============================================================================
// gortyn/5.1 P5-1a — the fleet-seat shape rule at the recipe writer doors
// =============================================================================

const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";

/// `sample_recipe` plus one ssh destination — a seat declaration when `host`
/// is in the `.mesh` suffix.
fn recipe_with_ssh(name: &str, host: &str, ports: Vec<u16>) -> HarnessRecipe {
    let mut r = sample_recipe(name);
    r.network_policy.allowed_destinations.push(
        AllowedDestination::new(
            DnsHostPattern::parse(host).unwrap(),
            ports,
            vec![Protocol::Ssh],
        )
        .unwrap(),
    );
    r
}

/// Write `r` the way a pre-rule daemon did: the encoded blob straight into
/// the table, past every writer door (`recipe register --ssh` accepted such
/// rows from gortyn/3.4 until this rule).
async fn insert_pre_rule_row(store: &Store, r: &HarnessRecipe) {
    let blob = proxenos_recipes::codec::encode_recipe(r).unwrap();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO recipes (id, name, enabled, descriptor_blob, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(r.id.0.to_string())
    .bind(&r.name)
    .bind(r.enabled)
    .bind(&blob)
    .bind(&now)
    .bind(&now)
    .execute(store.pool())
    .await
    .unwrap();
}

fn is_shape_refusal(err: &RecipeError) -> bool {
    matches!(
        err,
        RecipeError::Policy(proxenos_capabilities::CapabilityError::InvalidNetworkPolicy(_))
    )
}

/// The listing requirement the rule's placement exists for: a stored row
/// that violates it still gets AND lists — beside an ordinary recipe, so a
/// listing that failed whole on one row would red here.
#[tokio::test]
async fn a_pre_rule_mesh_row_still_gets_and_lists() {
    let (_tmp, store, _audit, reg, actor) = open_registry().await;
    let ordinary = reg
        .register_recipe(sample_recipe("ordinary"), actor)
        .await
        .unwrap();
    let legacy = HarnessRecipe {
        id: RecipeId(Uuid::new_v4()),
        ..recipe_with_ssh("legacy", "*.mesh", vec![])
    };
    insert_pre_rule_row(&store, &legacy).await;

    assert_eq!(
        reg.get_recipe(&legacy.id).await.unwrap(),
        Some(legacy.clone())
    );
    let listed: Vec<RecipeId> = reg
        .list_recipes(true)
        .await
        .expect("one pre-rule row never fails the listing")
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(listed, vec![ordinary, legacy.id]);
}

/// Registration (the CLI's and the app's `RegisterRecipe`) refuses a
/// malformed seat before writing — nothing persisted, nothing audited — and
/// admits a well-formed one.
#[tokio::test]
async fn registration_refuses_a_malformed_seat_before_writing() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    for (host, ports) in [("*.mesh", vec![]), (&*format!("{SEAT}.mesh"), vec![2222])] {
        let err = reg
            .register_recipe(recipe_with_ssh("bad", host, ports), actor)
            .await
            .unwrap_err();
        assert!(is_shape_refusal(&err), "{host}: {err}");
    }
    assert!(reg.list_recipes(true).await.unwrap().is_empty());
    assert_eq!(count_kind(&audit, "recipe.registered").await, 0);

    reg.register_recipe(
        recipe_with_ssh("good", &format!("{SEAT}.mesh"), vec![]),
        actor,
    )
    .await
    .expect("a canonical seat on the default port registers");
}

/// Default seeding goes through the same writer: a malformed seed is an
/// error, never a silent insert.
#[tokio::test]
async fn seeding_refuses_a_malformed_seat() {
    let (_tmp, _store, _audit, reg, _actor) = open_registry().await;
    let err = reg
        .seed_recipes(&[recipe_with_ssh("bad-seed", "*.mesh", vec![])])
        .await
        .unwrap_err();
    assert!(is_shape_refusal(&err), "{err}");
    assert!(reg.list_recipes(true).await.unwrap().is_empty());
}

// =============================================================================
// The guest-path rules (HIGH-1/HIGH-2 of the #459 `/tmp`-lens review)
// =============================================================================

/// One row per rule of `proxenos_sandbox::backend::check_guest_mount_path`,
/// with the fragment its refusal names.
const GUEST_PATH_ROWS: [(&str, &str); 9] = [
    ("/x:/", "':'"),
    ("/x:/usr", "':'"),
    ("/a proxenos.seccomp=off", "whitespace U+0020"),
    ("/a\u{2028}b", "whitespace U+2028"),
    ("/a\0b", "control character U+0000"),
    ("/etc/../tmp", "not in normal form"),
    ("/tmp/", "not in normal form: write it as \"/tmp\""),
    ("/", "guest root"),
    ("/proc/sys", "reserved guest directory /proc"),
];

/// The writer door: a recipe whose mount `guest_path` fails the sandbox
/// crate's guest-path rules is refused at register, naming the escaped path
/// and the rule, with nothing persisted and nothing audited.
#[tokio::test]
async fn register_refuses_a_guest_path_that_would_inject() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    for (guest, needle) in GUEST_PATH_ROWS {
        let mut bad = sample_recipe("bad");
        bad.mount_spec[0].guest_path = guest.into();
        let err = reg.register_recipe(bad, actor).await.unwrap_err();
        assert!(
            matches!(&err, RecipeError::InvalidGuestPath(m)
                if m.contains(needle) && m.contains(&format!("{guest:?}"))),
            "{guest:?}: expected the guest-path refusal naming {needle:?}, got {err}"
        );
    }
    assert!(reg.list_recipes(true).await.unwrap().is_empty());
    assert_eq!(count_kind(&audit, "recipe.registered").await, 0);
}

/// The rules are NOT in `validate()`, which decode runs: a row stored before
/// they existed (written here beneath the writer door, as an older daemon
/// would have) still decodes and lists, and is refused at the launch door,
/// before `recipe_launch` mints anything.
#[tokio::test]
async fn a_stored_pre_rule_guest_path_still_lists_and_is_refused_at_launch() {
    let (_tmp, store, _audit, reg, _actor) = open_registry().await;
    let mut old = sample_recipe("pre-rule");
    old.id = RecipeId(Uuid::new_v4());
    old.mount_spec[0].guest_path = "/x:/".into();
    let blob = proxenos_recipes::codec::encode_recipe(&old).expect("validate() admits it");
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO recipes (id, name, enabled, descriptor_blob, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(old.id.0.to_string())
    .bind(&old.name)
    .bind(old.enabled)
    .bind(blob)
    .bind(&now)
    .bind(&now)
    .execute(store.pool())
    .await
    .unwrap();

    let listed = reg.list_recipes(true).await.unwrap();
    assert_eq!(listed, vec![old.clone()], "the pre-rule row still lists");
    let err = proxenos_recipes::resolve_launch(
        &listed[0],
        &proxenos_recipes::LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, PathBuf::from("/srv/ws")),
                (MountRole::Harness, PathBuf::from("/srv/harness")),
            ],
        },
        |_| proxenos_recipes::MountRealization::HostBind,
    )
    .unwrap_err();
    assert!(
        matches!(&err, RecipeError::InvalidGuestPath(m) if m.contains("\"/x:/\"")),
        "{err}"
    );
}
