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
        kind_requested: SandboxKindRequest::NativeVm,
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
        agent_instructions: None,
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
    assert_eq!(payload.kind_requested, "native_vm");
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

/// A remove whose commit fails is an error: the recipe stays listed, and no
/// `recipe.removed` entry says otherwise. The commit fails here on a deferred
/// foreign key, which SQLite checks only once the delete has run.
#[tokio::test]
async fn a_remove_that_does_not_commit_is_an_error() {
    let (_tmp, store, audit, reg, actor) = open_registry().await;
    let id = reg
        .register_recipe(sample_recipe("claude-code"), actor)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE parent (id INTEGER PRIMARY KEY); \
         CREATE TABLE child (id INTEGER REFERENCES parent (id) DEFERRABLE INITIALLY DEFERRED); \
         CREATE TRIGGER fail_the_commit AFTER DELETE ON recipes \
         BEGIN INSERT INTO child VALUES (1); END;",
    )
    .execute(store.pool())
    .await
    .unwrap();

    let removed = reg.remove_recipe(&id, actor).await;

    assert!(
        matches!(removed, Err(RecipeError::Storage(_))),
        "{removed:?}"
    );
    assert!(reg.get_recipe(&id).await.unwrap().is_some());
    assert_eq!(count_kind(&audit, "recipe.removed").await, 0);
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
    insert_row_at(store, r, OffsetDateTime::now_utc()).await;
}

/// Write `r` straight into the table, as created at `at`.
async fn insert_row_at(store: &Store, r: &HarnessRecipe, at: OffsetDateTime) {
    let blob = proxenos_recipes::codec::encode_recipe(r).unwrap();
    let now = at.format(&Rfc3339).unwrap();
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

/// Two recipes list in the order in which they were created, also inside one
/// second. The stored text has no trailing zeros in its fraction, so its length
/// differs from row to row, and `Z` sorts after every digit (owed
/// release-readiness/t13/174).
#[tokio::test]
async fn recipes_list_in_the_order_of_their_time_not_of_its_text() {
    let mut wrong = Vec::new();
    for (earlier, later) in [
        ("2026-12-24T10:00:05.123456Z", "2026-12-24T10:00:05.123457Z"),
        ("2026-12-24T10:00:05Z", "2026-12-24T10:00:06Z"),
        ("2026-12-24T10:00:05Z", "2026-12-24T10:00:05.9Z"),
        ("2026-12-24T10:00:05.12Z", "2026-12-24T10:00:05.123456Z"),
        ("2026-12-24T10:00:05.12345Z", "2026-12-24T10:00:05.123456Z"),
    ] {
        let (_tmp, store, _audit, reg, _actor) = open_registry().await;
        // The later one is written first, so the order of the rows is not it.
        for (name, at) in [("later", later), ("earlier", earlier)] {
            let recipe = HarnessRecipe {
                id: RecipeId(Uuid::new_v4()),
                ..sample_recipe(name)
            };
            let at = OffsetDateTime::parse(at, &Rfc3339).unwrap();
            insert_row_at(&store, &recipe, at).await;
        }
        for include_disabled in [true, false] {
            let listed = reg.list_recipes(include_disabled).await.unwrap();
            let names: Vec<_> = listed.iter().map(|r| r.name.as_str()).collect();
            if names != ["earlier", "later"] {
                wrong.push(format!(
                    "{earlier} before {later}, {include_disabled}: {names:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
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

/// future/0158's write-door address rule rides the same writers: registration
/// and an in-place update each refuse a `localhost` destination (label-
/// anchored) and a forbidden-address literal before writing, and an update
/// that would add one leaves the stored row as it was.
#[tokio::test]
async fn registration_and_update_refuse_localhost_and_forbidden_literals() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    for host in ["localhost", "app.localhost", "*.localhost", "127.0.0.1"] {
        let err = reg
            .register_recipe(recipe_with_ssh("bad", host, vec![22]), actor)
            .await
            .unwrap_err();
        assert!(is_shape_refusal(&err), "{host}: {err}");
    }
    assert!(reg.list_recipes(true).await.unwrap().is_empty());
    assert_eq!(count_kind(&audit, "recipe.registered").await, 0);

    // The anchor: a label merely ending in the word is an ordinary name.
    reg.register_recipe(recipe_with_ssh("ok", "mylocalhost", vec![22]), actor)
        .await
        .expect("`mylocalhost` registers");
    let stored = reg.list_recipes(true).await.unwrap().remove(0);
    let stored_hash = proxenos_recipes::content_hash(&stored).unwrap();
    let mut next = stored.clone();
    next.network_policy.allowed_destinations.push(
        AllowedDestination::new(
            DnsHostPattern::parse("localhost").unwrap(),
            vec![22],
            vec![Protocol::Ssh],
        )
        .unwrap(),
    );
    let err = reg
        .update_recipe(next, &stored_hash, actor)
        .await
        .unwrap_err();
    assert!(is_shape_refusal(&err), "{err}");
    assert_eq!(reg.get_recipe(&stored.id).await.unwrap().unwrap(), stored);
}

/// An in-place update of a recipe that already holds a legacy `localhost`
/// row (registered before future/0158) keeps that row: an edit elsewhere
/// succeeds, and the row still lists (the floor refuses it at dial). An update
/// that would ADD such a row is refused (above).
#[tokio::test]
async fn an_update_keeps_a_legacy_localhost_row_it_does_not_touch() {
    let (_tmp, store, _audit, reg, actor) = open_registry().await;
    let legacy = HarnessRecipe {
        id: RecipeId(Uuid::new_v4()),
        ..recipe_with_ssh("legacy-localhost", "localhost", vec![2222])
    };
    insert_pre_rule_row(&store, &legacy).await;
    let stored = reg.get_recipe(&legacy.id).await.unwrap().unwrap();
    let stored_hash = proxenos_recipes::content_hash(&stored).unwrap();
    let mut next = stored.clone();
    next.name = "legacy-localhost-renamed".into();
    reg.update_recipe(next.clone(), &stored_hash, actor)
        .await
        .expect("an edit elsewhere keeps the untouched legacy row");
    assert_eq!(reg.get_recipe(&legacy.id).await.unwrap(), Some(next));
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
            harness_image: None,
        },
        |_| proxenos_recipes::MountRealization::HostBind,
    )
    .unwrap_err();
    assert!(
        matches!(&err, RecipeError::InvalidGuestPath(m) if m.contains("\"/x:/\"")),
        "{err}"
    );
}

// =============================================================================
// release-readiness T13 (0268) — the in-place update door
// =============================================================================

async fn registered(reg: &SqliteRecipeRegistry, actor: SessionId, name: &str) -> HarnessRecipe {
    let id = reg
        .register_recipe(sample_recipe(name), actor)
        .await
        .unwrap();
    reg.get_recipe(&id).await.unwrap().unwrap()
}

async fn updated_rows(audit: &Arc<dyn AuditLog>) -> Vec<audit_proto::RecipeUpdatedPayload> {
    audit
        .query(AuditQuery {
            event_kind: Some("recipe.updated".to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
        .iter()
        .map(|e| audit_proto::RecipeUpdatedPayload::decode(e.payload.as_slice()).unwrap())
        .collect()
}

/// A recipe that an earlier version stored with a kind that no longer exists (the
/// container's, ADR 0039) hides no other: it is listed and opened with its number,
/// can be changed to a kind that exists, and can be removed. No door writes one.
#[tokio::test]
async fn a_stored_recipe_whose_kind_does_not_exist_hides_no_other() {
    let (_tmp, store, _audit, reg, actor) = open_registry().await;
    let mut ids = Vec::new();
    for name in ["one", "old", "older", "two"] {
        ids.push(registered(&reg, actor, name).await);
    }
    let [one, mut old, mut older, two] = ids.try_into().unwrap();
    for recipe in [&mut old, &mut older] {
        recipe.kind_requested = SandboxKindRequest::Unknown(1);
        sqlx::query("UPDATE recipes SET descriptor_blob = ? WHERE id = ?")
            .bind(proxenos_recipes::codec::encode_recipe(recipe).unwrap())
            .bind(recipe.id.0.to_string())
            .execute(store.pool())
            .await
            .unwrap();
    }
    let all = [one, old.clone(), older.clone(), two];
    assert_eq!(reg.list_recipes(true).await.unwrap(), all);
    assert_eq!(reg.get_recipe(&old.id).await.unwrap(), Some(old.clone()));

    let refused = |r: Result<String, RecipeError>| {
        assert!(
            matches!(&r, Err(RecipeError::InvalidEncoding(m)) if *m == "unknown sandbox kind"),
            "{r:?}"
        );
    };
    for number in [1, 99] {
        let mut new = sample_recipe("new");
        new.kind_requested = SandboxKindRequest::Unknown(number);
        refused(
            reg.register_recipe(new, actor)
                .await
                .map(|id| id.0.to_string()),
        );
        let mut changed = old.clone();
        changed.name = "renamed".into();
        changed.kind_requested = SandboxKindRequest::Unknown(number);
        let hash = proxenos_recipes::content_hash(&old).unwrap();
        refused(reg.update_recipe(changed, &hash, actor).await);
    }
    assert_eq!(
        reg.list_recipes(true).await.unwrap(),
        all,
        "nothing was written"
    );

    let hash = proxenos_recipes::content_hash(&old).unwrap();
    old.kind_requested = SandboxKindRequest::NativeVm;
    reg.update_recipe(old.clone(), &hash, actor).await.unwrap();
    reg.remove_recipe(&older.id, actor).await.unwrap();
    assert_eq!(reg.get_recipe(&old.id).await.unwrap(), Some(old));
    assert_eq!(reg.get_recipe(&older.id).await.unwrap(), None);
}

#[tokio::test]
async fn an_update_keeps_the_id_and_records_the_diff() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let loaded = registered(&reg, actor, "cc").await;
    let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();
    let mut next = loaded.clone();
    next.kind_requested = SandboxKindRequest::Wasm;
    next.name = "cc2".into();

    let new_hash = reg
        .update_recipe(next.clone(), &loaded_hash, actor)
        .await
        .unwrap();

    // Same id, the new descriptor, the returned hash is the stored one's.
    let got = reg.get_recipe(&loaded.id).await.unwrap().unwrap();
    assert_eq!(got, next);
    assert_eq!(new_hash, proxenos_recipes::content_hash(&got).unwrap());
    assert_eq!(reg.list_recipes(true).await.unwrap().len(), 1);
    // No remove/register pair: the trace is ONE recipe.updated row.
    assert_eq!(count_kind(&audit, "recipe.removed").await, 0);
    assert_eq!(count_kind(&audit, "recipe.registered").await, 1);
    let rows = updated_rows(&audit).await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.recipe_id, loaded.id.0.to_string());
    assert_eq!(row.name, "cc2");
    assert_eq!(row.prior_content_hash, loaded_hash);
    assert_eq!(row.recipe_content_hash, new_hash);
    assert_eq!(row.changed_fields, vec!["kind_requested", "name"]);
    assert_eq!(row.changes[0].field, "kind_requested");
    assert_eq!(row.changes[0].old_value, "native_vm");
    assert_eq!(row.changes[0].new_value, "wasm");
    assert_eq!(row.changes[1].old_value, "cc");
    assert_eq!(row.changes[1].new_value, "cc2");
}

#[tokio::test]
async fn a_toggle_is_an_update_with_a_new_revision() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let loaded = registered(&reg, actor, "cc").await;
    let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();
    let mut off = loaded.clone();
    off.enabled = false;
    let off_hash = reg.update_recipe(off, &loaded_hash, actor).await.unwrap();
    assert_ne!(off_hash, loaded_hash, "enabled is part of the revision");
    let got = reg.get_recipe(&loaded.id).await.unwrap().unwrap();
    assert!(!got.enabled);
    assert_eq!(reg.list_recipes(false).await.unwrap().len(), 0);
    let rows = updated_rows(&audit).await;
    assert_eq!(rows[0].changed_fields, vec!["enabled"]);
}

#[tokio::test]
async fn a_stale_load_is_refused_with_no_write() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let loaded = registered(&reg, actor, "cc").await;
    let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();
    // Another session disables it after this caller loaded it.
    let mut other = loaded.clone();
    other.enabled = false;
    reg.update_recipe(other.clone(), &loaded_hash, actor)
        .await
        .unwrap();
    // This caller's save from the stale load (an unrelated edit, enabled
    // still true) must not silently re-enable it.
    let mut stale = loaded.clone();
    stale.recipe_version = "2".into();
    let err = reg
        .update_recipe(stale, &loaded_hash, actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::Stale(_)), "{err}");
    assert_eq!(reg.get_recipe(&loaded.id).await.unwrap().unwrap(), other);
    assert_eq!(updated_rows(&audit).await.len(), 1);
    // An empty token never matches.
    let err = reg
        .update_recipe(loaded.clone(), "", actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::Stale(_)), "{err}");
}

/// A client whose decode DROPPED a field it does not know (prost keeps no
/// unknown fields) computes another hash and cannot write back the
/// descriptor it saw — so a version-skewed client never silently resets a
/// field (design §3.1). The field is 100, far above any that `recipes.proto` uses.
#[tokio::test]
async fn a_client_that_dropped_an_unknown_field_cannot_update() {
    let (_tmp, store, audit, reg, actor) = open_registry().await;
    let loaded = registered(&reg, actor, "cc").await;
    // A newer writer's field 100 (varint, value 2), appended to the stored row.
    let mut blob: Vec<u8> = sqlx::query_scalar("SELECT descriptor_blob FROM recipes WHERE id = ?")
        .bind(loaded.id.0.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap();
    blob.extend_from_slice(&[0xA0, 0x06, 0x02]);
    sqlx::query("UPDATE recipes SET descriptor_blob = ? WHERE id = ?")
        .bind(&blob)
        .bind(loaded.id.0.to_string())
        .execute(store.pool())
        .await
        .unwrap();
    // The client decodes (dropping field 100) and hashes what it decoded.
    let seen = reg.get_recipe(&loaded.id).await.unwrap().unwrap();
    assert_eq!(seen, loaded, "the unknown field is invisible to this build");
    let seen_hash = proxenos_recipes::content_hash(&seen).unwrap();
    let mut next = seen.clone();
    next.recipe_version = "2".into();
    let err = reg
        .update_recipe(next, &seen_hash, actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::Stale(_)), "{err}");
    let after: Vec<u8> = sqlx::query_scalar("SELECT descriptor_blob FROM recipes WHERE id = ?")
        .bind(loaded.id.0.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(after, blob, "nothing was written");
    assert!(updated_rows(&audit).await.is_empty());
}

#[tokio::test]
async fn a_byte_equal_update_writes_and_records_nothing() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let loaded = registered(&reg, actor, "cc").await;
    let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();
    let hash = reg
        .update_recipe(loaded.clone(), &loaded_hash, actor)
        .await
        .unwrap();
    assert_eq!(hash, loaded_hash);
    assert!(updated_rows(&audit).await.is_empty());
}

#[tokio::test]
async fn an_update_runs_the_writer_door_rules_and_the_name_index() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let loaded = registered(&reg, actor, "cc").await;
    let other = registered(&reg, actor, "pi").await;
    let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();

    // The guest-path rule (the insert door's, `check_guest_mount_paths`).
    let mut bad = loaded.clone();
    bad.mount_spec[0].guest_path = PathBuf::from("/x:/");
    let err = reg
        .update_recipe(bad, &loaded_hash, actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::InvalidGuestPath(_)), "{err}");

    // A rename onto another enabled recipe's name.
    let mut clash = loaded.clone();
    clash.name = other.name.clone();
    let err = reg
        .update_recipe(clash, &loaded_hash, actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::Conflict(_)), "{err}");

    // Validation (the register door's `validate`, via the encode).
    let mut invalid = loaded.clone();
    invalid.entrypoint.clear();
    let err = reg
        .update_recipe(invalid, &loaded_hash, actor)
        .await
        .unwrap_err();
    assert!(matches!(err, RecipeError::InvalidDescriptor(_)), "{err}");

    assert_eq!(reg.get_recipe(&loaded.id).await.unwrap().unwrap(), loaded);
    assert!(updated_rows(&audit).await.is_empty());
}

/// The base URL's no-userinfo rule, one row per URL: `true` = refused. A
/// user name alone, a password alone and both are refused; a URL without
/// userinfo and the broker sentinel are admitted.
const BASE_URL_ROWS: [(&str, bool); 5] = [
    ("https://me:sk-live-1@proxy.example/v1", true),
    ("https://me@proxy.example/v1", true),
    ("https://:sk-live-1@proxy.example/v1", true),
    ("https://proxy.example/v1", false),
    (proxenos_recipes::BROKER_BASE_URL, false),
];

fn is_userinfo_refusal(err: &RecipeError) -> bool {
    matches!(err, RecipeError::InvalidDescriptor(m) if m.contains("user name or password"))
}

/// The register door refuses a base URL carrying userinfo before writing:
/// nothing persisted, nothing audited.
#[tokio::test]
async fn register_refuses_a_base_url_carrying_userinfo() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    for (i, (url, refused)) in BASE_URL_ROWS.into_iter().enumerate() {
        let mut r = sample_recipe(&format!("r{i}"));
        r.endpoint_config.base_url = url.into();
        match reg.register_recipe(r, actor).await {
            Err(e) => assert!(refused && is_userinfo_refusal(&e), "{url}: {e}"),
            Ok(_) => assert!(!refused, "{url}: registered"),
        }
    }
    let admitted = BASE_URL_ROWS.iter().filter(|(_, r)| !r).count();
    assert_eq!(reg.list_recipes(true).await.unwrap().len(), admitted);
    assert_eq!(count_kind(&audit, "recipe.registered").await, admitted);
}

/// The update door refuses the same rows with nothing written and nothing
/// recorded, so an edit cannot put a credential into `recipe.updated`.
#[tokio::test]
async fn an_update_refuses_a_base_url_carrying_userinfo() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    for (url, refused) in BASE_URL_ROWS {
        let loaded = registered(&reg, actor, "cc").await;
        let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();
        let mut next = loaded.clone();
        next.endpoint_config.base_url = url.into();
        match reg.update_recipe(next, &loaded_hash, actor).await {
            Err(e) => {
                assert!(refused && is_userinfo_refusal(&e), "{url}: {e}");
                assert_eq!(reg.get_recipe(&loaded.id).await.unwrap().unwrap(), loaded);
            }
            Ok(_) => assert!(!refused, "{url}: updated"),
        }
        reg.remove_recipe(&loaded.id, actor).await.unwrap();
    }
    let admitted = BASE_URL_ROWS.iter().filter(|(_, r)| !r).count();
    assert_eq!(updated_rows(&audit).await.len(), admitted);
}

/// A key can stand in the address's query or fragment: the row has the address
/// without them, and a change of only that part is still recorded as a change.
#[tokio::test]
async fn an_update_records_a_base_url_without_its_query() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let mut loaded = registered(&reg, actor, "cc").await;
    let start = loaded.endpoint_config.base_url.clone();
    let steps = [
        (
            "https://api.example/v1?key=SECRET-1",
            "https://api.example/v1",
        ),
        (
            "https://api.example/v1?key=SECRET-2#SECRET",
            "https://api.example/v1",
        ),
        (" https://api.example/v1#SECRET ", "https://api.example/v1"),
        ("https://api.example/v1", "https://api.example/v1"),
        (
            "https://other.example/v1?a=SECRET",
            "https://other.example/v1",
        ),
    ];
    let mut before = start;
    for (step, (url, recorded)) in steps.into_iter().enumerate() {
        let hash = proxenos_recipes::content_hash(&loaded).unwrap();
        loaded.endpoint_config.base_url = url.into();
        reg.update_recipe(loaded.clone(), &hash, actor)
            .await
            .unwrap();
        let got = reg.get_recipe(&loaded.id).await.unwrap().unwrap();
        assert_eq!(got.endpoint_config.base_url, url, "the recipe keeps it all");
        let rows = updated_rows(&audit).await;
        assert_eq!(rows.len(), step + 1);
        let row = &rows[step];
        assert!(!format!("{row:?}").contains("SECRET"), "{url}: {row:?}");
        assert_eq!(
            row.changed_fields,
            vec!["endpoint_config.base_url"],
            "{url}"
        );
        assert_eq!(row.changes[0].old_value, before, "{url}");
        assert_eq!(row.changes[0].new_value, recorded, "{url}");
        before = recorded.into();
    }
}

#[tokio::test]
async fn an_update_of_an_unknown_id_is_not_found() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ghost = HarnessRecipe {
        id: RecipeId(Uuid::new_v4()),
        ..sample_recipe("ghost")
    };
    let err = reg.update_recipe(ghost, "00", actor).await.unwrap_err();
    assert!(matches!(err, RecipeError::NotFound(_)), "{err}");
}
