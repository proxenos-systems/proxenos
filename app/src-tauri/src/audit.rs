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

/// What the feed shows for a decision whose name is too long for one answer.
const NAME_LEFT_OUT: &str = "(name too long to show)";

/// All entries of one kind, paged from the chain's start (the
/// credential-usage and recipe-launch joins need complete streams).
/// An entry whose payload was left out has nothing to join, and is not among them.
/// Local logs are session-scale; a few of these per pane refresh is
/// cheap.
pub(crate) async fn query_all_of_kind(
    session: &mut crate::daemon::DaemonSession,
    kind: &str,
) -> Result<Vec<proto::AuditEntry>, AppError> {
    Ok(query_all_and_left_out(session, kind).await?.0)
}

/// [`query_all_of_kind`], and whether an entry's payload was left out: for a reader
/// that must not take such an entry for an absent one.
pub(crate) async fn query_all_and_left_out(
    session: &mut crate::daemon::DaemonSession,
    kind: &str,
) -> Result<(Vec<proto::AuditEntry>, bool), AppError> {
    let mut entries = Vec::new();
    let mut left_out = false;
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
        since = take_answer(&mut entries, &mut left_out, r);
        if since.is_none() {
            return Ok((entries, left_out));
        }
    }
}

/// Add an answer's entries to `entries`; one without its payload only sets `left_out`.
/// Returns where the reader goes on: `None` when this was the last answer. A daemon
/// that does not say (`more` absent) is asked until an answer is empty, which ends:
/// these reads write no entry of the kinds they ask for.
fn take_answer(
    entries: &mut Vec<proto::AuditEntry>,
    left_out: &mut bool,
    answer: proto::QueryAuditLogResponse,
) -> Option<u64> {
    let last = answer.entries.last().map(|last| last.sequence);
    let whole = |e: &proto::AuditEntry| e.payload_bytes_left_out.is_none();
    *left_out |= !answer.entries.iter().all(whole);
    entries.extend(answer.entries.into_iter().filter(whole));
    last.filter(|_| answer.more != Some(false))
}

/// `route.decided` entries with `sequence > since_sequence`, ascending,
/// at most `min(limit, 1000)` of them. Poll-friendly: the caller keeps
/// the max sequence as its cursor. A full page means "page again"; one that the
/// daemon ended earlier, by size, is read on at the next poll.
#[tauri::command]
pub async fn route_decisions_recent(
    state: tauri::State<'_, DaemonState>,
    since_sequence: u64,
    limit: u32,
) -> Result<Vec<RouteDecision>, AppError> {
    let mut slot = state.lock().await;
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
    r.entries.iter().map(route_decision).collect()
}

/// One row of the feed. An entry without its payload is a row too: the reader's
/// cursor has to get past it, and its time is known.
fn route_decision(e: &proto::AuditEntry) -> Result<RouteDecision, AppError> {
    let mut p = audit_proto::RouteDecidedPayload::decode(e.payload.as_slice())
        .map_err(|err| AppError::local("io", format!("decode route.decided: {err}")))?;
    if e.payload_bytes_left_out.is_some() {
        p.target = NAME_LEFT_OUT.into();
        // Nothing is known of these, and an empty requestor would read as a dry run.
        p.outcome = "—".into();
        p.requestor_context = "—".into();
    }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(sequence: u64, left_out: Option<u64>) -> proto::AuditEntry {
        proto::AuditEntry {
            sequence,
            timestamp: "2026-06-12T00:00:00Z".into(),
            payload_bytes_left_out: left_out,
            ..Default::default()
        }
    }

    /// `more` decides whether a reader of all entries goes on, not the answer's length.
    /// A daemon that does not send it is asked until an answer is empty.
    #[test]
    fn a_reader_of_all_entries_goes_by_more() {
        let short = 1;
        let full = u64::from(MAX_PAGE);
        for (len, more, next) in [
            (short, Some(true), Some(short)),
            (full, Some(false), None),
            (short, None, Some(short)),
            (0, None, None),
            (0, Some(false), None),
        ] {
            let answer = proto::QueryAuditLogResponse {
                entries: (1..=len).map(|sequence| entry(sequence, None)).collect(),
                more,
            };
            let (mut entries, mut left_out) = (Vec::new(), false);
            let goes_on = take_answer(&mut entries, &mut left_out, answer);
            assert_eq!(goes_on, next, "{len} {more:?}");
            assert_eq!(entries.len() as u64, len);
            assert!(!left_out);
        }
    }

    /// An entry without its payload is not joined, the reader goes on behind it, and a
    /// later whole answer does not hide that there was one.
    #[test]
    fn an_entry_without_its_payload_is_left_out_and_passed() {
        let answer = proto::QueryAuditLogResponse {
            entries: vec![entry(4, None), entry(5, Some(9_000_000))],
            more: Some(true),
        };
        let rest = proto::QueryAuditLogResponse {
            entries: vec![entry(6, None)],
            more: Some(false),
        };
        let (mut entries, mut left_out) = (Vec::new(), false);
        assert_eq!(take_answer(&mut entries, &mut left_out, answer), Some(5));
        assert_eq!(take_answer(&mut entries, &mut left_out, rest), None);
        let sequences: Vec<_> = entries.iter().map(|e| e.sequence).collect();
        assert_eq!(sequences, [4, 6]);
        assert!(left_out);
    }

    /// The feed shows such an entry as a row of its own, so its cursor gets past it.
    #[test]
    fn the_feed_shows_a_decision_whose_name_was_left_out() {
        let row = route_decision(&entry(5, Some(9_000_000))).unwrap();
        assert_eq!((row.sequence, row.target.as_str()), (5, NAME_LEFT_OUT));
        assert_eq!(row.outcome, "—");
        assert_eq!(row.requestor_context.as_deref(), Some("—"));
        assert_eq!(row.timestamp, "2026-06-12T00:00:00Z");

        let named = proto::AuditEntry {
            payload: audit_proto::RouteDecidedPayload {
                target: "a-model".into(),
                ..Default::default()
            }
            .encode_to_vec(),
            ..entry(6, None)
        };
        assert_eq!(route_decision(&named).unwrap().target, "a-model");
    }
}
