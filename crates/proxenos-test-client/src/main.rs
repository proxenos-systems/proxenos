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
use proxenos_proto::capabilities as cap_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::pools as poolproto;
use proxenos_proto::recipes as recipesproto;
use proxenos_proto::routing as routingproto;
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
        cli::Command::Backend(cmd) => backend_dispatch(&mut conn, cmd).await?,
        cli::Command::Pool(cmd) => pool_dispatch(&mut conn, cmd).await?,
        cli::Command::Recipe(cmd) => recipe_dispatch(&mut conn, cmd).await?,
        cli::Command::Job(cmd) => job_dispatch(&mut conn, cmd).await?,
        cli::Command::Route {
            target,
            allow_hosted,
            min_context,
            modality,
            policy,
        } => {
            route_dry_run(
                &mut conn,
                target,
                *allow_hosted,
                *min_context,
                *modality,
                *policy,
            )
            .await?
        }
        cli::Command::RouteAlias(cmd) => route_alias_dispatch(&mut conn, cmd).await?,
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
        cli::SandboxCommand::Attach {
            sandbox_id,
            exec_cap,
            argv,
            env,
            cwd,
        } => sandbox_attach(conn, sandbox_id, exec_cap, argv.clone(), env.clone(), cwd).await,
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

/// Restores the saved termios on every exit path (incl. panics in
/// this thread's unwind) so an attach never leaves the operator's
/// terminal raw.
struct RawModeGuard {
    saved: rustix::termios::Termios,
}

impl RawModeGuard {
    fn enable() -> anyhow::Result<Self> {
        use std::os::fd::AsFd;
        let stdin = std::io::stdin();
        let saved = rustix::termios::tcgetattr(stdin.as_fd()).context("tcgetattr")?;
        let mut raw = saved.clone();
        raw.make_raw();
        rustix::termios::tcsetattr(stdin.as_fd(), rustix::termios::OptionalActions::Now, &raw)
            .context("tcsetattr raw")?;
        Ok(Self { saved })
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        use std::os::fd::AsFd;
        let _ = rustix::termios::tcsetattr(
            std::io::stdin().as_fd(),
            rustix::termios::OptionalActions::Now,
            &self.saved,
        );
    }
}

/// `sandbox attach` (v1.0/8.1): send the tag-91 request, then — after
/// the OK mode-switches the connection — relay the local terminal
/// against the in-sandbox PTY until the child exits. Raw mode applies
/// only when stdin is a tty (scripted/piped use skips it and sends
/// 0x0 geometry); Ctrl-C is byte 0x03 to the guest line discipline.
async fn sandbox_attach(
    conn: &mut Connection,
    sandbox_id: &str,
    exec_capability_id: &str,
    argv: Vec<String>,
    env: Vec<String>,
    cwd: &str,
) -> anyhow::Result<Value> {
    use std::io::Write as _;
    use std::os::fd::AsFd;

    let stdin_is_tty = rustix::termios::isatty(std::io::stdin().as_fd());
    let (rows, cols) = if stdin_is_tty {
        match rustix::termios::tcgetwinsize(std::io::stdout().as_fd()) {
            Ok(ws) => (u32::from(ws.ws_row), u32::from(ws.ws_col)),
            Err(_) => (0, 0),
        }
    } else {
        (0, 0)
    };
    let term = std::env::var("TERM").unwrap_or_default();

    let frame = proto::ClientFrame {
        request_id: 91,
        body: Some(proto::client_frame::Body::SandboxAttach(
            proto::SandboxAttachRequest {
                sandbox_id: sandbox_id.to_string(),
                exec_capability_id: exec_capability_id.to_string(),
                argv,
                env,
                working_dir: cwd.to_string(),
                rows,
                cols,
                term,
            },
        )),
    };
    conn.send(&frame).await.context("send SandboxAttach")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "SandboxAttach").await?;
    match resp.body {
        Some(proto::server_frame::Body::SandboxAttach(_)) => {}
        Some(proto::server_frame::Body::Error(e)) => return Err(server_error(&e)),
        other => return Err(anyhow!("unexpected response to SandboxAttach: {other:?}")),
    }

    // Mode switch done: from here the connection carries
    // AttachClientFrame / AttachServerFrame. Go raw, pump stdin on a
    // blocking thread, translate SIGWINCH into resize frames.
    let raw = if stdin_is_tty {
        Some(RawModeGuard::enable()?)
    } else {
        None
    };

    let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
    std::thread::spawn(move || {
        use std::io::Read as _;
        let mut stdin = std::io::stdin();
        let mut buf = [0u8; 4096];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    if stdin_tx.blocking_send(buf[..n].to_vec()).is_err() {
                        return;
                    }
                }
            }
        }
    });
    let mut winch = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change())
        .context("install SIGWINCH handler")?;

    // `stdin_rx` becomes None after local-EOF so the select stops
    // polling a closed receiver (output keeps relaying — a piped
    // driver may close stdin and still want the child's last words).
    let mut stdin_rx = Some(stdin_rx);
    enum Step {
        Stdin(Option<Vec<u8>>),
        Winch,
        Inbound(Result<Option<proto::AttachServerFrame>, proxenos_ipc::IpcError>),
    }
    let exit = loop {
        let step = tokio::select! {
            inbound = conn.recv::<proto::AttachServerFrame>() => Step::Inbound(inbound),
            chunk = async {
                match stdin_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => Step::Stdin(chunk),
            _ = winch.recv() => Step::Winch,
        };
        match step {
            Step::Inbound(Ok(Some(frame))) => match frame.body {
                Some(proto::attach_server_frame::Body::OutputChunk(chunk)) => {
                    let mut out = std::io::stdout().lock();
                    out.write_all(&chunk).context("write stdout")?;
                    out.flush().context("flush stdout")?;
                }
                Some(proto::attach_server_frame::Body::Exit(e)) => break Some(e),
                None => {}
            },
            // Daemon closed without an exit frame (sandbox teardown /
            // daemon shutdown): treat as detached.
            Step::Inbound(Ok(None) | Err(_)) => break None,
            Step::Stdin(Some(chunk)) => {
                let frame = proto::AttachClientFrame {
                    body: Some(proto::attach_client_frame::Body::StdinChunk(chunk)),
                };
                if conn.send(&frame).await.is_err() {
                    break None;
                }
            }
            Step::Stdin(None) => stdin_rx = None,
            Step::Winch => {
                if let Ok(ws) = rustix::termios::tcgetwinsize(std::io::stdout().as_fd()) {
                    let frame = proto::AttachClientFrame {
                        body: Some(proto::attach_client_frame::Body::Resize(
                            proto::AttachResize {
                                rows: u32::from(ws.ws_row),
                                cols: u32::from(ws.ws_col),
                            },
                        )),
                    };
                    if conn.send(&frame).await.is_err() {
                        break None;
                    }
                }
            }
        }
    };

    // Restore the terminal BEFORE the summary prints.
    drop(raw);
    match exit {
        Some(e) => Ok(json!({ "exit_code": e.exit_code, "signal": e.signal })),
        None => Ok(json!({ "detached": true })),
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

// =============================================================================
// Pool-registry dispatch (v1.0/phase-1 milestone 1.6)
// =============================================================================

/// Discover the calling session's `pool_manage` capability id. Every backend/pool
/// RPC is `PoolManage`-gated, but owner caps are session-bound: a cap id obtained
/// in an earlier invocation is rejected here (the engine checks `bound_to_session`
/// against this fresh session). So each gated command looks up its own session's
/// cap rather than taking a (cross-invocation-unusable) `--cap` flag.
async fn pool_manage_cap(conn: &mut Connection) -> anyhow::Result<String> {
    let frame = proto::ClientFrame {
        request_id: 69,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send ListCapabilities (pool_manage discovery)")?;
    let resp = recv_or_eof(conn, "ListCapabilities").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListCapabilities(r)) => r
            .capabilities
            .iter()
            .find(|c| c.grant_kind == "pool_manage" && !c.revoked)
            .map(|c| c.id.clone())
            .ok_or_else(|| {
                anyhow!("no pool_manage capability in this session (are you the owner?)")
            }),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListCapabilities: {other:?}"
        )),
    }
}

async fn backend_dispatch(
    conn: &mut Connection,
    cmd: &cli::BackendCommand,
) -> anyhow::Result<Value> {
    match cmd {
        cli::BackendCommand::Register {
            kind,
            paging_policy,
            endpoint,
            memory_ceiling_bytes,
            concurrency_budget,
            concurrency_profile,
            queue_depth,
            batch_behavior,
            sovereignty,
            isolation,
            management,
            model_filter,
            credential,
        } => {
            let credential_id = match credential {
                Some(label_or_id) => Some(resolve_credential_flag(conn, label_or_id).await?),
                None => None,
            };
            let config = build_backend_config(
                *kind,
                *paging_policy,
                endpoint,
                *memory_ceiling_bytes,
                *concurrency_budget,
                *concurrency_profile,
                *queue_depth,
                *batch_behavior,
                *sovereignty,
                *isolation,
                *management,
                model_filter.clone(),
                credential_id,
            )?;
            backend_register(conn, config).await
        }
        cli::BackendCommand::Remove { backend_id } => backend_remove(conn, backend_id).await,
        cli::BackendCommand::List => backend_list(conn).await,
        cli::BackendCommand::Get { backend_id } => backend_get(conn, backend_id).await,
    }
}

async fn pool_dispatch(conn: &mut Connection, cmd: &cli::PoolCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::PoolCommand::List { include_disabled } => pool_list(conn, *include_disabled).await,
        cli::PoolCommand::Get { pool_id } => pool_get(conn, pool_id).await,
        cli::PoolCommand::Routable { model, node } => {
            pool_routable(conn, model.as_deref(), node.as_deref()).await
        }
        cli::PoolCommand::Enable { pool_id } => pool_set_enablement(conn, pool_id, true).await,
        cli::PoolCommand::Disable { pool_id } => pool_set_enablement(conn, pool_id, false).await,
        cli::PoolCommand::Calibrate {
            pool_id,
            submit_async,
        } => pool_calibrate(conn, pool_id, *submit_async).await,
        cli::PoolCommand::Class(c) => match c {
            cli::PoolClassCommand::Get { model } => pool_class_get(conn, model).await,
            cli::PoolClassCommand::Set { model, class } => {
                pool_class_set(conn, model, Some(*class)).await
            }
            cli::PoolClassCommand::Clear { model } => pool_class_set(conn, model, None).await,
        },
    }
}

/// Assemble a `BackendConfigProto` from the register flags, enforcing that
/// `--queue-depth` is present iff the profile is `queue` (mirrors the oneof).
#[allow(clippy::too_many_arguments)]
fn build_backend_config(
    kind: cli::BackendKindArg,
    paging_policy: cli::PagingPolicyArg,
    endpoint: &str,
    memory_ceiling_bytes: u64,
    concurrency_budget: u32,
    concurrency_profile: cli::ConcurrencyProfileArg,
    queue_depth: Option<u32>,
    batch_behavior: cli::BatchBehaviorArg,
    sovereignty: cli::SovereigntyArg,
    isolation: cli::IsolationArg,
    management: cli::ManagementArg,
    model_filter: Vec<String>,
    credential_id: Option<String>,
) -> anyhow::Result<poolproto::BackendConfigProto> {
    use poolproto::concurrency_profile_proto::Profile;
    let profile = match concurrency_profile {
        cli::ConcurrencyProfileArg::Queue => {
            let depth = queue_depth.ok_or_else(|| {
                anyhow!("--queue-depth is required when --concurrency-profile=queue")
            })?;
            Profile::SerializesWithQueue(poolproto::QueueDepthProto { depth })
        }
        other => {
            if queue_depth.is_some() {
                return Err(anyhow!(
                    "--queue-depth is only valid with --concurrency-profile=queue"
                ));
            }
            match other {
                cli::ConcurrencyProfileArg::ConcurrentOk => {
                    Profile::ConcurrentOk(poolproto::UnitProto {})
                }
                cli::ConcurrencyProfileArg::SerializesStrict => {
                    Profile::SerializesStrict(poolproto::UnitProto {})
                }
                cli::ConcurrencyProfileArg::Queue => unreachable!("handled above"),
            }
        }
    };
    Ok(poolproto::BackendConfigProto {
        kind: backend_kind_to_i32(kind),
        paging_policy: paging_policy_to_i32(paging_policy),
        endpoint_url: endpoint.to_string(),
        memory_ceiling_bytes,
        concurrency_budget,
        concurrency_profile: Some(poolproto::ConcurrencyProfileProto {
            profile: Some(profile),
        }),
        batch_behavior: batch_behavior_to_i32(batch_behavior),
        sovereignty_default: sovereignty_to_i32(sovereignty),
        trust_class_isolation: isolation_to_i32(isolation),
        backend_management: management_to_i32(management),
        credential: credential_id.unwrap_or_default(),
        model_filter,
    })
}

/// Resolve the `--credential` flag for `backend register`: a raw
/// CredentialId UUID passes through; anything else is treated as a
/// label and resolved client-side via the list RPC. Labels are unique
/// only per (owner, provider), so an ambiguous label errors listing
/// the matching (id, provider) pairs.
async fn resolve_credential_flag(
    conn: &mut Connection,
    label_or_id: &str,
) -> anyhow::Result<String> {
    if uuid::Uuid::parse_str(label_or_id).is_ok() {
        return Ok(label_or_id.to_string());
    }
    let frame = proto::ClientFrame {
        request_id: 38,
        body: Some(proto::client_frame::Body::ListCredentials(
            proto::ListCredentialsRequest {},
        )),
    };
    conn.send(&frame).await.context("send ListCredentials")?;
    let resp: proto::ServerFrame = recv_or_eof(conn, "ListCredentials").await?;
    let creds = match resp.body {
        Some(proto::server_frame::Body::ListCredentials(r)) => r.credentials,
        Some(proto::server_frame::Body::Error(e)) => return Err(server_error(&e)),
        other => {
            return Err(anyhow!("unexpected response to ListCredentials: {other:?}"));
        }
    };
    let matches: Vec<_> = creds.iter().filter(|c| c.label == label_or_id).collect();
    match matches.as_slice() {
        [] => Err(anyhow!(
            "no credential labeled `{label_or_id}` — enroll one first (`credential enroll`) \
             or pass a credential id"
        )),
        [one] => Ok(one.id.clone()),
        many => Err(anyhow!(
            "credential label `{label_or_id}` is ambiguous across providers: {}; \
             pass the credential id instead",
            many.iter()
                .map(|c| format!("{} ({})", c.id, c.provider))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

async fn backend_register(
    conn: &mut Connection,
    config: poolproto::BackendConfigProto,
) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 70,
        body: Some(proto::client_frame::Body::RegisterBackend(
            proto::RegisterBackendRequest {
                capability_id,
                config: Some(config),
            },
        )),
    };
    conn.send(&frame).await.context("send RegisterBackend")?;
    let resp = recv_or_eof(conn, "RegisterBackend").await?;
    let backend_id = match resp.body {
        Some(proto::server_frame::Body::RegisterBackend(r)) => r.backend_id,
        Some(proto::server_frame::Body::Error(e)) => return Err(server_error(&e)),
        other => return Err(anyhow!("unexpected response to RegisterBackend: {other:?}")),
    };
    // Follow up with a get so the output shows the daemon-stamped node + the
    // realized descriptor (the register response carries only the id).
    match backend_get(conn, &backend_id).await? {
        Value::Null => Ok(json!({ "backend_id": backend_id })),
        descriptor => Ok(descriptor),
    }
}

async fn backend_remove(conn: &mut Connection, backend_id: &str) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 71,
        body: Some(proto::client_frame::Body::RemoveBackend(
            proto::RemoveBackendRequest {
                capability_id,
                backend_id: backend_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send RemoveBackend")?;
    let resp = recv_or_eof(conn, "RemoveBackend").await?;
    match resp.body {
        Some(proto::server_frame::Body::RemoveBackend(_)) => Ok(json!({ "ok": true })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to RemoveBackend: {other:?}")),
    }
}

async fn backend_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 72,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest { capability_id },
        )),
    };
    conn.send(&frame).await.context("send ListBackends")?;
    let resp = recv_or_eof(conn, "ListBackends").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListBackends(r)) => Ok(Value::Array(
            r.backends
                .iter()
                .map(backend_instance_summary_json)
                .collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to ListBackends: {other:?}")),
    }
}

async fn backend_get(conn: &mut Connection, backend_id: &str) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 73,
        body: Some(proto::client_frame::Body::GetBackend(
            proto::GetBackendRequest {
                capability_id,
                backend_id: backend_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send GetBackend")?;
    let resp = recv_or_eof(conn, "GetBackend").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetBackend(r)) => Ok(r
            .backend
            .as_ref()
            .map(backend_instance_to_json)
            .unwrap_or(Value::Null)),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to GetBackend: {other:?}")),
    }
}

async fn pool_list(conn: &mut Connection, include_disabled: bool) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 74,
        body: Some(proto::client_frame::Body::ListPools(
            proto::ListPoolsRequest {
                capability_id,
                include_disabled,
            },
        )),
    };
    conn.send(&frame).await.context("send ListPools")?;
    let resp = recv_or_eof(conn, "ListPools").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListPools(r)) => Ok(Value::Array(
            r.pools.iter().map(pool_summary_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to ListPools: {other:?}")),
    }
}

async fn pool_get(conn: &mut Connection, pool_id: &str) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 75,
        body: Some(proto::client_frame::Body::GetPool(proto::GetPoolRequest {
            capability_id,
            pool_id: pool_id.to_string(),
        })),
    };
    conn.send(&frame).await.context("send GetPool")?;
    let resp = recv_or_eof(conn, "GetPool").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetPool(r)) => {
            Ok(r.pool.as_ref().map(pool_to_json).unwrap_or(Value::Null))
        }
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to GetPool: {other:?}")),
    }
}

async fn pool_routable(
    conn: &mut Connection,
    model: Option<&str>,
    node: Option<&str>,
) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 76,
        body: Some(proto::client_frame::Body::ListRoutablePools(
            proto::ListRoutablePoolsRequest {
                capability_id,
                model_variant_id: model.unwrap_or_default().to_string(),
                node: node.unwrap_or_default().to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send ListRoutablePools")?;
    let resp = recv_or_eof(conn, "ListRoutablePools").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListRoutablePools(r)) => Ok(Value::Array(
            r.pools.iter().map(pool_summary_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListRoutablePools: {other:?}"
        )),
    }
}

async fn pool_calibrate(
    conn: &mut Connection,
    pool_id: &str,
    submit_async: bool,
) -> anyhow::Result<Value> {
    // State the consequence plainly BEFORE perturbing the backend (the bench
    // trigger faults the model in and may evict resident models). Stderr so it
    // never pollutes the JSON result on stdout. The async door perturbs just
    // the same — only the waiting moves.
    eprintln!(
        "calibrating pool {pool_id}: this faults the model into memory and runs a \
         real benchmark — on a demand-paged backend (oMLX) it may EVICT currently-\
         resident models. This can take a while on first model load."
    );
    let capability_id = pool_manage_cap(conn).await?;
    let request = proto::CalibratePoolRequest {
        capability_id,
        pool_id: pool_id.to_string(),
    };
    if submit_async {
        let frame = proto::ClientFrame {
            request_id: 93,
            body: Some(proto::client_frame::Body::SubmitCalibratePool(
                proto::SubmitCalibratePoolRequest {
                    request: Some(request),
                },
            )),
        };
        conn.send(&frame)
            .await
            .context("send SubmitCalibratePool")?;
        let resp = recv_or_eof(conn, "SubmitCalibratePool").await?;
        return match resp.body {
            Some(proto::server_frame::Body::SubmitCalibratePool(r)) => Ok(json!({
                "job_id": r.job_id,
                "kind": "pool_calibrate",
            })),
            Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
            other => Err(anyhow!(
                "unexpected response to SubmitCalibratePool: {other:?}"
            )),
        };
    }
    let frame = proto::ClientFrame {
        request_id: 86,
        body: Some(proto::client_frame::Body::CalibratePool(request)),
    };
    conn.send(&frame).await.context("send CalibratePool")?;
    let resp = recv_or_eof(conn, "CalibratePool").await?;
    match resp.body {
        Some(proto::server_frame::Body::CalibratePool(r)) => Ok(json!({
            "ok": true,
            "pool_id": pool_id,
            "throughput": r.sample.as_ref().map(throughput_to_json),
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to CalibratePool: {other:?}")),
    }
}

async fn pool_set_enablement(
    conn: &mut Connection,
    pool_id: &str,
    enabled: bool,
) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 77,
        body: Some(proto::client_frame::Body::SetPoolEnablement(
            proto::SetPoolEnablementRequest {
                capability_id,
                pool_id: pool_id.to_string(),
                enabled,
            },
        )),
    };
    conn.send(&frame).await.context("send SetPoolEnablement")?;
    let resp = recv_or_eof(conn, "SetPoolEnablement").await?;
    match resp.body {
        Some(proto::server_frame::Body::SetPoolEnablement(_)) => {
            Ok(json!({ "ok": true, "enabled": enabled }))
        }
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to SetPoolEnablement: {other:?}"
        )),
    }
}

async fn pool_class_get(conn: &mut Connection, model: &str) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 78,
        body: Some(proto::client_frame::Body::GetClassOverride(
            proto::GetClassOverrideRequest {
                capability_id,
                model_variant_id: model.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send GetClassOverride")?;
    let resp = recv_or_eof(conn, "GetClassOverride").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetClassOverride(r)) => Ok(json!({
            "model_variant_id": model,
            "class": if r.present { json!(capability_class_str(r.class)) } else { Value::Null },
        })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to GetClassOverride: {other:?}"
        )),
    }
}

/// `Some(class)` sets the override (`clear=false`); `None` clears it
/// (`clear=true` + `UNSPECIFIED`) — the explicit-bool wire encoding from 1.5.
async fn pool_class_set(
    conn: &mut Connection,
    model: &str,
    class: Option<cli::ClassArg>,
) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let (clear, class_i32) = match class {
        Some(c) => (false, class_to_i32(c)),
        None => (
            true,
            poolproto::CapabilityClassProto::CapabilityClassUnspecified as i32,
        ),
    };
    let frame = proto::ClientFrame {
        request_id: 79,
        body: Some(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id,
                model_variant_id: model.to_string(),
                clear,
                class: class_i32,
            },
        )),
    };
    conn.send(&frame).await.context("send SetClassOverride")?;
    let resp = recv_or_eof(conn, "SetClassOverride").await?;
    match resp.body {
        Some(proto::server_frame::Body::SetClassOverride(_)) => Ok(json!({ "ok": true })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to SetClassOverride: {other:?}"
        )),
    }
}

// -----------------------------------------------------------------------------
// CLI ValueEnum -> proto enum i32 (input). The daemon decodes these into the
// Rust enum whose append-only discriminant string it stores/audits.
// -----------------------------------------------------------------------------

fn backend_kind_to_i32(k: cli::BackendKindArg) -> i32 {
    use poolproto::BackendKindProto as P;
    (match k {
        cli::BackendKindArg::Mlx => P::BackendKindMlx,
        cli::BackendKindArg::Lemonade => P::BackendKindLemonade,
        cli::BackendKindArg::Vllm => P::BackendKindVllm,
        cli::BackendKindArg::OpenaiCompatible => P::BackendKindOpenaiCompatible,
        cli::BackendKindArg::Anthropic => P::BackendKindAnthropic,
        cli::BackendKindArg::Openai => P::BackendKindOpenai,
        cli::BackendKindArg::Google => P::BackendKindGoogle,
    }) as i32
}

fn paging_policy_to_i32(p: cli::PagingPolicyArg) -> i32 {
    use poolproto::PagingPolicyProto as P;
    (match p {
        cli::PagingPolicyArg::Pinned => P::PagingPolicyPinned,
        cli::PagingPolicyArg::DemandPaged => P::PagingPolicyDemandPaged,
        cli::PagingPolicyArg::Fronted => P::PagingPolicyFronted,
        cli::PagingPolicyArg::Hosted => P::PagingPolicyHosted,
    }) as i32
}

fn batch_behavior_to_i32(b: cli::BatchBehaviorArg) -> i32 {
    use poolproto::BatchBehaviorProto as P;
    (match b {
        cli::BatchBehaviorArg::RewardsBatch => P::BatchBehaviorRewardsBatch,
        cli::BatchBehaviorArg::Neutral => P::BatchBehaviorNeutral,
        cli::BatchBehaviorArg::PenaltyOnBatch => P::BatchBehaviorPenaltyOnBatch,
    }) as i32
}

fn sovereignty_to_i32(s: cli::SovereigntyArg) -> i32 {
    use poolproto::SovereigntyClassProto as P;
    (match s {
        cli::SovereigntyArg::Local => P::SovereigntyClassLocal,
        cli::SovereigntyArg::HostedTrusted => P::SovereigntyClassHostedTrusted,
        cli::SovereigntyArg::HostedAggregator => P::SovereigntyClassHostedAggregator,
    }) as i32
}

fn isolation_to_i32(t: cli::IsolationArg) -> i32 {
    use poolproto::TrustClassIsolationProto as P;
    (match t {
        cli::IsolationArg::Shared => P::TrustClassIsolationShared,
        cli::IsolationArg::Partitioned => P::TrustClassIsolationPartitioned,
    }) as i32
}

fn management_to_i32(m: cli::ManagementArg) -> i32 {
    use poolproto::BackendManagementProto as P;
    (match m {
        cli::ManagementArg::External => P::BackendManagementExternal,
        cli::ManagementArg::Managed => P::BackendManagementManaged,
    }) as i32
}

fn class_to_i32(c: cli::ClassArg) -> i32 {
    use poolproto::CapabilityClassProto as P;
    (match c {
        cli::ClassArg::Small => P::CapabilityClassSmall,
        cli::ClassArg::Mid => P::CapabilityClassMid,
        cli::ClassArg::Large => P::CapabilityClassLarge,
        cli::ClassArg::Frontier => P::CapabilityClassFrontier,
    }) as i32
}

// -----------------------------------------------------------------------------
// proto enum i32 -> discriminant string (output). These match the append-only
// `*_str` discriminants in `proxenos_pools` so what the CLI prints names the
// same thing the daemon stored.
// -----------------------------------------------------------------------------

fn backend_kind_str(i: i32) -> &'static str {
    use poolproto::BackendKindProto as P;
    match P::try_from(i).unwrap_or(P::BackendKindUnspecified) {
        P::BackendKindMlx => "mlx",
        P::BackendKindLemonade => "lemonade",
        P::BackendKindVllm => "vllm",
        P::BackendKindOpenaiCompatible => "openai_compatible",
        P::BackendKindAnthropic => "anthropic",
        P::BackendKindOpenai => "openai",
        P::BackendKindGoogle => "google",
        P::BackendKindUnspecified => "unspecified",
    }
}

fn paging_policy_str(i: i32) -> &'static str {
    use poolproto::PagingPolicyProto as P;
    match P::try_from(i).unwrap_or(P::PagingPolicyUnspecified) {
        P::PagingPolicyPinned => "pinned",
        P::PagingPolicyDemandPaged => "demand_paged",
        P::PagingPolicyFronted => "fronted",
        P::PagingPolicyHosted => "hosted",
        P::PagingPolicyUnspecified => "unspecified",
    }
}

fn reachability_str(i: i32) -> &'static str {
    use poolproto::ReachabilityProto as P;
    match P::try_from(i).unwrap_or(P::ReachabilityUnspecified) {
        P::ReachabilityReachable => "reachable",
        P::ReachabilityUnreachable => "unreachable",
        P::ReachabilityUnspecified => "unspecified",
    }
}

fn residency_str(i: i32) -> &'static str {
    use poolproto::ResidencyProto as P;
    match P::try_from(i).unwrap_or(P::ResidencyUnspecified) {
        P::ResidencyResident => "resident",
        P::ResidencyEvictable => "evictable",
        P::ResidencyPagedOut => "paged_out",
        P::ResidencyNotServed => "not_served",
        P::ResidencyUnspecified => "unspecified",
    }
}

fn sovereignty_str(i: i32) -> &'static str {
    use poolproto::SovereigntyClassProto as P;
    match P::try_from(i).unwrap_or(P::SovereigntyClassUnspecified) {
        P::SovereigntyClassLocal => "local",
        P::SovereigntyClassHostedTrusted => "hosted_trusted",
        P::SovereigntyClassHostedAggregator => "hosted_aggregator",
        P::SovereigntyClassUnspecified => "unspecified",
    }
}

fn isolation_str(i: i32) -> &'static str {
    use poolproto::TrustClassIsolationProto as P;
    match P::try_from(i).unwrap_or(P::TrustClassIsolationUnspecified) {
        P::TrustClassIsolationShared => "shared",
        P::TrustClassIsolationPartitioned => "partitioned",
        P::TrustClassIsolationUnspecified => "unspecified",
    }
}

fn management_str(i: i32) -> &'static str {
    use poolproto::BackendManagementProto as P;
    match P::try_from(i).unwrap_or(P::BackendManagementUnspecified) {
        P::BackendManagementExternal => "external",
        P::BackendManagementManaged => "managed",
        P::BackendManagementUnspecified => "unspecified",
    }
}

fn batch_behavior_str(i: i32) -> &'static str {
    use poolproto::BatchBehaviorProto as P;
    match P::try_from(i).unwrap_or(P::BatchBehaviorUnspecified) {
        P::BatchBehaviorRewardsBatch => "rewards_batch",
        P::BatchBehaviorNeutral => "neutral",
        P::BatchBehaviorPenaltyOnBatch => "penalty_on_batch",
        P::BatchBehaviorUnspecified => "unspecified",
    }
}

fn capability_class_str(i: i32) -> &'static str {
    use poolproto::CapabilityClassProto as P;
    match P::try_from(i).unwrap_or(P::CapabilityClassUnspecified) {
        P::CapabilityClassSmall => "small",
        P::CapabilityClassMid => "mid",
        P::CapabilityClassLarge => "large",
        P::CapabilityClassFrontier => "frontier",
        P::CapabilityClassUnspecified => "unspecified",
    }
}

fn modality_str(i: i32) -> &'static str {
    use poolproto::ModalityProto as P;
    match P::try_from(i).unwrap_or(P::ModalityUnspecified) {
        P::ModalityText => "text",
        P::ModalityVision => "vision",
        P::ModalityAudio => "audio",
        P::ModalityUnspecified => "unspecified",
    }
}

// -----------------------------------------------------------------------------
// Descriptor -> JSON renderers
// -----------------------------------------------------------------------------

fn opt_u64_json(v: u64) -> Value {
    if v == 0 { Value::Null } else { Value::from(v) }
}

fn opt_u32_json(v: u32) -> Value {
    if v == 0 { Value::Null } else { Value::from(v) }
}

fn concurrency_profile_to_json(p: &Option<poolproto::ConcurrencyProfileProto>) -> Value {
    use poolproto::concurrency_profile_proto::Profile as P;
    match p.as_ref().and_then(|x| x.profile.as_ref()) {
        Some(P::ConcurrentOk(_)) => json!("concurrent_ok"),
        Some(P::SerializesWithQueue(q)) => json!({ "serializes_with_queue": q.depth }),
        Some(P::SerializesStrict(_)) => json!("serializes_strict"),
        None => Value::Null,
    }
}

fn backend_instance_to_json(b: &poolproto::BackendInstanceProto) -> Value {
    json!({
        "id": b.id,
        "node": b.node,
        "kind": backend_kind_str(b.kind),
        "paging_policy": paging_policy_str(b.paging_policy),
        "endpoint_url": b.endpoint_url,
        "memory_ceiling_bytes": opt_u64_json(b.memory_ceiling_bytes),
        "concurrency_budget": b.concurrency_budget,
        "concurrency_profile": concurrency_profile_to_json(&b.concurrency_profile),
        "batch_behavior": batch_behavior_str(b.batch_behavior),
        "sovereignty_default": sovereignty_str(b.sovereignty_default),
        "trust_class_isolation": isolation_str(b.trust_class_isolation),
        "backend_management": management_str(b.backend_management),
        "reachability": reachability_str(b.reachability),
        "last_probed_at": opt_string(&b.last_probed_at),
        "backend_version": opt_string(&b.backend_version),
        "credential": opt_string(&b.credential),
        "model_filter": b.model_filter,
    })
}

fn backend_instance_summary_json(b: &poolproto::BackendInstanceProto) -> Value {
    json!({
        "id": b.id,
        "kind": backend_kind_str(b.kind),
        "paging_policy": paging_policy_str(b.paging_policy),
        "reachability": reachability_str(b.reachability),
        "endpoint_url": b.endpoint_url,
    })
}

fn pool_to_json(p: &poolproto::PoolProto) -> Value {
    json!({
        "id": p.id,
        "backend_instance": p.backend_instance,
        "node": p.node,
        "model_variant_id": p.model_variant_id,
        "serving_variant": opt_string(&p.serving_variant),
        "model_facts": p.model_facts.as_ref().map(model_facts_to_json).unwrap_or(Value::Null),
        "acceleration": p.acceleration.as_ref().map(acceleration_to_json).unwrap_or(Value::Null),
        "cost_vector": p.cost_vector.as_ref().map(cost_vector_to_json).unwrap_or(Value::Null),
        "residency": residency_str(p.residency),
        "effective_throughput": p.effective_throughput.as_ref().map(throughput_to_json).unwrap_or(Value::Null),
        "enabled": p.enabled,
        "last_probed_at": opt_string(&p.last_probed_at),
    })
}

fn pool_summary_json(p: &poolproto::PoolProto) -> Value {
    json!({
        "id": p.id,
        "model_variant_id": p.model_variant_id,
        "serving_variant": opt_string(&p.serving_variant),
        "residency": residency_str(p.residency),
        "enabled": p.enabled,
        "backend_instance": p.backend_instance,
    })
}

fn model_facts_to_json(m: &poolproto::ModelFactsProto) -> Value {
    json!({
        "total_params": opt_u64_json(m.total_params),
        "active_params": opt_u64_json(m.active_params),
        "context_window": opt_u32_json(m.context_window),
        "modality": m.modality.iter().map(|x| modality_str(*x)).collect::<Vec<_>>(),
        "quantization": opt_string(&m.quantization),
        "mtp_capable": m.mtp_capable,
        "family": opt_string(&m.family),
        "size_bytes": opt_u64_json(m.size_bytes),
    })
}

fn acceleration_to_json(a: &poolproto::AccelerationProto) -> Value {
    json!({
        "mtp_active": a.mtp_active,
        "draft_model": opt_string(&a.draft_model),
    })
}

fn cost_vector_to_json(c: &poolproto::CostVectorProto) -> Value {
    json!({
        "input_usd_per_mtok": c.input_usd_per_mtok,
        "output_usd_per_mtok": c.output_usd_per_mtok,
        "free_tier_quota_tok": opt_u64_json(c.free_tier_quota_tok),
    })
}

fn throughput_to_json(t: &poolproto::ThroughputSampleProto) -> Value {
    json!({
        "tok_per_s": t.tok_per_s,
        "measured_at_concurrency": t.measured_at_concurrency,
    })
}

// =============================================================================
// Harness-recipe dispatch (v1.0/phase-4 milestone 4.6)
// =============================================================================
//
// Every recipe RPC is `RecipeManage`-gated. Like the pool commands, each
// invocation auto-discovers this session's `recipe_manage` cap at dispatch
// time (a cap id from an earlier invocation is bound to that session and would
// be rejected here). `recipe register` builds the built-in Claude Code default
// descriptor client-side; the daemon assigns the server id.

async fn recipe_manage_cap(conn: &mut Connection) -> anyhow::Result<String> {
    let frame = proto::ClientFrame {
        request_id: 79,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send ListCapabilities (recipe_manage discovery)")?;
    let resp = recv_or_eof(conn, "ListCapabilities").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListCapabilities(r)) => r
            .capabilities
            .iter()
            .find(|c| c.grant_kind == "recipe_manage" && !c.revoked)
            .map(|c| c.id.clone())
            .ok_or_else(|| {
                anyhow!("no recipe_manage capability in this session (are you the owner?)")
            }),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListCapabilities: {other:?}"
        )),
    }
}

async fn recipe_dispatch(conn: &mut Connection, cmd: &cli::RecipeCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::RecipeCommand::Register {
            name,
            base_url,
            model,
            credential,
        } => {
            recipe_register(
                conn,
                name,
                base_url.as_deref(),
                model.as_deref(),
                credential.as_deref(),
            )
            .await
        }
        cli::RecipeCommand::Remove { recipe_id } => recipe_remove(conn, recipe_id).await,
        cli::RecipeCommand::List { include_disabled } => recipe_list(conn, *include_disabled).await,
        cli::RecipeCommand::Get { recipe_id } => recipe_get(conn, recipe_id).await,
        cli::RecipeCommand::Policy { recipe_id } => recipe_policy(conn, recipe_id).await,
        cli::RecipeCommand::Launch {
            recipe_id,
            project,
            work,
            submit_async,
        } => recipe_launch(conn, recipe_id, project, work.as_deref(), *submit_async).await,
    }
}

async fn recipe_register(
    conn: &mut Connection,
    name: &str,
    base_url: Option<&str>,
    model: Option<&str>,
    credential: Option<&str>,
) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    // The built-in Claude Code descriptor as an operator variant (base-url
    // override + derived egress destination, model pin, credential slot).
    // The daemon ignores the descriptor's id and assigns a server-side one.
    let credential_id = credential
        .map(|c| {
            c.parse::<uuid::Uuid>()
                .map(proxenos_recipes::CredentialId)
                .map_err(|e| anyhow!("--credential must be a credential UUID: {e}"))
        })
        .transpose()?;
    let recipe = proxenos_recipes::claude_code_variant(name, base_url, model, credential_id)
        .map_err(|e| anyhow!("could not build the recipe variant: {e}"))?;
    let recipe = proxenos_recipes::codec::recipe_to_proto(&recipe);
    let frame = proto::ClientFrame {
        request_id: 80,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id,
                recipe: Some(recipe),
            },
        )),
    };
    conn.send(&frame).await.context("send RegisterRecipe")?;
    let resp = recv_or_eof(conn, "RegisterRecipe").await?;
    let recipe_id = match resp.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        Some(proto::server_frame::Body::Error(e)) => return Err(server_error(&e)),
        other => return Err(anyhow!("unexpected response to RegisterRecipe: {other:?}")),
    };
    // Follow up with a get so the output shows the realized descriptor under
    // its server-assigned id (the register response carries only the id).
    match recipe_get(conn, &recipe_id).await? {
        Value::Null => Ok(json!({ "recipe_id": recipe_id })),
        descriptor => Ok(descriptor),
    }
}

async fn recipe_remove(conn: &mut Connection, recipe_id: &str) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 81,
        body: Some(proto::client_frame::Body::RemoveRecipe(
            proto::RemoveRecipeRequest {
                capability_id,
                recipe_id: recipe_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send RemoveRecipe")?;
    let resp = recv_or_eof(conn, "RemoveRecipe").await?;
    match resp.body {
        Some(proto::server_frame::Body::RemoveRecipe(_)) => Ok(json!({ "ok": true })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to RemoveRecipe: {other:?}")),
    }
}

async fn recipe_list(conn: &mut Connection, include_disabled: bool) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 82,
        body: Some(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id,
                include_disabled,
            },
        )),
    };
    conn.send(&frame).await.context("send ListRecipes")?;
    let resp = recv_or_eof(conn, "ListRecipes").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListRecipes(r)) => Ok(Value::Array(
            r.recipes.iter().map(recipe_summary_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to ListRecipes: {other:?}")),
    }
}

async fn recipe_get(conn: &mut Connection, recipe_id: &str) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 83,
        body: Some(proto::client_frame::Body::GetRecipe(
            proto::GetRecipeRequest {
                capability_id,
                recipe_id: recipe_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send GetRecipe")?;
    let resp = recv_or_eof(conn, "GetRecipe").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetRecipe(r)) => Ok(r
            .recipe
            .as_ref()
            .map(recipe_summary_json)
            .unwrap_or(Value::Null)),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to GetRecipe: {other:?}")),
    }
}

async fn recipe_policy(conn: &mut Connection, recipe_id: &str) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 60,
        body: Some(proto::client_frame::Body::GetNetworkPolicyForRecipe(
            proto::GetNetworkPolicyForRecipeRequest {
                recipe_id: recipe_id.to_string(),
                capability_id,
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send GetNetworkPolicyForRecipe")?;
    let resp = recv_or_eof(conn, "GetNetworkPolicyForRecipe").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetNetworkPolicyForRecipe(r)) => Ok(r
            .policy
            .as_ref()
            .map(network_policy_json)
            .unwrap_or(Value::Null)),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to GetNetworkPolicyForRecipe: {other:?}"
        )),
    }
}

async fn recipe_launch(
    conn: &mut Connection,
    recipe_id: &str,
    project: &str,
    work: Option<&str>,
    submit_async: bool,
) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let mut mounts = vec![proto::RecipeLaunchMount {
        role: recipesproto::MountRoleProto::MountRoleProject as i32,
        host_path: project.to_string(),
    }];
    if let Some(w) = work {
        mounts.push(proto::RecipeLaunchMount {
            role: recipesproto::MountRoleProto::MountRoleWork as i32,
            host_path: w.to_string(),
        });
    }
    let request = proto::LaunchRecipeRequest {
        capability_id,
        recipe_id: recipe_id.to_string(),
        mounts,
    };
    if submit_async {
        let frame = proto::ClientFrame {
            request_id: 92,
            body: Some(proto::client_frame::Body::SubmitLaunchRecipe(
                proto::SubmitLaunchRecipeRequest {
                    request: Some(request),
                },
            )),
        };
        conn.send(&frame).await.context("send SubmitLaunchRecipe")?;
        let resp = recv_or_eof(conn, "SubmitLaunchRecipe").await?;
        return match resp.body {
            Some(proto::server_frame::Body::SubmitLaunchRecipe(r)) => Ok(json!({
                "job_id": r.job_id,
                "kind": "recipe_launch",
            })),
            Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
            other => Err(anyhow!(
                "unexpected response to SubmitLaunchRecipe: {other:?}"
            )),
        };
    }
    let frame = proto::ClientFrame {
        request_id: 84,
        body: Some(proto::client_frame::Body::LaunchRecipe(request)),
    };
    conn.send(&frame).await.context("send LaunchRecipe")?;
    let resp = recv_or_eof(conn, "LaunchRecipe").await?;
    match resp.body {
        Some(proto::server_frame::Body::LaunchRecipe(r)) => launch_response_to_json(&r),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to LaunchRecipe: {other:?}")),
    }
}

/// The LaunchRecipeResponse JSON shape, shared by the sync door and a
/// completed `recipe_launch` job's decoded result.
fn launch_response_to_json(r: &proto::LaunchRecipeResponse) -> anyhow::Result<Value> {
    let setup_report = if r.setup_report_payload.is_empty() {
        Value::Null
    } else {
        let report = sbx::ExecutionReportProto::decode(r.setup_report_payload.as_slice())
            .context("decode setup-command ExecutionReport")?;
        execution_report_to_json(&report)
    };
    Ok(json!({
        "sandbox_id": r.sandbox_id,
        "kind": r.kind,
        "effective_cpu_millicores": r.effective_cpu_millicores,
        "lifecycle_capability_id": r.lifecycle_capability_id,
        "network_policy_capability_id": r.network_policy_capability_id,
        "exec_capability_id": r.exec_capability_id,
        "entrypoint": r.entrypoint,
        "setup_report": setup_report,
    }))
}

// =============================================================================
// v1.0/8.2: async-job dispatch (status / list)
// =============================================================================

async fn job_dispatch(conn: &mut Connection, cmd: &cli::JobCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::JobCommand::Status { job_id } => job_status(conn, job_id).await,
        cli::JobCommand::List => job_list(conn).await,
    }
}

async fn job_status(conn: &mut Connection, job_id: &str) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 94,
        body: Some(proto::client_frame::Body::JobStatus(
            proto::JobStatusRequest {
                job_id: job_id.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send JobStatus")?;
    let resp = recv_or_eof(conn, "JobStatus").await?;
    match resp.body {
        Some(proto::server_frame::Body::JobStatus(r)) => {
            let job = r.job.ok_or_else(|| anyhow!("JobStatus carried no job"))?;
            job_to_json(&job)
        }
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to JobStatus: {other:?}")),
    }
}

async fn job_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 95,
        body: Some(proto::client_frame::Body::JobList(proto::JobListRequest {})),
    };
    conn.send(&frame).await.context("send JobList")?;
    let resp = recv_or_eof(conn, "JobList").await?;
    match resp.body {
        Some(proto::server_frame::Body::JobList(r)) => {
            let jobs: Vec<Value> = r
                .jobs
                .iter()
                .map(job_to_json)
                .collect::<anyhow::Result<_>>()?;
            Ok(json!({ "jobs": jobs }))
        }
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to JobList: {other:?}")),
    }
}

/// Render a JobProto, decoding a completed job's result_payload with
/// the sync response codec for its kind (one codec, both doors).
fn job_to_json(job: &proto::JobProto) -> anyhow::Result<Value> {
    let result = if job.result_payload.is_empty() {
        Value::Null
    } else {
        match job.kind.as_str() {
            "recipe_launch" => {
                let r = proto::LaunchRecipeResponse::decode(job.result_payload.as_slice())
                    .context("decode LaunchRecipeResponse job result")?;
                launch_response_to_json(&r)?
            }
            "pool_calibrate" => {
                let r = proto::CalibratePoolResponse::decode(job.result_payload.as_slice())
                    .context("decode CalibratePoolResponse job result")?;
                json!({ "throughput": r.sample.as_ref().map(throughput_to_json) })
            }
            other => json!({ "undecoded_kind": other }),
        }
    };
    Ok(json!({
        "id": job.id,
        "kind": job.kind,
        "state": job.state,
        "submitted_at": job.submitted_at,
        "finished_at": if job.finished_at.is_empty() { Value::Null } else { Value::String(job.finished_at.clone()) },
        "result": result,
        "error_code": if job.error_code.is_empty() { Value::Null } else { Value::String(job.error_code.clone()) },
        "error_message": if job.error_message.is_empty() { Value::Null } else { Value::String(job.error_message.clone()) },
    }))
}

fn recipe_summary_json(r: &recipesproto::HarnessRecipeProto) -> Value {
    let endpoint = r.endpoint_config.as_ref().map(|e| {
        json!({
            "base_url": e.base_url,
            "api_flavor": recipe_api_flavor_str(e.api_flavor),
            "model_override": if e.model_override.is_empty() {
                Value::Null
            } else {
                Value::from(e.model_override.clone())
            },
        })
    });
    json!({
        "id": r.id,
        "name": r.name,
        "recipe_version": r.recipe_version,
        "enabled": r.enabled,
        "lifetime": recipe_lifetime_str(r.lifetime),
        "entrypoint": r.entrypoint,
        "setup_command": r.setup_command.as_ref().map(|s| Value::from(s.argv.clone())),
        "mounts": r
            .mount_spec
            .iter()
            .map(|m| {
                json!({
                    "role": recipe_mount_role_str(m.role),
                    "guest_path": m.guest_path,
                    "read_write": m.read_write,
                })
            })
            .collect::<Vec<_>>(),
        "endpoint": endpoint,
        // Handle REFS only — a credential id + target env var; a recipe row
        // (and so this dump) never holds key material.
        "credential_handles": r
            .credential_handles
            .iter()
            .map(|h| {
                json!({
                    "credential_id": h.credential_id,
                    "env_name": h.env_name,
                })
            })
            .collect::<Vec<_>>(),
        "network_policy": r.network_policy.as_ref().map(network_policy_json),
    })
}

fn network_policy_json(p: &cap_proto::NetworkPolicyProto) -> Value {
    use cap_proto::allowed_destination_proto::HostPattern;
    let destinations = p
        .allowed_destinations
        .iter()
        .map(|d| {
            let host = match &d.host_pattern {
                Some(HostPattern::Exact(h)) => h.clone(),
                Some(HostPattern::SubdomainGlob(h)) => format!("*.{h}"),
                None => String::new(),
            };
            json!({ "host": host, "ports": d.ports })
        })
        .collect::<Vec<_>>();
    json!({
        "allowed_destinations": destinations,
        "allow_http": p.allow_http,
        "mitm_enabled": p.mitm_enabled,
    })
}

fn recipe_lifetime_str(v: i32) -> &'static str {
    match recipesproto::LifetimeProto::try_from(v) {
        Ok(recipesproto::LifetimeProto::LifetimeSession) => "session",
        Ok(recipesproto::LifetimeProto::LifetimeOneShot) => "one_shot",
        _ => "unspecified",
    }
}

fn recipe_api_flavor_str(v: i32) -> &'static str {
    match recipesproto::ApiFlavorProto::try_from(v) {
        Ok(recipesproto::ApiFlavorProto::ApiFlavorAnthropic) => "anthropic",
        Ok(recipesproto::ApiFlavorProto::ApiFlavorOpenaiCompatible) => "openai_compatible",
        _ => "unspecified",
    }
}

fn recipe_mount_role_str(v: i32) -> &'static str {
    match recipesproto::MountRoleProto::try_from(v) {
        Ok(recipesproto::MountRoleProto::MountRoleProject) => "project",
        Ok(recipesproto::MountRoleProto::MountRoleWork) => "work",
        _ => "unspecified",
    }
}

// =============================================================================
// Routing dispatch (v1.0/phase-6 milestone 6.3)
// =============================================================================
//
// `route` (dry-run) + `route-alias` CRUD. Every RPC is PoolManage-gated; each
// auto-discovers the session's pool_manage cap (the pool/recipe precedent).
// Request ids mirror the proto tags (85, 87-90).

async fn route_dry_run(
    conn: &mut Connection,
    target: &str,
    allow_hosted: bool,
    min_context: Option<u32>,
    modality: Option<cli::ModalityArg>,
    policy: Option<cli::PresetArg>,
) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 85,
        body: Some(proto::client_frame::Body::RouteDryRun(
            proto::RouteDryRunRequest {
                capability_id,
                target: target.to_string(),
                allow_hosted,
                // 0 = unstated (the Option-sentinel the daemon decodes back).
                min_context: min_context.unwrap_or(0),
                required_modality: modality.map(modality_arg_to_i32).unwrap_or(0),
                policy_override: policy.map(preset_arg_to_i32).unwrap_or(0),
            },
        )),
    };
    conn.send(&frame).await.context("send RouteDryRun")?;
    let resp = recv_or_eof(conn, "RouteDryRun").await?;
    match resp.body {
        Some(proto::server_frame::Body::RouteDryRun(r)) => Ok(route_outcome_json(&r)),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to RouteDryRun: {other:?}")),
    }
}

async fn route_alias_dispatch(
    conn: &mut Connection,
    cmd: &cli::RouteAliasCommand,
) -> anyhow::Result<Value> {
    match cmd {
        cli::RouteAliasCommand::Set {
            name,
            class,
            model,
            policy,
            allow_hosted,
        } => route_alias_set(conn, name, *class, model.as_deref(), *policy, *allow_hosted).await,
        cli::RouteAliasCommand::Remove { name } => route_alias_remove(conn, name).await,
        cli::RouteAliasCommand::List => route_alias_list(conn).await,
        cli::RouteAliasCommand::Get { name } => route_alias_get(conn, name).await,
    }
}

async fn route_alias_set(
    conn: &mut Connection,
    name: &str,
    class: Option<cli::ClassArg>,
    model: Option<&str>,
    policy: Option<cli::PresetArg>,
    allow_hosted: bool,
) -> anyhow::Result<Value> {
    // Exactly one of --class / --model. clap's `conflicts_with` rejects BOTH;
    // we reject NEITHER here. Target travels as (kind, value) strings.
    let (target_kind, target_value) = match (class, model) {
        (Some(c), None) => ("class".to_string(), class_arg_str(c).to_string()),
        (None, Some(m)) => ("model".to_string(), m.to_string()),
        (None, None) => {
            return Err(anyhow!(
                "route-alias set requires exactly one of --class or --model"
            ));
        }
        (Some(_), Some(_)) => unreachable!("clap conflicts_with rejects --class + --model"),
    };
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 87,
        body: Some(proto::client_frame::Body::SetRouteAlias(
            proto::SetRouteAliasRequest {
                capability_id,
                alias: Some(routingproto::RouteAliasProto {
                    name: name.to_string(),
                    target_kind,
                    target_value,
                    // 0 = UNSPECIFIED = no per-alias policy.
                    policy: policy.map(preset_arg_to_i32).unwrap_or(0),
                    allow_hosted,
                }),
            },
        )),
    };
    conn.send(&frame).await.context("send SetRouteAlias")?;
    let resp = recv_or_eof(conn, "SetRouteAlias").await?;
    match resp.body {
        Some(proto::server_frame::Body::SetRouteAlias(_)) => Ok(json!({ "ok": true })),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to SetRouteAlias: {other:?}")),
    }
}

async fn route_alias_remove(conn: &mut Connection, name: &str) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 88,
        body: Some(proto::client_frame::Body::RemoveRouteAlias(
            proto::RemoveRouteAliasRequest {
                capability_id,
                name: name.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send RemoveRouteAlias")?;
    let resp = recv_or_eof(conn, "RemoveRouteAlias").await?;
    match resp.body {
        Some(proto::server_frame::Body::RemoveRouteAlias(r)) => {
            Ok(json!({ "ok": true, "existed": r.existed }))
        }
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to RemoveRouteAlias: {other:?}"
        )),
    }
}

async fn route_alias_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 89,
        body: Some(proto::client_frame::Body::ListRouteAliases(
            proto::ListRouteAliasesRequest { capability_id },
        )),
    };
    conn.send(&frame).await.context("send ListRouteAliases")?;
    let resp = recv_or_eof(conn, "ListRouteAliases").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListRouteAliases(r)) => Ok(Value::Array(
            r.aliases.iter().map(route_alias_json).collect(),
        )),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListRouteAliases: {other:?}"
        )),
    }
}

async fn route_alias_get(conn: &mut Connection, name: &str) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 90,
        body: Some(proto::client_frame::Body::GetRouteAlias(
            proto::GetRouteAliasRequest {
                capability_id,
                name: name.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send GetRouteAlias")?;
    let resp = recv_or_eof(conn, "GetRouteAlias").await?;
    match resp.body {
        Some(proto::server_frame::Body::GetRouteAlias(r)) => Ok(match (r.present, &r.alias) {
            (true, Some(a)) => route_alias_json(a),
            _ => Value::Null,
        }),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to GetRouteAlias: {other:?}")),
    }
}

// --- routing render + input helpers ---

fn route_outcome_json(resp: &proto::RouteDryRunResponse) -> Value {
    use proto::route_dry_run_response::Outcome;
    match &resp.outcome {
        Some(Outcome::Decided(d)) => json!({
            "outcome": "decided",
            "resolution": d.resolution.as_ref().map(resolution_json),
            "preset": preset_str(d.preset),
            "chain": d.chain.iter().map(route_candidate_json).collect::<Vec<_>>(),
        }),
        Some(Outcome::NoEligible(n)) => json!({
            "outcome": "no_eligible",
            "resolution": n.resolution.as_ref().map(resolution_json),
            "preset": preset_str(n.preset),
            "near_misses": n.near_misses.iter().map(near_miss_json).collect::<Vec<_>>(),
        }),
        Some(Outcome::Unresolved(u)) => json!({
            "outcome": "unresolved",
            "target": u.target,
        }),
        None => json!({ "outcome": "unknown" }),
    }
}

fn resolution_json(r: &routingproto::ResolutionProto) -> Value {
    json!({ "kind": r.kind, "value": r.value })
}

fn route_explanation_json(e: &routingproto::RouteExplanationProto) -> Value {
    json!({
        "residency": e.residency,
        "locality": e.locality,
        "cost": e.cost,
        "throughput": e.throughput,
        "headroom": e.headroom,
        "capability": e.capability,
        "total": e.total,
    })
}

fn route_candidate_json(c: &routingproto::RouteCandidateProto) -> Value {
    json!({
        "pool_id": c.pool_id,
        "score": c.score,
        "explanation": c.explanation.as_ref().map(route_explanation_json),
    })
}

fn near_miss_json(m: &routingproto::NearMissProto) -> Value {
    json!({
        "pool_id": m.pool_id,
        "eliminated_by": filter_stage_str(m.eliminated_by),
    })
}

fn route_alias_json(a: &routingproto::RouteAliasProto) -> Value {
    json!({
        "name": a.name,
        "target": { "kind": a.target_kind, "value": a.target_value },
        // null = no per-alias policy (request/daemon default applies).
        "policy": preset_str(a.policy),
        "allow_hosted": a.allow_hosted,
    })
}

fn modality_arg_to_i32(m: cli::ModalityArg) -> i32 {
    use poolproto::ModalityProto as P;
    (match m {
        cli::ModalityArg::Text => P::ModalityText,
        cli::ModalityArg::Vision => P::ModalityVision,
        cli::ModalityArg::Audio => P::ModalityAudio,
    }) as i32
}

fn preset_arg_to_i32(p: cli::PresetArg) -> i32 {
    use routingproto::PolicyPresetProto as P;
    (match p {
        cli::PresetArg::PreferLocal => P::PolicyPresetPreferLocal,
        cli::PresetArg::PreferFastest => P::PolicyPresetPreferFastest,
        cli::PresetArg::PreferCheapest => P::PolicyPresetPreferCheapest,
        cli::PresetArg::PreferLargestModel => P::PolicyPresetPreferLargestModel,
    }) as i32
}

/// A `ClassArg` → its `capability_class_str` discriminant (the alias `class`
/// target value). Reuses the existing input + output class helpers.
fn class_arg_str(c: cli::ClassArg) -> &'static str {
    capability_class_str(class_to_i32(c))
}

/// A routing `PolicyPresetProto` i32 → its `policy_preset_str` discriminant, or
/// `None` for `UNSPECIFIED` (rendered as JSON null — "no preset named").
fn preset_str(i: i32) -> Option<&'static str> {
    use routingproto::PolicyPresetProto as P;
    match P::try_from(i).unwrap_or(P::PolicyPresetUnspecified) {
        P::PolicyPresetUnspecified => None,
        P::PolicyPresetPreferLocal => Some("prefer_local"),
        P::PolicyPresetPreferFastest => Some("prefer_fastest"),
        P::PolicyPresetPreferCheapest => Some("prefer_cheapest"),
        P::PolicyPresetPreferLargestModel => Some("prefer_largest_model"),
    }
}

/// A `FilterStageProto` i32 → its discriminant string (near-miss rendering).
fn filter_stage_str(i: i32) -> &'static str {
    use routingproto::FilterStageProto as P;
    match P::try_from(i).unwrap_or(P::FilterStageUnspecified) {
        P::FilterStageTargetMatch => "target_match",
        P::FilterStageFlavor => "flavor",
        P::FilterStageContextWindow => "context_window",
        P::FilterStageModality => "modality",
        P::FilterStageHostedGate => "hosted_gate",
        P::FilterStageUnspecified => "unspecified",
    }
}

#[cfg(test)]
mod pool_discriminant_tests {
    //! The client renders pool enums at the proto layer, so it carries its own
    //! `*_str(i32)` copy of the append-only discriminant strings rather than
    //! depending on `proxenos-pools`. Those strings are locked there (with their
    //! own round-trip tripwires), so the residual risk is a typo in *this* crate's
    //! copy. These golden tests pin each rendered string and prove the CLI
    //! `ValueEnum` → proto-i32 → string path is self-consistent, so a register
    //! flag and the descriptor it reads back name the same thing. Adding a
    //! `ValueEnum` variant makes the matching arm non-exhaustive → compile error,
    //! forcing the golden to be updated in lockstep with the input mapper.

    use super::*;
    use clap::ValueEnum;

    /// Each CLI `ValueEnum` variant round-trips input-map → render to its expected
    /// append-only discriminant (the string the daemon stores/audits).
    #[test]
    fn cli_value_enums_round_trip_to_discriminants() {
        for v in cli::BackendKindArg::value_variants() {
            let expected = match v {
                cli::BackendKindArg::Mlx => "mlx",
                cli::BackendKindArg::Lemonade => "lemonade",
                cli::BackendKindArg::Vllm => "vllm",
                cli::BackendKindArg::OpenaiCompatible => "openai_compatible",
                cli::BackendKindArg::Anthropic => "anthropic",
                cli::BackendKindArg::Openai => "openai",
                cli::BackendKindArg::Google => "google",
            };
            assert_eq!(backend_kind_str(backend_kind_to_i32(*v)), expected);
        }
        for v in cli::PagingPolicyArg::value_variants() {
            let expected = match v {
                cli::PagingPolicyArg::Pinned => "pinned",
                cli::PagingPolicyArg::DemandPaged => "demand_paged",
                cli::PagingPolicyArg::Fronted => "fronted",
                cli::PagingPolicyArg::Hosted => "hosted",
            };
            assert_eq!(paging_policy_str(paging_policy_to_i32(*v)), expected);
        }
        for v in cli::ClassArg::value_variants() {
            let expected = match v {
                cli::ClassArg::Small => "small",
                cli::ClassArg::Mid => "mid",
                cli::ClassArg::Large => "large",
                cli::ClassArg::Frontier => "frontier",
            };
            assert_eq!(capability_class_str(class_to_i32(*v)), expected);
        }
        for v in cli::SovereigntyArg::value_variants() {
            let expected = match v {
                cli::SovereigntyArg::Local => "local",
                cli::SovereigntyArg::HostedTrusted => "hosted_trusted",
                cli::SovereigntyArg::HostedAggregator => "hosted_aggregator",
            };
            assert_eq!(sovereignty_str(sovereignty_to_i32(*v)), expected);
        }
        for v in cli::IsolationArg::value_variants() {
            let expected = match v {
                cli::IsolationArg::Shared => "shared",
                cli::IsolationArg::Partitioned => "partitioned",
            };
            assert_eq!(isolation_str(isolation_to_i32(*v)), expected);
        }
        for v in cli::ManagementArg::value_variants() {
            let expected = match v {
                cli::ManagementArg::External => "external",
                cli::ManagementArg::Managed => "managed",
            };
            assert_eq!(management_str(management_to_i32(*v)), expected);
        }
        for v in cli::BatchBehaviorArg::value_variants() {
            let expected = match v {
                cli::BatchBehaviorArg::RewardsBatch => "rewards_batch",
                cli::BatchBehaviorArg::Neutral => "neutral",
                cli::BatchBehaviorArg::PenaltyOnBatch => "penalty_on_batch",
            };
            assert_eq!(batch_behavior_str(batch_behavior_to_i32(*v)), expected);
        }
    }

    /// The probe-written, output-only enums (no CLI input) — pin each proto value
    /// to its expected discriminant directly.
    #[test]
    fn output_only_enums_render_to_discriminants() {
        use poolproto::ModalityProto as Md;
        use poolproto::ReachabilityProto as Re;
        use poolproto::ResidencyProto as Rs;

        assert_eq!(
            reachability_str(Re::ReachabilityReachable as i32),
            "reachable"
        );
        assert_eq!(
            reachability_str(Re::ReachabilityUnreachable as i32),
            "unreachable"
        );

        assert_eq!(residency_str(Rs::ResidencyResident as i32), "resident");
        assert_eq!(residency_str(Rs::ResidencyEvictable as i32), "evictable");
        assert_eq!(residency_str(Rs::ResidencyPagedOut as i32), "paged_out");
        assert_eq!(residency_str(Rs::ResidencyNotServed as i32), "not_served");

        assert_eq!(modality_str(Md::ModalityText as i32), "text");
        assert_eq!(modality_str(Md::ModalityVision as i32), "vision");
        assert_eq!(modality_str(Md::ModalityAudio as i32), "audio");
    }
}
