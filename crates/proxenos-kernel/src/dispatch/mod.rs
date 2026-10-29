// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-connection IPC dispatch.
//!
//! [`handle_connection`] runs the entire session lifecycle for a single
//! verified peer connection: it reads the mandatory `OpenSession`
//! handshake, opens a session in the identity store, then dispatches
//! subsequent client frames (`Ping`, `GetIdentity`, `QueryAudit`,
//! `CloseSession`) until the client disconnects, the session is
//! closed, or the supplied [`CancellationToken`] fires. Once
//! `open_session` has returned, EVERY exit path — including a failure
//! during the remaining setup — drops the session's jobs, revokes its
//! session-bound capabilities, and emits `session.closed` via the
//! identity store; `run_session` exists to make that structural rather
//! than a property of where the `?`s happen to sit.
//!
//! ## Module layout (v1.0/8r — `docs/future/0023` Part B)
//!
//! This file keeps the dispatch *registry*: [`run_dispatch`]'s
//! `match client_frame::Body` and [`handle_connection`]. Every `handle_*`
//! RPC handler and its per-domain helpers/error-mappers live in a
//! per-subsystem submodule, grouped by proto tag range:
//!
//! | Tags | Submodule | Subsystem |
//! |------|-----------|-----------|
//! | (cross-cutting) | [`shared`] | error frames, capability gates, codecs |
//! | 20–24 | [`capabilities`] | capability management |
//! | 30–36 | [`credentials`] | credential broker |
//! | 40–45, 61, 91 | [`sandbox`] | sandbox lifecycle, network events, PTY attach |
//! | 70–79, 86 | [`pools`] | pool registry, calibrate |
//! | 60, 80–84 | [`recipes`] | harness recipes |
//! | 85, 87–90 | [`routing`] | routing engine + route aliases |
//! | 92–95 | [`jobs`] | async jobs |
//! | 96, 98 | [`mesh`] | mesh ingress (the outbound a2a arm, byzantion/3.2) + the mesh-status read (byzantion/6.1) |
//! | 99 | [`grants`] | the installed-grants read (gortyn/1.1) |
//! | 102–103 | [`ssh`] | the fleet-SSH dial door + the known-hosts read (gortyn/2.2) |
//!
//! **To add an RPC:** add the match arm in [`run_dispatch`] here, and the
//! `handle_*` fn in the submodule for its tag range. Thread `Requestor`
//! through to the routing decision and the audit envelope; never branch on
//! caller type or recipe id (Principle 17; invariants 4.1 / 4.4).

use crate::error_codes;
use crate::jobs::{JobFailure, JobSnapshot, job_state_str};
use crate::recipe_launch::{RecipeLaunchError, recipe_launch_until};
use crate::sandbox_create::{
    CreateOrigin, CreateRefusal, SuppliedCapRefusal, check_supplied_capability_value,
    create_sandbox_in_process,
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
use proxenos_ipc::{
    Connection, IpcError, OsUserName, PeerInfo, lookup_local_user, lookup_local_user_by_sid,
};
use proxenos_pools::codec as pool_codec;
use proxenos_pools::{BackendInstance, CapabilityClass, PoolError, PoolFilter};
use proxenos_proto::ipc as proto;
use proxenos_recipes::{LaunchParams, RecipeError, codec as recipe_codec};
use proxenos_routing::{
    DefaultScorer, RegistrySnapshot, RouteAlias, RouteRequest, RouteScorer, RoutingError,
    codec as routing_codec, decide,
};
use proxenos_sandbox::{
    ExecStop, ExecStopCause, NetworkConnectionRow, Sandbox, SandboxError, SandboxRegistry, Signal,
    codec as sandbox_codec,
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

mod capabilities;
mod credentials;
mod grants;
mod jobs;
mod mesh;
mod pools;
mod recipes;
mod routing;
mod sandbox;
mod shared;
pub(crate) mod ssh;

// Re-export the per-subsystem handlers + helpers so `run_dispatch`'s arms
// (and the cross-submodule helper calls each submodule reaches through its
// own `use super::*`) resolve unqualified — exactly as when this was one file.
use capabilities::*;
use credentials::*;
use grants::*;
use jobs::*;
use mesh::*;
use pools::*;
use recipes::*;
use routing::*;
use sandbox::*;
use shared::*;
use ssh::*;

/// Server-side cap on a single `QueryAudit` response. Keeps a malicious
/// or unbounded client from forcing the daemon to materialise an
/// arbitrarily large vector of rows. Pinned conservatively under the
/// 16 MiB frame cap so even maximally-sized payloads stay under it.
const MAX_QUERY_LIMIT: u32 = 10_000;

impl Kernel {
    /// The `QueryAuditLog` internals in wire shape — shared VERBATIM by the
    /// local tag-13 arm and the byzantion/3.2 a2a serving gate (the
    /// async-jobs "the doors run the sync internals" precedent), so the mesh
    /// ingress differs from the local path only in how the grant arrives and
    /// how the requestor is attributed. The `MAX_QUERY_LIMIT` server cap
    /// (10 000) is enforced here (`limit == 0` = the server default), and
    /// An absent `since_sequence` means "no lower bound"; an explicit zero
    /// means "after genesis" because the store's bound is exclusive.
    pub async fn query_audit_wire(
        &self,
        since_sequence: Option<u64>,
        limit: u32,
        event_kind_filter: String,
    ) -> Result<proto::QueryAuditLogResponse, proxenos_audit::AuditError> {
        let limit = if limit == 0 {
            MAX_QUERY_LIMIT
        } else {
            limit.min(MAX_QUERY_LIMIT)
        };
        let event_kind = if event_kind_filter.is_empty() {
            None
        } else {
            Some(event_kind_filter)
        };
        let entries = self
            .audit
            .query(AuditQuery {
                since_sequence,
                limit: Some(limit),
                event_kind,
                ..Default::default()
            })
            .await?;
        Ok(proto::QueryAuditLogResponse {
            entries: entries.into_iter().map(audit_entry_to_proto).collect(),
        })
    }
}

/// The `uid_or_sid` an [`OsUserInfo`] carries for this peer: the peer's real
/// Windows SID when the transport supplied one, the decimal UID otherwise.
///
/// `IdentityStore`'s documented contract is "Decimal UID on Unix, SID on
/// Windows" — and before R39 the Windows half was unmeetable, because a SID
/// does not fit `PeerInfo.uid: u32`. Every Windows peer therefore stringified
/// the `0` placeholder and every account on the machine collapsed onto ONE
/// owner record. Pure, so the contract is asserted on every target rather than
/// only where a named pipe exists.
fn uid_or_sid_for(peer: &PeerInfo) -> String {
    match peer.sid.as_deref() {
        Some(sid) => sid.to_string(),
        None => peer.uid.to_string(),
    }
}

/// Drive one connection's session lifecycle to completion.
pub async fn handle_connection(
    kernel: Arc<Kernel>,
    mut conn: Connection,
    shutdown: CancellationToken,
) -> Result<(), KernelError> {
    let peer = conn.peer().clone();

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
    //
    // R39: a Windows named-pipe peer carries a real SID and no uid, so the
    // branch is on what the transport supplied, not on `cfg` — see
    // `uid_or_sid_for`. Every Unix peer takes the same path it always did.
    let uid_or_sid = uid_or_sid_for(&peer);
    let name = match peer.sid.as_deref() {
        Some(sid) => lookup_local_user_by_sid(sid),
        None => lookup_local_user(peer.uid),
    }
    .unwrap_or_else(|| match peer.sid.as_deref() {
        Some(sid) => OsUserName {
            username: format!("user-{sid}"),
            display_name: format!("SID {sid}"),
        },
        None => OsUserName {
            username: format!("user-{}", peer.uid),
            display_name: format!("UID {}", peer.uid),
        },
    });
    let os_user = OsUserInfo {
        uid_or_sid: uid_or_sid.clone(),
        username: name.username,
        display_name: name.display_name,
    };

    // 3. Find or create the user record.
    let user = match kernel.identity.get_or_create_local_user(os_user).await {
        Ok(u) => u,
        // The peer passed the transport's admission (the peer-uid check on
        // Unix, the pipe DACL on Windows) but is not the store's owner: a
        // store whose owner was created under another uid (a restored state
        // dir, `sudo proxd`), LocalSystem on the Windows pipe (on a fresh
        // store too: SYSTEM never becomes the owner, gortyn/phase-8 review
        // W4), or a pre-R39 Windows store keyed by the placeholder "0"
        // (future/0132). The identity store logs both identities; the answer
        // names neither.
        Err(IdentityError::AutoCreateRefused) => {
            send_error(
                &mut conn,
                request_id,
                error_codes::UNAUTHENTICATED,
                "this OS identity is not this store's owner",
            )
            .await?;
            return Ok(());
        }
        Err(e) => return Err(KernelError::from(e)),
    };

    // 3b. gortyn/1.1 (ADR 0029): latch the grant plane's subject.
    //
    // HERE, and not at startup, because auto-create is a first-connection path:
    // `main` seeds the plane from `IdentityStore::seat_user()`, which on a seat
    // that has never accepted a client is `None`, and without a later latch it
    // stays `None` for the life of the process — a `VerifyCtx` with no subject,
    // and every verdict denying `subject_user_unknown` until a restart. That is
    // fail-CLOSED, but it is a total outage shaped like a config error, and
    // nothing in the enforcement PR would create the subject either.
    //
    // The value comes from a RE-READ of `seat_user()`, never from `user` above.
    // The two differ in exactly the case that matters: `seat_user()` answers
    // `None` for an ambiguous `users` table (two or more rows) as well as an
    // empty one, and its own contract explains why — "picking one of them would
    // silently bind every grant on the seat to whichever row sorted first".
    // Latching the CONNECTING user would reintroduce that defect through a
    // different door, binding the plane to whoever dialled first instead of to
    // whichever row sorted first. Re-reading asks the only honest question —
    // "does this seat have a sole owner, and who" — and an unownable seat keeps
    // no subject and authorizes nothing.
    //
    // A read the handshake already pays for several times over; the write
    // happens once per process.
    //
    // Deliberately not in the tag-99 read: an inspection surface that
    // opportunistically repairs plane state is a read with a side effect, and
    // the next person to add a caller would have no way to know.
    if let Some(grants) = &kernel.grants {
        match kernel.identity.seat_user().await {
            // The equality guard is defence in depth: after
            // `get_or_create_local_user` resolved `user`, a `Some` here can only
            // be that same row. If it ever is not, the seat is in a state this
            // path does not understand, and adopting either answer would be a
            // guess about whose grants apply.
            Ok(Some(seat)) if seat.id == user.id => grants.observe_subject(seat.id),
            // "does not change the latched subject", never "keeps no subject":
            // the plane may already hold one — seeded at startup from the same
            // read, or latched by an earlier connection — and these arms
            // decline to REVISE it rather than clearing it. Nothing here ever
            // un-latches.
            Ok(Some(seat)) => tracing::warn!(
                seat_user = %seat.id.0,
                connecting_user = %user.id.0,
                "the seat's sole user is not the connecting user; \
                 the grant plane does not change the latched subject"
            ),
            Ok(None) => tracing::debug!(
                "no sole seat user (an empty or ambiguous users table); \
                 the grant plane does not change the latched subject"
            ),
            Err(e) => tracing::warn!(
                error = %e,
                "seat-user read failed; the grant plane does not change the latched subject"
            ),
        }
    }

    // 4. Open the session (auto-emits session.opened).
    let client = ClientInfo {
        name: open_req.client_name,
        version: open_req.client_version,
        host: open_req.client_host,
    };
    let session = kernel.identity.open_session(&user, client).await?;
    let session_id = session.id;

    // 5-7. Everything from here on runs inside `run_session`, whose Result is
    //    CAPTURED rather than `?`-propagated (M10/R33). Four `?`s used to sit
    //    between the session-creating call above and the cleanup below — the
    //    role-binding read, the template instantiation, the handshake
    //    response write, and the dispatch loop — and each of the first three
    //    returned with the `sessions` row open, its 7 session-bound
    //    capabilities live, and its async jobs undropped, contradicting this
    //    module's own "on exit it always emits session.closed". The everyday
    //    driver is not an attacker: it is a client that dies between
    //    `OpenSession` and the response, which AF_UNIX surfaces promptly as
    //    EPIPE on the write.
    //
    //    `close_reason` is set on every exit path so the final `close_session`
    //    records what caused the disconnect.
    let mut close_reason: &'static str = "client_disconnect";
    let dispatch_result = run_session(
        &kernel,
        &mut conn,
        &user,
        &session,
        request_id,
        &shutdown,
        &mut close_reason,
    )
    .await;

    // 8a. Drop the session's async jobs (v1.0/8.2): visibility is
    //    session-scoped, so nothing can read them after this. A running
    //    launch's stop fires here, before the revoke below, as the sync
    //    door's does; the revoke then seals the session, so a launch still
    //    running mints nothing live for it (owed/release-readiness/t13/11).
    //    Their completions no-op.
    kernel.jobs.drop_session(
        session_id,
        job_stop_cause(shutdown.is_cancelled(), close_reason),
    );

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

/// The close reason recorded when a session never reached its dispatch loop
/// — the role-binding read, the template instantiation, or the handshake
/// response write failed (M10/R33). Distinct from `client_disconnect` on
/// purpose: an operator reading the chain must be able to tell a session that
/// served requests and ended from one that never opened for business.
const CLOSE_REASON_SETUP_FAILED: &str = "session_setup_failed";

/// The close reason the dispatch loop's shutdown arm writes.
const CLOSE_REASON_DAEMON_SHUTDOWN: &str = "daemon_shutdown";

/// The close reason a sync exec stopped by a mid-exec frame writes
/// ([`end_after_exec`]); [`job_stop_cause`] keys on it, so the writer and
/// the reader share one spelling.
const CLOSE_REASON_REQUEST_DURING_EXEC: &str = "request_during_exec";

/// Session setup (the capability instantiation + the handshake response) and
/// then the dispatch loop, separated from [`handle_connection`] so that its
/// cleanup — job drop, capability revoke, `session.closed` — runs on EVERY
/// exit path, not only on the ones that reach the loop.
async fn run_session(
    kernel: &Arc<Kernel>,
    conn: &mut Connection,
    user: &proxenos_identity::User,
    session: &proxenos_identity::Session,
    request_id: u64,
    shutdown: &CancellationToken,
    close_reason: &mut &'static str,
) -> Result<(), KernelError> {
    // Instantiate the user's session-bound capability templates. Each
    // instantiation emits its own `capability.issued` audit entry; we report
    // the count to the client so it can decide whether to call
    // ListCapabilities for the IDs.
    let setup = async {
        let bindings = kernel.identity.list_role_bindings(user.id).await?;
        let role_ids: Vec<String> = bindings.iter().map(|rb| rb.role_id.clone()).collect();
        let issued = kernel
            .capabilities
            .instantiate_session_capabilities(&role_ids, user.id, session.id)
            .await?;

        // Send OpenSessionResponse echoing the handshake request_id.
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
        Ok::<(), KernelError>(())
    }
    .await;
    if let Err(e) = setup {
        *close_reason = CLOSE_REASON_SETUP_FAILED;
        return Err(e);
    }

    run_dispatch(kernel, conn, user, session.id, shutdown, close_reason).await
}

/// The cause a running async job's stop carries at session close: what
/// ended the session, as the sync door's stop would name it. A shutdown is
/// `DaemonShutdown` whatever the close reason (the loop's own shutdown arm,
/// or an attach or ssh relay that a shutdown ended); a session ended by its
/// sync exec's mid-exec frame is `RequestDuringExec`; every other close
/// (the client gone, or ending the session itself) is `ClientDisconnected`.
/// The teardown chooses once: a client that went away just before a
/// shutdown began is labelled `DaemonShutdown`, where the sync door's
/// first-cause-wins stop would have said `ClientDisconnected`. Both are
/// existing reasons and the label carries no authority.
fn job_stop_cause(shutting_down: bool, close_reason: &str) -> ExecStopCause {
    if shutting_down {
        ExecStopCause::DaemonShutdown
    } else if close_reason == CLOSE_REASON_REQUEST_DURING_EXEC {
        ExecStopCause::RequestDuringExec
    } else {
        ExecStopCause::ClientDisconnected
    }
}

/// After a sync door stopped its exec ([`await_watching_client`]): a gone
/// client ends the loop with its close reason, so the teardown revokes the
/// session's grants now; a shutdown returns `None` and the loop's own
/// shutdown arm answers it (`unavailable`, `daemon_shutdown`).
fn end_after_exec(
    gone: ExecStopCause,
    close_reason: &mut &'static str,
) -> Option<Result<(), KernelError>> {
    // The session close reasons (append-only).
    *close_reason = match gone {
        ExecStopCause::DaemonShutdown => return None,
        ExecStopCause::ClientDisconnected => "client_disconnect",
        ExecStopCause::RequestDuringExec => CLOSE_REASON_REQUEST_DURING_EXEC,
    };
    Some(Ok(()))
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
                *close_reason = CLOSE_REASON_DAEMON_SHUTDOWN;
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
        // One reborrow per frame: the ctx dies with the arm, so the inline arms
        // below (Ping, CloseSession, ...) can keep using `conn` directly.
        let mut ctx = DispatchCtx {
            kernel,
            conn: &mut *conn,
            request_id,
            user,
            session_id,
            shutdown,
        };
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
                let resp = kernel
                    .query_audit_wire(req.since_sequence, req.limit, req.event_kind_filter)
                    .await?;
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::QueryAudit(resp)),
                })
                .await?;
            }
            Some(proto::client_frame::Body::ListCapabilities(req)) => {
                handle_list_capabilities(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::GetCapability(req)) => {
                handle_get_capability(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::IssueCapability(req)) => {
                handle_issue_capability(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::AttenuateCapability(req)) => {
                handle_attenuate_capability(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RevokeCapability(req)) => {
                handle_revoke_capability(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::EnrollCredential(req)) => {
                handle_enroll_credential(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListCredentials(_)) => {
                handle_list_credentials(&mut ctx).await?;
            }
            Some(proto::client_frame::Body::GetCredentialMetadata(req)) => {
                handle_get_credential_metadata(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RotateCredential(req)) => {
                handle_rotate_credential(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RevokeCredential(req)) => {
                handle_revoke_credential(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::IssueHandle(req)) => {
                handle_issue_handle(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RevokeHandle(req)) => {
                handle_revoke_handle(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SandboxCreate(req)) => {
                handle_sandbox_create(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SandboxDestroy(req)) => {
                handle_sandbox_destroy(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SandboxSignal(req)) => {
                handle_sandbox_signal(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SandboxList(req)) => {
                handle_sandbox_list(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SandboxGet(req)) => {
                handle_sandbox_get(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SandboxExec(req)) => {
                if let Some(gone) = handle_sandbox_exec(&mut ctx, req).await?
                    && let Some(end) = end_after_exec(gone, close_reason)
                {
                    return end;
                }
            }
            Some(proto::client_frame::Body::SandboxAttach(req)) => {
                // v1.0/8.1 — the one mode-switching RPC: on success the
                // relay has consumed the connection (it spoke
                // Attach*Frames after the OK and ends with close), so
                // exit the dispatch loop and let the normal session
                // teardown run. On any refusal the handler already
                // answered an Error frame and the connection stays in
                // RPC mode.
                if handle_sandbox_attach(&mut ctx, req).await? {
                    *close_reason = "attach_closed";
                    return Ok(());
                }
            }
            // ---- v1.0/phase-8 milestone 8.2 (async jobs) ----
            Some(proto::client_frame::Body::SubmitLaunchRecipe(req)) => {
                handle_submit_launch_recipe(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SubmitCalibratePool(req)) => {
                handle_submit_calibrate_pool(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::JobStatus(req)) => {
                handle_job_status(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::JobList(_)) => {
                handle_job_list(&mut ctx).await?;
            }
            Some(proto::client_frame::Body::QueryPeerAudit(req)) => {
                handle_query_peer_audit(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::QueryFleetView(_)) => {
                handle_query_fleet_view(&mut ctx).await?;
            }
            Some(proto::client_frame::Body::QueryMeshStatus(_)) => {
                handle_query_mesh_status(&mut ctx).await?;
            }
            Some(proto::client_frame::Body::QueryInstalledGrants(_)) => {
                handle_query_installed_grants(&mut ctx).await?;
            }
            // ---- gortyn/2.2 (the fleet-SSH dial door) ----
            Some(proto::client_frame::Body::SshDial(req)) => {
                // The second mode-switching RPC (the tag-91 contract): on
                // success the relay has consumed the connection, so exit
                // the dispatch loop and let the normal session teardown
                // run; on any refusal the handler already answered an
                // Error frame and the connection stays in RPC mode.
                if handle_ssh_dial(&mut ctx, req).await? {
                    *close_reason = "ssh_closed";
                    return Ok(());
                }
            }
            Some(proto::client_frame::Body::SshKnownHosts(req)) => {
                handle_ssh_known_hosts(&mut ctx, req).await?;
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
                handle_get_network_policy_for_recipe(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListRecentNetworkEvents(req)) => {
                handle_list_recent_network_events(&mut ctx, req).await?;
            }
            // ---- v1.0/phase-1 (pool registry management) ----
            // All PoolManage-gated, reads included (the registry is global
            // infrastructure; design-note decision 4). Grouped after the
            // network handlers, mirroring the proto tag order (70-79).
            Some(proto::client_frame::Body::RegisterBackend(req)) => {
                handle_register_backend(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RemoveBackend(req)) => {
                handle_remove_backend(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListBackends(req)) => {
                handle_list_backends(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::GetBackend(req)) => {
                handle_get_backend(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListPools(req)) => {
                handle_list_pools(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::GetPool(req)) => {
                handle_get_pool(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListRoutablePools(req)) => {
                handle_list_routable_pools(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SetPoolEnablement(req)) => {
                handle_set_pool_enablement(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::GetClassOverride(req)) => {
                handle_get_class_override(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SetClassOverride(req)) => {
                handle_set_class_override(&mut ctx, req).await?;
            }
            // ---- v1.0/phase-4 (harness recipe management + launch) ----
            // All RecipeManage-gated (reads included; the registry is global
            // infrastructure, the pool precedent). Grouped after the pool
            // handlers, mirroring the proto tag order (80-84).
            Some(proto::client_frame::Body::RegisterRecipe(req)) => {
                handle_register_recipe(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RemoveRecipe(req)) => {
                handle_remove_recipe(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListRecipes(req)) => {
                handle_list_recipes(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::GetRecipe(req)) => {
                handle_get_recipe(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::LaunchRecipe(req)) => {
                if let Some(gone) = handle_launch_recipe(&mut ctx, req).await?
                    && let Some(end) = end_after_exec(gone, close_reason)
                {
                    return end;
                }
            }
            // release-readiness T13 (0268): the in-place update, tag 104.
            Some(proto::client_frame::Body::UpdateRecipe(req)) => {
                handle_update_recipe(&mut ctx, req).await?;
            }
            // ---- v1.0/phase-6 (routing engine) ----
            // route_dry_run (read-gated) + alias CRUD (read/manage-gated).
            // PoolManage-gated via the existing pool wrappers (no new grant).
            // Grouped after the recipe handlers, mirroring proto tag order
            // (85, 87-90; 86 is 6.4's calibrate_pool).
            Some(proto::client_frame::Body::RouteDryRun(req)) => {
                handle_route_dry_run(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::CalibratePool(req)) => {
                handle_calibrate_pool(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::SetRouteAlias(req)) => {
                handle_set_route_alias(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::RemoveRouteAlias(req)) => {
                handle_remove_route_alias(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::ListRouteAliases(req)) => {
                handle_list_route_aliases(&mut ctx, req).await?;
            }
            Some(proto::client_frame::Body::GetRouteAlias(req)) => {
                handle_get_route_alias(&mut ctx, req).await?;
            }
            None => {
                send_error(conn, request_id, error_codes::BAD_REQUEST, "missing body").await?;
            }
        }
    }
}

// The `OsUserInfo.uid_or_sid` contract (`identity/src/lib.rs`: "Decimal UID on
// Unix, SID on Windows"). Pure and cross-platform on purpose: the defect it
// pins is Windows-only but the rule is not, and a Mjolnir-only test would let
// a regression land green on every other lane.
#[cfg(test)]
mod os_identity_tests {
    use super::uid_or_sid_for;
    use proxenos_ipc::PeerInfo;

    fn peer(uid: u32, sid: Option<&str>) -> PeerInfo {
        PeerInfo {
            uid,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: sid.map(Into::into),
        }
    }

    #[test]
    fn a_unix_peer_is_its_decimal_uid() {
        assert_eq!(uid_or_sid_for(&peer(501, None)), "501");
        assert_eq!(uid_or_sid_for(&peer(0, None)), "0");
    }

    #[test]
    fn a_peer_carrying_a_sid_is_that_sid_not_the_uid_placeholder() {
        // The named-pipe transport supplies `uid: 0` as a placeholder AND a
        // real SID. Reading the placeholder is the defect: every account on
        // the machine collapses onto one "0" owner record.
        let sid = "S-1-5-21-720390108-2935705586-3133287330-1000";
        assert_eq!(uid_or_sid_for(&peer(0, Some(sid))), sid);
    }

    #[test]
    fn two_accounts_do_not_collapse_onto_one_identity() {
        let a = "S-1-5-21-720390108-2935705586-3133287330-1000";
        let b = "S-1-5-21-720390108-2935705586-3133287330-1001";
        assert_ne!(
            uid_or_sid_for(&peer(0, Some(a))),
            uid_or_sid_for(&peer(0, Some(b)))
        );
    }
}

#[cfg(test)]
mod end_after_exec_tests {
    use super::{CLOSE_REASON_SETUP_FAILED, end_after_exec, job_stop_cause};
    use proxenos_sandbox::ExecStopCause;

    /// The session close reasons a stopped sync exec writes are
    /// append-only (`owed/release-readiness/t13/03`); daemon shutdown
    /// leaves the reason to the loop's shutdown arm.
    #[test]
    fn exec_stop_close_reasons_are_the_pinned_table() {
        for (cause, want) in [
            (ExecStopCause::ClientDisconnected, Some("client_disconnect")),
            (
                ExecStopCause::RequestDuringExec,
                Some("request_during_exec"),
            ),
            (ExecStopCause::DaemonShutdown, None),
        ] {
            let mut reason = "unset";
            let end = end_after_exec(cause, &mut reason);
            assert_eq!(end.is_some(), want.is_some(), "{cause:?}");
            assert_eq!(reason, want.unwrap_or("unset"), "{cause:?}");
        }
    }

    /// owed/release-readiness/t13/11: a running async job is stopped with the
    /// cause of what ended its session, as the sync door's stop would name it:
    /// a shutdown whatever the close reason (relays included), the sync
    /// exec's mid-exec frame, or the client.
    #[test]
    fn job_stop_causes_are_the_pinned_table() {
        for (shutting_down, close_reason, want) in [
            (true, "daemon_shutdown", ExecStopCause::DaemonShutdown),
            (true, "attach_closed", ExecStopCause::DaemonShutdown),
            (true, "ssh_closed", ExecStopCause::DaemonShutdown),
            (
                false,
                "request_during_exec",
                ExecStopCause::RequestDuringExec,
            ),
            (
                false,
                "client_disconnect",
                ExecStopCause::ClientDisconnected,
            ),
            (false, "client_requested", ExecStopCause::ClientDisconnected),
            (false, "attach_closed", ExecStopCause::ClientDisconnected),
            (false, "ssh_closed", ExecStopCause::ClientDisconnected),
            (
                false,
                CLOSE_REASON_SETUP_FAILED,
                ExecStopCause::ClientDisconnected,
            ),
        ] {
            assert_eq!(
                job_stop_cause(shutting_down, close_reason),
                want,
                "{shutting_down} {close_reason}"
            );
        }
    }
}
