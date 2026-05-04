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
use solenoid_identity::{ClientInfo, IdentityError, OsUserInfo};
use solenoid_ipc::{Connection, IpcError, OsUserName, lookup_local_user};
use solenoid_proto::ipc as proto;
use std::sync::Arc;
use time::format_description::well_known::Rfc3339;
use tokio_util::sync::CancellationToken;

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
