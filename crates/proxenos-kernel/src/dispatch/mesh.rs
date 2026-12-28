// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Mesh-ingress dispatch — IPC tag 96 (byzantion/3.2): the OUTBOUND half of
//! the cross-node audit read.
//!
//! The arm is session-gated EXACTLY like the local `QueryAudit` arm — on
//! HOLDING `SystemMetadata`, the grant the envelope wraps (the attenuation
//! principle: you cannot delegate what you do not hold). Minting is
//! daemon-internal at the point of the call (no wire surface hands a caller
//! a detached envelope — a recorded non-goal); the kernel reaches the mesh
//! through the [`crate::stoa::PeerAuditDialer`] seam the daemon installs
//! after mesh startup, so this module sees no iroh and no capability key.
//!
//! Ordering (the ratified shape): gate → outbound-readiness (a keyless seat
//! refuses loudly NAMING the keyfile, producing no phantom audit) → the
//! peer's id (any other text is `bad_request`, and leaves no row) →
//! `mesh.stoa_requested` with REAL local actors (the delegation record —
//! fail-closed: an append failure refuses the call; authority must not
//! cross a node boundary unaudited) → the dial. Errors map onto the eight
//! wire codes only.

use super::*;

/// Handle `QueryPeerAuditLog` (tag 96).
pub(crate) async fn handle_query_peer_audit(
    ctx: &mut DispatchCtx<'_>,
    req: proto::QueryPeerAuditLogRequest,
) -> Result<(), KernelError> {
    let kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user = ctx.user;
    let session_id = ctx.session_id;
    if !require_session_grant(
        kernel,
        conn,
        request_id,
        user.id,
        session_id,
        &CapabilityGrant::SystemMetadata,
        "query_peer_audit",
    )
    .await?
    {
        return Ok(());
    }
    let Some(dialer) = kernel.peer_audit.get() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "mesh stoa is not configured on this seat (no [mesh] config, or a mesh-less build)",
        )
        .await?;
        return Ok(());
    };
    if let Err(e) = dialer.outbound_ready() {
        return send_peer_audit_error(conn, request_id, e).await;
    }
    if req.peer_device_uuid.is_empty() {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "peer_device_uuid is required",
        )
        .await?;
        return Ok(());
    }
    // The text goes into a permanent row before the dial can say that nobody has it,
    // so only a device's id gets that far.
    if !proxenos_mesh_cert::is_canonical_device_uuid(&req.peer_device_uuid) {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "peer_device_uuid is not a device's uuid (lowercase, with hyphens)",
        )
        .await?;
        return Ok(());
    }
    // The mint-side half of the double refusal (envelopes never wrap
    // CapabilityIssue) — structurally satisfied here (the op's grant IS
    // SystemMetadata), enforced anyway so every future outbound arm
    // inherits the check by construction.
    let grant_payload = match crate::stoa::encode_delegated_grant(&CapabilityGrant::SystemMetadata)
    {
        Ok(bytes) => bytes,
        Err(reason) => {
            send_error(conn, request_id, error_codes::INTERNAL, reason).await?;
            return Ok(());
        }
    };
    // The delegation record — REAL local actors (the caller who authorized
    // it), audited before the dial: a dial failure still leaves the true
    // "an authorized delegation was requested" fact on the chain.
    kernel
        .audit
        .append(proxenos_audit::build_event(
            proxenos_proto::audit::MeshStoaRequestedPayload {
                audience_device_uuid: req.peer_device_uuid.clone(),
                op: crate::stoa::STOA_OP_QUERY_AUDIT.to_string(),
            },
            Some(user.id),
            Some(session_id),
            None,
            None,
        ))
        .await?;
    match dialer
        .query_peer_audit(
            req.peer_device_uuid,
            grant_payload,
            session_id.to_string(),
            req.since_sequence,
            req.limit,
            req.event_kind_filter,
        )
        .await
    {
        Ok(reply) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::QueryPeerAudit(
                    proto::QueryPeerAuditLogResponse {
                        origin_device_uuid: reply.origin_device_uuid,
                        entries: reply.entries,
                        more: reply.more,
                    },
                )),
            })
            .await?;
            Ok(())
        }
        Err(e) => send_peer_audit_error(conn, request_id, e).await,
    }
}

/// Map a [`crate::stoa::PeerAuditError`] onto the eight wire codes (no new
/// codes — the standing rule): provisioning/reachability → `unavailable`,
/// an unknown peer device → `not_found`, the serving seat's refusal →
/// `permission_denied` (the append-only denial reason rides the message),
/// structural faults → `internal`.
async fn send_peer_audit_error(
    conn: &mut Connection,
    request_id: u64,
    err: crate::stoa::PeerAuditError,
) -> Result<(), KernelError> {
    use crate::stoa::PeerAuditError;
    let (code, message) = match err {
        PeerAuditError::NoCapabilityKey { path } => (
            error_codes::UNAVAILABLE,
            format!(
                "no capability key at {path}: provision the seat's capability key to enable outbound stoa"
            ),
        ),
        PeerAuditError::UnknownPeer(device) => (
            error_codes::NOT_FOUND,
            format!("peer device {device} is not in the installed authorized set"),
        ),
        PeerAuditError::Unavailable(msg) => (error_codes::UNAVAILABLE, msg),
        PeerAuditError::Refused(reason) => (
            error_codes::PERMISSION_DENIED,
            format!("the serving seat refused: {reason}"),
        ),
        PeerAuditError::Internal(msg) => (error_codes::INTERNAL, msg),
    };
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Handle `QueryFleetView` (tag 97, byzantion/4.2): the operator/CLI read
/// of the RAM-only fleet view — origin-tagged and staleness-stamped, and
/// strictly LOCAL (no dial, no mint; the puller feeds the view on its own
/// cadence). Session-gated on HOLDING `PoolManage`, the same grant the
/// local pool read demands (the phase-4 ledger's entry 3; `PoolObserve` is
/// the recorded org-tier split, not built). Pools re-encode through the
/// ordinary local descriptor codec — the node boundary already happened at
/// ingest; this is a local IPC surface.
pub(crate) async fn handle_query_fleet_view(ctx: &mut DispatchCtx<'_>) -> Result<(), KernelError> {
    let kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user = ctx.user;
    let session_id = ctx.session_id;
    if !require_session_grant(
        kernel,
        conn,
        request_id,
        user.id,
        session_id,
        &CapabilityGrant::PoolManage,
        "query_fleet_view",
    )
    .await?
    {
        return Ok(());
    }
    let Some(handle) = kernel.fleet_view.get() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "the fleet view is not configured on this seat",
        )
        .await?;
        return Ok(());
    };
    let now = time::OffsetDateTime::now_utc();
    let peers = handle
        .view
        .read(now)
        .into_iter()
        .map(|s| proto::FleetPeerSliceProto {
            present: s.present,
            rtt_ms: s.rtt_ms.unwrap_or(0),
            fetched_at: s
                .fetched_at
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default(),
            age_secs: u64::try_from((now - s.fetched_at).whole_seconds().max(0)).unwrap_or(0),
            views: s
                .views
                .iter()
                .map(proxenos_pools::codec::cross_node_view_to_proto)
                .collect(),
            pools: s
                .pools
                .iter()
                .map(proxenos_pools::codec::pool_to_proto)
                .collect(),
            device_uuid: s.device_uuid,
        })
        .collect();
    // The seat's cumulative per-decision merge-refusal occurrences. A
    // persistent conflict contributes again on later decisions, so these are
    // historical totals rather than a current-object gauge. They live on the
    // persistent view handle and surface where an operator asking "where did
    // that machine's models go?" is already looking.
    let r = handle.view.merge_refusals();
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::QueryFleetView(
            proto::QueryFleetViewResponse {
                peers,
                merge_refusals: Some(proto::FleetMergeRefusalsProto {
                    backend_id_collisions: r.backend_id_collisions,
                    pools_without_accepted_backend: r.pools_without_accepted_backend,
                    pool_id_collisions: r.pool_id_collisions,
                }),
            },
        )),
    })
    .await?;
    Ok(())
}

/// Handle `QueryMeshStatus` (tag 98, byzantion/6.1 — ADR 0021): the seat's
/// own mesh state out of the supervisor loop, RAM-only advisory and strictly
/// LOCAL (no dial, no mint, no audit append — tag-97 parity: reads are not
/// consequential operations). Session-gated on HOLDING `PoolManage`, the
/// same grant as the fleet-view read (`PoolObserve` is the recorded
/// org-tier split, not built). A daemon without mesh answers
/// `enabled = false` — a state, not an error — so the pane's empty state
/// needs no error-code archaeology; `unavailable` is reserved for a
/// supervisor gone mid-shutdown.
pub(crate) async fn handle_query_mesh_status(ctx: &mut DispatchCtx<'_>) -> Result<(), KernelError> {
    let kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user = ctx.user;
    let session_id = ctx.session_id;
    if !require_session_grant(
        kernel,
        conn,
        request_id,
        user.id,
        session_id,
        &CapabilityGrant::PoolManage,
        "query_mesh_status",
    )
    .await?
    {
        return Ok(());
    }
    // No handle = no mesh on this seat (no [mesh] config, a mesh-less
    // build, or the pre-wire startup window): the clean disabled shape.
    let Some(source) = kernel.mesh_status.get() else {
        conn.send(&proto::ServerFrame {
            request_id,
            body: Some(proto::server_frame::Body::QueryMeshStatus(
                proto::QueryMeshStatusResponse::default(),
            )),
        })
        .await?;
        return Ok(());
    };
    match source.status().await {
        Ok(report) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::QueryMeshStatus(report)),
            })
            .await?;
            Ok(())
        }
        Err(e) => {
            send_error(conn, request_id, error_codes::UNAVAILABLE, &e.message).await?;
            Ok(())
        }
    }
}
