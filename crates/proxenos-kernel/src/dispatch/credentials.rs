// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Credential-broker dispatch — IPC tags 30–36 (foundation/phase-3).

use super::*;

// =============================================================================
// Credential broker dispatch (Phase 3 / workspace 0.0.2)
// =============================================================================
//
// All credential RPCs follow the same pattern as the capability
// RPCs: parse the IDs, fetch a CapabilityCheckPass via
// `engine.check`, hand off to the broker. There is one important
// extra concern -- inbound `bytes` fields carrying secret material
// (`EnrollCredentialRequest.secret`,
// `RotateCredentialRequest.new_secret`) must be moved into a
// `Zeroizing<Vec<u8>>` immediately after prost decode, with the
// original prost-owned buffer replaced by `Vec::new()`. This is
// the "prost has no allocator hook" workaround documented in the
// Phase 3 plan: prost emits owned `Vec<u8>` and never gives us a
// custom-buffer hook, so we shoulder the zeroize discipline at
// the dispatch boundary.

/// Ceiling on `IssueHandleRequest.ttl_seconds` — ten years, expressed as a
/// range check at the dispatch door (repo-correctness hardening, R9).
///
/// The wire field is a `uint64` with no bound of its own. Ten years is far past
/// any legitimate credential-handle lifetime and far short of both hazards it
/// closes: `OffsetDateTime`'s year-9999 ceiling (~2.5e11 s out), past which
/// `impl Add<Duration>` PANICS in the connection task, and 2^63, at which
/// `ttl.as_secs() as i64` wraps negative and mints a handle that is already
/// expired rather than refusing it.
const MAX_HANDLE_TTL_SECONDS: u64 = 10 * 365 * 24 * 60 * 60;

/// Handles `EnrollCredential`: stores a new secret via the broker, gated on a
/// supplied `CredentialManage` capability. The inbound secret bytes are
/// `Zeroizing`-wrapped at the dispatch boundary before anything else runs.
pub(crate) async fn handle_enroll_credential(
    ctx: &mut DispatchCtx<'_>,
    mut req: proto::EnrollCredentialRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    // Move secret bytes into a Zeroizing wrapper IMMEDIATELY, so
    // the prost-owned buffer is wiped on drop. The original
    // `req.secret` is replaced with Vec::new() before we yield the
    // task back to anyone else -- not load-bearing for correctness
    // but saves the daemon from accumulating dead secret bytes in
    // memory if the broker call hangs.
    let secret_bytes = Zeroizing::new(std::mem::take(&mut req.secret));

    let kind = match credential_kind_from_str(&req.kind) {
        Some(k) => k,
        None => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "unknown credential kind",
            )
            .await?;
            return Ok(());
        }
    };
    let expires_at = match parse_optional_rfc3339(&req.expires_at) {
        Ok(t) => t,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "expires_at is not RFC 3339",
            )
            .await?;
            return Ok(());
        }
    };

    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.manage_capability_id,
        &CapabilityGrant::CredentialManage,
        "enroll_credential",
    )
    .await?
    else {
        return Ok(());
    };

    // H.4 of v1-prelim-housekeeping: move the Zeroizing buffer
    // directly into the Secret via `From<Zeroizing<Vec<u8>>>`.
    // Previously this was `Secret::new(secret_bytes.to_vec())`,
    // which cloned the inner Vec into a brief non-Zeroizing
    // allocation; the From impl consumes the Zeroizing wrapper so
    // the same backing buffer flows into the broker.
    let secret = Secret::from(secret_bytes);
    let result = kernel
        .broker
        .enroll(
            pass,
            user_id,
            req.provider,
            kind,
            req.label,
            req.scopes,
            secret,
            expires_at,
            session_id,
        )
        .await;
    match result {
        Ok(cred) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::EnrollCredential(
                    proto::EnrollCredentialResponse {
                        credential_id: cred.id.0.to_string(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `ListCredentials`: an ungated metadata read scoped to the calling
/// user's credentials (metadata only — never secret bytes).
pub(crate) async fn handle_list_credentials(ctx: &mut DispatchCtx<'_>) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    match kernel.broker.list_for_user(user_id).await {
        Ok(creds) => {
            let metas = creds.iter().map(credential_to_metadata).collect();
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::ListCredentials(
                    proto::ListCredentialsResponse { credentials: metas },
                )),
            })
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `GetCredentialMetadata`: an ungated metadata read; another user's
/// credential answers `not_found` (ownership opacity — existence never leaks).
pub(crate) async fn handle_get_credential_metadata(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetCredentialMetadataRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let id = match Uuid::parse_str(&req.credential_id) {
        Ok(u) => CredentialId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "credential_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };
    match kernel.broker.get_metadata(id).await {
        Ok(Some(cred)) if cred.owner_user == user_id => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::GetCredentialMetadata(
                    proto::GetCredentialMetadataResponse {
                        metadata: Some(credential_to_metadata(&cred)),
                    },
                )),
            })
            .await?;
        }
        Ok(_) => {
            // Either no row, or row owned by a different user.
            // Same opacity rule as Phase 2 GetCapability: don't
            // leak whether the row exists.
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "credential not found",
            )
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RotateCredential`: replaces a caller-owned credential's secret,
/// gated on a supplied `CredentialManage` capability after the
/// ownership-opacity check; the new secret is `Zeroizing`-wrapped at the
/// dispatch boundary.
pub(crate) async fn handle_rotate_credential(
    ctx: &mut DispatchCtx<'_>,
    mut req: proto::RotateCredentialRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let secret_bytes = Zeroizing::new(std::mem::take(&mut req.new_secret));

    let id = match Uuid::parse_str(&req.credential_id) {
        Ok(u) => CredentialId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "credential_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };

    // Ownership opacity: NotFound for credentials owned by another
    // user (mirror Phase 2 capability dispatch).
    match kernel.broker.get_metadata(id).await {
        Ok(Some(c)) if c.owner_user == user_id => {}
        Ok(_) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "credential not found",
            )
            .await?;
            return Ok(());
        }
        Err(e) => {
            map_credential_error_to_wire(conn, request_id, e).await?;
            return Ok(());
        }
    }

    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.manage_capability_id,
        &CapabilityGrant::CredentialManage,
        "rotate_credential",
    )
    .await?
    else {
        return Ok(());
    };

    // H.4 of v1-prelim-housekeeping: see the matching comment in
    // `handle_enroll_credential`. Direct From-conversion avoids the
    // intermediate non-Zeroizing Vec.
    let secret = Secret::from(secret_bytes);
    match kernel.broker.rotate(pass, id, secret, session_id).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RotateCredential(
                    proto::RotateCredentialResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RevokeCredential`: revokes a caller-owned credential, gated on a
/// supplied `CredentialManage` capability after the ownership-opacity check.
pub(crate) async fn handle_revoke_credential(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RevokeCredentialRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let id = match Uuid::parse_str(&req.credential_id) {
        Ok(u) => CredentialId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "credential_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };

    match kernel.broker.get_metadata(id).await {
        Ok(Some(c)) if c.owner_user == user_id => {}
        Ok(_) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "credential not found",
            )
            .await?;
            return Ok(());
        }
        Err(e) => {
            map_credential_error_to_wire(conn, request_id, e).await?;
            return Ok(());
        }
    }

    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.manage_capability_id,
        &CapabilityGrant::CredentialManage,
        "revoke_credential",
    )
    .await?
    else {
        return Ok(());
    };

    match kernel.broker.revoke(pass, id, req.reason, session_id).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RevokeCredential(
                    proto::RevokeCredentialResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `IssueHandle`: mints a session- or task-bound use handle, gated on
/// a supplied `CredentialUse` capability that covers exactly this credential
/// and operation set (the lattice minimum).
pub(crate) async fn handle_issue_handle(
    ctx: &mut DispatchCtx<'_>,
    req: proto::IssueHandleRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let credential_id = match Uuid::parse_str(&req.credential_id) {
        Ok(u) => CredentialId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "credential_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };
    let granted_to_task = if req.granted_to_task.is_empty() {
        None
    } else {
        match Uuid::parse_str(&req.granted_to_task) {
            Ok(u) => Some(TaskId(u)),
            Err(_) => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "granted_to_task is not a UUID",
                )
                .await?;
                return Ok(());
            }
        }
    };
    // Translate operation strings -> typed enum.
    let mut allowed_operations: Vec<CredentialOperation> =
        Vec::with_capacity(req.allowed_operations.len());
    for s in &req.allowed_operations {
        match operation_from_str(s) {
            Some(op) => allowed_operations.push(op),
            None => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "unknown credential operation",
                )
                .await?;
                return Ok(());
            }
        }
    }
    let granted_to_session = if granted_to_task.is_some() {
        None
    } else {
        Some(session_id)
    };
    // `ttl_seconds` is a wire `uint64` and every sibling field on this request
    // has a `bad_request` arm; this one had none. Unbounded it reaches
    // `OffsetDateTime + Duration` in the broker, which panics past the year-9999
    // ceiling, and `as i64` wraps negative at 2^63 — minting an already-expired
    // handle instead of refusing. Range-check at the door, in the same shape as
    // `operation_from_str` above.
    if req.ttl_seconds > MAX_HANDLE_TTL_SECONDS {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "ttl_seconds exceeds the maximum handle lifetime",
        )
        .await?;
        return Ok(());
    }
    let ttl = std::time::Duration::from_secs(req.ttl_seconds);
    let use_count_limit = if req.use_count_limit == 0 {
        None
    } else {
        Some(req.use_count_limit)
    };

    // Required grant is the minimum -- one credential, one
    // operation set. The lattice check inside engine.check
    // confirms the supplied cap covers it.
    let required = CapabilityGrant::CredentialUse {
        credential_ids: vec![credential_id],
        operations: allowed_operations.clone(),
    };
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.use_capability_id,
        &required,
        "issue_handle",
    )
    .await?
    else {
        return Ok(());
    };

    let result = kernel
        .broker
        .issue_handle(
            pass,
            credential_id,
            granted_to_task,
            granted_to_session,
            allowed_operations,
            ttl,
            use_count_limit,
            session_id,
        )
        .await;
    match result {
        Ok(handle) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::IssueHandle(
                    proto::IssueHandleResponse {
                        handle_id: handle.id.0.to_string(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RevokeHandle`: revokes a use handle. No grant gate — ownership is
/// checked through the credential the handle points at (non-owned reads as
/// `not_found`, the same opacity rule).
pub(crate) async fn handle_revoke_handle(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RevokeHandleRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let id = match Uuid::parse_str(&req.handle_id) {
        Ok(u) => HandleId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "handle_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };

    // Ownership filter via the credential the handle points at.
    // Handles don't carry owner_user directly, so we look up the
    // handle, then the credential, then check ownership.
    let handle = match kernel.broker.get_handle(id).await {
        Ok(Some(h)) => h,
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "handle not found").await?;
            return Ok(());
        }
        Err(e) => {
            map_credential_error_to_wire(conn, request_id, e).await?;
            return Ok(());
        }
    };
    match kernel.broker.get_metadata(handle.credential_id).await {
        Ok(Some(c)) if c.owner_user == user_id => {}
        Ok(_) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "handle not found").await?;
            return Ok(());
        }
        Err(e) => {
            map_credential_error_to_wire(conn, request_id, e).await?;
            return Ok(());
        }
    }

    match kernel
        .broker
        .revoke_handle(id, req.reason, session_id)
        .await
    {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RevokeHandle(
                    proto::RevokeHandleResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_credential_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Translate a [`CredentialError`] to a `(wire_code, message)`
/// pair. No new wire codes were added in Phase 3 -- every variant
/// maps to one of the existing 8 strings (per the plan's
/// "no new wire error codes" normative invariant).
pub(crate) async fn map_credential_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: CredentialError,
) -> Result<(), KernelError> {
    let (code, message) = credential_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_credential_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
pub(crate) fn credential_error_wire_code(err: &CredentialError) -> (&'static str, String) {
    match err {
        CredentialError::NotFound => (error_codes::NOT_FOUND, "credential not found".to_string()),
        CredentialError::HandleNotFound => (error_codes::NOT_FOUND, "handle not found".to_string()),
        CredentialError::Revoked => (error_codes::REVOKED, "credential revoked".to_string()),
        CredentialError::HandleRevoked => (error_codes::REVOKED, "handle revoked".to_string()),
        CredentialError::HandleExpired => (error_codes::REVOKED, "handle expired".to_string()),
        CredentialError::HandleUseLimitExceeded => (
            error_codes::PERMISSION_DENIED,
            "handle use limit exceeded".to_string(),
        ),
        CredentialError::HandleBindingMismatch { .. } => (
            error_codes::PERMISSION_DENIED,
            "handle binding mismatch".to_string(),
        ),
        CredentialError::OperationNotPermitted(_) => (
            error_codes::PERMISSION_DENIED,
            "operation not permitted by handle".to_string(),
        ),
        CredentialError::AuthorizingCapabilityInvalid => (
            error_codes::REVOKED,
            "authorizing capability revoked or expired".to_string(),
        ),
        CredentialError::DuplicateLabel => (
            error_codes::BAD_REQUEST,
            "credential with this provider+label already exists".to_string(),
        ),
        CredentialError::NotAuthorized => {
            (error_codes::PERMISSION_DENIED, "not authorized".to_string())
        }
        CredentialError::InvalidInput(msg) => (error_codes::BAD_REQUEST, (*msg).to_string()),
        CredentialError::Backend(be) => match be {
            proxenos_credentials::BackendError::NotFound => (
                error_codes::NOT_FOUND,
                "backend entry not found".to_string(),
            ),
            proxenos_credentials::BackendError::PermissionDenied
            | proxenos_credentials::BackendError::Unavailable(_) => (
                error_codes::UNAVAILABLE,
                "credential backend unavailable".to_string(),
            ),
            proxenos_credentials::BackendError::Other(_) => {
                tracing::warn!(error = %err, "internal credential backend error");
                (error_codes::INTERNAL, "internal error".to_string())
            }
            // BackendError is #[non_exhaustive]; future variants
            // map to internal until they get explicit handling.
            _ => {
                tracing::warn!(error = %err, "unhandled backend error variant");
                (error_codes::INTERNAL, "internal error".to_string())
            }
        },
        CredentialError::AuditWrite(_) | CredentialError::Storage(_) => {
            tracing::warn!(error = %err, "internal credential error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        // CredentialError is #[non_exhaustive]; future variants
        // map to internal until they get explicit handling.
        _ => {
            tracing::warn!(error = %err, "unhandled credential error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

pub(crate) fn credential_to_metadata(cred: &Credential) -> proto::CredentialMetadata {
    proto::CredentialMetadata {
        id: cred.id.0.to_string(),
        provider: cred.provider.clone(),
        kind: credential_kind_str(cred.kind).to_string(),
        label: cred.label.clone(),
        scopes: cred.scopes.clone(),
        created_at: cred
            .created_at
            .format(&Rfc3339)
            .expect("Rfc3339 cannot fail on a valid OffsetDateTime"),
        last_used_at: cred
            .last_used_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        expires_at: cred
            .expires_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        revoked: cred.revoked_at.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_credentials::BackendError;

    /// The (code, message) table is an append-only wire contract shared by
    /// the sync and job doors; every constructible variant is pinned. The
    /// two arms this deliberately does NOT discriminate —
    /// `Backend(Other(_))` and `AuditWrite(_) | Storage(_)` — are
    /// output-identical to their wildcard fallbacks (`internal error`), so
    /// deleting them changes only a log line; see future/0074.
    #[test]
    fn credential_error_wire_codes_are_the_pinned_table() {
        use CredentialError as E;
        let cases: Vec<(E, &str, &str)> = vec![
            (E::NotFound, error_codes::NOT_FOUND, "credential not found"),
            (
                E::HandleNotFound,
                error_codes::NOT_FOUND,
                "handle not found",
            ),
            (E::Revoked, error_codes::REVOKED, "credential revoked"),
            (E::HandleRevoked, error_codes::REVOKED, "handle revoked"),
            (E::HandleExpired, error_codes::REVOKED, "handle expired"),
            (
                E::HandleUseLimitExceeded,
                error_codes::PERMISSION_DENIED,
                "handle use limit exceeded",
            ),
            (
                E::HandleBindingMismatch {
                    bound: None,
                    caller: None,
                },
                error_codes::PERMISSION_DENIED,
                "handle binding mismatch",
            ),
            (
                E::OperationNotPermitted(proxenos_capabilities::CredentialOperation::Generic),
                error_codes::PERMISSION_DENIED,
                "operation not permitted by handle",
            ),
            (
                E::AuthorizingCapabilityInvalid,
                error_codes::REVOKED,
                "authorizing capability revoked or expired",
            ),
            (
                E::DuplicateLabel,
                error_codes::BAD_REQUEST,
                "credential with this provider+label already exists",
            ),
            (
                E::NotAuthorized,
                error_codes::PERMISSION_DENIED,
                "not authorized",
            ),
            (
                E::InvalidInput("both session and task bindings"),
                error_codes::BAD_REQUEST,
                "both session and task bindings",
            ),
            (
                E::Backend(BackendError::NotFound),
                error_codes::NOT_FOUND,
                "backend entry not found",
            ),
            (
                E::Backend(BackendError::PermissionDenied),
                error_codes::UNAVAILABLE,
                "credential backend unavailable",
            ),
            (
                E::Backend(BackendError::Unavailable("secret service down".into())),
                error_codes::UNAVAILABLE,
                "credential backend unavailable",
            ),
            (
                E::Backend(BackendError::Other("platform said no".into())),
                error_codes::INTERNAL,
                "internal error",
            ),
        ];
        for (err, want_code, want_msg) in &cases {
            let (code, msg) = credential_error_wire_code(err);
            assert_eq!(&code, want_code, "{err:?}");
            assert_eq!(&msg, want_msg, "{err:?}");
        }
    }

    /// Every field of the metadata projection, byte-for-byte — a
    /// `Default::default()` here would silently blank the app's
    /// credentials pane.
    #[test]
    fn credential_to_metadata_carries_every_field() {
        use time::format_description::well_known::Rfc3339;
        let created = time::OffsetDateTime::from_unix_timestamp(1_755_000_000).unwrap();
        let used = created + time::Duration::hours(1);
        let expires = created + time::Duration::days(30);
        let cred = Credential {
            id: CredentialId(Uuid::parse_str("00000000-0000-4000-8000-0000000000c1").unwrap()),
            owner_user: UserId(Uuid::new_v4()),
            provider: "anthropic".into(),
            kind: proxenos_credentials::CredentialKind::ApiKey,
            label: "work-key".into(),
            scopes: vec!["inference".into()],
            created_at: created,
            last_used_at: Some(used),
            expires_at: Some(expires),
            revoked_at: Some(used),
            revoke_reason: Some("rotated away".into()),
        };
        let meta = credential_to_metadata(&cred);
        assert_eq!(meta.id, "00000000-0000-4000-8000-0000000000c1");
        assert_eq!(meta.provider, "anthropic");
        assert_eq!(meta.kind, "api_key");
        assert_eq!(meta.label, "work-key");
        assert_eq!(meta.scopes, vec!["inference".to_string()]);
        assert_eq!(meta.created_at, created.format(&Rfc3339).unwrap());
        assert_eq!(meta.last_used_at, used.format(&Rfc3339).unwrap());
        assert_eq!(meta.expires_at, expires.format(&Rfc3339).unwrap());
        assert!(meta.revoked);
    }
}
