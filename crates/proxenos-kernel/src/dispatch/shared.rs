// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Cross-cutting dispatch helpers shared by the per-subsystem handler
//! modules: error-frame emission, the session-grant and supplied-capability
//! gates, the RFC3339 / task-id parse helpers, and the audit-entry codec.

use super::*;

/// The per-request context every dispatch handler receives — the values
/// `run_dispatch` used to thread positionally through each `handle_*`
/// signature. One bundle keeps the handler family uniform and gives future
/// cross-cutting context (a deadline, a trace span, the multi-seat
/// principal) one home instead of ~50 signatures. A pure argument bundle:
/// nothing here may branch on caller type or recipe id (Principle 17).
pub(crate) struct DispatchCtx<'a> {
    pub(crate) kernel: &'a Arc<Kernel>,
    pub(crate) conn: &'a mut Connection,
    pub(crate) request_id: u64,
    pub(crate) user: &'a proxenos_identity::User,
    pub(crate) session_id: SessionId,
    pub(crate) shutdown: &'a CancellationToken,
}

/// Await a sync door's operation (`SandboxExec`, `LaunchRecipe`'s setup
/// command) while watching the connection it answers on, so a client that
/// is gone does not hold its session, and the session's grants, until the
/// exec ends (`owed/release-readiness/t13/03`). On EOF, a mid-exec request
/// frame (no client sends one: each waits for its reply), or daemon
/// shutdown, `stop` fires with that cause and `op` is still awaited
/// to its end: the exec's stop is bounded by its graces, and dropping `op`
/// instead would skip the stop, the slot removal and the audit row. The
/// watch runs in place (no task outlives the request); `recv` is
/// cancel-safe, so a partial frame stays buffered. Returns `op`'s output
/// and, if the watch fired, why; the caller answers through
/// [`answer_after_watch`].
pub(crate) async fn await_watching_client<T>(
    conn: &mut Connection,
    shutdown: &CancellationToken,
    stop: &ExecStop,
    op: impl std::future::Future<Output = T>,
) -> (T, Option<ExecStopCause>) {
    tokio::pin!(op);
    let mut gone = None;
    loop {
        let cause = tokio::select! {
            biased;
            out = &mut op => return (out, gone),
            _ = shutdown.cancelled(), if gone.is_none() => ExecStopCause::DaemonShutdown,
            frame = conn.recv::<proto::ClientFrame>(), if gone.is_none() => match frame {
                // A frame arrived (readable or not): no client sends one.
                Ok(Some(_)) | Err(IpcError::Decode(_) | IpcError::FrameTooLarge { .. }) => {
                    ExecStopCause::RequestDuringExec
                }
                Ok(None) | Err(_) => ExecStopCause::ClientDisconnected,
            },
        };
        gone = Some(cause);
        stop.stop(cause);
    }
}

/// Answer a sync door's request once [`await_watching_client`] returns.
/// A gone client gets nothing. On daemon shutdown the client is still
/// there: an operation the stop did not end (it finished, or failed on its
/// own) is answered, so a retry never runs it twice, and a failed send is
/// only logged, so the session still closes `daemon_shutdown`. One the stop
/// ended is answered by the loop's shutdown arm.
pub(crate) async fn answer_after_watch(
    gone: Option<ExecStopCause>,
    stop: &ExecStop,
    answer: impl std::future::Future<Output = Result<(), KernelError>>,
) -> Result<Option<ExecStopCause>, KernelError> {
    match gone {
        None => answer.await.map(|()| None),
        Some(ExecStopCause::DaemonShutdown) if !stop.ended() => {
            if let Err(e) = answer.await {
                tracing::warn!(error = %e, "a sync door's answer during shutdown was not sent");
            }
            Ok(gone)
        }
        Some(_) => Ok(gone),
    }
}

pub(crate) async fn send_error(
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
pub(crate) async fn require_session_grant(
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
        calling_session: Some(session_id),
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
pub(crate) async fn check_supplied_capability(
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

pub(crate) fn parse_optional_rfc3339(
    s: &str,
) -> Result<Option<OffsetDateTime>, time::error::Parse> {
    if s.is_empty() {
        Ok(None)
    } else {
        OffsetDateTime::parse(s, &Rfc3339).map(Some)
    }
}

/// Parse the `owning_task` field: empty = session-scoped (`None`), a
/// UUID = task-bound, anything else = malformed.
pub(crate) fn parse_optional_task(s: &str) -> Result<Option<TaskId>, ()> {
    if s.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(s).map(|u| Some(TaskId(u))).map_err(|_| ())
}

pub(crate) fn audit_row_to_proto(row: proxenos_audit::AuditPageRow) -> proto::AuditEntry {
    let entry = row.entry;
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
        payload_bytes_left_out: row.payload_bytes_left_out,
    }
}

/// Test support: a connected pair, the door's end first, whose client reads
/// nothing and whose buffers have no room left for one more byte.
#[cfg(all(test, unix))]
pub(crate) fn full_client_socket() -> (tokio::net::UnixStream, tokio::net::UnixStream) {
    use std::io::{ErrorKind, Write as _};
    let (mut door, client) = std::os::unix::net::UnixStream::pair().unwrap();
    door.set_nonblocking(true).unwrap();
    client.set_nonblocking(true).unwrap();
    for chunk in [&[0u8; 4096][..], &[0u8; 1][..]] {
        loop {
            match door.write(chunk) {
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => panic!("filling the client's socket: {e}"),
            }
        }
    }
    (
        tokio::net::UnixStream::from_std(door).unwrap(),
        tokio::net::UnixStream::from_std(client).unwrap(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_optional_rfc3339_distinguishes_empty_valid_and_garbage() {
        assert_eq!(parse_optional_rfc3339("").unwrap(), None);
        // Round-trip rather than hand-computed epoch math: Some(the parsed
        // instant) must format back to the exact input byte string.
        let parsed = parse_optional_rfc3339("2026-08-17T12:00:00Z")
            .expect("a valid stamp parses")
            .expect("a non-empty stamp is Some");
        assert_eq!(parsed.format(&Rfc3339).unwrap(), "2026-08-17T12:00:00Z");
        assert!(parse_optional_rfc3339("not-a-date").is_err());
    }

    /// What the log counts for an entry beside its kind and payload covers the wire's
    /// largest one, as a row of the answer.
    #[test]
    fn an_entry_takes_no_more_on_the_wire_than_the_log_counts() {
        use prost::Message as _;
        let id = Uuid::new_v4();
        let entry = |kind: usize, payload: usize| proxenos_audit::AuditEntry {
            id,
            sequence: u64::MAX,
            timestamp: OffsetDateTime::from_unix_timestamp_nanos(1_798_157_000_123_456_789)
                .unwrap(),
            event_kind: "k".repeat(kind),
            actor_user: Some(proxenos_types::UserId(id)),
            actor_session: Some(proxenos_types::SessionId(id)),
            actor_task: Some(TaskId(id)),
            actor_sandbox: Some(proxenos_types::SandboxId(id)),
            payload: vec![7; payload],
        };
        for (kind, payload, left_out) in [(200, 5_000_000, None), (200, 0, Some(u64::MAX))] {
            let row = proxenos_audit::AuditPageRow {
                entry: entry(kind, payload),
                payload_bytes_left_out: left_out,
            };
            let answer = proto::QueryAuditLogResponse {
                entries: vec![audit_row_to_proto(row)],
                more: None,
            };
            let beside = answer.encoded_len() - kind - payload;
            assert!(beside <= proxenos_audit::ENTRY_FRAME_BYTES, "{beside}");
        }
    }

    #[test]
    fn parse_optional_task_distinguishes_empty_uuid_and_garbage() {
        assert_eq!(parse_optional_task(""), Ok(None));
        let id = Uuid::new_v4();
        assert_eq!(parse_optional_task(&id.to_string()), Ok(Some(TaskId(id))));
        assert_eq!(parse_optional_task("not-a-uuid"), Err(()));
    }
}
