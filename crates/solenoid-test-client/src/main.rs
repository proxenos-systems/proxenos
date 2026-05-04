//! Solenoid test-client binary.
//!
//! A small CLI that opens a session against a running daemon, performs one
//! operation, and prints the response as JSON. Each subcommand is
//! self-contained: it opens its own session, executes the operation, and
//! closes the session before exit. Useful as a manual smoke-test tool and
//! as a worked example of the IPC frame protocol.

mod cli;

use anyhow::{Context, anyhow};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use clap::Parser;
use prost::Message;
use serde_json::{Value, json};
use solenoid_ipc::Connection;
use solenoid_proto::audit as audit_proto;
use solenoid_proto::ipc as proto;
use std::path::PathBuf;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args = cli::Args::parse();
    let socket_path = resolve_socket_path(&args)?;
    let mut conn = Connection::connect(&socket_path)
        .await
        .with_context(|| format!("connect to daemon at {}", socket_path.display()))?;

    let open_resp = open_session(&mut conn).await?;
    let result: Value = match &args.command {
        cli::Command::OpenSession => open_session_to_json(&open_resp),
        cli::Command::GetIdentity => get_identity(&mut conn).await?,
        cli::Command::QueryAudit { since, limit, kind } => {
            query_audit(&mut conn, *since, *limit, kind).await?
        }
        cli::Command::Cap(cmd) => cap_dispatch(&mut conn, cmd).await?,
    };
    let _ = close_session(&mut conn).await;

    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn resolve_socket_path(args: &cli::Args) -> anyhow::Result<PathBuf> {
    if let Some(p) = &args.socket {
        return Ok(p.clone());
    }
    let state_dir = match &args.state_dir {
        Some(p) => p.clone(),
        None => solenoid_store::default_state_dir().context("resolve default state dir")?,
    };
    let discovery = state_dir.join("socket-path");
    let raw = std::fs::read_to_string(&discovery)
        .with_context(|| format!("read discovery file {}", discovery.display()))?;
    Ok(PathBuf::from(raw.trim()))
}

async fn open_session(conn: &mut Connection) -> anyhow::Result<proto::OpenSessionResponse> {
    let frame = proto::ClientFrame {
        request_id: 1,
        body: Some(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "solenoid-test-client".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: std::env::var("HOSTNAME").unwrap_or_default(),
            },
        )),
    };
    conn.send(&frame).await.context("send OpenSession")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "OpenSession").await?;
    match resp.body {
        Some(proto::server_frame::Body::OpenSession(r)) => Ok(r),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to OpenSession: {other:?}")),
    }
}

async fn get_identity(conn: &mut Connection) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::GetIdentity(
            proto::GetIdentityRequest {},
        )),
    };
    conn.send(&frame).await.context("send GetIdentity")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "GetIdentity").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetIdentity(g)) => Ok(json!({
            "user_id": g.user_id,
            "user_handle": g.user_handle,
            "display_name": g.display_name,
            "session_id": g.session_id,
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to GetIdentity: {other:?}")),
    }
}

async fn query_audit(
    conn: &mut Connection,
    since: u64,
    limit: u32,
    kind: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: since,
                limit,
                event_kind_filter: kind.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send QueryAudit")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "QueryAudit").await?;
    match resp.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => Ok(Value::Array(
            q.entries.iter().map(audit_entry_to_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to QueryAudit: {other:?}")),
    }
}

async fn close_session(conn: &mut Connection) -> anyhow::Result<()> {
    let frame = proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::CloseSession(
            proto::CloseSessionRequest {},
        )),
    };
    conn.send(&frame).await.context("send CloseSession")?;
    let _resp: proto::ServerFrame = recv_or_eof(conn, "CloseSession").await?;
    Ok(())
}

async fn recv_or_eof(conn: &mut Connection, ctx: &str) -> anyhow::Result<proto::ServerFrame> {
    conn.recv()
        .await
        .with_context(|| format!("recv response to {ctx}"))?
        .ok_or_else(|| anyhow!("daemon closed connection while awaiting {ctx} response"))
}

fn server_error(e: &proto::Error) -> anyhow::Error {
    anyhow!("daemon error: code={} message={}", e.code, e.message)
}

fn open_session_to_json(r: &proto::OpenSessionResponse) -> Value {
    json!({
        "session_id": r.session_id,
        "user_id": r.user_id,
        "user_handle": r.user_handle,
        "expires_at": r.expires_at,
        "bindings": r.bindings.iter().map(|b| json!({
            "role_id": b.role_id,
            "scope": b.scope,
        })).collect::<Vec<_>>(),
    })
}

fn audit_entry_to_json(e: &proto::AuditEntry) -> Value {
    let payload = decode_payload(&e.event_kind, &e.payload);
    json!({
        "id": e.id,
        "sequence": e.sequence,
        "timestamp": e.timestamp,
        "event_kind": e.event_kind,
        "actor_user": opt_string(&e.actor_user),
        "actor_session": opt_string(&e.actor_session),
        "actor_task": opt_string(&e.actor_task),
        "actor_sandbox": opt_string(&e.actor_sandbox),
        "payload": payload,
    })
}

fn opt_string(s: &str) -> Value {
    if s.is_empty() {
        Value::Null
    } else {
        Value::String(s.to_string())
    }
}

fn decode_payload(kind: &str, bytes: &[u8]) -> Value {
    // Falls back to a length-only stub on decode failure or unknown kind
    // so the test client keeps working when the daemon ships a new
    // payload type ahead of this binary.
    match kind {
        "session.opened" => match audit_proto::SessionOpenedPayload::decode(bytes) {
            Ok(p) => json!({
                "client_name": p.client_name,
                "client_version": p.client_version,
                "client_host": p.client_host,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "session.closed" => match audit_proto::SessionClosedPayload::decode(bytes) {
            Ok(p) => json!({ "close_reason": p.close_reason }),
            Err(_) => unknown_payload(bytes),
        },
        "session.expired" => match audit_proto::SessionExpiredPayload::decode(bytes) {
            Ok(_) => json!({}),
            Err(_) => unknown_payload(bytes),
        },
        "user.created" => match audit_proto::UserCreatedPayload::decode(bytes) {
            Ok(p) => json!({
                "uid_or_sid": p.uid_or_sid,
                "username": p.username,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "genesis" => json!({}),
        _ => unknown_payload(bytes),
    }
}

fn unknown_payload(bytes: &[u8]) -> Value {
    json!({ "raw_payload_bytes": bytes.len() })
}

async fn cap_dispatch(conn: &mut Connection, cmd: &cli::CapCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::CapCommand::List { scope } => cap_list(conn, scope).await,
        cli::CapCommand::Get { capability_id } => cap_get(conn, capability_id).await,
        cli::CapCommand::Issue {
            grant_base64,
            binding,
            expires_at,
            label,
        } => {
            let payload = decode_b64(grant_base64)?;
            cap_issue(conn, payload, binding, expires_at, label).await
        }
        cli::CapCommand::Attenuate {
            parent_id,
            grant_base64,
            binding,
            expires_at,
            label,
        } => {
            let payload = decode_b64(grant_base64)?;
            cap_attenuate(conn, parent_id, payload, binding, expires_at, label).await
        }
        cli::CapCommand::Revoke {
            capability_id,
            reason,
        } => cap_revoke(conn, capability_id, reason).await,
    }
}

fn decode_b64(s: &str) -> anyhow::Result<Vec<u8>> {
    B64.decode(s).context("--grant-base64 is not valid base64")
}

async fn cap_list(conn: &mut Connection, scope: &str) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: scope.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send ListCapabilities")?;
    let resp = recv_or_eof(conn, "ListCapabilities").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListCapabilities(r)) => Ok(Value::Array(
            r.capabilities.iter().map(summary_to_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListCapabilities: {other:?}"
        )),
    }
}

async fn cap_get(conn: &mut Connection, capability_id: &str) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::GetCapability(
            proto::GetCapabilityRequest {
                capability_id: capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send GetCapability")?;
    let resp = recv_or_eof(conn, "GetCapability").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetCapability(r)) => Ok(json!({
            "summary": r.summary.as_ref().map(summary_to_json).unwrap_or(Value::Null),
            "grant_payload_base64": B64.encode(&r.grant_payload),
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to GetCapability: {other:?}")),
    }
}

async fn cap_issue(
    conn: &mut Connection,
    grant_payload: Vec<u8>,
    binding: &str,
    expires_at: &str,
    label: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::IssueCapability(
            proto::IssueCapabilityRequest {
                grant_payload,
                binding: binding.to_string(),
                expires_at: expires_at.to_string(),
                label: label.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send IssueCapability")?;
    let resp = recv_or_eof(conn, "IssueCapability").await?;
    match resp.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => Ok(json!({
            "capability_id": r.capability_id,
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to IssueCapability: {other:?}")),
    }
}

async fn cap_attenuate(
    conn: &mut Connection,
    parent_id: &str,
    child_grant_payload: Vec<u8>,
    binding: &str,
    expires_at: &str,
    label: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::AttenuateCapability(
            proto::AttenuateCapabilityRequest {
                parent_id: parent_id.to_string(),
                child_grant_payload,
                binding: binding.to_string(),
                expires_at: expires_at.to_string(),
                label: label.to_string(),
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send AttenuateCapability")?;
    let resp = recv_or_eof(conn, "AttenuateCapability").await?;
    match resp.body {
        Some(proto::server_frame::Body::AttenuateCapability(r)) => Ok(json!({
            "capability_id": r.capability_id,
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to AttenuateCapability: {other:?}"
        )),
    }
}

async fn cap_revoke(
    conn: &mut Connection,
    capability_id: &str,
    reason: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: capability_id.to_string(),
                reason: reason.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send RevokeCapability")?;
    let resp = recv_or_eof(conn, "RevokeCapability").await?;
    match resp.body {
        Some(proto::server_frame::Body::RevokeCapability(r)) => Ok(json!({
            "cascade_count": r.cascade_count,
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to RevokeCapability: {other:?}"
        )),
    }
}

fn summary_to_json(s: &proto::CapabilitySummary) -> Value {
    json!({
        "id": s.id,
        "grant_kind": s.grant_kind,
        "binding": s.binding,
        "parent_id": opt_string(&s.parent_id),
        "issued_at": s.issued_at,
        "expires_at": opt_string(&s.expires_at),
        "revoked": s.revoked,
        "label": s.label,
    })
}
