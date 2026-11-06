// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Capability-management dispatch — IPC tags 20–24 (foundation/phase-2).

use super::*;

pub(crate) async fn map_capability_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: CapabilityError,
) -> Result<(), KernelError> {
    let (code, message) = capability_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_capability_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
pub(crate) fn capability_error_wire_code(err: &CapabilityError) -> (&'static str, String) {
    match err {
        CapabilityError::NotFound => (error_codes::NOT_FOUND, "capability not found".to_string()),
        CapabilityError::Revoked => (error_codes::REVOKED, "capability revoked".to_string()),
        CapabilityError::Expired => (error_codes::REVOKED, "capability expired".to_string()),
        CapabilityError::BindingMismatch => (
            error_codes::PERMISSION_DENIED,
            "capability binding mismatch".to_string(),
        ),
        CapabilityError::GrantExceeded => (
            error_codes::PERMISSION_DENIED,
            "requested grant exceeds capability".to_string(),
        ),
        CapabilityError::AttenuationOverreach => (
            error_codes::BAD_REQUEST,
            "attenuation widens parent grant".to_string(),
        ),
        CapabilityError::TemplateNotFound => {
            (error_codes::NOT_FOUND, "template not found".to_string())
        }
        CapabilityError::NotAuthorized => {
            (error_codes::PERMISSION_DENIED, "not authorized".to_string())
        }
        CapabilityError::InvalidBinding(msg) => (error_codes::BAD_REQUEST, (*msg).to_string()),
        CapabilityError::InvalidNetworkPolicy(msg) => {
            (error_codes::BAD_REQUEST, (*msg).to_string())
        }
        CapabilityError::GrantDecode(_)
        | CapabilityError::Storage(_)
        | CapabilityError::AuditWrite(_) => {
            tracing::warn!(error = %err, "internal capability error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

/// gortyn/5.1 P5-1a: the fleet-seat shape rule at the two doors that WRITE a
/// grant row — `IssueCapability` and `AttenuateCapability`'s child. Decode
/// stays lenient (a stored pre-rule row must keep listing and revoking), so
/// the rule runs here, before persistence. Attenuation's subset check does
/// not establish it: a legacy `*.mesh` parent admits `bad.mesh` as a child.
/// future/0158's write-door address rule rides the same two doors for the
/// same reasons (a legacy `*.localhost` parent admits an `app.localhost`
/// child). An attenuation's `parent` is the stored row it narrows: the
/// address rule then judges only the destinations the child adds or
/// changes, as the recipe store's update does, so a legacy row carried
/// through unchanged is kept (refused at dial) and never refuses the
/// attenuation. The shape rule still judges the whole child
/// (`owed/release-readiness/t13/32`).
fn check_grant_write_rules(
    grant: &CapabilityGrant,
    parent: Option<&CapabilityGrant>,
) -> Result<(), CapabilityError> {
    match grant {
        CapabilityGrant::NetworkPolicy(policy) => {
            policy.check_mesh_shape()?;
            match parent {
                Some(CapabilityGrant::NetworkPolicy(stored)) => {
                    policy.check_write_addresses_beside(stored)
                }
                _ => policy.check_write_addresses(),
            }
        }
        _ => Ok(()),
    }
}

pub(crate) fn parse_binding_string(
    s: &str,
    session: SessionId,
    user: UserId,
) -> Option<CapabilityBinding> {
    if s == "session" {
        return Some(CapabilityBinding::Session(session));
    }
    if s == "user" {
        return Some(CapabilityBinding::User(user));
    }
    if let Some(rest) = s.strip_prefix("task:")
        && let Ok(uuid) = Uuid::parse_str(rest)
    {
        return Some(CapabilityBinding::Task(TaskId(uuid)));
    }
    None
}

pub(crate) fn capability_to_summary(cap: &Capability) -> proto::CapabilitySummary {
    let binding = if cap.bound_to_task.is_some() {
        binding_kind_str(proxenos_capabilities::BindingKind::TaskBound)
    } else if cap.bound_to_session.is_some() {
        binding_kind_str(proxenos_capabilities::BindingKind::SessionBound)
    } else {
        binding_kind_str(proxenos_capabilities::BindingKind::UserBound)
    };
    proto::CapabilitySummary {
        id: cap.id.0.to_string(),
        grant_kind: grant_kind_str(&cap.grant).to_string(),
        binding: binding.to_string(),
        parent_id: cap.parent_id.map(|p| p.0.to_string()).unwrap_or_default(),
        issued_at: cap
            .issued_at
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime"),
        expires_at: cap
            .expires_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        revoked: cap.revoked_at.is_some(),
        label: cap.label.clone(),
    }
}

/// Handles `ListCapabilities`: an ungated read over a `session` | `task:<id>` |
/// `user` | `user:live` scope, filtered to capabilities the calling user owns.
///
/// # `user:live` (gortyn/4.4)
///
/// A new accepted SPELLING of the existing free-form `scope` string — not a
/// proto field, so an older daemon answers the typed `bad_request` below
/// rather than silently ignoring a filter it does not implement (version skew
/// fails closed). It exists because `user` returns EVERY row the owner has
/// ever held — 57,273 on a seat this project dogfoods, several MB against the
/// 16 MiB frame cap — while the arm verb only needs to know which halves are
/// still standing.
///
/// **It means UNREVOKED and USER-BOUND, and nothing more than that.** Two
/// consequences, both deliberate and both the caller's to know:
/// - a live SESSION-bound or TASK-bound row is NOT returned. This is not
///   "every live row you hold"; it is "the rows that outlive the session
///   asking", which is the set a door can be armed with.
/// - an EXPIRED row IS returned. Expiry is a clock read, and the summary
///   already carries `expires_at`; the daemon does not hide a row the caller
///   can judge for itself. (The arm verb refuses to reuse any half carrying
///   one, precisely because it cannot judge it.)
pub(crate) async fn handle_list_capabilities(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListCapabilitiesRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let caps = match req.scope.as_str() {
        "session" => kernel.capabilities.list_for_session(session_id).await?,
        "user" => kernel.capabilities.list_for_user(user_id).await?,
        "user:live" => {
            kernel
                .capabilities
                .list_live_user_bound(user_id, proxenos_capabilities::GRANT_KIND_STRINGS)
                .await?
        }
        other if other.starts_with("task:") => {
            let raw = &other[5..];
            match Uuid::parse_str(raw) {
                Ok(u) => kernel.capabilities.list_for_task(TaskId(u)).await?,
                Err(_) => {
                    send_error(
                        conn,
                        request_id,
                        error_codes::BAD_REQUEST,
                        "task scope: id is not a UUID",
                    )
                    .await?;
                    return Ok(());
                }
            }
        }
        _ => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "scope must be 'session' | 'task:<id>' | 'user' | 'user:live'",
            )
            .await?;
            return Ok(());
        }
    };
    // Ownership filter: only return rows owned by the calling session's
    // user. Multi-user isolation is enforced here (capabilities table
    // FK already prevents cross-user inserts).
    let summaries = caps
        .into_iter()
        .filter(|c| c.owner_user == user_id)
        .map(|c| capability_to_summary(&c))
        .collect();
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::ListCapabilities(
            proto::ListCapabilitiesResponse {
                capabilities: summaries,
            },
        )),
    })
    .await?;
    Ok(())
}

/// Handles `GetCapability`: an ungated single-row read; another user's
/// capability answers `not_found` (ownership opacity — existence never leaks).
pub(crate) async fn handle_get_capability(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetCapabilityRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let cap_id = match Uuid::parse_str(&req.capability_id) {
        Ok(u) => CapabilityId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "capability_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };
    let cap = kernel.capabilities.get(cap_id).await?;
    let cap = match cap {
        Some(c) if c.owner_user == user_id => c,
        Some(_) => {
            // Ownership mismatch; refuse without leaking that the row
            // exists.
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "capability not found",
            )
            .await?;
            return Ok(());
        }
        None => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "capability not found",
            )
            .await?;
            return Ok(());
        }
    };
    let payload = proxenos_capabilities::encode_grant(&cap.grant);
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::GetCapability(
            proto::GetCapabilityResponse {
                summary: Some(capability_to_summary(&cap)),
                grant_payload: payload,
            },
        )),
    })
    .await?;
    Ok(())
}

/// Handles `IssueCapability`: mints a capability from the decoded grant, gated
/// on the session HOLDING `CapabilityIssue` (intentionally not
/// delegation-bounded in v1 — ADR 0007 D2, the owner-admin primitive).
pub(crate) async fn handle_issue_capability(
    ctx: &mut DispatchCtx<'_>,
    req: proto::IssueCapabilityRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !require_session_grant(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &CapabilityGrant::CapabilityIssue,
        "issue_capability",
    )
    .await?
    {
        return Ok(());
    }
    let grant = match decode_grant(&req.grant_payload) {
        Ok(g) => g,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "grant_payload could not be decoded",
            )
            .await?;
            return Ok(());
        }
    };
    if let Err(e) = check_grant_write_rules(&grant, None) {
        return map_capability_error_to_wire(conn, request_id, e).await;
    }

    // ADR 0007: issuance is intentionally NOT delegation-bounded in v1.
    // `CapabilityIssue` is the deliberate primitive for minting SCOPED,
    // per-resource capabilities the issuer does not itself hold: the
    // credential broker mints a `CredentialUse` per handle, and 4.8 mints
    // a `SandboxExec` per sandbox, this way. v1 safety rests on (a)
    // `CapabilityIssue` being seeded owner-only and (b) sandboxes being
    // unable to open a session at all (the per-sandbox
    // control-channel-only listener, ADR 0007 D1) -- so the only holder
    // is the host owner = trust root, for whom self-issuance is not an
    // escalation. Bounding issue-authority for the non-root principals of
    // v2/v3 (fleet peers, sub-agents) needs a real delegation model
    // (delegate-only-what-you-hold PLUS scoped minting) and is deferred;
    // see docs/architecture/capabilities.md and docs/future.

    let binding = match parse_binding_string(&req.binding, session_id, user_id) {
        Some(b) => b,
        None => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "binding must be 'session' | 'task:<id>' | 'user'",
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
                "expires_at must be RFC 3339 or empty",
            )
            .await?;
            return Ok(());
        }
    };
    match kernel
        .capabilities
        .issue(grant, binding, user_id, session_id, expires_at, req.label)
        .await
    {
        Ok(cap) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::IssueCapability(
                    proto::IssueCapabilityResponse {
                        capability_id: cap.id.0.to_string(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_capability_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `AttenuateCapability`: derives a child capability (child ≤ parent
/// under the `Attenuable` lattice, enforced by the engine), gated on
/// `CapabilityIssue` plus caller ownership of the parent.
pub(crate) async fn handle_attenuate_capability(
    ctx: &mut DispatchCtx<'_>,
    req: proto::AttenuateCapabilityRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !require_session_grant(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &CapabilityGrant::CapabilityIssue,
        "attenuate_capability",
    )
    .await?
    {
        return Ok(());
    }
    let parent_id = match Uuid::parse_str(&req.parent_id) {
        Ok(u) => CapabilityId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "parent_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };
    // Ownership check: parent must belong to this user.
    let parent = match kernel.capabilities.get(parent_id).await? {
        Some(parent) if parent.owner_user == user_id => parent,
        Some(_) | None => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "parent capability not found",
            )
            .await?;
            return Ok(());
        }
    };
    let child_grant = match decode_grant(&req.child_grant_payload) {
        Ok(g) => g,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "child_grant_payload could not be decoded",
            )
            .await?;
            return Ok(());
        }
    };
    if let Err(e) = check_grant_write_rules(&child_grant, Some(&parent.grant)) {
        return map_capability_error_to_wire(conn, request_id, e).await;
    }
    let binding = match parse_binding_string(&req.binding, session_id, user_id) {
        Some(b) => b,
        None => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "binding must be 'session' | 'task:<id>' | 'user'",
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
                "expires_at must be RFC 3339 or empty",
            )
            .await?;
            return Ok(());
        }
    };
    match kernel
        .capabilities
        .attenuate(
            parent_id,
            child_grant,
            binding,
            session_id,
            expires_at,
            req.label,
        )
        .await
    {
        Ok(cap) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::AttenuateCapability(
                    proto::AttenuateCapabilityResponse {
                        capability_id: cap.id.0.to_string(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_capability_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RevokeCapability`: cascade-revokes a caller-owned capability. No
/// grant gate — ownership is the authority here; non-owned ids answer
/// `not_found`.
pub(crate) async fn handle_revoke_capability(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RevokeCapabilityRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let cap_id = match Uuid::parse_str(&req.capability_id) {
        Ok(u) => CapabilityId(u),
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "capability_id is not a UUID",
            )
            .await?;
            return Ok(());
        }
    };
    // Ownership check: caller must own the capability (engine doesn't
    // enforce this — IPC is the right layer per the PRD).
    match kernel.capabilities.get(cap_id).await? {
        Some(c) if c.owner_user == user_id => {}
        Some(_) | None => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "capability not found",
            )
            .await?;
            return Ok(());
        }
    };
    match kernel
        .capabilities
        .revoke(cap_id, req.reason, session_id)
        .await
    {
        Ok(count) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RevokeCapability(
                    proto::RevokeCapabilityResponse {
                        cascade_count: count,
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_capability_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The (code, message) table shared by the sync and job doors — every
    /// mappable variant pinned (the three internal-collapse variants carry
    /// foreign inner errors and land on the same `internal` pair).
    #[test]
    fn capability_error_wire_codes_are_the_pinned_table() {
        use CapabilityError as E;
        let cases: Vec<(E, &str, &str)> = vec![
            (E::NotFound, error_codes::NOT_FOUND, "capability not found"),
            (E::Revoked, error_codes::REVOKED, "capability revoked"),
            (E::Expired, error_codes::REVOKED, "capability expired"),
            (
                E::BindingMismatch,
                error_codes::PERMISSION_DENIED,
                "capability binding mismatch",
            ),
            (
                E::GrantExceeded,
                error_codes::PERMISSION_DENIED,
                "requested grant exceeds capability",
            ),
            (
                E::AttenuationOverreach,
                error_codes::BAD_REQUEST,
                "attenuation widens parent grant",
            ),
            (
                E::TemplateNotFound,
                error_codes::NOT_FOUND,
                "template not found",
            ),
            (
                E::NotAuthorized,
                error_codes::PERMISSION_DENIED,
                "not authorized",
            ),
            (
                E::InvalidBinding("task binding requires a task id"),
                error_codes::BAD_REQUEST,
                "task binding requires a task id",
            ),
            (
                E::InvalidNetworkPolicy("empty destination set"),
                error_codes::BAD_REQUEST,
                "empty destination set",
            ),
        ];
        for (err, want_code, want_msg) in &cases {
            let (code, msg) = capability_error_wire_code(err);
            assert_eq!(&code, want_code, "{err:?}");
            assert_eq!(&msg, want_msg, "{err:?}");
        }
    }

    /// The three accepted binding spellings, and both refusal shapes.
    /// (`CapabilityBinding` has no `PartialEq`, so pattern-match.)
    #[test]
    fn parse_binding_string_accepts_exactly_the_three_spellings() {
        let session = SessionId(Uuid::new_v4());
        let user = UserId(Uuid::new_v4());
        assert!(matches!(
            parse_binding_string("session", session, user),
            Some(CapabilityBinding::Session(s)) if s == session
        ));
        assert!(matches!(
            parse_binding_string("user", session, user),
            Some(CapabilityBinding::User(u)) if u == user
        ));
        let task = Uuid::new_v4();
        assert!(matches!(
            parse_binding_string(&format!("task:{task}"), session, user),
            Some(CapabilityBinding::Task(t)) if t == TaskId(task)
        ));
        assert!(parse_binding_string("task:not-a-uuid", session, user).is_none());
        assert!(parse_binding_string("anything-else", session, user).is_none());
    }
}
