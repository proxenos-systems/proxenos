// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
use crate::jobs::{JobFailure, JobSnapshot, job_state_str};
use crate::recipe_launch::{RecipeLaunchError, recipe_launch};
use crate::sandbox_create::{
    CreateRefusal, SuppliedCapRefusal, check_supplied_capability_value, create_sandbox_in_process,
};
use crate::{Kernel, KernelError};

use prost::Message as _;
use proxenos_audit::AuditQuery;
use proxenos_backends::AdapterError;
use proxenos_capabilities::{
    Attenuable, Capability, CapabilityBinding, CapabilityError, CapabilityGrant, CheckContext,
    CredentialOperation, binding_kind_str, decode_grant, grant_kind_str,
};
use proxenos_credentials::{
    Credential, CredentialError, ResolveConsumer, Secret, credential_kind_from_str,
    credential_kind_str, operation_from_str,
};
use proxenos_identity::{ClientInfo, IdentityError, OsUserInfo};
use proxenos_ipc::{Connection, IpcError, OsUserName, lookup_local_user};
use proxenos_pools::codec as pool_codec;
use proxenos_pools::{BackendInstance, CapabilityClass, PoolError, PoolFilter};
use proxenos_proto::ipc as proto;
use proxenos_recipes::{LaunchParams, RecipeError, codec as recipe_codec};
use proxenos_routing::{
    DefaultScorer, RegistrySnapshot, RouteAlias, RouteRequest, RouteScorer, RoutingError,
    codec as routing_codec, decide,
};
use proxenos_sandbox::{
    NetworkConnectionRow, Sandbox, SandboxError, SandboxRegistry, Signal, codec as sandbox_codec,
};
use proxenos_types::{
    BackendInstanceId, CapabilityId, CredentialId, HandleId, JobId, NodeId, PoolId, RecipeId,
    SandboxId, SessionId, TaskId, UserId,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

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
        // Sandbox-session authority hardening (ADR 0007): a sandbox's
        // only daemon byte-path is its own per-sandbox,
        // control-channel-only listener (owned by the backend) — the
        // shared host socket is never bind-mounted into a sandbox. A
        // SandboxControlHello arriving on THIS (host) socket is
        // therefore not from a managed sandbox; reject it. The handshake
        // is handled by the backend's per-sandbox listener, never here.
        Some(proto::client_frame::Body::SandboxControlHello(_)) => {
            send_error(
                &mut conn,
                first.request_id,
                error_codes::UNAUTHENTICATED,
                "control handshakes are not accepted on the host socket",
            )
            .await?;
            return Ok(());
        }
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

    // 8a. Drop the session's async jobs (v1.0/8.2): visibility is
    //    session-scoped, so nothing can read them after this; running
    //    tasks detach (their products are session-bound and cascade
    //    with the session anyway) and their completions no-op.
    kernel.jobs.drop_session(session_id);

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
    kernel: &Arc<Kernel>,
    conn: &mut Connection,
    user: &proxenos_identity::User,
    session_id: proxenos_types::SessionId,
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
            Some(proto::client_frame::Body::EnrollCredential(req)) => {
                handle_enroll_credential(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::ListCredentials(_)) => {
                handle_list_credentials(kernel, conn, request_id, user.id).await?;
            }
            Some(proto::client_frame::Body::GetCredentialMetadata(req)) => {
                handle_get_credential_metadata(kernel, conn, request_id, user.id, req).await?;
            }
            Some(proto::client_frame::Body::RotateCredential(req)) => {
                handle_rotate_credential(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::RevokeCredential(req)) => {
                handle_revoke_credential(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::IssueHandle(req)) => {
                handle_issue_handle(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::RevokeHandle(req)) => {
                handle_revoke_handle(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxCreate(req)) => {
                handle_sandbox_create(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxDestroy(req)) => {
                handle_sandbox_destroy(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxSignal(req)) => {
                handle_sandbox_signal(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxList(req)) => {
                handle_sandbox_list(kernel, conn, request_id, user.id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxGet(req)) => {
                handle_sandbox_get(kernel, conn, request_id, user.id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxExec(req)) => {
                handle_sandbox_exec(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::SandboxAttach(req)) => {
                // v1.0/8.1 — the one mode-switching RPC: on success the
                // relay has consumed the connection (it spoke
                // Attach*Frames after the OK and ends with close), so
                // exit the dispatch loop and let the normal session
                // teardown run. On any refusal the handler already
                // answered an Error frame and the connection stays in
                // RPC mode.
                if handle_sandbox_attach(
                    kernel, conn, request_id, user.id, session_id, shutdown, req,
                )
                .await?
                {
                    *close_reason = "attach_closed";
                    return Ok(());
                }
            }
            // ---- v1.0/phase-8 milestone 8.2 (async jobs) ----
            Some(proto::client_frame::Body::SubmitLaunchRecipe(req)) => {
                handle_submit_launch_recipe(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::SubmitCalibratePool(req)) => {
                handle_submit_calibrate_pool(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::JobStatus(req)) => {
                handle_job_status(kernel, conn, request_id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::JobList(_)) => {
                handle_job_list(kernel, conn, request_id, session_id).await?;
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
            Some(proto::client_frame::Body::SandboxControlHello(_)) => {
                // SandboxControlHello is only valid as the FIRST
                // frame on a connection (handled in
                // handle_connection's first-frame switch). Any
                // subsequent appearance is a client error.
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "sandbox control hello is only valid as a first frame",
                )
                .await?;
            }
            // v1.0/3.1 staged the wire shapes for the network-policy
            // management RPCs here so the client could probe the
            // daemon's surface ahead of their handlers.
            // `get_network_policy_for_recipe` (tag 60) is live as of
            // v1.0/4.5: the recipe registry it waited on now exists, so it
            // resolves a recipe's declared policy (RecipeManage-gated, the
            // GetRecipe sibling). `list_recent_network_events` (tag 61) is
            // live as of v1.0/3.8 (the proxy writes the
            // `network_connections` table the handler pages over).
            Some(proto::client_frame::Body::GetNetworkPolicyForRecipe(req)) => {
                handle_get_network_policy_for_recipe(
                    kernel, conn, request_id, user.id, session_id, req,
                )
                .await?;
            }
            Some(proto::client_frame::Body::ListRecentNetworkEvents(req)) => {
                handle_list_recent_network_events(kernel, conn, request_id, user.id, req).await?;
            }
            // ---- v1.0/phase-1 (pool registry management) ----
            // All PoolManage-gated, reads included (the registry is global
            // infrastructure; design-note decision 4). Grouped after the
            // network handlers, mirroring the proto tag order (70-79).
            Some(proto::client_frame::Body::RegisterBackend(req)) => {
                handle_register_backend(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::RemoveBackend(req)) => {
                handle_remove_backend(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::ListBackends(req)) => {
                handle_list_backends(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::GetBackend(req)) => {
                handle_get_backend(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::ListPools(req)) => {
                handle_list_pools(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::GetPool(req)) => {
                handle_get_pool(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::ListRoutablePools(req)) => {
                handle_list_routable_pools(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::SetPoolEnablement(req)) => {
                handle_set_pool_enablement(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::GetClassOverride(req)) => {
                handle_get_class_override(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::SetClassOverride(req)) => {
                handle_set_class_override(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            // ---- v1.0/phase-4 (harness recipe management + launch) ----
            // All RecipeManage-gated (reads included; the registry is global
            // infrastructure, the pool precedent). Grouped after the pool
            // handlers, mirroring the proto tag order (80-84).
            Some(proto::client_frame::Body::RegisterRecipe(req)) => {
                handle_register_recipe(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::RemoveRecipe(req)) => {
                handle_remove_recipe(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::ListRecipes(req)) => {
                handle_list_recipes(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::GetRecipe(req)) => {
                handle_get_recipe(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::LaunchRecipe(req)) => {
                handle_launch_recipe(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            // ---- v1.0/phase-6 (routing engine) ----
            // route_dry_run (read-gated) + alias CRUD (read/manage-gated).
            // PoolManage-gated via the existing pool wrappers (no new grant).
            // Grouped after the recipe handlers, mirroring proto tag order
            // (85, 87-90; 86 is 6.4's calibrate_pool).
            Some(proto::client_frame::Body::RouteDryRun(req)) => {
                handle_route_dry_run(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::CalibratePool(req)) => {
                handle_calibrate_pool(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::SetRouteAlias(req)) => {
                handle_set_route_alias(kernel, conn, request_id, user.id, session_id, req).await?;
            }
            Some(proto::client_frame::Body::RemoveRouteAlias(req)) => {
                handle_remove_route_alias(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::ListRouteAliases(req)) => {
                handle_list_route_aliases(kernel, conn, request_id, user.id, session_id, req)
                    .await?;
            }
            Some(proto::client_frame::Body::GetRouteAlias(req)) => {
                handle_get_route_alias(kernel, conn, request_id, user.id, session_id, req).await?;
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
        let payload = proxenos_proto::audit::CapabilityDeniedPayload {
            capability_id: String::new(),
            required_grant_kind: grant_kind_str(required).to_string(),
            reason: "not_held".to_string(),
            calling_task: String::new(),
            calling_session: session_id.0.to_string(),
            calling_sandbox: String::new(),
        };
        if let Err(e) = kernel
            .audit
            .append(proxenos_audit::build_event(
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
    let (code, message) = capability_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_capability_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
fn capability_error_wire_code(err: &CapabilityError) -> (&'static str, String) {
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

/// Mint a `CapabilityCheckPass` for a specific capability the
/// caller named in their request. Used by the cred_* / handle_*
/// arms to convert a `manage_capability_id` / `use_capability_id`
/// string into the pass token the broker needs.
///
/// Distinct from `require_session_grant` (which scans the calling
/// session's caps for any one that covers the operation): here the
/// PRD specifies the client supplies a *specific* capability id so
/// audit attribution is explicit. Returns Ok(Some(pass)) on
/// success, Ok(None) after sending an error frame, or propagates
/// internal errors.
#[allow(clippy::too_many_arguments)]
async fn check_supplied_capability(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    cap_id_str: &str,
    required: &CapabilityGrant,
    operation_summary: &str,
) -> Result<Option<proxenos_capabilities::CapabilityCheckPass>, KernelError> {
    // The check itself (uuid parse, same-user ownership for cross-user
    // opacity, engine.check with its capability.checked/denied audits)
    // lives connection-free in `sandbox_create` since v1.0/4.3, where
    // `recipe_launch` is its second caller; this wrapper only maps the
    // refusals to the same frames it sent before the extraction.
    match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        cap_id_str,
        required,
        operation_summary,
    )
    .await?
    {
        Ok(pass) => Ok(Some(pass)),
        Err(SuppliedCapRefusal::NotAUuid) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "capability_id is not a UUID",
            )
            .await?;
            Ok(None)
        }
        Err(SuppliedCapRefusal::NotFound) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "capability not found",
            )
            .await?;
            Ok(None)
        }
        Err(SuppliedCapRefusal::Check(e)) => {
            map_capability_error_to_wire(conn, request_id, e).await?;
            Ok(None)
        }
    }
}

async fn handle_enroll_credential(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    mut req: proto::EnrollCredentialRequest,
) -> Result<(), KernelError> {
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

async fn handle_list_credentials(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
) -> Result<(), KernelError> {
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

async fn handle_get_credential_metadata(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    req: proto::GetCredentialMetadataRequest,
) -> Result<(), KernelError> {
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

async fn handle_rotate_credential(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    mut req: proto::RotateCredentialRequest,
) -> Result<(), KernelError> {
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

async fn handle_revoke_credential(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RevokeCredentialRequest,
) -> Result<(), KernelError> {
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

async fn handle_issue_handle(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::IssueHandleRequest,
) -> Result<(), KernelError> {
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

async fn handle_revoke_handle(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RevokeHandleRequest,
) -> Result<(), KernelError> {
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
async fn map_credential_error_to_wire(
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
fn credential_error_wire_code(err: &CredentialError) -> (&'static str, String) {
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

fn credential_to_metadata(cred: &Credential) -> proto::CredentialMetadata {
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

fn audit_entry_to_proto(entry: proxenos_audit::AuditEntry) -> proto::AuditEntry {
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

// =============================================================================
// Phase 4 / 4.8: sandbox-management RPCs
// =============================================================================
//
// These expose the kernel's `sandbox_registry` (composed in 4.7) to a
// HOST client. A sandboxed process cannot reach them: per ADR 0007 its
// only daemon byte-path is a control-channel-only listener that never
// admits an OpenSession. Capability gating mirrors the credential
// handlers (caller supplies an explicit `*_capability_id`); ownership
// is enforced separately so another user's sandbox reads as
// `not_found`.

fn parse_sandbox_id(s: &str) -> Option<SandboxId> {
    Uuid::parse_str(s).ok().map(SandboxId)
}

/// Parse the `owning_task` field: empty = session-scoped (`None`), a
/// UUID = task-bound, anything else = malformed.
fn parse_optional_task(s: &str) -> Result<Option<TaskId>, ()> {
    if s.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(s).map(|u| Some(TaskId(u))).map_err(|_| ())
}

fn signal_from_str(s: &str) -> Option<Signal> {
    match s {
        "term" => Some(Signal::Term),
        "kill" => Some(Signal::Kill),
        "int" => Some(Signal::Int),
        "hup" => Some(Signal::Hup),
        "usr1" => Some(Signal::Usr1),
        "usr2" => Some(Signal::Usr2),
        _ => None,
    }
}

/// Load a sandbox and enforce ownership. Returns `Ok(None)` (after
/// sending `not_found`) for ids that don't exist OR belong to another
/// user — the two are indistinguishable on the wire (opacity), so a
/// caller can never probe for another user's sandboxes.
async fn load_owned_sandbox(
    registry: &Arc<dyn SandboxRegistry>,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    sandbox_id: SandboxId,
) -> Result<Option<Sandbox>, KernelError> {
    match registry.get(sandbox_id).await {
        Ok(Some(s)) if s.owner_user == user_id => Ok(Some(s)),
        Ok(_) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "sandbox not found",
            )
            .await?;
            Ok(None)
        }
        Err(e) => {
            map_sandbox_error_to_wire(conn, request_id, e).await?;
            Ok(None)
        }
    }
}

fn sandbox_to_summary(s: &Sandbox) -> proto::SandboxSummary {
    proto::SandboxSummary {
        id: s.id.0.to_string(),
        kind: sandbox_codec::kind_str(s.kind).to_string(),
        name: s.name.clone(),
        owner_user: s.owner_user.0.to_string(),
        owning_task: s.owning_task.map(|t| t.0.to_string()).unwrap_or_default(),
        created_by_session: s.created_by_session.0.to_string(),
        authorizing_capability: s.authorizing_capability.0.to_string(),
        created_at: s.created_at.format(&Rfc3339).unwrap_or_default(),
        terminated_at: s
            .terminated_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        termination_reason: s
            .termination_reason
            .as_ref()
            .map(sandbox_codec::termination_reason_str)
            .unwrap_or_default(),
        memory_bytes: s.limits.memory_bytes,
        cpu_millicores: s.limits.cpu_millicores,
    }
}

async fn handle_sandbox_create(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SandboxCreateRequest,
) -> Result<(), KernelError> {
    let spec = match sandbox_codec::decode_spec(&req.spec_payload) {
        Ok(s) => s,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "spec_payload could not be decoded",
            )
            .await?;
            return Ok(());
        }
    };
    let owning_task = match parse_optional_task(&req.owning_task) {
        Ok(t) => t,
        Err(()) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "owning_task must be a task UUID or empty",
            )
            .await?;
            return Ok(());
        }
    };
    // The capability checks, the network-policy gate, and the create
    // call live connection-free in `sandbox_create` since v1.0/4.3
    // (recipe_launch is the second caller); the mapping below sends the
    // exact frames the pre-extraction handler sent.
    match create_sandbox_in_process(
        kernel,
        user_id,
        session_id,
        spec,
        owning_task,
        &req.lifecycle_capability_id,
        &req.network_policy_capability_id,
    )
    .await?
    {
        Ok(sandbox) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxCreate(
                    proto::SandboxCreateResponse {
                        sandbox_id: sandbox.id.0.to_string(),
                        kind: sandbox_codec::kind_str(sandbox.kind).to_string(),
                        effective_cpu_millicores: sandbox.limits.cpu_millicores,
                    },
                )),
            })
            .await?;
        }
        Err(refusal) => map_create_refusal_to_wire(conn, request_id, refusal).await?,
    }
    Ok(())
}

/// Map a [`CreateRefusal`] from the shared create core onto its wire frame.
/// Both callers of [`create_sandbox_in_process`] use it: the wire
/// `handle_sandbox_create` (since v1.0/4.3) and `handle_launch_recipe` (the
/// second caller, v1.0/4.5) — one copy of the refusal→frame mapping, no
/// drift. The frames are byte-identical to the pre-extraction handler's.
async fn map_create_refusal_to_wire(
    conn: &mut Connection,
    request_id: u64,
    refusal: CreateRefusal,
) -> Result<(), KernelError> {
    let (code, message) = create_refusal_wire_code(&refusal);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_create_refusal_to_wire`] (v1.0/8.2).
fn create_refusal_wire_code(refusal: &CreateRefusal) -> (&'static str, String) {
    match refusal {
        CreateRefusal::BadRequest(msg) => (error_codes::BAD_REQUEST, msg.to_string()),
        CreateRefusal::CapabilityNotFound => {
            (error_codes::NOT_FOUND, "capability not found".to_string())
        }
        CreateRefusal::Capability(e) => capability_error_wire_code(e),
        CreateRefusal::Unavailable => (
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host".to_string(),
        ),
        CreateRefusal::Sandbox(e) => sandbox_error_wire_code(e),
    }
}

async fn handle_sandbox_destroy(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SandboxDestroyRequest,
) -> Result<(), KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    if load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.lifecycle_capability_id,
        &CapabilityGrant::SandboxLifecycle,
        "sandbox_destroy",
    )
    .await?
    else {
        return Ok(());
    };
    match registry.destroy(pass, sandbox_id, req.reason).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxDestroy(
                    proto::SandboxDestroyResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_sandbox_signal(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SandboxSignalRequest,
) -> Result<(), KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    if load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let Some(signal) = signal_from_str(&req.signal) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "signal must be one of: term | kill | int | hup | usr1 | usr2",
        )
        .await?;
        return Ok(());
    };
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.lifecycle_capability_id,
        &CapabilityGrant::SandboxLifecycle,
        "sandbox_signal",
    )
    .await?
    else {
        return Ok(());
    };
    match registry.signal(pass, sandbox_id, signal).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxSignal(
                    proto::SandboxSignalResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_sandbox_list(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    req: proto::SandboxListRequest,
) -> Result<(), KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    // No capability gate: listing is owner-scoped at the store layer,
    // so a caller only ever sees their own sandboxes (consistent with
    // ListCapabilities / ListCredentials).
    match registry.list(user_id, req.include_terminated).await {
        Ok(sandboxes) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxList(
                    proto::SandboxListResponse {
                        sandboxes: sandboxes.iter().map(sandbox_to_summary).collect(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_sandbox_get(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    req: proto::SandboxGetRequest,
) -> Result<(), KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox) = load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id).await?
    else {
        return Ok(());
    };
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SandboxGet(
            proto::SandboxGetResponse {
                sandbox: Some(sandbox_to_summary(&sandbox)),
            },
        )),
    })
    .await?;
    Ok(())
}

/// v1.0/3.8: page the `network_connections` table for the caller's
/// recent egress events, newest-first. Owner-scoped at the store layer
/// (no capability gate — a caller only ever sees their own sandboxes'
/// events, consistent with [`handle_sandbox_list`]). An empty
/// `sandbox_id` spans all the caller's sandboxes; a non-empty one must
/// be a UUID. `limit` is clamped to [`MAX_QUERY_LIMIT`].
async fn handle_list_recent_network_events(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    req: proto::ListRecentNetworkEventsRequest,
) -> Result<(), KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    // Empty filter = all the caller's sandboxes; a non-empty non-UUID is
    // a client error.
    let sandbox_filter = if req.sandbox_id.is_empty() {
        None
    } else {
        match parse_sandbox_id(&req.sandbox_id) {
            Some(id) => Some(id),
            None => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "sandbox_id is not a UUID",
                )
                .await?;
                return Ok(());
            }
        }
    };
    let after = if req.after_event_id.is_empty() {
        None
    } else {
        Some(req.after_event_id.as_str())
    };
    let limit = if req.limit == 0 {
        MAX_QUERY_LIMIT
    } else {
        req.limit.min(MAX_QUERY_LIMIT)
    };

    match registry
        .list_recent_network_events(user_id, sandbox_filter, after, limit)
        .await
    {
        Ok(rows) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::ListRecentNetworkEvents(
                    proto::ListRecentNetworkEventsResponse {
                        events: rows.iter().map(network_row_to_proto).collect(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Map a stored `network_connections` row to its wire shape. NULL
/// `recipe_id` / `reason` / `ended_at` become the empty string, per the
/// proto's documented "empty when …" convention.
fn network_row_to_proto(r: &NetworkConnectionRow) -> proto::NetworkEvent {
    proto::NetworkEvent {
        event_id: r.event_id.clone(),
        sandbox_id: r.sandbox_id.0.to_string(),
        recipe_id: r.recipe_id.clone().unwrap_or_default(),
        destination_host: r.destination_host.clone(),
        destination_port: u32::from(r.destination_port),
        protocol: r.protocol.clone(),
        decision: r.decision.clone(),
        reason: r.reason.clone().unwrap_or_default(),
        bytes_uploaded: r.bytes_uploaded,
        bytes_downloaded: r.bytes_downloaded,
        started_at: r.started_at.clone(),
        ended_at: r.ended_at.clone().unwrap_or_default(),
    }
}

async fn handle_sandbox_exec(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SandboxExecRequest,
) -> Result<(), KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox) = load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id).await?
    else {
        return Ok(());
    };
    // The exec capability is scoped to sandbox *names* (glob patterns);
    // build the required grant from the resolved name so a held
    // `SandboxExec{["*"]}` or `{[name]}` subsumes it via the lattice.
    let required = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![sandbox.name.clone()],
    };
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.exec_capability_id,
        &required,
        "sandbox_exec",
    )
    .await?
    else {
        return Ok(());
    };
    let command = match sandbox_codec::decode_exec_command(&req.command_payload) {
        Ok(c) => c,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "command_payload could not be decoded",
            )
            .await?;
            return Ok(());
        }
    };
    match registry.exec_in(pass, sandbox_id, command).await {
        Ok(report) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxExec(
                    proto::SandboxExecResponse {
                        report_payload: sandbox_codec::encode_execution_report(&report),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// `SandboxAttach` (tag 91, v1.0/8.1): start an interactive PTY exec
/// and mode-switch this connection into its duplex relay.
///
/// The gate chain is [`handle_sandbox_exec`]'s verbatim — registry
/// guard, sandbox-id parse, owner-opacity load, a `SandboxExec`
/// capability whose name patterns cover the target — so attach grants
/// exactly the authority exec already grants; the mode-switched
/// connection downstream adds none (the client can express only
/// terminal bytes + resizes, and never names an exec). On success the
/// OK response is sent and the connection becomes the PTY relay until
/// the session ends; returns `Ok(true)` iff that switch happened (the
/// caller must then exit the dispatch loop). Every refusal answers an
/// Error frame BEFORE any switch and returns `Ok(false)` with the
/// connection still in RPC mode.
#[allow(clippy::too_many_arguments)] // the dispatch-handler signature family + shutdown
async fn handle_sandbox_attach(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    shutdown: &CancellationToken,
    req: proto::SandboxAttachRequest,
) -> Result<bool, KernelError> {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(false);
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(false);
    };
    if req.argv.is_empty() {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "argv must not be empty",
        )
        .await?;
        return Ok(false);
    }
    let Some(sandbox) = load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id).await?
    else {
        return Ok(false);
    };
    let required = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![sandbox.name.clone()],
    };
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.exec_capability_id,
        &required,
        "sandbox_attach",
    )
    .await?
    else {
        return Ok(false);
    };

    // Literal env only (KEY=VALUE, split on the first '='); entries
    // without '=' are dropped. Credentials never ride this surface.
    let env: Vec<(String, String)> = req
        .env
        .iter()
        .filter_map(|s| {
            s.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect();
    let command = proxenos_sandbox::AttachCommand {
        argv: req.argv,
        env,
        cwd: if req.working_dir.is_empty() {
            None
        } else {
            Some(PathBuf::from(req.working_dir))
        },
        rows: req.rows,
        cols: req.cols,
        term: req.term,
    };
    let session = match registry.attach_in(pass, sandbox_id, command).await {
        Ok(s) => s,
        Err(e) => {
            map_sandbox_error_to_wire(conn, request_id, e).await?;
            return Ok(false);
        }
    };

    // The mode switch: after this frame, the connection carries
    // AttachClientFrame / AttachServerFrame until close.
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SandboxAttach(
            proto::SandboxAttachResponse {},
        )),
    })
    .await?;

    run_attach_relay(conn, session, shutdown).await;
    Ok(true)
}

/// One step of the post-switch relay select. Pulled into a value so
/// the `select!` arms only *construct* (no conflicting `conn` /
/// `session` borrows in the bodies); the match below acts.
enum AttachRelayStep {
    Shutdown,
    Event(Option<proxenos_sandbox::AttachEvent>),
    Inbound(Result<Option<proto::AttachClientFrame>, IpcError>),
}

/// The post-switch duplex relay: session events → `AttachServerFrame`s
/// (output, then the final exit), client frames → the attach session
/// (stdin bytes, resizes). Ends when the child exits (exit frame sent,
/// connection closes after return), the client disconnects (PTY hangup
/// via `close()` — in-guest SIGHUP; no reattach in v1.0), the sandbox
/// dies (event stream ends), or the daemon shuts down.
async fn run_attach_relay(
    conn: &mut Connection,
    mut session: proxenos_sandbox::AttachSession,
    shutdown: &CancellationToken,
) {
    loop {
        let step = tokio::select! {
            biased;
            _ = shutdown.cancelled() => AttachRelayStep::Shutdown,
            event = session.next_event() => AttachRelayStep::Event(event),
            inbound = conn.recv::<proto::AttachClientFrame>() => AttachRelayStep::Inbound(inbound),
        };
        match step {
            AttachRelayStep::Shutdown => {
                session.close().await;
                return;
            }
            AttachRelayStep::Event(Some(proxenos_sandbox::AttachEvent::Output(chunk))) => {
                let frame = proto::AttachServerFrame {
                    body: Some(proto::attach_server_frame::Body::OutputChunk(chunk)),
                };
                if conn.send(&frame).await.is_err() {
                    session.close().await;
                    return;
                }
            }
            AttachRelayStep::Event(Some(proxenos_sandbox::AttachEvent::Exit {
                exit_code,
                signal,
            })) => {
                let frame = proto::AttachServerFrame {
                    body: Some(proto::attach_server_frame::Body::Exit(proto::AttachExit {
                        exit_code,
                        signal,
                    })),
                };
                let _ = conn.send(&frame).await;
                return;
            }
            // The control channel died (sandbox teardown): nothing
            // more can arrive; the connection closing on return is
            // the client's signal.
            AttachRelayStep::Event(None) => return,
            AttachRelayStep::Inbound(Ok(Some(frame))) => {
                let forwarded = match frame.body {
                    Some(proto::attach_client_frame::Body::StdinChunk(chunk)) => {
                        session.send_stdin(chunk).await
                    }
                    Some(proto::attach_client_frame::Body::Resize(r)) => {
                        session.resize(r.rows, r.cols).await
                    }
                    None => Ok(()),
                };
                // A dead control channel: the exit/None event will end
                // the relay, but don't keep accepting input meanwhile.
                if forwarded.is_err() {
                    return;
                }
            }
            // Client gone (clean EOF or error): hang the PTY up.
            AttachRelayStep::Inbound(Ok(None) | Err(_)) => {
                session.close().await;
                return;
            }
        }
    }
}

/// Map a [`SandboxError`] onto one of the eight append-only wire
/// codes. `CapabilityDenied` delegates to the capability mapper for a
/// precise code; everything internal collapses to `internal`.
async fn map_sandbox_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: SandboxError,
) -> Result<(), KernelError> {
    let (code, message) = sandbox_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_sandbox_error_to_wire`] (v1.0/8.2).
/// `CapabilityDenied` delegates to the capability table for a precise
/// code; everything internal collapses to `internal`.
fn sandbox_error_wire_code(err: &SandboxError) -> (&'static str, String) {
    match err {
        SandboxError::CapabilityDenied(ce) => capability_error_wire_code(ce),
        SandboxError::NotFound => (error_codes::NOT_FOUND, "sandbox not found".to_string()),
        SandboxError::AlreadyTerminated => (
            error_codes::NOT_FOUND,
            "sandbox already terminated".to_string(),
        ),
        SandboxError::FeatureUnsupported(m) => (
            error_codes::BAD_REQUEST,
            format!("feature not supported: {m}"),
        ),
        SandboxError::InvalidLimits(m) => (
            error_codes::BAD_REQUEST,
            format!("invalid resource limits: {m}"),
        ),
        SandboxError::KindMismatch { .. } => (
            error_codes::BAD_REQUEST,
            "operation does not apply to this sandbox kind".to_string(),
        ),
        // Backend / CredentialInjection / Storage + future
        // #[non_exhaustive] variants are internal failures.
        other => {
            tracing::warn!(error = %other, "internal sandbox error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

// =============================================================================
// v1.0/phase-1: pool-registry management handlers
// =============================================================================
//
// Ten RPCs over the `SqlitePoolRegistry`, all `PoolManage`-gated (reads
// included: the registry is global infrastructure with no owner-scoped read
// fallback, design-note decision 4). Each handler: gate -> registry-absent
// guard -> decode -> registry call -> encode / map_pool_error_to_wire. Reads
// and writes gate through two distinguishable wrappers so a future
// `PoolObserve` grant is a one-function edit, not a scatter of call-site edits.

/// Authorize a pool-registry READ. Today this requires `PoolManage`; splitting
/// reads onto a future `PoolObserve` grant is a one-line change here (swap the
/// required grant). `Ok(true)` when authorized; `Ok(false)` after an error
/// frame was already sent.
async fn gate_pool_read(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    capability_id: &str,
    op: &str,
) -> Result<bool, KernelError> {
    Ok(check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        capability_id,
        &CapabilityGrant::PoolManage,
        op,
    )
    .await?
    .is_some())
}

/// Authorize a pool-registry MANAGE (write). Requires `PoolManage`. Same
/// machinery as [`gate_pool_read`]; kept a distinct function so the future
/// `PoolObserve` read/write split is a one-function edit.
async fn gate_pool_manage(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    capability_id: &str,
    op: &str,
) -> Result<bool, KernelError> {
    Ok(check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        capability_id,
        &CapabilityGrant::PoolManage,
        op,
    )
    .await?
    .is_some())
}

/// The registry-absent arm (kernel-level tests construct `pool_registry =
/// None`; the daemon always has one). Mirrors the `sandbox_registry` guard.
async fn pool_unavailable(conn: &mut Connection, request_id: u64) -> Result<(), KernelError> {
    send_error(
        conn,
        request_id,
        error_codes::UNAVAILABLE,
        "pool registry not available",
    )
    .await?;
    Ok(())
}

/// Send a pool-registry success response frame.
async fn send_pool_frame(
    conn: &mut Connection,
    request_id: u64,
    body: proto::server_frame::Body,
) -> Result<(), KernelError> {
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(body),
    })
    .await?;
    Ok(())
}

fn parse_backend_instance_id(s: &str) -> Option<BackendInstanceId> {
    Uuid::parse_str(s).ok().map(BackendInstanceId)
}

fn parse_pool_id(s: &str) -> Option<PoolId> {
    Uuid::parse_str(s).ok().map(PoolId)
}

/// Map a [`PoolError`] to a wire error code. Every currently-known variant is
/// mapped explicitly; the trailing arm exists only because `PoolError` is
/// `#[non_exhaustive]` (a foreign enum cannot be matched exhaustively from this
/// crate) and it fails safe with a `warn!`, never silently.
async fn map_pool_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: PoolError,
) -> Result<(), KernelError> {
    let (code, message) = pool_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_pool_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
fn pool_error_wire_code(err: &PoolError) -> (&'static str, String) {
    match err {
        PoolError::InvalidDescriptor(m) | PoolError::InvalidEncoding(m) => {
            (error_codes::BAD_REQUEST, (*m).to_string())
        }
        PoolError::Conflict(m) => (error_codes::BAD_REQUEST, (*m).to_string()),
        PoolError::NotFound(m) => (error_codes::NOT_FOUND, format!("{m} not found")),
        PoolError::Decode(_) | PoolError::Storage(_) => {
            tracing::warn!(error = %err, "internal pool registry error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        PoolError::Audit(_) => {
            // The audit append happens AFTER the row commits, so an Audit error
            // means the change persisted — say so, so an operator doesn't
            // blind-retry and double-write.
            tracing::warn!(error = %err, "pool registry audit write failed after commit");
            (
                error_codes::INTERNAL,
                "the change persisted but its audit write failed; do not blindly retry".to_string(),
            )
        }
        other => {
            tracing::warn!(error = %other, "unhandled pool registry error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

/// Map an [`AdapterError`] (from the v1.0/6.4 `calibrate_pool` bench trigger) to
/// a wire error code. Explicit per known variant with a warned catch-all for the
/// `#[non_exhaustive]` enum (the `map_pool_error_to_wire` precedent).
///
/// `Unsupported` is the operator's mistake (calibrating a hosted pool, whose
/// throughput is never measured) → `bad_request`. The backend-side failures
/// (`MalformedResponse` carrying the bench's own error string, `Unauthorized`
/// for a keyed backend that rejected the resolved credential) are `unavailable`
/// — the backend could not produce a measurement, akin to a down probe. The
/// detail of `MalformedResponse` is surfaced verbatim: it is the bench's
/// operator-facing error (e.g. "Model type … not supported"), never a secret.
/// The `AdapterError` (code, message) table (v1.0/8.2 — formerly the
/// conn-coupled `map_adapter_error_to_wire`; `calibrate_pool` is its
/// only consumer and now reaches it through the shared operation).
fn adapter_error_wire_code(err: &AdapterError) -> (&'static str, String) {
    match err {
        AdapterError::Unsupported { kind } => (
            error_codes::BAD_REQUEST,
            format!("throughput calibration is not supported for {kind:?} backends"),
        ),
        AdapterError::MalformedResponse { detail, .. } => (
            error_codes::UNAVAILABLE,
            format!("calibration failed: {detail}"),
        ),
        AdapterError::Unauthorized { .. } => (
            error_codes::UNAVAILABLE,
            "the backend rejected the credential during calibration".to_string(),
        ),
        AdapterError::InvalidEndpoint { .. } => {
            // The backend's stored endpoint is unusable — operator/server
            // misconfiguration, not a client error.
            tracing::warn!(error = %err, "calibrate: backend endpoint unusable");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        AdapterError::ClientInit(_) => {
            tracing::warn!(error = %err, "calibrate: adapter HTTP client init failed");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        other => {
            tracing::warn!(error = %other, "unhandled adapter error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

async fn handle_register_backend(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RegisterBackendRequest,
) -> Result<(), KernelError> {
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "register_backend",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(config_proto) = req.config else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "config is required",
        )
        .await?;
        return Ok(());
    };
    // The client never asserts node identity; the daemon stamps its own.
    let config = match pool_codec::proto_to_backend_config(config_proto, kernel.node.clone()) {
        Ok(c) => c,
        Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
    };
    match registry.register_backend(config, session_id).await {
        Ok(id) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::RegisterBackend(proto::RegisterBackendResponse {
                    backend_id: id.0.to_string(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_remove_backend(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RemoveBackendRequest,
) -> Result<(), KernelError> {
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "remove_backend",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_backend_instance_id(&req.backend_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "backend_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.remove_backend(&id, session_id).await {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::RemoveBackend(proto::RemoveBackendResponse {}),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_list_backends(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::ListBackendsRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_backends",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    match registry.list_backends().await {
        Ok(backends) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListBackends(proto::ListBackendsResponse {
                    backends: backends
                        .iter()
                        .map(pool_codec::backend_instance_to_proto)
                        .collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_get_backend(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::GetBackendRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_backend",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_backend_instance_id(&req.backend_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "backend_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_backend(&id).await {
        Ok(Some(b)) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetBackend(proto::GetBackendResponse {
                    backend: Some(pool_codec::backend_instance_to_proto(&b)),
                }),
            )
            .await?;
        }
        Ok(None) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "backend not found",
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_list_pools(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::ListPoolsRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_pools",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    match registry.list_pools(req.include_disabled).await {
        Ok(pools) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListPools(proto::ListPoolsResponse {
                    pools: pools.iter().map(pool_codec::pool_to_proto).collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_get_pool(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::GetPoolRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_pool",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_pool_id(&req.pool_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "pool_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_pool(&id).await {
        Ok(Some(p)) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetPool(proto::GetPoolResponse {
                    pool: Some(pool_codec::pool_to_proto(&p)),
                }),
            )
            .await?;
        }
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "pool not found").await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_list_routable_pools(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::ListRoutablePoolsRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_routable_pools",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    // Inline PoolFilter: "" = unset (the Option-sentinel house pattern).
    let node = if req.node.is_empty() {
        None
    } else {
        match NodeId::new(&req.node) {
            Ok(n) => Some(n),
            Err(_) => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "node is not a valid node name",
                )
                .await?;
                return Ok(());
            }
        }
    };
    let filter = PoolFilter {
        model_variant_id: (!req.model_variant_id.is_empty()).then_some(req.model_variant_id),
        node,
    };
    match registry.list_routable_pools(filter).await {
        Ok(pools) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListRoutablePools(proto::ListRoutablePoolsResponse {
                    pools: pools.iter().map(pool_codec::pool_to_proto).collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_set_pool_enablement(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SetPoolEnablementRequest,
) -> Result<(), KernelError> {
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "set_pool_enablement",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_pool_id(&req.pool_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "pool_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry
        .set_pool_enablement(&id, req.enabled, session_id)
        .await
    {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::SetPoolEnablement(proto::SetPoolEnablementResponse {}),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// `calibrate_pool` (v1.0/6.4 — the bench trigger; tag 86). Resolves the pool →
/// its backend → the adapter for that backend's kind, drives `trigger_bench`,
/// and writes the result through `record_pool_throughput` (which stamps
/// `last_probed_at`). `gate_pool_manage`: it perturbs the backend (faults the
/// model in, may evict resident models) — a manage op, not a read. Not audited
/// (advisory throughput write — the pool-registry invariant).
///
/// The credential note (see the `Kernel::credential_resolver` doc): when the
/// backend has a bind-time credential, the handler resolves it through the
/// daemon-internal resolver and passes it to the adapter. This is the one
/// dispatch-reachable use of `resolve_for_daemon`, and a deliberate narrowing of
/// its invariant — the caller names a `pool_id`, never a credential id, so the
/// only resolvable secret is the operator's own bind-time `BackendConfig`
/// credential, and the plaintext flows only to the adapter, never back to the
/// caller. Our oMLX is keyless, so this is normally `None`; hosted backends have
/// a credential, so a hosted calibrate resolves it before the adapter returns
/// the typed `Unsupported` — a true (if doomed) `credential.resolved` egress.
async fn handle_calibrate_pool(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::CalibratePoolRequest,
) -> Result<(), KernelError> {
    match calibrate_pool_operation(kernel, user_id, session_id, req).await? {
        Ok(resp) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::CalibratePool(resp)),
            })
            .await?;
        }
        Err(f) => send_error(conn, request_id, f.code, &f.message).await?,
    }
    Ok(())
}

/// The whole calibrate-pool operation, connection-free, capability
/// gate included (v1.0/8.2) — the single implementation behind BOTH
/// doors (tag 86 sync, tag 93 submit). Outer `Err` is a
/// datastore-level [`KernelError`] (the sync door propagates it
/// exactly as before; the job door folds it to `internal`); inner
/// `Err` is the wire (code, message) the sync door answers.
///
/// The body is the v1.0/6.4 handler verbatim: resolve pool → backend
/// → the kind-matched adapter → the bind-time credential narrowing →
/// `trigger_bench` (the long, faults-a-model-in step) →
/// `record_pool_throughput` (throughput's only writer, stamps
/// `last_probed_at`).
async fn calibrate_pool_operation(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    req: proto::CalibratePoolRequest,
) -> Result<Result<proto::CalibratePoolResponse, JobFailure>, KernelError> {
    match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        &req.capability_id,
        &CapabilityGrant::PoolManage,
        "calibrate_pool",
    )
    .await?
    {
        Ok(_pass) => {}
        Err(refusal) => return Ok(Err(supplied_cap_refusal_to_failure(refusal))),
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return Ok(Err((
            error_codes::UNAVAILABLE,
            "pool registry not available".to_string(),
        )
            .into()));
    };
    let Some(id) = parse_pool_id(&req.pool_id) else {
        return Ok(Err((
            error_codes::BAD_REQUEST,
            "pool_id is not a UUID".to_string(),
        )
            .into()));
    };

    // Resolve the pool, then its backend.
    let pool = match registry.get_pool(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return Ok(Err(
                (error_codes::NOT_FOUND, "pool not found".to_string()).into()
            ));
        }
        Err(e) => return Ok(Err(pool_error_wire_code(&e).into())),
    };
    let backend = match registry.get_backend(&pool.backend_instance).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            // A pool referencing a vanished backend is a registry inconsistency,
            // not a client error.
            tracing::warn!(
                pool_id = %id.0,
                backend_id = %pool.backend_instance.0,
                "calibrate: pool references a backend that no longer exists"
            );
            return Ok(Err(
                (error_codes::INTERNAL, "internal error".to_string()).into()
            ));
        }
        Err(e) => return Ok(Err(pool_error_wire_code(&e).into())),
    };

    // Find the adapter for the backend's kind. Hosted kinds have one too (it
    // returns typed Unsupported); a missing adapter means an unknown kind or the
    // empty set kernel-level tests construct.
    let Some(adapter) = kernel
        .backend_adapters
        .iter()
        .find(|a| a.kind() == backend.kind)
    else {
        return Ok(Err((
            error_codes::UNAVAILABLE,
            "no backend adapter for this pool's backend kind".to_string(),
        )
            .into()));
    };

    // Resolve the backend's bind-time credential iff it has one (keyless oMLX →
    // None). The resolved Secret is held only for the trigger_bench borrow and
    // zeroizes on drop. See the narrowing note on Kernel::credential_resolver.
    let credential = match &backend.credential {
        Some(cid) => {
            let consumer = ResolveConsumer::PoolCalibrate {
                backend_id: backend.id.0.to_string(),
            };
            match kernel.credential_resolver.resolve(*cid, &consumer).await {
                Ok(secret) => Some(secret),
                Err(e) => return Ok(Err(credential_error_wire_code(&e).into())),
            }
        }
        None => None,
    };

    // The bench itself (trigger → poll to completion). This is the long, faults-
    // a-model-in operation the CLI warns about.
    let sample = match adapter
        .trigger_bench(
            &backend.endpoint_url,
            credential.as_ref(),
            &pool.model_variant_id,
        )
        .await
    {
        Ok(s) => s,
        Err(e) => return Ok(Err(adapter_error_wire_code(&e).into())),
    };

    // Write-through: record_pool_throughput stamps last_probed_at (the phase-2
    // rule). This is throughput's only writer.
    if let Err(e) = registry.record_pool_throughput(&id, sample).await {
        return Ok(Err(pool_error_wire_code(&e).into()));
    }

    Ok(Ok(proto::CalibratePoolResponse {
        sample: Some(pool_codec::throughput_sample_to_proto(&sample)),
    }))
}

async fn handle_get_class_override(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::GetClassOverrideRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_class_override",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    match registry.get_class_override(&req.model_variant_id).await {
        Ok(opt) => {
            // present = false => class = UNSPECIFIED (0), per the proto's
            // explicit-bool encoding.
            let (present, class) = match opt {
                Some(c) => (true, pool_codec::capability_class_to_proto(c) as i32),
                None => (false, 0),
            };
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetClassOverride(proto::GetClassOverrideResponse {
                    present,
                    class,
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_set_class_override(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SetClassOverrideRequest,
) -> Result<(), KernelError> {
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "set_class_override",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    // Explicit-bool clear/set encoding: clear=true requires class=UNSPECIFIED
    // (0); clear=false requires a valid class. The decoder enforces both.
    let class: Option<CapabilityClass> = if req.clear {
        if req.class != 0 {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "clear=true requires class=UNSPECIFIED",
            )
            .await?;
            return Ok(());
        }
        None
    } else {
        match pool_codec::proto_to_capability_class(req.class) {
            Ok(c) => Some(c),
            Err(_) => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "clear=false requires a valid capability class",
                )
                .await?;
                return Ok(());
            }
        }
    };
    match registry
        .set_class_override(&req.model_variant_id, class, session_id)
        .await
    {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::SetClassOverride(proto::SetClassOverrideResponse {}),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

// =============================================================================
// v1.0/phase-4: harness-recipe management + launch handlers
// =============================================================================
//
// Six RPCs over the SqliteRecipeRegistry + recipe_launch, all RecipeManage-
// gated (reads included: the registry is global infrastructure with no
// owner-scoped read fallback, the pool-registry precedent). Reads, management,
// and launch gate through three distinguishable wrappers so a future
// RecipeLaunch-vs-RecipeManage split (delegated principals that may launch but
// not manage) is a one-function edit, not a scatter of call-site changes.

/// Authorize a recipe-registry READ (list/get/tag-60). Today requires
/// `RecipeManage`; splitting reads onto a future `RecipeObserve` grant is a
/// one-line change here. `Ok(true)` when authorized; `Ok(false)` after an
/// error frame was already sent.
async fn gate_recipe_read(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    capability_id: &str,
    op: &str,
) -> Result<bool, KernelError> {
    Ok(check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        capability_id,
        &CapabilityGrant::RecipeManage,
        op,
    )
    .await?
    .is_some())
}

/// Authorize a recipe-registry MANAGE (register/remove). Requires
/// `RecipeManage`. Kept distinct from [`gate_recipe_read`] /
/// [`gate_recipe_launch`] for the future grant split.
async fn gate_recipe_manage(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    capability_id: &str,
    op: &str,
) -> Result<bool, KernelError> {
    Ok(check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        capability_id,
        &CapabilityGrant::RecipeManage,
        op,
    )
    .await?
    .is_some())
}

/// The registry-absent arm (kernel-level tests construct `recipe_registry =
/// None`; the daemon always has one). Mirrors `pool_unavailable`.
async fn recipe_unavailable(conn: &mut Connection, request_id: u64) -> Result<(), KernelError> {
    send_error(
        conn,
        request_id,
        error_codes::UNAVAILABLE,
        "recipe registry not available",
    )
    .await?;
    Ok(())
}

fn parse_recipe_id(s: &str) -> Option<RecipeId> {
    Uuid::parse_str(s).ok().map(RecipeId)
}

/// Map a [`RecipeError`] to a wire error code. Every current variant is
/// mapped explicitly; the trailing arm exists only because `RecipeError` is a
/// foreign `#[non_exhaustive]` enum (it cannot be matched exhaustively from
/// this crate) and fails safe with a `warn!`, never silently — the
/// `map_pool_error_to_wire` precedent.
async fn map_recipe_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: RecipeError,
) -> Result<(), KernelError> {
    let (code, message) = recipe_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_recipe_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
fn recipe_error_wire_code(err: &RecipeError) -> (&'static str, String) {
    match err {
        RecipeError::InvalidDescriptor(m)
        | RecipeError::InvalidEncoding(m)
        | RecipeError::InvalidLaunchParams(m)
        | RecipeError::Unsupported(m)
        | RecipeError::Conflict(m) => (error_codes::BAD_REQUEST, (*m).to_string()),
        RecipeError::NotFound(m) => (error_codes::NOT_FOUND, format!("{m} not found")),
        // A bad embedded NetworkPolicy / CredentialOperation in the
        // descriptor is a malformed request, not a server fault.
        RecipeError::Policy(_) => (error_codes::BAD_REQUEST, err.to_string()),
        RecipeError::Decode(_) | RecipeError::Storage(_) => {
            tracing::warn!(error = %err, "internal recipe registry error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        RecipeError::Audit(_) => {
            // Audit appends AFTER the row commits, so an Audit error means the
            // change persisted — say so, so an operator doesn't blind-retry.
            tracing::warn!(error = %err, "recipe registry audit write failed after commit");
            (
                error_codes::INTERNAL,
                "the change persisted but its audit write failed; do not blindly retry".to_string(),
            )
        }
        other => {
            tracing::warn!(error = %other, "unhandled recipe registry error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

/// Map a [`RecipeLaunchError`] to a wire error code. Delegates to the shared
/// mappers for the embedded `RecipeError` / `CreateRefusal` / capability /
/// sandbox errors so the launch path reports identically to the direct RPCs.
/// The `RecipeLaunchError` (code, message) table (v1.0/8.2 — formerly
/// the conn-coupled `map_recipe_launch_error_to_wire`; the launch
/// operation behind both doors is its only consumer).
fn recipe_launch_error_wire_code(err: &RecipeLaunchError) -> (&'static str, String) {
    match err {
        RecipeLaunchError::RecipeRegistryUnavailable => (
            error_codes::UNAVAILABLE,
            "recipe registry not available".to_string(),
        ),
        RecipeLaunchError::SandboxBackendUnavailable => (
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host".to_string(),
        ),
        RecipeLaunchError::RecipeNotFound => {
            (error_codes::NOT_FOUND, "recipe not found".to_string())
        }
        // The recipe exists but the operator disabled it: a client-correctable
        // condition (enable it, or pick another), so bad_request — not the
        // not_found opacity the per-user sandbox/credential surfaces use
        // (recipes are global, un-scoped infrastructure).
        RecipeLaunchError::RecipeDisabled => {
            (error_codes::BAD_REQUEST, "recipe is disabled".to_string())
        }
        RecipeLaunchError::Recipe(e) => recipe_error_wire_code(e),
        RecipeLaunchError::Capability(e) => capability_error_wire_code(e),
        // A recipe-declared credential handle could not be issued (missing /
        // revoked / not owned). Reuse the credential-error table (the
        // RecipeLaunchError Display already names the enroll step for logs).
        RecipeLaunchError::Credential(e) => credential_error_wire_code(e),
        RecipeLaunchError::Create(refusal) => create_refusal_wire_code(refusal),
        RecipeLaunchError::Sandbox(e) => sandbox_error_wire_code(e),
        e @ RecipeLaunchError::LifecycleTemplateMissing => {
            // A server seed/schema fault, not a caller error.
            tracing::warn!(error = %e, "recipe_launch: owner SandboxLifecycle template missing");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        e @ RecipeLaunchError::SetupCommandFailed { .. } => {
            // The sandbox WAS created and is still running; the failure is the
            // recipe's own setup step (e.g. an `npm install`). Report it with
            // the detail (sandbox id + exit + stderr tail) so the operator can
            // inspect/destroy it via the caller-held lifecycle capability.
            tracing::warn!(error = %e, "recipe_launch setup command failed");
            (error_codes::INTERNAL, e.to_string())
        }
        e @ RecipeLaunchError::Audit(_) => {
            // The launch fully succeeded; only the audit append failed.
            tracing::warn!(error = %e, "recipe_launch succeeded but its audit append failed");
            (
                error_codes::INTERNAL,
                "the launch succeeded but its audit write failed; do not blindly retry".to_string(),
            )
        }
    }
}

// =============================================================================
// v1.0/phase-8 milestone 8.2: async jobs (future/0018 resolved)
// =============================================================================
//
// `recipe_launch` and `calibrate_pool` are the two recorded long RPCs. Each is
// ONE connection-free implementation — the `*_operation` fns, capability gate
// included — behind TWO doors: the original sync tag (84 / 86; the handler
// sends the result on the connection) and the tag-92/93 submit form (a
// spawned task stores the result in the session-scoped JobRegistry). The pure
// `*_wire_code` halves of the error mappers keep the doors' codes identical
// by construction. Jobs add no authority (the same gates run, at execution)
// and no audit kinds (the wrapped operations already audit).

/// Map a capability-supply refusal to the wire pair
/// [`check_supplied_capability`] would have sent.
fn supplied_cap_refusal_to_failure(refusal: SuppliedCapRefusal) -> JobFailure {
    match refusal {
        SuppliedCapRefusal::NotAUuid => (
            error_codes::BAD_REQUEST,
            "capability_id is not a UUID".to_string(),
        )
            .into(),
        SuppliedCapRefusal::NotFound => {
            (error_codes::NOT_FOUND, "capability not found".to_string()).into()
        }
        SuppliedCapRefusal::Check(e) => capability_error_wire_code(&e).into(),
    }
}

/// The whole launch-recipe operation, connection-free, capability gate
/// included (v1.0/8.2) — the single implementation behind BOTH doors
/// (tag 84 sync, tag 92 submit). Outer `Err` is a datastore-level
/// [`KernelError`] (the sync door propagates it exactly as before; the
/// job door folds it to `internal`); inner `Err` is the wire (code,
/// message) the sync door answers.
async fn launch_recipe_operation(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    req: proto::LaunchRecipeRequest,
) -> Result<Result<proto::LaunchRecipeResponse, JobFailure>, KernelError> {
    match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        &req.capability_id,
        &CapabilityGrant::RecipeManage,
        "launch_recipe",
    )
    .await?
    {
        Ok(_pass) => {}
        Err(refusal) => return Ok(Err(supplied_cap_refusal_to_failure(refusal))),
    }
    let Some(recipe_id) = parse_recipe_id(&req.recipe_id) else {
        return Ok(Err((
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID".to_string(),
        )
            .into()));
    };
    let mut host_paths = Vec::with_capacity(req.mounts.len());
    for m in req.mounts {
        let role = match recipe_codec::proto_to_mount_role(m.role) {
            Ok(r) => r,
            Err(e) => return Ok(Err(recipe_error_wire_code(&e).into())),
        };
        host_paths.push((role, PathBuf::from(m.host_path)));
    }
    let params = LaunchParams { host_paths };
    // recipe_launch does its own registry-absent / backend-absent fail-fast
    // (before any capability is minted), so there is no registry guard here.
    match recipe_launch(kernel, user_id, session_id, recipe_id, params).await {
        Ok(outcome) => {
            let setup_report_payload = outcome
                .setup_report
                .as_ref()
                .map(sandbox_codec::encode_execution_report)
                .unwrap_or_default();
            Ok(Ok(proto::LaunchRecipeResponse {
                sandbox_id: outcome.sandbox.id.0.to_string(),
                kind: sandbox_codec::kind_str(outcome.sandbox.kind).to_string(),
                effective_cpu_millicores: outcome.sandbox.limits.cpu_millicores,
                lifecycle_capability_id: outcome.lifecycle_capability_id.0.to_string(),
                network_policy_capability_id: outcome.network_policy_capability_id.0.to_string(),
                exec_capability_id: outcome.exec_capability_id.0.to_string(),
                entrypoint: outcome.entrypoint,
                setup_report_payload,
            }))
        }
        Err(e) => Ok(Err(recipe_launch_error_wire_code(&e).into())),
    }
}

/// `submit_launch_recipe` (tag 92): register a Running job, spawn the
/// launch operation, answer the job id immediately. The embedded
/// request must be present; UUID/registry validation happens INSIDE
/// the job (gate-at-execution — identical sequencing and audit trail
/// to the sync door).
async fn handle_submit_launch_recipe(
    kernel: &Arc<Kernel>,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SubmitLaunchRecipeRequest,
) -> Result<(), KernelError> {
    let Some(inner) = req.request else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "missing embedded LaunchRecipeRequest",
        )
        .await?;
        return Ok(());
    };
    let Ok(job_id) = kernel.jobs.submit(session_id, "recipe_launch") else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "job registry full for this session",
        )
        .await?;
        return Ok(());
    };
    let k = kernel.clone();
    tokio::spawn(async move {
        let outcome = match launch_recipe_operation(&k, user_id, session_id, inner).await {
            Ok(Ok(resp)) => Ok(resp.encode_to_vec()),
            Ok(Err(failure)) => Err(failure),
            Err(e) => {
                tracing::warn!(error = %e, "recipe_launch job: internal kernel error");
                Err((error_codes::INTERNAL, "internal error".to_string()).into())
            }
        };
        k.jobs.complete(session_id, job_id, outcome);
    });
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SubmitLaunchRecipe(
            proto::SubmitLaunchRecipeResponse {
                job_id: job_id.0.to_string(),
            },
        )),
    })
    .await?;
    Ok(())
}

/// `submit_calibrate_pool` (tag 93): the calibrate sibling of
/// [`handle_submit_launch_recipe`].
async fn handle_submit_calibrate_pool(
    kernel: &Arc<Kernel>,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SubmitCalibratePoolRequest,
) -> Result<(), KernelError> {
    let Some(inner) = req.request else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "missing embedded CalibratePoolRequest",
        )
        .await?;
        return Ok(());
    };
    let Ok(job_id) = kernel.jobs.submit(session_id, "pool_calibrate") else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "job registry full for this session",
        )
        .await?;
        return Ok(());
    };
    let k = kernel.clone();
    tokio::spawn(async move {
        let outcome = match calibrate_pool_operation(&k, user_id, session_id, inner).await {
            Ok(Ok(resp)) => Ok(resp.encode_to_vec()),
            Ok(Err(failure)) => Err(failure),
            Err(e) => {
                tracing::warn!(error = %e, "pool_calibrate job: internal kernel error");
                Err((error_codes::INTERNAL, "internal error".to_string()).into())
            }
        };
        k.jobs.complete(session_id, job_id, outcome);
    });
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SubmitCalibratePool(
            proto::SubmitCalibratePoolResponse {
                job_id: job_id.0.to_string(),
            },
        )),
    })
    .await?;
    Ok(())
}

/// `job_status` (tag 94). Session-scoped: an unknown id and another
/// session's job are both `not_found` (opacity).
async fn handle_job_status(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    session_id: SessionId,
    req: proto::JobStatusRequest,
) -> Result<(), KernelError> {
    let Ok(uuid) = Uuid::parse_str(&req.job_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "job_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match kernel.jobs.get(session_id, JobId(uuid)) {
        Some(snapshot) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::JobStatus(
                    proto::JobStatusResponse {
                        job: Some(job_snapshot_to_proto(&snapshot)),
                    },
                )),
            })
            .await?;
        }
        None => send_error(conn, request_id, error_codes::NOT_FOUND, "job not found").await?,
    }
    Ok(())
}

/// `job_list` (tag 95): the calling session's jobs, submission order.
async fn handle_job_list(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    session_id: SessionId,
) -> Result<(), KernelError> {
    let jobs = kernel
        .jobs
        .list(session_id)
        .iter()
        .map(job_snapshot_to_proto)
        .collect();
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::JobList(proto::JobListResponse {
            jobs,
        })),
    })
    .await?;
    Ok(())
}

fn job_snapshot_to_proto(snapshot: &JobSnapshot) -> proto::JobProto {
    proto::JobProto {
        id: snapshot.id.0.to_string(),
        kind: snapshot.kind.to_string(),
        state: job_state_str(snapshot.state).to_string(),
        submitted_at: snapshot.submitted_at.format(&Rfc3339).unwrap_or_default(),
        finished_at: snapshot
            .finished_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        result_payload: snapshot.result_payload.clone(),
        error_code: snapshot
            .failure
            .as_ref()
            .map(|f| f.code.to_string())
            .unwrap_or_default(),
        error_message: snapshot
            .failure
            .as_ref()
            .map(|f| f.message.clone())
            .unwrap_or_default(),
    }
}

/// Tag-60 (v1.0/phase-3, resolved at v1.0/4.5): return the `NetworkPolicy` a
/// recipe would launch with — a strict subset of `GetRecipe`, so gated
/// identically on `RecipeManage`. A recipe's policy is the single source for
/// both this preview and the policy `recipe_launch` issues a capability from.
async fn handle_get_network_policy_for_recipe(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::GetNetworkPolicyForRecipeRequest,
) -> Result<(), KernelError> {
    if !gate_recipe_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_network_policy_for_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_recipe_id(&req.recipe_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_recipe(&id).await {
        Ok(Some(recipe)) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::GetNetworkPolicyForRecipe(
                    proto::GetNetworkPolicyForRecipeResponse {
                        policy: Some(proxenos_capabilities::network_policy_to_proto(
                            &recipe.network_policy,
                        )),
                    },
                )),
            })
            .await?;
        }
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "recipe not found").await?
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_register_recipe(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RegisterRecipeRequest,
) -> Result<(), KernelError> {
    if !gate_recipe_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "register_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(recipe_proto) = req.recipe else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe is required",
        )
        .await?;
        return Ok(());
    };
    // Structural decode here; the registry's encode-on-insert runs the full
    // domain validation (an invalid descriptor surfaces as bad_request).
    let recipe = match recipe_codec::proto_to_recipe(recipe_proto) {
        Ok(r) => r,
        Err(e) => return map_recipe_error_to_wire(conn, request_id, e).await,
    };
    match registry.register_recipe(recipe, session_id).await {
        Ok(id) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RegisterRecipe(
                    proto::RegisterRecipeResponse {
                        recipe_id: id.0.to_string(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_remove_recipe(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RemoveRecipeRequest,
) -> Result<(), KernelError> {
    if !gate_recipe_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "remove_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_recipe_id(&req.recipe_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.remove_recipe(&id, session_id).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RemoveRecipe(
                    proto::RemoveRecipeResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_list_recipes(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::ListRecipesRequest,
) -> Result<(), KernelError> {
    if !gate_recipe_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_recipes",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    match registry.list_recipes(req.include_disabled).await {
        Ok(recipes) => {
            let recipes = recipes.iter().map(recipe_codec::recipe_to_proto).collect();
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::ListRecipes(
                    proto::ListRecipesResponse { recipes },
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_get_recipe(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::GetRecipeRequest,
) -> Result<(), KernelError> {
    if !gate_recipe_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_recipe_id(&req.recipe_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_recipe(&id).await {
        Ok(Some(recipe)) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::GetRecipe(
                    proto::GetRecipeResponse {
                        recipe: Some(recipe_codec::recipe_to_proto(&recipe)),
                    },
                )),
            })
            .await?;
        }
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "recipe not found").await?
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_launch_recipe(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::LaunchRecipeRequest,
) -> Result<(), KernelError> {
    match launch_recipe_operation(kernel, user_id, session_id, req).await? {
        Ok(resp) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::LaunchRecipe(resp)),
            })
            .await?;
        }
        Err(f) => send_error(conn, request_id, f.code, &f.message).await?,
    }
    Ok(())
}

// =============================================================================
// v1.0/phase-6: routing-engine handlers
// =============================================================================
//
// Five RPCs over the SqliteRouteAliasRegistry + the pure `decide()` engine, all
// PoolManage-gated through the EXISTING pool wrappers (gate_pool_read for the
// dry-run + reads, gate_pool_manage for alias writes) — routing is pool-
// registry-adjacent global infrastructure and needs no new grant. `route_dry_run`
// assembles a RegistrySnapshot from the pool registry + the alias registry, runs
// the engine over the (empty, read-only in 6.3) RouterState, emits route.decided,
// and returns the structured outcome. The alias CRUD delegates to the registry,
// which emits route.alias_set / route.alias_removed itself (the set_class_override
// precedent — the handler passes the acting session for attribution).

/// The routing-registries-absent arm (kernel-level tests construct both as
/// `None`; the daemon always has them). `route_dry_run` needs BOTH the pool
/// registry (for the snapshot) and the alias registry (for resolution); the
/// alias RPCs need only the latter.
async fn routing_unavailable(conn: &mut Connection, request_id: u64) -> Result<(), KernelError> {
    send_error(
        conn,
        request_id,
        error_codes::UNAVAILABLE,
        "routing registry not available",
    )
    .await?;
    Ok(())
}

/// Map a [`RoutingError`] to a wire error code — explicit per known variant,
/// with a warned catch-all for the `#[non_exhaustive]` enum (the
/// `map_pool_error_to_wire` precedent). An `Audit` error means the alias row
/// already committed (audit is appended post-commit), so the message says so.
async fn map_route_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: RoutingError,
) -> Result<(), KernelError> {
    let (code, message) = match &err {
        RoutingError::InvalidAlias(m) | RoutingError::InvalidEncoding(m) => {
            (error_codes::BAD_REQUEST, (*m).to_string())
        }
        RoutingError::Storage(_) => {
            tracing::warn!(error = %err, "internal route-alias registry error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        RoutingError::Audit(_) => {
            tracing::warn!(error = %err, "route-alias audit write failed after commit");
            (
                error_codes::INTERNAL,
                "the change persisted but its audit write failed; do not blindly retry".to_string(),
            )
        }
        other => {
            tracing::warn!(error = %other, "unhandled route-alias registry error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    };
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

async fn handle_route_dry_run(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RouteDryRunRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "route_dry_run",
    )
    .await?
    {
        return Ok(());
    }
    let (Some(pool_registry), Some(alias_registry)) = (
        kernel.pool_registry.as_ref(),
        kernel.route_alias_registry.as_ref(),
    ) else {
        return routing_unavailable(conn, request_id).await;
    };

    // Build the engine request from the wrapper's scalar fields. The requestor
    // is the calling session (server-derived; never on the wire — Principle 14).
    // An out-of-range modality is the one decode error a client can trigger.
    let required_modality = match routing_codec::proto_to_required_modality(req.required_modality) {
        Ok(m) => m,
        Err(e) => return map_route_error_to_wire(conn, request_id, e).await,
    };
    let route_request = RouteRequest {
        target: req.target.clone(),
        allow_hosted: req.allow_hosted,
        // "" / 0 = unstated (the Option-sentinel house pattern).
        min_context: (req.min_context != 0).then_some(req.min_context),
        required_modality,
        // The dry-run tool does not constrain by API flavor (v1.0/7.2 — the
        // live endpoint sets it; an operator what-if routes across both shapes).
        api_flavor: None,
        policy_override: routing_codec::proto_to_policy_preset_opt(req.policy_override),
        requestor: session_id,
        prefill_decode_ratio: None,
        latency_budget_ms: None,
    };

    // Assemble the owned snapshot: routable pools, their backends (point-lookup
    // map), the per-model class overrides, and the aliases. Tens of pools — a
    // fresh snapshot per decide is the deliberate simplicity choice.
    let pools = match pool_registry
        .list_routable_pools(PoolFilter::default())
        .await
    {
        Ok(p) => p,
        Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
    };
    let backends: HashMap<BackendInstanceId, BackendInstance> =
        match pool_registry.list_backends().await {
            Ok(bs) => bs.into_iter().map(|b| (b.id, b)).collect(),
            Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
        };
    // One get_class_override per UNIQUE model_variant_id among the routable
    // pools (the override follows the model, not the pool).
    let unique_models: BTreeSet<String> =
        pools.iter().map(|p| p.model_variant_id.clone()).collect();
    let mut class_overrides: BTreeMap<String, CapabilityClass> = BTreeMap::new();
    for model in &unique_models {
        match pool_registry.get_class_override(model).await {
            Ok(Some(c)) => {
                class_overrides.insert(model.clone(), c);
            }
            Ok(None) => {}
            Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
        }
    }
    let aliases: BTreeMap<String, RouteAlias> = match alias_registry.list_aliases().await {
        Ok(list) => list.into_iter().map(|a| (a.name.clone(), a)).collect(),
        Err(e) => return map_route_error_to_wire(conn, request_id, e).await,
    };
    let snapshot = RegistrySnapshot::new(pools, backends, class_overrides, aliases);

    // Decide over the (read-only, empty in 6.3) RouterState.
    let scorer = DefaultScorer;
    let outcome = decide(
        &route_request,
        &snapshot,
        &kernel.router_state,
        &scorer,
        kernel.default_route_preset,
    );

    // route.decided fires on EVERY decide() — dry-run included (an operator
    // probing routes IS operator action). Warn-and-continue on audit failure:
    // this is a read-only what-if, so it must still answer; the fail-closed-on-
    // audit posture is for credential plaintext, not decisions (the
    // require_session_grant denial-audit precedent).
    // Dry-run is session-based: no structural endpoint context (the calling
    // session rides the AuditEvent envelope below).
    let payload = routing_codec::route_decided_payload(&outcome, &req.target, scorer.id(), "");
    if let Err(e) = kernel
        .audit
        .append(proxenos_audit::build_event(
            payload,
            None,
            Some(session_id),
            None,
            None,
        ))
        .await
    {
        tracing::warn!(
            error = %e,
            "failed to audit route.decided (dry-run; returning the decision anyway)"
        );
    }

    // Encode the outcome 1:1 into the response oneof.
    use proxenos_routing::RouteOutcome;
    let outcome_proto = match &outcome {
        RouteOutcome::Decided(d) => proto::route_dry_run_response::Outcome::Decided(
            routing_codec::route_decision_to_proto(d),
        ),
        RouteOutcome::NoEligible(n) => proto::route_dry_run_response::Outcome::NoEligible(
            routing_codec::no_eligible_to_proto(n),
        ),
        RouteOutcome::Unresolved => proto::route_dry_run_response::Outcome::Unresolved(
            routing_codec::unresolved_to_proto(&req.target),
        ),
    };
    send_pool_frame(
        conn,
        request_id,
        proto::server_frame::Body::RouteDryRun(proto::RouteDryRunResponse {
            outcome: Some(outcome_proto),
        }),
    )
    .await?;
    Ok(())
}

async fn handle_set_route_alias(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::SetRouteAliasRequest,
) -> Result<(), KernelError> {
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "set_route_alias",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    let Some(alias_proto) = req.alias else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "alias is required",
        )
        .await?;
        return Ok(());
    };
    let alias = match routing_codec::proto_to_route_alias(&alias_proto) {
        Ok(a) => a,
        Err(e) => return map_route_error_to_wire(conn, request_id, e).await,
    };
    // set_alias validates (non-empty name / model) and emits route.alias_set
    // attributed to the acting session.
    match registry.set_alias(alias, session_id).await {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::SetRouteAlias(proto::SetRouteAliasResponse {}),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_remove_route_alias(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::RemoveRouteAliasRequest,
) -> Result<(), KernelError> {
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "remove_route_alias",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    // Idempotent: removing an absent alias is not an error; `existed` reports
    // whether a row was there (and route.alias_removed fires only if so).
    match registry.remove_alias(&req.name, session_id).await {
        Ok(existed) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::RemoveRouteAlias(proto::RemoveRouteAliasResponse {
                    existed,
                }),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_list_route_aliases(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::ListRouteAliasesRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_route_aliases",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    match registry.list_aliases().await {
        Ok(list) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListRouteAliases(proto::ListRouteAliasesResponse {
                    aliases: list
                        .iter()
                        .map(routing_codec::route_alias_to_proto)
                        .collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

async fn handle_get_route_alias(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    req: proto::GetRouteAliasRequest,
) -> Result<(), KernelError> {
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_route_alias",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    match registry.get_alias(&req.name).await {
        Ok(opt) => {
            // present = false => alias unset (the explicit-bool house pattern).
            let (present, alias) = match opt {
                Some(a) => (true, Some(routing_codec::route_alias_to_proto(&a))),
                None => (false, None),
            };
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetRouteAlias(proto::GetRouteAliasResponse {
                    present,
                    alias,
                }),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}
