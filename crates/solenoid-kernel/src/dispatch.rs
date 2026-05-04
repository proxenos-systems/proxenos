//! Per-connection IPC dispatch.
//!
//! [`handle_connection`] runs the entire session lifecycle for a single
//! verified peer connection: it reads the mandatory `OpenSession`
//! handshake, opens a session in the identity store, then dispatches
//! subsequent client frames (`Ping`, `GetIdentity`, `QueryAudit`,
//! `CloseSession`) until the client disconnects, the session is
//! closed, or the supplied [`CancellationToken`] fires. On exit it
//! always emits `session.closed` via the identity store.

use crate::error_codes;
use crate::{Kernel, KernelError};

use solenoid_audit::AuditQuery;
use solenoid_capabilities::{
    Attenuable, Capability, CapabilityBinding, CapabilityError, CapabilityGrant, CheckContext,
    binding_kind_str, decode_grant, grant_kind_str,
};
use solenoid_identity::{ClientInfo, IdentityError, OsUserInfo};
use solenoid_ipc::{Connection, IpcError, OsUserName, lookup_local_user};
use solenoid_proto::ipc as proto;
use solenoid_types::{CapabilityId, SessionId, TaskId, UserId};
use std::sync::Arc;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Server-side cap on a single `QueryAudit` response. Keeps a malicious
/// or unbounded client from forcing the daemon to materialise an
/// arbitrarily large vector of rows. Pinned conservatively under the
/// 16 MiB frame cap so even maximally-sized payloads stay under it.
const MAX_QUERY_LIMIT: u32 = 10_000;

/// Drive one connection's session lifecycle to completion.
pub async fn handle_connection(
    kernel: Arc<Kernel>,
    mut conn: Connection,
    shutdown: CancellationToken,
) -> Result<(), KernelError> {
    let peer = *conn.peer();

    // 1. Mandatory OpenSession handshake.
    let first = match conn.recv::<proto::ClientFrame>().await? {
        Some(f) => f,
        None => return Ok(()),
    };
    let (request_id, open_req) = match first.body {
        Some(proto::client_frame::Body::OpenSession(req)) => (first.request_id, req),
        _ => {
            send_error(
                &mut conn,
                first.request_id,
                error_codes::UNAUTHENTICATED,
                "first frame must be OpenSession",
            )
            .await?;
            return Ok(());
        }
    };

    // 2. Resolve OS user identity for this peer.
    let name = lookup_local_user(peer.uid).unwrap_or_else(|| OsUserName {
        username: format!("user-{}", peer.uid),
        display_name: format!("UID {}", peer.uid),
    });
    let os_user = OsUserInfo {
        uid_or_sid: peer.uid.to_string(),
        username: name.username,
        display_name: name.display_name,
    };

    // 3. Find or create the user record.
    let user = match kernel.identity.get_or_create_local_user(os_user).await {
        Ok(u) => u,
        Err(IdentityError::AutoCreateRefused) => {
            tracing::error!(
                peer_uid = peer.uid,
                "auto-create refused; should be unreachable under peer-cred verification"
            );
            send_error(
                &mut conn,
                request_id,
                error_codes::INTERNAL,
                "internal error",
            )
            .await?;
            return Ok(());
        }
        Err(e) => return Err(KernelError::from(e)),
    };

    // 4. Open the session (auto-emits session.opened).
    let client = ClientInfo {
        name: open_req.client_name,
        version: open_req.client_version,
        host: open_req.client_host,
    };
    let session = kernel.identity.open_session(&user, client).await?;
    let session_id = session.id;

    // 5. Instantiate the user's session-bound capability templates.
    //    Each template instantiation emits its own `capability.issued`
    //    audit entry; we report the count to the client so it can decide
    //    whether to call ListCapabilities for the IDs.
    let bindings = kernel.identity.list_role_bindings(user.id).await?;
    let role_ids: Vec<String> = bindings.iter().map(|rb| rb.role_id.clone()).collect();
    let issued = kernel
        .capabilities
        .instantiate_session_capabilities(&role_ids, user.id, session_id)
        .await?;

    // 6. Send OpenSessionResponse echoing the handshake request_id.
    let response = proto::OpenSessionResponse {
        session_id: session.id.to_string(),
        user_id: user.id.to_string(),
        user_handle: user.handle.clone(),
        bindings: bindings
            .into_iter()
            .map(|rb| proto::RoleBinding {
                role_id: rb.role_id,
                scope: rb.scope,
            })
            .collect(),
        expires_at: session
            .expires_at
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime"),
        capabilities_issued: issued.len() as u32,
    };
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::OpenSession(response)),
    })
    .await?;

    // 7. Dispatch loop. `close_reason` is set on every exit path so the
    //    final `close_session` records what caused the disconnect.
    let mut close_reason: &'static str = "client_disconnect";
    let dispatch_result = run_dispatch(
        &kernel,
        &mut conn,
        &user,
        session_id,
        &shutdown,
        &mut close_reason,
    )
    .await;

    // 8. Revoke any session-bound capabilities before closing the
    //    session, so the audit log reflects the right ordering
    //    (capability.revoked × N, then session.closed).
    if let Err(e) = kernel
        .capabilities
        .revoke_session_capabilities(session_id, close_reason)
        .await
    {
        tracing::warn!(
            session_id = %session_id,
            error = %e,
            "failed to revoke session-bound capabilities on disconnect"
        );
    }

    // 9. Always close the session, regardless of how the loop exited.
    //    Don't propagate close errors — the connection is already gone.
    if let Err(e) = kernel
        .identity
        .close_session(session_id, close_reason)
        .await
    {
        tracing::warn!(
            session_id = %session_id,
            error = %e,
            "failed to record session.closed on disconnect"
        );
    }

    dispatch_result
}

/// Inner request loop, separated so the cleanup in
/// [`handle_connection`] always runs.
async fn run_dispatch(
    kernel: &Kernel,
    conn: &mut Connection,
    user: &solenoid_identity::User,
    session_id: solenoid_types::SessionId,
    shutdown: &CancellationToken,
    close_reason: &mut &'static str,
) -> Result<(), KernelError> {
    loop {
        let frame = tokio::select! {
            biased;
            _ = shutdown.cancelled() => {
                // request_id 0 — a server-initiated frame per ipc.proto
                // §"Server-initiated frames (events) use request_id = 0".
                let _ = send_error(
                    conn,
                    0,
                    error_codes::UNAVAILABLE,
                    "daemon shutting down",
                ).await;
                *close_reason = "daemon_shutdown";
                return Ok(());
            }
            recv = conn.recv::<proto::ClientFrame>() => match recv {
                Ok(Some(f)) => f,
                Ok(None) => return Ok(()),
                Err(IpcError::PeerClosed) => return Ok(()),
                Err(e) => return Err(KernelError::from(e)),
            },
        };

        let request_id = frame.request_id;
        match frame.body {
            Some(proto::client_frame::Body::Ping(_)) => {
                let resp = proto::PingResponse {
                    daemon_version: kernel.daemon_version.to_string(),
                };
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::Ping(resp)),
                })
                .await?;
            }
            Some(proto::client_frame::Body::GetIdentity(_)) => {
                let resp = proto::GetIdentityResponse {
                    user_id: user.id.to_string(),
                    user_handle: user.handle.clone(),
                    display_name: user.display_name.clone(),
                    session_id: session_id.to_string(),
                };
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::GetIdentity(resp)),
                })
                .await?;
            }
            Some(proto::client_frame::Body::QueryAudit(req)) => {
                if !require_session_grant(
                    kernel,
                    conn,
                    request_id,
                    user.id,
                    session_id,
                    &CapabilityGrant::SystemMetadata,
                    "query_audit",
                )
                .await?
                {
                    continue;
                }
                let limit = if req.limit == 0 {
                    MAX_QUERY_LIMIT
                } else {
                    req.limit.min(MAX_QUERY_LIMIT)
                };
                let event_kind = if req.event_kind_filter.is_empty() {
                    None
                } else {
                    Some(req.event_kind_filter)
                };
                let entries = kernel
                    .audit
                    .query(AuditQuery {
                        since_sequence: Some(req.since_sequence),
                        limit: Some(limit),
                        event_kind,
                        ..Default::default()
                    })
                    .await?;
                let resp = proto::QueryAuditLogResponse {
                    entries: entries.into_iter().map(audit_entry_to_proto).collect(),
                };
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::QueryAudit(resp)),
                })
                .await?;
            }
            Some(proto::client_frame::Body::ListCapabilities(req)) => {
                handle_list_capabilities(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::GetCapability(req)) => {
                handle_get_capability(kernel, conn, request_id, user.id, req).await?;
            }
            Some(proto::client_frame::Body::IssueCapability(req)) => {
                handle_issue_capability(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::AttenuateCapability(req)) => {
                handle_attenuate_capability(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::RevokeCapability(req)) => {
                handle_revoke_capability(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::CloseSession(_)) => {
                let resp = proto::CloseSessionResponse {};
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::CloseSession(resp)),
                })
                .await?;
                *close_reason = "client_requested";
                return Ok(());
            }
            Some(proto::client_frame::Body::OpenSession(_)) => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "session already open",
                )
                .await?;
            }
            None => {
                send_error(conn, request_id, error_codes::BAD_REQUEST, "missing body").await?;
            }
        }
    }
}

async fn send_error(
    conn: &mut Connection,
    request_id: u64,
    code: &str,
    message: &str,
) -> Result<(), IpcError> {
    let frame = proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::Error(proto::Error {
            code: code.to_string(),
            message: message.to_string(),
        })),
    };
    conn.send(&frame).await
}

/// Look up an active session-bound capability whose grant covers
/// `required`, then engine.check it. Sends a `permission_denied`
/// error frame to the client and returns `Ok(false)` if no such
/// capability exists; returns `Ok(true)` after a successful check.
///
/// Both denial paths emit a `capability.denied` audit entry: the
/// engine.check path emits one with the row's id; the "no cap held"
/// path emits one with empty `capability_id` and `reason = "not_held"`.
async fn require_session_grant(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    required: &CapabilityGrant,
    operation_summary: &str,
) -> Result<bool, KernelError> {
    let session_caps = kernel.capabilities.list_for_session(session_id).await?;
    let now = OffsetDateTime::now_utc();
    let candidate = session_caps.into_iter().find(|c| {
        c.owner_user == user_id
            && c.revoked_at.is_none()
            && c.expires_at.map(|e| e > now).unwrap_or(true)
            && required.is_at_most_as_permissive_as(&c.grant)
    });
    let Some(cap) = candidate else {
        // Record the dispatch-layer denial in the audit chain so the
        // forensic story is complete: the engine never saw this
        // request because the session held no satisfying cap, but the
        // audit log shouldn't be silent about it.
        let payload = solenoid_proto::audit::CapabilityDeniedPayload {
            capability_id: String::new(),
            required_grant_kind: grant_kind_str(required).to_string(),
            reason: "not_held".to_string(),
            calling_task: String::new(),
            calling_session: session_id.0.to_string(),
            calling_sandbox: String::new(),
        };
        if let Err(e) = kernel
            .audit
            .append(solenoid_audit::build_event(
                payload,
                None,
                Some(session_id),
                None,
                None,
            ))
            .await
        {
            tracing::warn!(error = %e, op = operation_summary, "failed to audit dispatch denial");
        }
        send_error(
            conn,
            request_id,
            error_codes::PERMISSION_DENIED,
            "session does not hold a capability for this operation",
        )
        .await?;
        return Ok(false);
    };
    let ctx = CheckContext {
        calling_task: None,
        calling_session: session_id,
        calling_sandbox: None,
        operation_summary: operation_summary.to_string(),
    };
    match kernel.capabilities.check(cap.id, required, ctx).await {
        Ok(_pass) => Ok(true),
        Err(e) => {
            map_capability_error_to_wire(conn, request_id, e).await?;
            Ok(false)
        }
    }
}

async fn map_capability_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: CapabilityError,
) -> Result<(), KernelError> {
    let (code, message) = match &err {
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
        CapabilityError::GrantDecode(_)
        | CapabilityError::Storage(_)
        | CapabilityError::AuditWrite(_) => {
            tracing::warn!(error = %err, "internal capability error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    };
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

fn parse_binding_string(s: &str, session: SessionId, user: UserId) -> Option<CapabilityBinding> {
    if s == "session" {
        return Some(CapabilityBinding::Session(session));
    }
    if s == "user" {
        return Some(CapabilityBinding::User(user));
    }
    if let Some(rest) = s.strip_prefix("task:") {
        if let Ok(uuid) = Uuid::parse_str(rest) {
            return Some(CapabilityBinding::Task(TaskId(uuid)));
        }
    }
    None
}

fn parse_optional_rfc3339(s: &str) -> Result<Option<OffsetDateTime>, time::error::Parse> {
    if s.is_empty() {
        Ok(None)
    } else {
        OffsetDateTime::parse(s, &Rfc3339).map(Some)
    }
}

fn capability_to_summary(cap: &Capability) -> proto::CapabilitySummary {
    let binding = if cap.bound_to_task.is_some() {
        binding_kind_str(solenoid_capabilities::BindingKind::TaskBound)
    } else if cap.bound_to_session.is_some() {
        binding_kind_str(solenoid_capabilities::BindingKind::SessionBound)
    } else {
        binding_kind_str(solenoid_capabilities::BindingKind::UserBound)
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

async fn handle_list_capabilities(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::ListCapabilitiesRequest,
) -> Result<(), KernelError> {
    let caps = match req.scope.as_str() {
        "session" => kernel.capabilities.list_for_session(session_id).await?,
        "user" => kernel.capabilities.list_for_user(user_id).await?,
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
                "scope must be 'session' | 'task:<id>' | 'user'",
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

async fn handle_get_capability(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    req: proto::GetCapabilityRequest,
) -> Result<(), KernelError> {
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
    let payload = solenoid_capabilities::encode_grant(&cap.grant);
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

async fn handle_issue_capability(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::IssueCapabilityRequest,
) -> Result<(), KernelError> {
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

async fn handle_attenuate_capability(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::AttenuateCapabilityRequest,
) -> Result<(), KernelError> {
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
    match kernel.capabilities.get(parent_id).await? {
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

async fn handle_revoke_capability(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RevokeCapabilityRequest,
) -> Result<(), KernelError> {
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

fn audit_entry_to_proto(entry: solenoid_audit::AuditEntry) -> proto::AuditEntry {
    proto::AuditEntry {
        id: entry.id.to_string(),
        sequence: entry.sequence,
        timestamp: entry
            .timestamp
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime"),
        event_kind: entry.event_kind,
        actor_user: entry.actor_user.map(|u| u.to_string()).unwrap_or_default(),
        actor_session: entry
            .actor_session
            .map(|s| s.to_string())
            .unwrap_or_default(),
        actor_task: entry.actor_task.map(|t| t.to_string()).unwrap_or_default(),
        actor_sandbox: entry
            .actor_sandbox
            .map(|s| s.to_string())
            .unwrap_or_default(),
        payload: entry.payload,
    }
}
