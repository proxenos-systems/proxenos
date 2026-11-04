// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the capability-management dispatch handlers (IPC
//! tags 20–24) over the shared [`crate::handshake::Harness`] — the in-crate
//! mirror of `proxenos-daemon`'s `capabilities_e2e.rs`, focused on the arms
//! `handshake.rs` never drives: the list scopes, get, attenuate, and the
//! cross-user ownership opacity.

#![cfg(unix)]

use crate::handshake::{
    Harness, expect_error, issue_capability_frame, open_session, recv_frame, seed_user_b,
};
use proxenos_capabilities::{
    AllowedDestination, CapabilityBinding, CapabilityGrant, CredentialOperation, DnsHostPattern,
    NetworkPolicy, Protocol, decode_grant,
};
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_types::CredentialId;
use uuid::Uuid;

fn list_frame(req_id: u64, scope: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: scope.into(),
            },
        )),
    }
}

fn get_frame(req_id: u64, capability_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetCapability(
            proto::GetCapabilityRequest {
                capability_id: capability_id.into(),
            },
        )),
    }
}

fn attenuate_frame(
    req_id: u64,
    parent_id: &str,
    child: &CapabilityGrant,
    label: &str,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::AttenuateCapability(
            proto::AttenuateCapabilityRequest {
                parent_id: parent_id.into(),
                child_grant_payload: proxenos_capabilities::encode_grant(child),
                binding: "session".into(),
                expires_at: String::new(),
                label: label.into(),
            },
        )),
    }
}

fn revoke_frame(req_id: u64, capability_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: capability_id.into(),
                reason: "test".into(),
            },
        )),
    }
}

async fn wire_issue(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    grant: &CapabilityGrant,
    label: &str,
) -> String {
    wire_issue_bound(conn, req_id, grant, "session", label).await
}

/// [`wire_issue`] with the binding spelled out (gortyn/4.4 needs `user`).
async fn wire_issue_bound(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    grant: &CapabilityGrant,
    binding: &str,
    label: &str,
) -> String {
    conn.send(&issue_capability_frame(req_id, grant, binding, "", label))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
        other => panic!("expected IssueCapability, got {other:?}"),
    }
}

/// A two-credential `CredentialUse` grant — the attenuation fixtures'
/// parent: literal subset narrowing, no glob semantics involved.
fn cred_use(ids: &[Uuid], ops: &[CredentialOperation]) -> CapabilityGrant {
    CapabilityGrant::CredentialUse {
        credential_ids: ids.iter().copied().map(CredentialId).collect(),
        operations: ops.to_vec(),
    }
}

/// Every accepted list scope answers a ListCapabilities response; the
/// refused scope answers the scope-grammar message — NOT the task-parse
/// one, which is what a `task:`-guard flipped to `true` would produce.
#[tokio::test]
async fn list_scopes_user_task_and_bogus() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    conn.send(&list_frame(2, "user")).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => {
            assert!(
                !l.capabilities.is_empty(),
                "the owner user's seeded capabilities list under the user scope"
            );
        }
        other => panic!("expected ListCapabilities, got {other:?}"),
    }

    let task = Uuid::new_v4();
    conn.send(&list_frame(3, &format!("task:{task}")))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => {
            assert!(l.capabilities.is_empty(), "no caps bound to a fresh task");
        }
        other => panic!("expected ListCapabilities, got {other:?}"),
    }

    // ≥ 5 bytes on purpose: a task-guard flipped to `true` slices [5..]
    // and answers the task-parse message instead of the scope grammar.
    conn.send(&list_frame(4, "bogus")).await.unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::BAD_REQUEST).await;
    assert_eq!(
        msg,
        "scope must be 'session' | 'task:<id>' | 'user' | 'user:live'"
    );

    drop(conn);
    h.shutdown().await;
}

/// Read one list scope's rows, or panic naming what came back instead.
async fn list_scope(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    scope: &str,
) -> Vec<proto::CapabilitySummary> {
    conn.send(&list_frame(req_id, scope)).await.unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::ListCapabilities(l)) => l.capabilities,
        other => panic!("expected ListCapabilities for scope {scope}, got {other:?}"),
    }
}

/// gortyn/4.4: `user:live` is UNREVOKED and USER-BOUND, which is narrower
/// than `user` on both axes at once.
///
/// The session's seven seeded owner capabilities are all SESSION-bound, so an
/// owner session that has issued nothing sees an EMPTY `user:live` beside a
/// non-empty `user` — that gap is the binding filter, and a `user:live` arm
/// wired to `list_for_user` could not produce it. Revoking the one User-bound
/// row then empties it again while `user` still shows the row, which is the
/// revocation filter.
#[tokio::test]
async fn list_scope_user_live_is_unrevoked_and_user_bound() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let seeded = list_scope(&mut conn, 2, "user").await;
    assert!(
        !seeded.is_empty(),
        "the owner session seeds capabilities under the user scope"
    );
    assert!(
        seeded.iter().all(|c| c.binding == "session"),
        "every seeded owner capability is session-bound: {seeded:?}"
    );
    assert!(
        list_scope(&mut conn, 3, "user:live").await.is_empty(),
        "session-bound rows are not user-bound rows"
    );

    // One User-bound row — the shape the arm verb issues.
    let user_bound = wire_issue_bound(
        &mut conn,
        4,
        &CapabilityGrant::agent_brokering_presence(),
        "user",
        "user-live-fixture",
    )
    .await;
    let live = list_scope(&mut conn, 5, "user:live").await;
    assert_eq!(live.len(), 1, "exactly the one User-bound row: {live:?}");
    assert_eq!(live[0].id, user_bound);
    assert_eq!(live[0].binding, "user");
    assert_eq!(live[0].grant_kind, "agent_brokering");

    // A session-bound issue does not widen it.
    wire_issue_bound(
        &mut conn,
        6,
        &CapabilityGrant::agent_brokering_presence(),
        "session",
        "session-bound-fixture",
    )
    .await;
    let live = list_scope(&mut conn, 7, "user:live").await;
    assert_eq!(live.len(), 1, "still only the User-bound row: {live:?}");
    assert_eq!(live[0].id, user_bound);

    // Revoked drops out of `user:live` while `user` still reports it.
    conn.send(&revoke_frame(8, &user_bound)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(
        matches!(
            frame.body,
            Some(proto::server_frame::Body::RevokeCapability(_))
        ),
        "revoke the User-bound row"
    );
    assert!(
        list_scope(&mut conn, 9, "user:live").await.is_empty(),
        "a revoked row is not live"
    );
    assert!(
        list_scope(&mut conn, 10, "user")
            .await
            .iter()
            .any(|c| c.id == user_bound && c.revoked),
        "`user` still reports it, revoked — the scopes differ, the row did not vanish"
    );

    drop(conn);
    h.shutdown().await;
}

/// Get: the owner reads their capability back (summary + the exact grant
/// payload); user B's EXISTING capability answers the same `not_found` a
/// nonexistent id does.
#[tokio::test]
async fn get_own_and_cross_user_capability() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let grant = cred_use(&[Uuid::new_v4()], &[CredentialOperation::HttpAuthBearer]);
    let own = wire_issue(&mut conn, 2, &grant, "own-cap").await;
    conn.send(&get_frame(3, &own)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetCapability(r)) => {
            let s = r.summary.expect("summary present");
            assert_eq!(s.id, own);
            assert_eq!(s.grant_kind, "credential_use");
            assert_eq!(s.binding, "session");
            assert_eq!(s.label, "own-cap");
            assert!(!s.revoked);
            assert_eq!(decode_grant(&r.grant_payload).unwrap(), grant);
        }
        other => panic!("expected GetCapability, got {other:?}"),
    }

    let (b_user, b_session) = seed_user_b(h.store.as_ref().unwrap().pool()).await;
    let b_cap = h
        .kernel
        .capabilities
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(b_session),
            b_user,
            b_session,
            None,
            "b-cap".into(),
        )
        .await
        .unwrap();
    conn.send(&get_frame(4, &b_cap.id.0.to_string()))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    drop(conn);
    h.shutdown().await;
}

/// Attenuate: a literal-subset child mints and records its parent; a
/// widening child is refused with the lattice's own message; user B's
/// parent reads `not_found` (opacity before any lattice work).
#[tokio::test]
async fn attenuate_narrows_refuses_widening_and_respects_opacity() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let (c1, c2) = (Uuid::new_v4(), Uuid::new_v4());
    let parent_grant = cred_use(
        &[c1, c2],
        &[
            CredentialOperation::HttpAuthBearer,
            CredentialOperation::Generic,
        ],
    );
    let parent = wire_issue(&mut conn, 2, &parent_grant, "parent").await;

    // Narrowing: fewer credentials, fewer operations.
    let child_grant = cred_use(&[c1], &[CredentialOperation::HttpAuthBearer]);
    conn.send(&attenuate_frame(3, &parent, &child_grant, "child"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let child_id = match frame.body {
        Some(proto::server_frame::Body::AttenuateCapability(r)) => r.capability_id,
        other => panic!("expected AttenuateCapability, got {other:?}"),
    };
    conn.send(&get_frame(4, &child_id)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetCapability(r)) => {
            let s = r.summary.expect("summary present");
            assert_eq!(s.parent_id, parent, "the child records its parent");
            assert_eq!(decode_grant(&r.grant_payload).unwrap(), child_grant);
        }
        other => panic!("expected GetCapability, got {other:?}"),
    }

    // Widening: a third credential the parent never held.
    let widening = cred_use(&[c1, c2, Uuid::new_v4()], &[CredentialOperation::Generic]);
    conn.send(&attenuate_frame(5, &parent, &widening, "wider"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "attenuation widens parent grant");

    // Opacity: B's capability as the parent.
    let (b_user, b_session) = seed_user_b(h.store.as_ref().unwrap().pool()).await;
    let b_cap = h
        .kernel
        .capabilities
        .issue(
            parent_grant.clone(),
            CapabilityBinding::Session(b_session),
            b_user,
            b_session,
            None,
            "b-parent".into(),
        )
        .await
        .unwrap();
    conn.send(&attenuate_frame(
        6,
        &b_cap.id.0.to_string(),
        &child_grant,
        "via-b",
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "parent capability not found");

    drop(conn);
    h.shutdown().await;
}

/// Revoke: user B's EXISTING capability answers `not_found` and stays
/// live — a flipped ownership guard would cascade-revoke another user's
/// authority from this session.
#[tokio::test]
async fn revoke_cross_user_capability_reads_not_found_and_changes_nothing() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let (b_user, b_session) = seed_user_b(h.store.as_ref().unwrap().pool()).await;
    let b_cap = h
        .kernel
        .capabilities
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(b_session),
            b_user,
            b_session,
            None,
            "b-standing".into(),
        )
        .await
        .unwrap();

    conn.send(&revoke_frame(2, &b_cap.id.0.to_string()))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    let still = h
        .kernel
        .capabilities
        .get(b_cap.id)
        .await
        .unwrap()
        .expect("B's capability still exists");
    assert!(still.revoked_at.is_none(), "A's probe revoked nothing");

    drop(conn);
    h.shutdown().await;
}

// =============================================================================
// gortyn/5.1 P5-1a — the fleet-seat shape rule at the grant writer doors
// =============================================================================

const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";

/// A one-destination ssh policy; the rows below are built with
/// `DnsHostPattern::parse` + `AllowedDestination::new`, which accept every
/// shape — the rule under test lives at the doors, not the constructors.
fn ssh_policy(host: &str) -> CapabilityGrant {
    CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![
                AllowedDestination::new(
                    DnsHostPattern::parse(host).unwrap(),
                    vec![],
                    vec![Protocol::Ssh],
                )
                .unwrap(),
            ],
            false,
            false,
            None,
        )
        .unwrap(),
    )
}

/// `IssueCapability` refuses a malformed seat policy before persisting — the
/// user's capability list is unchanged — and mints a well-formed one.
#[tokio::test]
async fn issue_refuses_a_malformed_seat_policy_before_persisting() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let before = list_scope(&mut conn, 2, "user").await.len();

    conn.send(&issue_capability_frame(
        3,
        &ssh_policy("*.mesh"),
        "session",
        "",
        "bad",
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("may not be a glob"), "{msg}");
    assert_eq!(
        list_scope(&mut conn, 4, "user").await.len(),
        before,
        "nothing persisted"
    );

    wire_issue(&mut conn, 5, &ssh_policy(&format!("{SEAT}.mesh")), "good").await;
    assert_eq!(list_scope(&mut conn, 6, "user").await.len(), before + 1);

    drop(conn);
    h.shutdown().await;
}

/// future/0158's write-door address rule at the two grant writers:
/// `IssueCapability` refuses a `localhost` policy before persisting, and
/// under a legacy `*.localhost` parent (minted past the door, as before the
/// rule) the lattice admits an `app.localhost` child that only the rule
/// refuses; no row is stored either way.
#[tokio::test]
async fn the_grant_writers_refuse_a_localhost_destination() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    let session = open_session(&mut conn).await;
    let user = proxenos_types::UserId(Uuid::parse_str(&session.user_id).unwrap());
    let session_id = proxenos_types::SessionId(Uuid::parse_str(&session.session_id).unwrap());
    let before = list_scope(&mut conn, 2, "user").await.len();

    conn.send(&issue_capability_frame(
        3,
        &ssh_policy("localhost"),
        "session",
        "",
        "bad",
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("localhost"), "{msg}");

    let parent = h
        .kernel
        .capabilities
        .issue(
            ssh_policy("*.localhost"),
            CapabilityBinding::Session(session_id),
            user,
            session_id,
            None,
            "legacy-parent".into(),
        )
        .await
        .unwrap()
        .id
        .0
        .to_string();
    let with_parent = list_scope(&mut conn, 4, "user").await.len();
    assert_eq!(with_parent, before + 1, "only the legacy parent was stored");
    conn.send(&attenuate_frame(
        5,
        &parent,
        &ssh_policy("app.localhost"),
        "bad",
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("localhost"), "{msg}");
    assert_eq!(
        list_scope(&mut conn, 6, "user").await.len(),
        with_parent,
        "no child row stored"
    );

    drop(conn);
    h.shutdown().await;
}

/// `AttenuateCapability`'s child is a writer too (the Codex review's F2):
/// under a legacy `*.mesh` parent the LATTICE admits `bad.mesh` (an exact
/// host under the glob, 22 ⊆ 22) — only the shape rule refuses it, and no
/// child row is stored. A well-formed seat still attenuates under the same
/// parent.
#[tokio::test]
async fn attenuate_under_a_legacy_parent_refuses_a_malformed_child() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    let session = open_session(&mut conn).await;
    let user = proxenos_types::UserId(Uuid::parse_str(&session.user_id).unwrap());
    let session_id = proxenos_types::SessionId(Uuid::parse_str(&session.session_id).unwrap());

    // The pre-rule row: minted through the engine, past the door that now
    // refuses it — as `IssueCapability` did before this rule.
    let parent = h
        .kernel
        .capabilities
        .issue(
            ssh_policy("*.mesh"),
            CapabilityBinding::Session(session_id),
            user,
            session_id,
            None,
            "legacy-parent".into(),
        )
        .await
        .unwrap()
        .id
        .0
        .to_string();
    let before = list_scope(&mut conn, 2, "user").await.len();

    conn.send(&attenuate_frame(3, &parent, &ssh_policy("bad.mesh"), "bad"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("exactly `<uuid>.mesh`"), "{msg}");
    assert_eq!(
        list_scope(&mut conn, 4, "user").await.len(),
        before,
        "no child row stored"
    );

    conn.send(&attenuate_frame(
        5,
        &parent,
        &ssh_policy(&format!("{SEAT}.mesh")),
        "good",
    ))
    .await
    .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::AttenuateCapability(_)) => {}
        other => panic!("a well-formed seat attenuates under the lattice, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// A policy of `(host, ports, protocol)` rows, built past every door (the
/// constructors accept every shape).
fn policy_of(rows: &[(&str, &[u16], Protocol)]) -> CapabilityGrant {
    CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            rows.iter()
                .map(|(host, ports, protocol)| {
                    AllowedDestination::new(
                        DnsHostPattern::parse(host).unwrap(),
                        ports.to_vec(),
                        vec![*protocol],
                    )
                    .unwrap()
                })
                .collect(),
            false,
            false,
            None,
        )
        .unwrap(),
    )
}

/// The #786 review's F10: `AttenuateCapability` judges the address rule
/// beside its PARENT, as the recipe store's update judges beside the stored
/// recipe. Under a legacy parent holding `localhost` (minted past the door,
/// as before future/0158), a child that carries the row through IDENTICAL
/// while narrowing another row attenuates; a child that CHANGES the
/// `localhost` row (one port of two) is refused, and stores nothing.
#[tokio::test]
async fn attenuate_keeps_a_legacy_localhost_row_it_carries_unchanged() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    let session = open_session(&mut conn).await;
    let user = proxenos_types::UserId(Uuid::parse_str(&session.user_id).unwrap());
    let session_id = proxenos_types::SessionId(Uuid::parse_str(&session.session_id).unwrap());

    let parent = h
        .kernel
        .capabilities
        .issue(
            policy_of(&[
                ("*.github.com", &[], Protocol::Https),
                ("localhost", &[2222, 2223], Protocol::Ssh),
            ]),
            CapabilityBinding::Session(session_id),
            user,
            session_id,
            None,
            "legacy-parent".into(),
        )
        .await
        .unwrap()
        .id
        .0
        .to_string();
    let before = list_scope(&mut conn, 2, "user").await.len();

    conn.send(&attenuate_frame(
        3,
        &parent,
        &policy_of(&[
            ("api.github.com", &[], Protocol::Https),
            ("localhost", &[2222, 2223], Protocol::Ssh),
        ]),
        "kept",
    ))
    .await
    .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::AttenuateCapability(_)) => {}
        other => panic!("an unchanged legacy row must not refuse the attenuation, got {other:?}"),
    }
    let with_child = list_scope(&mut conn, 4, "user").await.len();
    assert_eq!(with_child, before + 1, "the narrowed child was stored");

    conn.send(&attenuate_frame(
        5,
        &parent,
        &policy_of(&[("localhost", &[2222], Protocol::Ssh)]),
        "changed",
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("localhost"), "{msg}");
    assert_eq!(
        list_scope(&mut conn, 6, "user").await.len(),
        with_child,
        "no changed-row child stored"
    );

    drop(conn);
    h.shutdown().await;
}
