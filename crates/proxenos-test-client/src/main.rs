// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Proxenos test-client binary.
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
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use serde_json::{Value, json};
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
        cli::Command::Cred(cmd) => cred_dispatch(&mut conn, cmd).await?,
        cli::Command::Handle(cmd) => handle_dispatch(&mut conn, cmd).await?,
        cli::Command::Sandbox(cmd) => sandbox_dispatch(&mut conn, cmd).await?,
        cli::Command::Network(cmd) => network_dispatch(&mut conn, cmd).await?,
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
        None => proxenos_store::default_state_dir().context("resolve default state dir")?,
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
                client_name: "proxenos-test-client".into(),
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

// =============================================================================
// Credential broker dispatch (Phase 3 / workspace 0.0.2)
// =============================================================================

async fn cred_dispatch(conn: &mut Connection, cmd: &cli::CredCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::CredCommand::Enroll {
            provider,
            kind,
            label,
            scope,
            expires_at,
            manage_cap,
        } => {
            let secret_string = zeroize::Zeroizing::new(
                rpassword::prompt_password(format!("secret for '{label}': "))
                    .context("read secret from stdin")?,
            );
            cred_enroll(
                conn,
                provider,
                kind,
                label,
                scope.clone(),
                secret_string.as_bytes().to_vec(),
                expires_at,
                manage_cap,
            )
            .await
        }
        cli::CredCommand::List => cred_list(conn).await,
        cli::CredCommand::Get { credential_id } => cred_get(conn, credential_id).await,
        cli::CredCommand::Rotate {
            credential_id,
            manage_cap,
        } => {
            let secret_string = zeroize::Zeroizing::new(
                rpassword::prompt_password(format!("new secret for {credential_id}: "))
                    .context("read secret from stdin")?,
            );
            cred_rotate(
                conn,
                credential_id,
                secret_string.as_bytes().to_vec(),
                manage_cap,
            )
            .await
        }
        cli::CredCommand::Revoke {
            credential_id,
            reason,
            manage_cap,
        } => cred_revoke(conn, credential_id, reason, manage_cap).await,
    }
}

#[allow(clippy::too_many_arguments)]
async fn cred_enroll(
    conn: &mut Connection,
    provider: &str,
    kind: &str,
    label: &str,
    scopes: Vec<String>,
    secret: Vec<u8>,
    expires_at: &str,
    manage_capability_id: &str,
) -> anyhow::Result<Value> {
    // Wrap the secret bytes immediately so they zeroize on drop
    // even if the rest of this function panics. The frame builder
    // takes ownership; the wrapper is dropped at function exit.
    let secret = zeroize::Zeroizing::new(secret);
    let frame = proto::ClientFrame {
        request_id: 30,
        body: Some(proto::client_frame::Body::EnrollCredential(
            proto::EnrollCredentialRequest {
                provider: provider.to_string(),
                kind: kind.to_string(),
                label: label.to_string(),
                scopes,
                secret: secret.to_vec(),
                expires_at: expires_at.to_string(),
                manage_capability_id: manage_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send EnrollCredential")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "EnrollCredential").await?;
    match resp.body {
        Some(proto::server_frame::Body::EnrollCredential(r)) => Ok(json!({
            "credential_id": r.credential_id,
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to EnrollCredential: {other:?}"
        )),
    }
}

async fn cred_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 31,
        body: Some(proto::client_frame::Body::ListCredentials(
            proto::ListCredentialsRequest {},
        )),
    };
    conn.send(&frame).await.context("send ListCredentials")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "ListCredentials").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListCredentials(r)) => Ok(json!({
            "credentials": r.credentials.iter().map(credential_to_json).collect::<Vec<_>>(),
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to ListCredentials: {other:?}")),
    }
}

async fn cred_get(conn: &mut Connection, credential_id: &str) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 36,
        body: Some(proto::client_frame::Body::GetCredentialMetadata(
            proto::GetCredentialMetadataRequest {
                credential_id: credential_id.to_string(),
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send GetCredentialMetadata")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "GetCredentialMetadata").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetCredentialMetadata(r)) => match r.metadata {
            Some(m) => Ok(credential_to_json(&m)),
            None => Ok(json!(null)),
        },
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to GetCredentialMetadata: {other:?}"
        )),
    }
}

async fn cred_rotate(
    conn: &mut Connection,
    credential_id: &str,
    new_secret: Vec<u8>,
    manage_capability_id: &str,
) -> anyhow::Result<Value> {
    let new_secret = zeroize::Zeroizing::new(new_secret);
    let frame = proto::ClientFrame {
        request_id: 33,
        body: Some(proto::client_frame::Body::RotateCredential(
            proto::RotateCredentialRequest {
                credential_id: credential_id.to_string(),
                new_secret: new_secret.to_vec(),
                manage_capability_id: manage_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send RotateCredential")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "RotateCredential").await?;
    match resp.body {
        Some(proto::server_frame::Body::RotateCredential(_)) => Ok(json!({"ok": true})),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to RotateCredential: {other:?}"
        )),
    }
}

async fn cred_revoke(
    conn: &mut Connection,
    credential_id: &str,
    reason: &str,
    manage_capability_id: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 32,
        body: Some(proto::client_frame::Body::RevokeCredential(
            proto::RevokeCredentialRequest {
                credential_id: credential_id.to_string(),
                reason: reason.to_string(),
                manage_capability_id: manage_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send RevokeCredential")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "RevokeCredential").await?;
    match resp.body {
        Some(proto::server_frame::Body::RevokeCredential(_)) => Ok(json!({"ok": true})),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to RevokeCredential: {other:?}"
        )),
    }
}

async fn handle_dispatch(conn: &mut Connection, cmd: &cli::HandleCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::HandleCommand::Issue {
            credential,
            task,
            operation,
            ttl_seconds,
            use_limit,
            use_cap,
        } => {
            let frame = proto::ClientFrame {
                request_id: 34,
                body: Some(proto::client_frame::Body::IssueHandle(
                    proto::IssueHandleRequest {
                        credential_id: credential.clone(),
                        granted_to_task: task.clone(),
                        allowed_operations: operation.clone(),
                        ttl_seconds: *ttl_seconds,
                        use_count_limit: *use_limit,
                        use_capability_id: use_cap.clone(),
                    },
                )),
            };
            conn.send(&frame).await.context("send IssueHandle")?;
            let resp: proto::ServerFrame = recv_or_eof(conn, "IssueHandle").await?;
            match resp.body {
                Some(proto::server_frame::Body::IssueHandle(r)) => Ok(json!({
                    "handle_id": r.handle_id,
                })),
                Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
                other => Err(anyhow!("unexpected response to IssueHandle: {other:?}")),
            }
        }
        cli::HandleCommand::Revoke { handle_id, reason } => {
            let frame = proto::ClientFrame {
                request_id: 35,
                body: Some(proto::client_frame::Body::RevokeHandle(
                    proto::RevokeHandleRequest {
                        handle_id: handle_id.clone(),
                        reason: reason.clone(),
                    },
                )),
            };
            conn.send(&frame).await.context("send RevokeHandle")?;
            let resp: proto::ServerFrame = recv_or_eof(conn, "RevokeHandle").await?;
            match resp.body {
                Some(proto::server_frame::Body::RevokeHandle(_)) => Ok(json!({"ok": true})),
                Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
                other => Err(anyhow!("unexpected response to RevokeHandle: {other:?}")),
            }
        }
    }
}

fn credential_to_json(m: &proto::CredentialMetadata) -> Value {
    json!({
        "id": m.id,
        "provider": m.provider,
        "kind": m.kind,
        "label": m.label,
        "scopes": m.scopes,
        "created_at": m.created_at,
        "last_used_at": opt_string(&m.last_used_at),
        "expires_at": opt_string(&m.expires_at),
        "revoked": m.revoked,
    })
}

// =============================================================================
// Sandbox-management dispatch (Phase 4 / 4.8)
// =============================================================================

async fn sandbox_dispatch(
    conn: &mut Connection,
    cmd: &cli::SandboxCommand,
) -> anyhow::Result<Value> {
    match cmd {
        cli::SandboxCommand::Create {
            lifecycle_cap,
            kind,
            task,
            memory_bytes,
            cpu_millicores,
            wall_time_ms,
            label,
            name_hint,
        } => {
            let spec_payload = build_spec_payload(
                kind,
                *memory_bytes,
                *cpu_millicores,
                *wall_time_ms,
                label,
                name_hint,
            );
            sandbox_create(conn, spec_payload, task, lifecycle_cap).await
        }
        cli::SandboxCommand::Exec {
            sandbox_id,
            exec_cap,
            argv,
            wall_time_ms,
        } => {
            let command_payload = build_exec_command_payload(argv.clone(), *wall_time_ms);
            sandbox_exec(conn, sandbox_id, command_payload, exec_cap).await
        }
        cli::SandboxCommand::Signal {
            sandbox_id,
            signal,
            lifecycle_cap,
        } => sandbox_signal(conn, sandbox_id, signal, lifecycle_cap).await,
        cli::SandboxCommand::Destroy {
            sandbox_id,
            reason,
            lifecycle_cap,
        } => sandbox_destroy(conn, sandbox_id, reason, lifecycle_cap).await,
        cli::SandboxCommand::List { include_terminated } => {
            sandbox_list(conn, *include_terminated).await
        }
        cli::SandboxCommand::Get { sandbox_id } => sandbox_get(conn, sandbox_id).await,
    }
}

/// Build a minimal `SandboxSpecProto` payload. Mounts/env/networking
/// are left at their inert defaults — enough to exercise the create
/// RPC end-to-end; richer specs are a daemon-side concern.
fn build_spec_payload(
    kind: &str,
    memory_bytes: u64,
    cpu_millicores: u32,
    wall_time_ms: u64,
    label: &str,
    name_hint: &str,
) -> Vec<u8> {
    let kind_requested = if kind == "wasm" {
        sbx::SandboxKindRequestProto::SandboxKindRequestWasm
    } else {
        sbx::SandboxKindRequestProto::SandboxKindRequestNative
    };
    let spec = sbx::SandboxSpecProto {
        kind_requested: kind_requested as i32,
        limits: Some(sbx::ResourceLimitsProto {
            memory_bytes,
            cpu_millicores,
            pids_max: 0,
            wall_time_ms,
            wasm_fuel: 0,
            wasm_epoch_deadline_ms: 0,
        }),
        mounts: vec![],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: label.to_string(),
        name_hint: name_hint.to_string(),
        policy: None,
    };
    spec.encode_to_vec()
}

fn build_exec_command_payload(argv: Vec<String>, wall_time_ms: u64) -> Vec<u8> {
    let command = sbx::ExecCommandProto {
        argv,
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms,
    };
    command.encode_to_vec()
}

async fn sandbox_create(
    conn: &mut Connection,
    spec_payload: Vec<u8>,
    owning_task: &str,
    lifecycle_capability_id: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 40,
        body: Some(proto::client_frame::Body::SandboxCreate(
            proto::SandboxCreateRequest {
                spec_payload,
                owning_task: owning_task.to_string(),
                lifecycle_capability_id: lifecycle_capability_id.to_string(),
                // v1.0/3.7: the test-client creates non-DnsAllowList sandboxes
                // only; a `network policy`-aware create subcommand is deferred
                // to v1.0/3.8. A DnsAllowList spec without this is rejected by
                // the create-time gate (bad_request) — correct until 3.8.
                network_policy_capability_id: String::new(),
            },
        )),
    };
    conn.send(&frame).await.context("send SandboxCreate")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxCreate").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => Ok(json!({
            "sandbox_id": r.sandbox_id,
            "kind": r.kind,
            "effective_cpu_millicores": r.effective_cpu_millicores,
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SandboxCreate: {other:?}")),
    }
}

async fn sandbox_exec(
    conn: &mut Connection,
    sandbox_id: &str,
    command_payload: Vec<u8>,
    exec_capability_id: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 45,
        body: Some(proto::client_frame::Body::SandboxExec(
            proto::SandboxExecRequest {
                sandbox_id: sandbox_id.to_string(),
                command_payload,
                exec_capability_id: exec_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send SandboxExec")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxExec").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxExec(r)) => {
            let report = sbx::ExecutionReportProto::decode(r.report_payload.as_slice())
                .context("decode ExecutionReport")?;
            Ok(execution_report_to_json(&report))
        }
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SandboxExec: {other:?}")),
    }
}

async fn sandbox_signal(
    conn: &mut Connection,
    sandbox_id: &str,
    signal: &str,
    lifecycle_capability_id: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 42,
        body: Some(proto::client_frame::Body::SandboxSignal(
            proto::SandboxSignalRequest {
                sandbox_id: sandbox_id.to_string(),
                signal: signal.to_string(),
                lifecycle_capability_id: lifecycle_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send SandboxSignal")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxSignal").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxSignal(_)) => Ok(json!({"ok": true})),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SandboxSignal: {other:?}")),
    }
}

async fn sandbox_destroy(
    conn: &mut Connection,
    sandbox_id: &str,
    reason: &str,
    lifecycle_capability_id: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 41,
        body: Some(proto::client_frame::Body::SandboxDestroy(
            proto::SandboxDestroyRequest {
                sandbox_id: sandbox_id.to_string(),
                reason: reason.to_string(),
                lifecycle_capability_id: lifecycle_capability_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send SandboxDestroy")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxDestroy").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxDestroy(_)) => Ok(json!({"ok": true})),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SandboxDestroy: {other:?}")),
    }
}

async fn sandbox_list(conn: &mut Connection, include_terminated: bool) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 43,
        body: Some(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest { include_terminated },
        )),
    };
    conn.send(&frame).await.context("send SandboxList")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxList").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxList(r)) => Ok(Value::Array(
            r.sandboxes.iter().map(sandbox_summary_to_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SandboxList: {other:?}")),
    }
}

async fn sandbox_get(conn: &mut Connection, sandbox_id: &str) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 44,
        body: Some(proto::client_frame::Body::SandboxGet(
            proto::SandboxGetRequest {
                sandbox_id: sandbox_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send SandboxGet")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxGet").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxGet(r)) => Ok(r
            .sandbox
            .as_ref()
            .map(sandbox_summary_to_json)
            .unwrap_or(Value::Null)),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SandboxGet: {other:?}")),
    }
}

fn sandbox_summary_to_json(s: &proto::SandboxSummary) -> Value {
    json!({
        "id": s.id,
        "kind": s.kind,
        "name": s.name,
        "owner_user": s.owner_user,
        "owning_task": opt_string(&s.owning_task),
        "created_by_session": s.created_by_session,
        "authorizing_capability": s.authorizing_capability,
        "created_at": s.created_at,
        "terminated_at": opt_string(&s.terminated_at),
        "termination_reason": opt_string(&s.termination_reason),
        "memory_bytes": s.memory_bytes,
        "cpu_millicores": s.cpu_millicores,
    })
}

fn execution_report_to_json(r: &sbx::ExecutionReportProto) -> Value {
    json!({
        "exit_code": if r.has_exit_code { Value::from(r.exit_code) } else { Value::Null },
        "termination_reason": opt_string(&r.termination_reason),
        "stdout_base64": if r.has_stdout { Value::String(B64.encode(&r.stdout)) } else { Value::Null },
        "stderr_base64": if r.has_stderr { Value::String(B64.encode(&r.stderr)) } else { Value::Null },
        "wall_time_elapsed_ms": r.wall_time_elapsed_ms,
        "peak_memory_bytes": r.peak_memory_bytes,
    })
}

async fn network_dispatch(
    conn: &mut Connection,
    cmd: &cli::NetworkCommand,
) -> anyhow::Result<Value> {
    match cmd {
        cli::NetworkCommand::Events {
            sandbox,
            limit,
            after,
        } => network_events(conn, sandbox, *limit, after).await,
    }
}

async fn network_events(
    conn: &mut Connection,
    sandbox_id: &str,
    limit: u32,
    after: &str,
) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 50,
        body: Some(proto::client_frame::Body::ListRecentNetworkEvents(
            proto::ListRecentNetworkEventsRequest {
                sandbox_id: sandbox_id.to_string(),
                limit,
                after_event_id: after.to_string(),
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send ListRecentNetworkEvents")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "ListRecentNetworkEvents").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListRecentNetworkEvents(r)) => Ok(Value::Array(
            r.events.iter().map(network_event_to_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListRecentNetworkEvents: {other:?}"
        )),
    }
}

fn network_event_to_json(e: &proto::NetworkEvent) -> Value {
    json!({
        "event_id": e.event_id,
        "sandbox_id": e.sandbox_id,
        "recipe_id": opt_string(&e.recipe_id),
        "destination_host": e.destination_host,
        "destination_port": e.destination_port,
        "protocol": e.protocol,
        "decision": e.decision,
        "reason": opt_string(&e.reason),
        "bytes_uploaded": e.bytes_uploaded,
        "bytes_downloaded": e.bytes_downloaded,
        "started_at": e.started_at,
        "ended_at": opt_string(&e.ended_at),
    })
}
