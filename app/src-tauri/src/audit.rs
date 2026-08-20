// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `route.decided` feed command (v1.0/8.4) — a thin cursor read
//! over `QueryAuditLog` (tag 13, `SystemMetadata`-gated by the session
//! merely holding the grant), filtered to one kind and decoded to the
//! pane DTO. The recorded audit-browser down-payment: the full browser
//! is a non-goal; this surface stays one kind, one pane.

use crate::daemon::DaemonState;
use crate::types::{AppError, RouteDecision};
use prost::Message;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;

/// Entries-per-call ceiling. The pane's catch-up loop pages with this;
/// the daemon's own cap (10k) stays the true bound.
const MAX_PAGE: u32 = 1000;

/// All entries of one kind, paged from the chain's start (the
/// credential-usage and recipe-launch joins need complete streams).
/// Local logs are session-scale; a few of these per pane refresh is
/// cheap.
pub(crate) async fn query_all_of_kind(
    session: &mut crate::daemon::DaemonSession,
    kind: &str,
) -> Result<Vec<proto::AuditEntry>, AppError> {
    let mut entries = Vec::new();
    let mut since = None;
    loop {
        let resp = session
            .round_trip(proto::client_frame::Body::QueryAudit(
                proto::QueryAuditLogRequest {
                    since_sequence: since,
                    limit: MAX_PAGE,
                    event_kind_filter: kind.into(),
                },
            ))
            .await?;
        let proto::server_frame::Body::QueryAudit(r) = resp else {
            return Err(AppError::local("io", "unexpected response to QueryAudit"));
        };
        let page_len = r.entries.len();
        if let Some(last) = r.entries.last() {
            since = Some(last.sequence);
        }
        entries.extend(r.entries);
        if page_len < MAX_PAGE as usize {
            return Ok(entries);
        }
    }
}

/// `route.decided` entries with `sequence > since_sequence`, ascending,
/// at most `min(limit, 1000)` of them. Poll-friendly: the caller keeps
/// the max sequence as its cursor; a full page means "page again".
#[tauri::command]
pub async fn route_decisions_recent(
    state: tauri::State<'_, DaemonState>,
    since_sequence: u64,
    limit: u32,
) -> Result<Vec<RouteDecision>, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let resp = session
        .round_trip(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: Some(since_sequence),
                limit: limit.clamp(1, MAX_PAGE),
                event_kind_filter: "route.decided".into(),
            },
        ))
        .await?;
    let proto::server_frame::Body::QueryAudit(r) = resp else {
        return Err(AppError::local("io", "unexpected response to QueryAudit"));
    };
    r.entries
        .iter()
        .map(|e| {
            let p = audit_proto::RouteDecidedPayload::decode(e.payload.as_slice())
                .map_err(|err| AppError::local("io", format!("decode route.decided: {err}")))?;
            let opt = |s: &str| (!s.is_empty()).then(|| s.to_string());
            Ok(RouteDecision {
                sequence: e.sequence,
                timestamp: e.timestamp.clone(),
                target: p.target,
                resolution: p.resolution,
                outcome: p.outcome,
                selected_pool_id: opt(&p.selected_pool_id),
                preset: opt(&p.preset),
                candidate_count: p.candidate_count,
                requestor_context: opt(&p.requestor_context),
            })
        })
        .collect()
}
