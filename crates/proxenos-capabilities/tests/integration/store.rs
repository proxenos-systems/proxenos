// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for `CapabilityStore` against a real (tempdir-backed)
//! SQLite database opened via `proxenos_store::Store::open`.
//!
//! Test fixtures insert the minimum identity chain (auth_method → user →
//! session) directly via SQL, since `proxenos-identity`'s API requires an
//! audit log we don't otherwise need here.

use proxenos_capabilities::grant::HttpMethod;
use proxenos_capabilities::seal::SessionSeal;
use proxenos_capabilities::store::CapabilityStore;
use proxenos_capabilities::{
    BindingKind, Capability, CapabilityBinding, CapabilityError, CapabilityGrant,
    CapabilityTemplate, CredentialOperation, HostPattern, HttpMethodSet, PathGlob,
};
use proxenos_store::Store;
use proxenos_types::{
    CapabilityId, CapabilityTemplateId, CredentialId, McpServerId, SessionId, UserId,
};
use sqlx::SqlitePool;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures
// =============================================================================

async fn open_store() -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    (tmp, store)
}

async fn seed_user_session(pool: &SqlitePool) -> (UserId, SessionId) {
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
    .bind(format!("{{\"uid_or_sid\":\"{}\"}}", auth_id))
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

fn cap_id() -> CapabilityId {
    CapabilityId(Uuid::new_v4())
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn make_cap(
    id: CapabilityId,
    parent: Option<CapabilityId>,
    grant: CapabilityGrant,
    owner: UserId,
    session: SessionId,
    label: &str,
) -> Capability {
    Capability {
        id,
        parent_id: parent,
        grant,
        bound_to_task: None,
        bound_to_session: Some(session),
        owner_user: owner,
        issued_by_session: session,
        issued_at: now(),
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
        label: label.to_string(),
    }
}

/// Insert `cap` under a permit from an empty seal of its own: these tests are
/// about the row, and `session_seal_table.rs` is about the seal.
async fn insert(store: &CapabilityStore, cap: &Capability) -> Result<(), CapabilityError> {
    let seal = SessionSeal::new();
    let issued_by = cap.issued_by_session;
    let permit = seal
        .admit(CapabilityBinding::Session(issued_by), issued_by)
        .await?;
    store.insert_capability(&permit, cap).await
}

// =============================================================================
// Round-trip every grant variant through encode → store → fetch → decode.
// =============================================================================

#[tokio::test]
async fn roundtrip_every_grant_variant() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session) = seed_user_session(store.pool()).await;

    let grants: Vec<CapabilityGrant> = vec![
        CapabilityGrant::SystemMetadata,
        CapabilityGrant::TaskManage,
        CapabilityGrant::CapabilityIssue,
        CapabilityGrant::CredentialUse {
            credential_ids: vec![CredentialId(Uuid::new_v4())],
            operations: vec![
                CredentialOperation::HttpAuthBearer,
                CredentialOperation::EnvInject("FOO".into()),
            ],
        },
        CapabilityGrant::CredentialManage,
        CapabilityGrant::sandbox_lifecycle_all(),
        CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["builder-*".into()],
        },
        CapabilityGrant::WasmModuleManage,
        CapabilityGrant::WasmModuleExec {
            module_patterns: vec!["math.*".into()],
        },
        CapabilityGrant::FilesystemRead {
            paths: vec![
                PathGlob::new("/etc/**").unwrap(),
                PathGlob::new("/usr/local/bin/git").unwrap(),
            ],
        },
        CapabilityGrant::FilesystemWrite {
            paths: vec![PathGlob::new("/tmp/**").unwrap()],
        },
        CapabilityGrant::ContextPin,
        {
            let mut methods = HttpMethodSet::empty();
            methods.insert(HttpMethod::Get);
            methods.insert(HttpMethod::Post);
            CapabilityGrant::HttpRequest {
                hosts: vec![
                    HostPattern::Exact("api.example.com".into()),
                    HostPattern::SuffixMatch(".internal".into()),
                    HostPattern::Any,
                ],
                methods: vec![methods],
            }
        },
        CapabilityGrant::McpTool {
            server_id: McpServerId(Uuid::new_v4()),
            tool_patterns: vec!["github.*".into()],
        },
        CapabilityGrant::McpServerManage,
        CapabilityGrant::A2ATask {
            peer_patterns: vec!["peer-*".into()],
            skill_patterns: vec!["plan".into()],
        },
        CapabilityGrant::A2APeerManage,
        CapabilityGrant::Checkpoint,
        CapabilityGrant::MemoryRead {
            namespace_prefix: "user/alice".into(),
        },
        CapabilityGrant::MemoryWrite {
            namespace_prefix: "user/alice/notes".into(),
        },
        CapabilityGrant::MemoryAttest {
            namespace_prefix: "user/alice".into(),
        },
    ];

    for grant in grants {
        let id = cap_id();
        let cap = make_cap(id, None, grant.clone(), user, session, "roundtrip");
        insert(&cap_store, &cap).await.unwrap();
        let fetched = cap_store.get_capability(id).await.unwrap().expect("row");
        assert_eq!(fetched.grant, grant, "grant mismatch for {grant:?}");
        assert_eq!(fetched.id, id);
        assert_eq!(fetched.owner_user, user);
        assert_eq!(fetched.bound_to_session, Some(session));
        assert!(fetched.revoked_at.is_none());
    }
}

// =============================================================================
// Templates
// =============================================================================

#[tokio::test]
async fn template_insert_and_fetch_roundtrip() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());

    let tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.system_metadata.".into(),
        introduced_in_version: "0.0.1".into(),
    };

    cap_store.insert_template(&tpl, now()).await.unwrap();

    let fetched = cap_store.get_template(tpl.id).await.unwrap().expect("row");
    assert_eq!(fetched.id, tpl.id);
    assert_eq!(fetched.role_id, "owner");
    assert_eq!(fetched.grant, CapabilityGrant::SystemMetadata);
    assert_eq!(fetched.binding_kind, BindingKind::SessionBound);
    assert_eq!(fetched.label_prefix, "owner.system_metadata.");

    // List by role + binding filter.
    let all = cap_store.list_templates_for_role("owner").await.unwrap();
    assert_eq!(all.len(), 1);
    let session_only = cap_store
        .list_templates_for_role_binding("owner", BindingKind::SessionBound)
        .await
        .unwrap();
    assert_eq!(session_only.len(), 1);
    let task_only = cap_store
        .list_templates_for_role_binding("owner", BindingKind::TaskBound)
        .await
        .unwrap();
    assert_eq!(task_only.len(), 0);
}

// =============================================================================
// Listing and filtering
// =============================================================================

#[tokio::test]
async fn list_by_session_excludes_other_sessions() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session_a) = seed_user_session(store.pool()).await;
    let (_user_b, session_b) = seed_user_session(store.pool()).await;

    let id_a = cap_id();
    let id_b = cap_id();
    insert(
        &cap_store,
        &make_cap(
            id_a,
            None,
            CapabilityGrant::SystemMetadata,
            user,
            session_a,
            "a",
        ),
    )
    .await
    .unwrap();
    insert(
        &cap_store,
        &make_cap(
            id_b,
            None,
            CapabilityGrant::SystemMetadata,
            user,
            session_b,
            "b",
        ),
    )
    .await
    .unwrap();

    let only_a = cap_store.list_by_session(session_a).await.unwrap();
    assert_eq!(only_a.len(), 1);
    assert_eq!(only_a[0].id, id_a);
    assert_eq!(only_a[0].label, "a");
}

/// gortyn/4.4 (the S5b review's F-H): the kind filter runs on the stored
/// COLUMN, before any payload is decoded.
///
/// That ordering is the whole robustness claim of
/// `list_live_user_bound`: `Iterator::collect` into a `Result` short-circuits,
/// so ONE row this build cannot decode — a grant variant appended by a newer
/// daemon, replicated or rolled back into this store — would otherwise turn
/// every lookup into an `Err` for the life of that row, and the host door
/// fails closed on an `Err`. One undecodable row of an unknown kind would
/// disarm the door.
///
/// The second half of this test is what makes the first half mean anything:
/// asking for the poison row's OWN kind must be an `Err`, or the row was
/// never undecodable and the filter proved nothing.
#[tokio::test]
async fn list_live_user_bound_filters_kinds_before_decoding_anything() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session) = seed_user_session(store.pool()).await;

    for (id, grant) in [
        (cap_id(), CapabilityGrant::agent_brokering_presence()),
        (
            cap_id(),
            CapabilityGrant::AgentForward {
                target_device_uuids: vec!["6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b".to_string()],
            },
        ),
    ] {
        let mut cap = make_cap(id, None, grant, user, session, "armed");
        cap.bound_to_session = None; // User-bound: the door's only shape
        insert(&cap_store, &cap).await.unwrap();
    }

    // The poison row: a kind this build has never heard of, and a payload
    // that is not a `CapabilityGrantProto` at all. Inserted by hand because
    // `insert_capability` derives the kind FROM the grant and so cannot
    // produce one.
    sqlx::query(
        "INSERT INTO capabilities (\
            id, parent_id, grant_kind, grant_payload, owner_user, \
            bound_to_task, bound_to_session, issued_by_session, \
            issued_at, expires_at, revoked_at, revoke_reason, label) \
         VALUES (?, NULL, 'teleport_manage', ?, ?, NULL, NULL, ?, ?, NULL, NULL, NULL, 'poison')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(vec![0xffu8, 0xff, 0xff, 0xff])
    .bind(user.0.to_string())
    .bind(session.0.to_string())
    .bind(now().format(&Rfc3339).unwrap())
    .execute(store.pool())
    .await
    .unwrap();

    let armed = cap_store
        .list_live_user_bound(user, &["agent_brokering", "agent_forward"])
        .await
        .expect("an undecodable row of ANOTHER kind must not break this lookup");
    assert_eq!(armed.len(), 2, "both halves come back: {armed:?}");

    assert!(
        cap_store
            .list_live_user_bound(user, &["teleport_manage"])
            .await
            .is_err(),
        "the poison row must really be undecodable, or the filter above proved nothing"
    );
}

/// The host door's live-row lookup returns USER-bound rows only: a task-bound
/// or a session-bound half of the right kind is excluded by the QUERY (S5b
/// review F-G). Each conjunct is fail-closed for authority, but without it an
/// OLDER task-bound half would shadow a live User-bound one in the door's
/// oldest-first pick — the same "must not shadow a live newer" property that
/// is pinned for expiry and for revocation. Pinned HERE rather than at the
/// door, because the door's pure selector asks the same question again, so a
/// single splice of the query reds nothing a door-level test can see; and
/// nothing else in the tree creates a task-bound row of these kinds.
#[tokio::test]
async fn list_live_user_bound_excludes_task_and_session_bound_rows() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session) = seed_user_session(store.pool()).await;

    let user_bound = cap_id();
    for (id, task, bound_session) in [
        (cap_id(), Some(proxenos_types::TaskId(Uuid::new_v4())), None),
        (cap_id(), None, Some(session)),
        (user_bound, None, None),
    ] {
        let mut cap = make_cap(
            id,
            None,
            CapabilityGrant::agent_brokering_presence(),
            user,
            session,
            "half",
        );
        cap.bound_to_task = task;
        cap.bound_to_session = bound_session;
        insert(&cap_store, &cap).await.unwrap();
    }

    let live = cap_store
        .list_live_user_bound(user, &["agent_brokering"])
        .await
        .unwrap();
    assert_eq!(
        live.iter().map(|cap| cap.id).collect::<Vec<_>>(),
        vec![user_bound],
        "only the User-bound row: {live:?}"
    );
}

// =============================================================================
// Revocation cascade
// =============================================================================

#[tokio::test]
async fn revocation_cascades_through_parent_chain() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session) = seed_user_session(store.pool()).await;

    // Build a 3-level chain: root → mid → leaf
    let root = cap_id();
    let mid = cap_id();
    let leaf = cap_id();
    insert(
        &cap_store,
        &make_cap(
            root,
            None,
            CapabilityGrant::SystemMetadata,
            user,
            session,
            "root",
        ),
    )
    .await
    .unwrap();
    insert(
        &cap_store,
        &make_cap(
            mid,
            Some(root),
            CapabilityGrant::SystemMetadata,
            user,
            session,
            "mid",
        ),
    )
    .await
    .unwrap();
    insert(
        &cap_store,
        &make_cap(
            leaf,
            Some(mid),
            CapabilityGrant::SystemMetadata,
            user,
            session,
            "leaf",
        ),
    )
    .await
    .unwrap();

    let revoked_ids = cap_store
        .mark_descendants_revoked(root, now(), "test cascade")
        .await
        .unwrap();
    assert_eq!(revoked_ids.len(), 3, "cascade should mark all three rows");
    assert!(revoked_ids.contains(&root));
    assert!(revoked_ids.contains(&mid));
    assert!(revoked_ids.contains(&leaf));

    for id in [root, mid, leaf] {
        let row = cap_store.get_capability(id).await.unwrap().unwrap();
        assert!(row.revoked_at.is_some(), "{id:?} not revoked");
        assert_eq!(row.revoke_reason.as_deref(), Some("test cascade"));
    }

    // Idempotent: a second cascade leaves the rows alone (already revoked).
    let redo = cap_store
        .mark_descendants_revoked(root, now(), "redo")
        .await
        .unwrap();
    assert!(redo.is_empty(), "second cascade should be a no-op");
}

#[tokio::test]
async fn revoke_unknown_root_returns_not_found() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let result = cap_store
        .mark_descendants_revoked(cap_id(), now(), "nope")
        .await;
    assert!(matches!(result, Err(CapabilityError::NotFound)));
}

// =============================================================================
// Binding rejection
// =============================================================================

#[tokio::test]
async fn mark_revoked_marks_a_single_row_without_cascading() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session) = seed_user_session(store.pool()).await;

    let root = cap_id();
    let child = cap_id();
    insert(
        &cap_store,
        &make_cap(
            root,
            None,
            CapabilityGrant::SystemMetadata,
            user,
            session,
            "root",
        ),
    )
    .await
    .unwrap();
    insert(
        &cap_store,
        &make_cap(
            child,
            Some(root),
            CapabilityGrant::SystemMetadata,
            user,
            session,
            "child",
        ),
    )
    .await
    .unwrap();

    cap_store.mark_revoked(root, now(), "solo").await.unwrap();

    let root_row = cap_store.get_capability(root).await.unwrap().unwrap();
    assert!(root_row.revoked_at.is_some());
    assert_eq!(root_row.revoke_reason.as_deref(), Some("solo"));

    let child_row = cap_store.get_capability(child).await.unwrap().unwrap();
    assert!(
        child_row.revoked_at.is_none(),
        "mark_revoked must not cascade"
    );
}

#[tokio::test]
async fn malformed_uuid_columns_report_their_own_context() {
    // Every distinct `ctx_msg` arm, isolated: a row with every UUID-shaped
    // column valid EXCEPT the one under test. `ctx_msg` is only reachable
    // through a stored value that fails `Uuid::parse_str`, which
    // `insert_capability`'s typed API can never produce — corrupt the row
    // directly via SQL after a normal insert.
    let cases: [(&str, &str); 6] = [
        ("id", "stored capability id is not a UUID"),
        ("parent_id", "stored capability parent_id is not a UUID"),
        ("owner_user", "stored owner_user is not a UUID"),
        ("bound_to_task", "stored bound_to_task is not a UUID"),
        ("bound_to_session", "stored bound_to_session is not a UUID"),
        (
            "issued_by_session",
            "stored issued_by_session is not a UUID",
        ),
    ];

    for (column, expected) in cases {
        // A fresh store per case: fetching by ANY still-valid column would
        // otherwise also surface an earlier case's corrupted row from the
        // SAME table, and `Result`-collecting iterators short-circuit on
        // whichever Err comes first in row order — not necessarily this
        // case's.
        let (_tmp, store) = open_store().await;
        let cap_store = CapabilityStore::new(store.pool().clone());
        let (user, session) = seed_user_session(store.pool()).await;

        let id = cap_id();
        let mut cap = make_cap(
            id,
            None,
            CapabilityGrant::SystemMetadata,
            user,
            session,
            "x",
        );
        if column == "bound_to_task" {
            cap.bound_to_task = Some(proxenos_types::TaskId(Uuid::new_v4()));
            cap.bound_to_session = None;
        }
        insert(&cap_store, &cap).await.unwrap();

        // `parent_id`, `owner_user`, `bound_to_session` and
        // `issued_by_session` all carry a real SQLite FOREIGN KEY, so an
        // ordinary UPDATE to a garbage string is itself refused by the
        // database — exactly the protection this test's premise (a
        // corrupted row) requires bypassing. FK enforcement OFF on a
        // dedicated connection is the honest model of how such a row could
        // ever exist: only a tool that reaches around the app entirely.
        let mut conn = store.pool().acquire().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE capabilities SET {column} = 'not-a-uuid' WHERE id = ?"
        )))
        .bind(id.0.to_string())
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);

        // Fetch through whichever column stays valid in this case.
        let result = if column == "owner_user" {
            cap_store.list_by_session(session).await
        } else {
            cap_store.list_by_user(user).await
        };
        match result.unwrap_err() {
            CapabilityError::InvalidBinding(msg) => {
                assert_eq!(msg, expected, "column {column}")
            }
            other => panic!("column {column}: wrong error variant: {other:?}"),
        }
    }
}

#[tokio::test]
async fn malformed_template_id_reports_its_own_context() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());

    let tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.system_metadata.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store.insert_template(&tpl, now()).await.unwrap();
    sqlx::query("UPDATE capability_templates SET id = 'not-a-uuid' WHERE id = ?")
        .bind(tpl.id.0.to_string())
        .execute(store.pool())
        .await
        .unwrap();

    let result = cap_store.list_templates_for_role("owner").await;
    match result.unwrap_err() {
        CapabilityError::InvalidBinding(msg) => {
            assert_eq!(msg, "stored template id is not a UUID")
        }
        other => panic!("wrong error variant: {other:?}"),
    }
}

#[tokio::test]
async fn insert_rejects_both_bindings_set() {
    let (_tmp, store) = open_store().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let (user, session) = seed_user_session(store.pool()).await;
    let bad = Capability {
        id: cap_id(),
        parent_id: None,
        grant: CapabilityGrant::SystemMetadata,
        bound_to_task: Some(proxenos_types::TaskId(Uuid::new_v4())),
        bound_to_session: Some(session),
        owner_user: user,
        issued_by_session: session,
        issued_at: now(),
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
        label: "bad".into(),
    };
    let result = insert(&cap_store, &bad).await;
    assert!(
        matches!(result, Err(CapabilityError::InvalidBinding(_))),
        "should reject double-bound cap; got {result:?}"
    );
}
