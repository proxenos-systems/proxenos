// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-connection egress handling: identify the sandbox, parse the
//! `CONNECT`, match the policy, re-check the capability, audit, and (on
//! allow) byte-copy a TLS tunnel through to the real destination.
//!
//! The proxy is **CONNECT-style passthrough** (locked in the v1.0/3.2 design
//! note): it reads the destination from the `CONNECT` request line but
//! never sees the TLS bytes that follow — credentials brokered into
//! `Authorization` headers stay end-to-end encrypted.

// On Windows the egress *serving* path (`serve` + its private helpers) has no
// caller yet: the UDS entry point (`handle_uds_connection`) is `cfg(unix)` and
// the vsock entry point (`EgressProxy::serve_vsock_connection`) is `cfg(macos)`.
// The transport-neutral `serve` stays compiled and ready for the M12.4 HvSocket
// egress data-plane; until that caller lands, suppress the Windows-only
// dead-code warnings (inert on macOS/Linux).
#![cfg_attr(not(unix), allow(dead_code))]

use std::time::Instant;

use proxenos_audit::{AuditLogExt, build_event};
use proxenos_capabilities::{CapabilityError, CapabilityGrant, CheckContext, Protocol};
#[cfg(unix)]
use proxenos_ipc::read_peer_info;
use proxenos_proto::audit as audit_proto;
use proxenos_types::SandboxId;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::TcpStream;
#[cfg(unix)]
use tokio::net::UnixStream;
use uuid::Uuid;

use super::EgressProxy;
use super::connect_parser::parse_connect;
use super::policy_registry::RegisteredPolicy;

/// Upper bound on the `CONNECT` header block we will buffer before
/// giving up. A well-formed CONNECT is a few hundred bytes; anything
/// larger is malformed or hostile.
const MAX_HEAD_BYTES: usize = 8 * 1024;

/// Handle a single accepted **UDS** egress connection (Linux). Resolve
/// the originating sandbox from the peer's PID, then hand off to the
/// transport-neutral [`serve`]. Errors are logged and the connection
/// dropped; this never propagates — one bad connection must not take
/// down the accept loop.
///
/// Unix-only: `UnixStream` + the `SO_PEERCRED` PID lookup (`read_peer_info`)
/// have no Windows analogue. The Windows backend attributes by HvSocket `VmId`,
/// not peer PID, and will hand its stream to [`serve`] directly (M12.4).
#[cfg(unix)]
pub(super) async fn handle_uds_connection(proxy: &EgressProxy, client: UnixStream) {
    // 1. Identify the originating sandbox from the peer's PID. A
    //    connection we cannot attribute is dropped silently (no policy
    //    to check it against, no sandbox to attribute an audit row to).
    let pid = match read_peer_info(&client) {
        Ok(info) => match info.pid {
            Some(pid) => pid,
            None => {
                tracing::warn!("egress connection with no peer pid; dropping");
                return;
            }
        },
        Err(e) => {
            tracing::warn!(error = %e, "failed to read egress peer credentials; dropping");
            return;
        }
    };
    let sandbox_id = match proxy.attribution.lookup_pid(pid).await {
        Some(id) => id,
        None => {
            tracing::warn!(pid, "egress connection from unattributed pid; dropping");
            return;
        }
    };
    serve(proxy, sandbox_id, client).await;
}

/// Serve one accepted egress connection whose originating `sandbox_id`
/// is already resolved. Transport-neutral: the UDS path
/// ([`handle_uds_connection`]) resolves the sandbox from the peer PID,
/// and the macOS per-VM vsock listener (v1.0/3.5) knows it from the VM's
/// CID — both call here with any [`AsyncRead`]`+`[`AsyncWrite`] byte
/// stream. Reads the `CONNECT`, matches the policy, re-checks the
/// capability, audits, and (on allow) splices an end-to-end-encrypted
/// tunnel.
pub(super) async fn serve<S>(proxy: &EgressProxy, sandbox_id: SandboxId, mut client: S)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // 1b. Take an in-flight permit. Held for the connection's WHOLE life
    //     (this binding outlives the tunnel below), because the authorized
    //     splice is unbounded in time too — capping only the head read would
    //     bound nothing. `try_acquire`, not `acquire`: queueing here would
    //     leave the queued connections holding their descriptors, which is
    //     the resource the cap exists to bound. Refusal drops the connection
    //     without a status line — nothing has been read yet, so there is no
    //     request to answer, and the client sees EOF.
    let _permit = match proxy.inflight.try_acquire() {
        Ok(permit) => permit,
        Err(_) => {
            tracing::warn!(
                sandbox_id = %sandbox_id.0,
                "egress connection refused: in-flight cap reached; dropping"
            );
            return;
        }
    };

    // 2. Load the sandbox's registered egress policy.
    let reg = match proxy.registry.get(sandbox_id).await {
        Some(reg) => reg,
        None => {
            tracing::warn!(
                sandbox_id = %sandbox_id.0,
                "egress connection from sandbox with no registered policy; dropping"
            );
            return;
        }
    };

    // 3. Read and parse the CONNECT request line.
    let head = match read_head(&mut client, proxy.head_read_deadline).await {
        Ok(head) => head,
        Err(e) => {
            tracing::warn!(error = %e, sandbox_id = %sandbox_id.0, "failed to read CONNECT head");
            return;
        }
    };
    let target = match parse_connect(&head) {
        Ok(target) => target,
        Err(e) => {
            tracing::warn!(error = %e, sandbox_id = %sandbox_id.0, "malformed CONNECT request");
            let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            return;
        }
    };

    let event_id = Uuid::new_v4().to_string();
    // Wall-clock birth of this connection, shared by the audit and the
    // `network_connections` row. Captured here (not from the monotonic
    // `Instant` below, which can't format to RFC3339) so the allow- and
    // deny-paths — the latter returns before the `Instant` is taken —
    // stamp one consistent `started_at`.
    let started_wall = OffsetDateTime::now_utc();

    // 4. The connection has a recognizable target: record the attempt.
    emit_attempted(
        proxy,
        sandbox_id,
        &reg,
        &target.host,
        target.port,
        &event_id,
    )
    .await;

    // 5. Policy match. v1.0 CONNECT is HTTPS-only.
    if !reg
        .policy
        .permits(&target.host, target.port, Protocol::Https)
    {
        emit_denied(
            proxy,
            sandbox_id,
            &reg,
            &target.host,
            target.port,
            &event_id,
            "destination_not_in_policy",
            started_wall,
        )
        .await;
        let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
        return;
    }

    // 6. Per-connection capability re-check (catches revoke/expiry/
    //    attenuation since sandbox-create — never cached, per Principle
    //    16).
    let ctx = CheckContext {
        calling_task: None,
        calling_session: reg.session,
        calling_sandbox: Some(sandbox_id),
        operation_summary: format!("egress CONNECT {}:{}", target.host, target.port),
    };
    if let Err(e) = proxy
        .capabilities
        .check(
            reg.capability_id,
            &CapabilityGrant::NetworkPolicy(reg.policy.clone()),
            ctx,
        )
        .await
    {
        emit_denied(
            proxy,
            sandbox_id,
            &reg,
            &target.host,
            target.port,
            &event_id,
            denial_reason(&e),
            started_wall,
        )
        .await;
        let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
        return;
    }

    // 7. Allowed.
    emit_allowed(
        proxy,
        sandbox_id,
        &reg,
        &target.host,
        target.port,
        &event_id,
        started_wall,
    )
    .await;

    // 8. Open the outbound connection to the real destination.
    let started = Instant::now();
    let mut upstream = match TcpStream::connect((target.host.as_str(), target.port)).await {
        Ok(stream) => stream,
        Err(e) => {
            tracing::warn!(
                error = %e,
                host = %target.host,
                port = target.port,
                "egress upstream connect failed"
            );
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
            emit_closed(
                proxy,
                sandbox_id,
                &reg,
                &event_id,
                0,
                0,
                started.elapsed(),
                false,
            )
            .await;
            return;
        }
    };

    // 9. Tell the client the tunnel is up, then splice the two sockets.
    if client
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
        .await
        .is_err()
    {
        emit_closed(
            proxy,
            sandbox_id,
            &reg,
            &event_id,
            0,
            0,
            started.elapsed(),
            false,
        )
        .await;
        return;
    }

    // `copy_bidirectional` returns (client→upstream, upstream→client):
    // the first is bytes uploaded, the second bytes downloaded. On an
    // I/O error mid-stream the counts are not recoverable from this
    // primitive; we report a non-clean close with zeroed counters. A
    // counting splice that survives errors is a later refinement.
    let (uploaded, downloaded, clean) = match copy_bidirectional(&mut client, &mut upstream).await {
        Ok((up, down)) => (up, down, true),
        Err(e) => {
            tracing::warn!(error = %e, "egress tunnel copy error");
            (0, 0, false)
        }
    };
    emit_closed(
        proxy,
        sandbox_id,
        &reg,
        &event_id,
        uploaded,
        downloaded,
        started.elapsed(),
        clean,
    )
    .await;
}

/// Read the request head up to and including the terminating
/// `\r\n\r\n`. Reads one byte at a time so we never consume any tunnel
/// bytes that follow the header block.
///
/// `deadline` is ONE wall-clock budget for the entire head, not a per-read
/// timeout: a client dripping a byte at a time would renew a per-read timer
/// forever while `MAX_HEAD_BYTES` — a size bound, reached only once bytes
/// actually arrive — never fires. Elapsing maps to `TimedOut`, which `serve`
/// handles like any other head-read error: log and drop. No audit kind is
/// needed because the connection never reaches a decision.
async fn read_head<S: AsyncRead + Unpin>(
    client: &mut S,
    deadline: std::time::Duration,
) -> std::io::Result<String> {
    tokio::time::timeout(deadline, read_head_inner(client))
        .await
        .unwrap_or_else(|_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "CONNECT head not completed within the read deadline",
            ))
        })
}

async fn read_head_inner<S: AsyncRead + Unpin>(client: &mut S) -> std::io::Result<String> {
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        let n = client.read(&mut byte).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed before CONNECT head completed",
            ));
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "CONNECT head exceeded maximum size",
            ));
        }
    }
    String::from_utf8(buf)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "CONNECT head not UTF-8"))
}

/// Map a capability-check failure to its append-only network denial
/// reason string (see `proxenos_audit::NETWORK_DENIAL_REASONS`).
fn denial_reason(err: &CapabilityError) -> &'static str {
    match err {
        CapabilityError::Revoked => "capability_revoked",
        CapabilityError::Expired => "capability_expired",
        CapabilityError::NotFound
        | CapabilityError::GrantExceeded
        | CapabilityError::BindingMismatch => "policy_disagrees_with_capability",
        _ => "internal",
    }
}

// ---------------------------------------------------------------------------
// Audit emission. Each helper fails **closed**: if the append errors,
// `AuditLogExt::append_or_log` logs loudly but the connection's decision
// still completes — mirroring the engine's `emit_denied_fail_closed`
// discipline (commit 19f7508).
// ---------------------------------------------------------------------------

async fn emit_attempted(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    event_id: &str,
) {
    let payload = audit_proto::NetworkConnectionAttemptedPayload {
        sandbox_id: sandbox_id.0.to_string(),
        recipe_id: reg.recipe_id.clone().unwrap_or_default(),
        destination_host: host.to_string(),
        destination_port: u32::from(port),
        protocol: "https".to_string(),
        event_id: event_id.to_string(),
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn emit_allowed(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    event_id: &str,
    started_at: OffsetDateTime,
) {
    let payload = audit_proto::NetworkConnectionAllowedPayload {
        event_id: event_id.to_string(),
        policy_capability_id: reg.capability_id.0.to_string(),
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
    insert_or_log(
        proxy, event_id, sandbox_id, reg, host, port, "allowed", None, started_at,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn emit_denied(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    event_id: &str,
    reason: &str,
    started_at: OffsetDateTime,
) {
    let payload = audit_proto::NetworkConnectionDeniedPayload {
        event_id: event_id.to_string(),
        denial_reason: reason.to_string(),
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
    insert_or_log(
        proxy,
        event_id,
        sandbox_id,
        reg,
        host,
        port,
        "denied",
        Some(reason),
        started_at,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn emit_closed(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    event_id: &str,
    bytes_uploaded: u64,
    bytes_downloaded: u64,
    duration: std::time::Duration,
    clean_close: bool,
) {
    let payload = audit_proto::NetworkConnectionClosedPayload {
        event_id: event_id.to_string(),
        bytes_uploaded,
        bytes_downloaded,
        duration_ms: duration.as_millis() as u64,
        clean_close,
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
    finish_or_log(
        proxy,
        event_id,
        OffsetDateTime::now_utc(),
        bytes_uploaded,
        bytes_downloaded,
    )
    .await;
}

/// Write the `network_connections` row at the decision (allow/deny),
/// failing **closed**: on a DB error we log loudly but complete the
/// connection — mirroring [`append_or_log`]'s audit discipline. The
/// queryable mirror is best-effort; the hash-chained audit log remains
/// the canonical record. `protocol` is hard-coded `"https"` to match the
/// audit payloads (v1.0 CONNECT is HTTPS-only).
#[allow(clippy::too_many_arguments)]
async fn insert_or_log(
    proxy: &EgressProxy,
    event_id: &str,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    decision: &str,
    reason: Option<&str>,
    started_at: OffsetDateTime,
) {
    if let Err(e) = proxy
        .store
        .insert_network_connection(
            event_id,
            sandbox_id,
            reg.recipe_id.as_deref(),
            host,
            port,
            "https",
            decision,
            reason,
            started_at,
        )
        .await
    {
        tracing::error!(
            error = %e,
            event_id,
            decision,
            "network_connections insert FAILED; queryable record lost (audit chain unaffected)"
        );
    }
}

/// Stamp `ended_at` + final byte counters on an allowed connection's
/// row at close, failing closed like [`insert_or_log`].
async fn finish_or_log(
    proxy: &EgressProxy,
    event_id: &str,
    ended_at: OffsetDateTime,
    bytes_uploaded: u64,
    bytes_downloaded: u64,
) {
    if let Err(e) = proxy
        .store
        .finish_network_connection(event_id, ended_at, bytes_uploaded, bytes_downloaded)
        .await
    {
        tracing::error!(
            error = %e,
            event_id,
            "network_connections finish FAILED; row left in-flight (audit chain unaffected)"
        );
    }
}
