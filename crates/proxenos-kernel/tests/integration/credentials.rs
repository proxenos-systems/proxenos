// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the credential-broker dispatch handlers (IPC tags
//! 30–36) over the shared [`crate::handshake::Harness`] — the in-crate
//! mirror of `proxenos-daemon`'s `credentials_e2e.rs`, so the kernel's own
//! mutation gate can see this surface. The harness broker is
//! `MemoryBackend`-backed: no OS keychain, synthetic secret bytes only.

#![cfg(unix)]

use crate::handshake::{
    Harness, expect_error, issue_capability_frame, open_session, recv_frame, seed_user_b,
};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityGrant, CheckContext, CredentialOperation,
};
use proxenos_credentials::{CredentialKind, Secret};
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_types::{CredentialId, SessionId, UserId};
use uuid::Uuid;

fn enroll_frame(req_id: u64, label: &str, manage_cap: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::EnrollCredential(
            proto::EnrollCredentialRequest {
                provider: "anthropic".into(),
                kind: "api_key".into(),
                label: label.into(),
                scopes: vec!["inference".into()],
                secret: b"sk-ant-api03-test-bytes".to_vec(),
                expires_at: String::new(),
                manage_capability_id: manage_cap.into(),
            },
        )),
    }
}

fn get_metadata_frame(req_id: u64, credential_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetCredentialMetadata(
            proto::GetCredentialMetadataRequest {
                credential_id: credential_id.into(),
            },
        )),
    }
}

fn rotate_frame(req_id: u64, credential_id: &str, manage_cap: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RotateCredential(
            proto::RotateCredentialRequest {
                credential_id: credential_id.into(),
                new_secret: b"sk-ant-api03-rotated".to_vec(),
                manage_capability_id: manage_cap.into(),
            },
        )),
    }
}

fn revoke_frame(req_id: u64, credential_id: &str, manage_cap: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RevokeCredential(
            proto::RevokeCredentialRequest {
                credential_id: credential_id.into(),
                reason: "test".into(),
                manage_capability_id: manage_cap.into(),
            },
        )),
    }
}

fn issue_handle_frame(
    req_id: u64,
    credential_id: &str,
    use_count_limit: u32,
    use_cap: &str,
) -> proto::ClientFrame {
    issue_handle_frame_with_ttl(req_id, credential_id, use_count_limit, use_cap, 3600)
}

fn issue_handle_frame_with_ttl(
    req_id: u64,
    credential_id: &str,
    use_count_limit: u32,
    use_cap: &str,
    ttl_seconds: u64,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::IssueHandle(
            proto::IssueHandleRequest {
                credential_id: credential_id.into(),
                granted_to_task: String::new(),
                allowed_operations: vec!["http_auth_bearer".into()],
                ttl_seconds,
                use_count_limit,
                use_capability_id: use_cap.into(),
            },
        )),
    }
}

fn revoke_handle_frame(req_id: u64, handle_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RevokeHandle(
            proto::RevokeHandleRequest {
                handle_id: handle_id.into(),
                reason: "test".into(),
            },
        )),
    }
}

/// Mint a session-bound capability over the wire and return its id.
/// The owner session holds the seeded `CapabilityIssue`, so this is pure
/// dispatch — no engine back-door.
async fn wire_issue(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    grant: &CapabilityGrant,
    label: &str,
) -> String {
    conn.send(&issue_capability_frame(req_id, grant, "session", "", label))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
        other => panic!("expected IssueCapability, got {other:?}"),
    }
}

async fn wire_enroll(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    label: &str,
    manage_cap: &str,
) -> String {
    conn.send(&enroll_frame(req_id, label, manage_cap))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, req_id);
    match frame.body {
        Some(proto::server_frame::Body::EnrollCredential(r)) => r.credential_id,
        other => panic!("expected EnrollCredential, got {other:?}"),
    }
}

/// Enroll + read back + list: the metadata round-trip every credential
/// mirror test in `credentials_e2e.rs` starts from.
#[tokio::test]
async fn enroll_get_and_list_round_trip() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let manage = wire_issue(&mut conn, 2, &CapabilityGrant::CredentialManage, "cm").await;
    let cred_a = wire_enroll(&mut conn, 3, "work-key", &manage).await;
    let _cred_b = wire_enroll(&mut conn, 4, "spare-key", &manage).await;

    conn.send(&get_metadata_frame(5, &cred_a)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetCredentialMetadata(r)) => {
            let m = r.metadata.expect("metadata present");
            assert_eq!(m.id, cred_a);
            assert_eq!(m.provider, "anthropic");
            assert_eq!(m.kind, "api_key");
            assert_eq!(m.label, "work-key");
            assert!(!m.revoked);
        }
        other => panic!("expected GetCredentialMetadata, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::ListCredentials(
            proto::ListCredentialsRequest {},
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListCredentials(r)) => {
            let mut labels: Vec<_> = r.credentials.iter().map(|c| c.label.clone()).collect();
            labels.sort();
            assert_eq!(
                labels,
                vec!["spare-key".to_string(), "work-key".to_string()]
            );
        }
        other => panic!("expected ListCredentials, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// A broker-level refusal maps through the wire table: enrolling the same
/// provider+label twice answers `bad_request` with the DuplicateLabel
/// message (the error-frame path a stubbed mapper would silently drop).
#[tokio::test]
async fn duplicate_label_maps_to_bad_request() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let manage = wire_issue(&mut conn, 2, &CapabilityGrant::CredentialManage, "cm").await;
    wire_enroll(&mut conn, 3, "dup", &manage).await;
    conn.send(&enroll_frame(4, "dup", &manage)).await.unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "credential with this provider+label already exists");

    drop(conn);
    h.shutdown().await;
}

/// Rotate then revoke an OWN credential — the ownership guards must admit
/// the owner (a flipped comparison turns both into `not_found`).
#[tokio::test]
async fn rotate_and_revoke_own_credential() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let manage = wire_issue(&mut conn, 2, &CapabilityGrant::CredentialManage, "cm").await;
    let cred = wire_enroll(&mut conn, 3, "rotating", &manage).await;

    conn.send(&rotate_frame(4, &cred, &manage)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(
        matches!(
            frame.body,
            Some(proto::server_frame::Body::RotateCredential(_))
        ),
        "the owner rotates their own credential"
    );

    conn.send(&revoke_frame(5, &cred, &manage)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(
        matches!(
            frame.body,
            Some(proto::server_frame::Body::RevokeCredential(_))
        ),
        "the owner revokes their own credential"
    );

    conn.send(&get_metadata_frame(6, &cred)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetCredentialMetadata(r)) => {
            assert!(r.metadata.expect("metadata present").revoked);
        }
        other => panic!("expected GetCredentialMetadata, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// Repo-correctness hardening R9: `IssueHandleRequest.ttl_seconds` is a wire
/// `uint64` and reached the broker with no range check at all, while every
/// sibling field on the request has a `bad_request` arm.
///
/// Two distinct hazards, both asserted here:
///
/// - `u64::MAX` casts to `-1i64`, so `now + Duration::seconds(-1)` lands in the
///   PAST — pre-fix the daemon minted a handle that was already expired
///   (checked later at `h.expires_at <= now`) and answered `Ok`.
/// - Anything past `OffsetDateTime`'s year-9999 ceiling (~2.5e11 s out) hit
///   `impl Add<Duration> for OffsetDateTime`, which is
///   `checked_add(..).expect(..)` — a PANIC in the dispatch connection task,
///   which also skips the session cleanup on the way out.
///
/// The connection surviving to answer a fourth request is part of the
/// assertion: a panicking handler takes the task with it.
#[tokio::test]
async fn an_out_of_range_handle_ttl_is_refused_not_minted_or_panicked() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let manage = wire_issue(&mut conn, 2, &CapabilityGrant::CredentialManage, "cm").await;
    let cred = wire_enroll(&mut conn, 3, "ttl-range", &manage).await;
    let cred_id = CredentialId(Uuid::parse_str(&cred).unwrap());
    let use_cap = wire_issue(
        &mut conn,
        4,
        &CapabilityGrant::CredentialUse {
            credential_ids: vec![cred_id],
            operations: vec![CredentialOperation::HttpAuthBearer],
        },
        "cu",
    )
    .await;

    // (5) the wrap-negative arm, (6) the year-9999 panic arm, (7) one past the
    // documented ceiling.
    for (req_id, ttl) in [
        (5u64, u64::MAX),
        (6, 1u64 << 62),
        (7, 10 * 365 * 24 * 60 * 60 + 1),
    ] {
        conn.send(&issue_handle_frame_with_ttl(
            req_id, &cred, 0, &use_cap, ttl,
        ))
        .await
        .unwrap();
        let msg = expect_error(&mut conn, req_id, error_codes::BAD_REQUEST).await;
        assert!(
            msg.contains("ttl_seconds"),
            "the refusal names the field: {msg}"
        );
    }

    // The connection is still alive — no handler panicked. A legitimate TTL
    // still mints.
    conn.send(&issue_handle_frame_with_ttl(8, &cred, 0, &use_cap, 3600))
        .await
        .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::IssueHandle(_)) => {}
        other => panic!("expected IssueHandle after the refusals, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// Handle issuance + the use-count sentinel (wire `0` = unlimited = stored
/// `None`; a non-zero limit is stored as-is) + revocation through the
/// credential-ownership chain.
#[tokio::test]
async fn issue_and_revoke_handles_with_use_count_sentinel() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    let manage = wire_issue(&mut conn, 2, &CapabilityGrant::CredentialManage, "cm").await;
    let cred = wire_enroll(&mut conn, 3, "handled", &manage).await;
    let cred_id = CredentialId(Uuid::parse_str(&cred).unwrap());
    let use_cap = wire_issue(
        &mut conn,
        4,
        &CapabilityGrant::CredentialUse {
            credential_ids: vec![cred_id],
            operations: vec![CredentialOperation::HttpAuthBearer],
        },
        "cu",
    )
    .await;

    let mut handle_ids = Vec::new();
    for (req_id, limit) in [(5u64, 0u32), (6, 3)] {
        conn.send(&issue_handle_frame(req_id, &cred, limit, &use_cap))
            .await
            .unwrap();
        let frame = recv_frame(&mut conn).await;
        match frame.body {
            Some(proto::server_frame::Body::IssueHandle(r)) => handle_ids.push(r.handle_id),
            other => panic!("expected IssueHandle, got {other:?}"),
        }
    }

    // The sentinel translation is observable on the stored handle rows.
    let h0 = h
        .kernel
        .broker
        .get_handle(proxenos_types::HandleId(
            Uuid::parse_str(&handle_ids[0]).unwrap(),
        ))
        .await
        .unwrap()
        .expect("handle 0 exists");
    assert_eq!(h0.use_count_limit, None, "wire 0 = unlimited");
    let h1 = h
        .kernel
        .broker
        .get_handle(proxenos_types::HandleId(
            Uuid::parse_str(&handle_ids[1]).unwrap(),
        ))
        .await
        .unwrap()
        .expect("handle 1 exists");
    assert_eq!(h1.use_count_limit, Some(3));

    conn.send(&revoke_handle_frame(7, &handle_ids[0]))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(
        matches!(frame.body, Some(proto::server_frame::Body::RevokeHandle(_))),
        "the owner revokes their own handle"
    );

    drop(conn);
    h.shutdown().await;
}

/// Mint user B's rows through the REAL engine + broker (no schema-coupled
/// inserts beyond the identity trio): B's `CredentialManage` /
/// `CredentialUse` capabilities, one credential, one handle.
async fn seed_b_credential_and_handle(
    h: &Harness,
    b_user: UserId,
    b_session: SessionId,
) -> (String, String, String) {
    let manage_cap = h
        .kernel
        .capabilities
        .issue(
            CapabilityGrant::CredentialManage,
            CapabilityBinding::Session(b_session),
            b_user,
            b_session,
            None,
            "b-manage".into(),
        )
        .await
        .unwrap();
    let pass = h
        .kernel
        .capabilities
        .check(
            manage_cap.id,
            &CapabilityGrant::CredentialManage,
            CheckContext {
                calling_task: None,
                calling_session: Some(b_session),
                calling_sandbox: None,
                operation_summary: "b-enroll".into(),
            },
        )
        .await
        .unwrap();
    let cred = h
        .kernel
        .broker
        .enroll(
            pass,
            b_user,
            "anthropic".into(),
            CredentialKind::ApiKey,
            "b-key".into(),
            vec![],
            Secret::new(b"sk-ant-api03-user-b".to_vec()),
            None,
            b_session,
        )
        .await
        .unwrap();
    let use_grant = CapabilityGrant::CredentialUse {
        credential_ids: vec![cred.id],
        operations: vec![CredentialOperation::HttpAuthBearer],
    };
    let use_cap = h
        .kernel
        .capabilities
        .issue(
            use_grant.clone(),
            CapabilityBinding::Session(b_session),
            b_user,
            b_session,
            None,
            "b-use".into(),
        )
        .await
        .unwrap();
    let use_pass = h
        .kernel
        .capabilities
        .check(
            use_cap.id,
            &use_grant,
            CheckContext {
                calling_task: None,
                calling_session: Some(b_session),
                calling_sandbox: None,
                operation_summary: "b-issue-handle".into(),
            },
        )
        .await
        .unwrap();
    let handle = h
        .kernel
        .broker
        .issue_handle(
            use_pass,
            cred.id,
            None,
            Some(b_session),
            vec![CredentialOperation::HttpAuthBearer],
            std::time::Duration::from_secs(3600),
            None,
            b_session,
        )
        .await
        .unwrap();
    (
        cred.id.0.to_string(),
        handle.id.0.to_string(),
        manage_cap.id.0.to_string(),
    )
}

/// Ownership opacity, the discriminating direction: rows that EXIST but
/// belong to user B answer the same `not_found` a nonexistent id does — on
/// every credential surface, and on the supplied-capability gate itself. A
/// guard flipped to `true` serves B's rows to A and fails each arm here.
#[tokio::test]
async fn cross_user_rows_read_not_found() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let (b_user, b_session) = seed_user_b(h.store.as_ref().unwrap().pool()).await;
    let (b_cred, b_handle, b_manage_cap) =
        seed_b_credential_and_handle(&h, b_user, b_session).await;
    let a_manage = wire_issue(&mut conn, 2, &CapabilityGrant::CredentialManage, "cm").await;

    conn.send(&get_metadata_frame(3, &b_cred)).await.unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "credential not found");

    conn.send(&rotate_frame(4, &b_cred, &a_manage))
        .await
        .unwrap();
    expect_error(&mut conn, 4, error_codes::NOT_FOUND).await;

    conn.send(&revoke_frame(5, &b_cred, &a_manage))
        .await
        .unwrap();
    expect_error(&mut conn, 5, error_codes::NOT_FOUND).await;

    conn.send(&revoke_handle_frame(6, &b_handle)).await.unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "handle not found");

    // The supplied-capability gate has the same opacity: naming B's
    // capability id reads exactly like a nonexistent one.
    conn.send(&enroll_frame(7, "via-b-cap", &b_manage_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    // And B's rows are untouched: still present, not revoked.
    let meta = h
        .kernel
        .broker
        .get_metadata(CredentialId(Uuid::parse_str(&b_cred).unwrap()))
        .await
        .unwrap()
        .expect("B's credential still exists");
    assert!(meta.revoked_at.is_none(), "A's probes changed nothing");

    drop(conn);
    h.shutdown().await;
}
