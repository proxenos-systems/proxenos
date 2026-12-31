// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos test-client binary.
//!
//! A small CLI that opens a session against a running daemon, performs one
//! operation, and prints the response as JSON. Each subcommand is
//! self-contained: it opens its own session, executes the operation, and
//! closes the session before exit. Useful as a manual smoke-test tool and
//! as a worked example of the IPC frame protocol.

#[cfg(unix)]
mod attach_filter;
#[cfg(unix)]
mod attach_raw;
#[cfg(unix)]
mod attach_relay;
#[cfg(unix)]
mod attach_tty;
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
#[cfg(unix)]
use std::path::PathBuf;

/// Not `#[tokio::main]` itself: that builds the runtime before `main`'s first line.
fn main() -> anyhow::Result<std::process::ExitCode> {
    // First: before anything loads a DLL by its name (owed release-readiness/t9/168).
    #[cfg(windows)]
    proxenos_ipc::load_dlls_from_system_dir_only()
        .context("limit DLL loading to the Windows system folder")?;
    run()
}

#[tokio::main(flavor = "current_thread")]
async fn run() -> anyhow::Result<std::process::ExitCode> {
    let args = cli::Args::parse();
    refuse_raw_attach_on_terminal(&args.command)?;
    // The daemon listens on a UDS on Unix (discovered via state-dir/socket) and a
    // named pipe on Windows (well-known name; no on-disk discovery file).
    #[cfg(unix)]
    let mut conn = {
        let socket_path = resolve_socket_path(&args)?;
        Connection::connect(&socket_path)
            .await
            .with_context(|| format!("connect to daemon at {}", socket_path.display()))?
    };
    #[cfg(windows)]
    let mut conn = {
        let pipe_name = resolve_pipe_name(&args);
        Connection::connect_pipe(&pipe_name)
            .await
            .with_context(|| format!("connect to daemon pipe {pipe_name}"))?
    };

    let open_resp = open_session(&mut conn).await?;
    let mut cut_short = false;
    let result: Value = match &args.command {
        cli::Command::OpenSession => open_session_to_json(&open_resp),
        cli::Command::GetIdentity => get_identity(&mut conn).await?,
        cli::Command::QueryAudit { since, limit, kind } => {
            let answer = query_audit(&mut conn, *since, *limit, kind).await?;
            if let Some(hint) = more_hint(&answer) {
                eprintln!("{hint}");
            }
            cut_short = ended_before_the_limit(&answer, *limit);
            Value::Array(answer.entries.iter().map(audit_entry_to_json).collect())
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
        cli::Command::Peer(cmd) => peer_dispatch(&mut conn, cmd).await?,
        cli::Command::Fleet(cmd) => fleet_dispatch(&mut conn, cmd).await?,
    };
    if owes_close_session(&args.command) {
        let _ = close_session(&mut conn).await;
    }

    let record = serde_json::to_string_pretty(&result)?;
    if record_to_stderr(&args.command) {
        eprintln!("{record}");
    } else {
        println!("{record}");
    }
    if cut_short {
        return Ok(std::process::ExitCode::from(CUT_SHORT_STATUS));
    }
    // The commands that report a run rather than a value: the exec
    // driver's verdict, and an attach's program status, ride the exit
    // status so a runner can gate on it without parsing stdout (the record
    // is still printed in full).
    if let Some(status) = result.get("exit_status").and_then(Value::as_u64) {
        return Ok(std::process::ExitCode::from(
            u8::try_from(status).unwrap_or(u8::MAX),
        ));
    }
    Ok(if result.get("all_steps_ok") == Some(&Value::Bool(false)) {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    })
}

#[cfg(unix)]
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

/// Resolve the daemon named-pipe name on Windows: the `--pipe` flag, else the
/// well-known `proxenos_ipc::default_pipe_name()` (`\\.\pipe\proxenos`).
#[cfg(windows)]
fn resolve_pipe_name(args: &cli::Args) -> String {
    args.pipe.clone().unwrap_or_else(|| {
        proxenos_ipc::default_pipe_name()
            .to_string_lossy()
            .into_owned()
    })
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

/// `query-audit`'s exit status when the daemon ended the answer before `--limit`
/// rows: the rows on stdout are not all that match, and a script must not take
/// them for all.
const CUT_SHORT_STATUS: u8 = 3;

/// The line for stderr when rows may follow the answer. An older daemon does not
/// say, so it gets the line too.
fn more_hint(answer: &proto::QueryAuditLogResponse) -> Option<String> {
    let last = answer.entries.last()?.sequence;
    (answer.more != Some(false)).then(|| format!("there may be more: go on with --since {last}"))
}

/// Whether the daemon says that rows follow although `limit` was not reached. `0` is
/// the server's own cap, never the caller's wish.
fn ended_before_the_limit(answer: &proto::QueryAuditLogResponse, limit: u32) -> bool {
    answer.more == Some(true) && (limit == 0 || answer.entries.len() < limit as usize)
}

async fn query_audit(
    conn: &mut Connection,
    since: Option<u64>,
    limit: u32,
    kind: &str,
) -> anyhow::Result<proto::QueryAuditLogResponse> {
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
        Some(proto::server_frame::Body::QueryAudit(q)) => Ok(q),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!("unexpected response to QueryAudit: {other:?}")),
    }
}

/// The cross-node audit read (byzantion/3.2, tag 96). Output is
/// origin-tagged: the serving seat's device UUID appears at the top level
/// AND on every entry (origin identity is added at aggregation time, never
/// inside the entries themselves — the Amendment 03 rule made visible).
async fn peer_dispatch(conn: &mut Connection, cmd: &cli::PeerCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::PeerCommand::Audit {
            device,
            since,
            limit,
            kind,
        } => {
            let frame = proto::ClientFrame {
                request_id: 3,
                body: Some(proto::client_frame::Body::QueryPeerAudit(
                    proto::QueryPeerAuditLogRequest {
                        peer_device_uuid: device.clone(),
                        since_sequence: *since,
                        limit: *limit,
                        event_kind_filter: kind.clone(),
                    },
                )),
            };
            conn.send(&frame).await.context("send QueryPeerAudit")?;
            let resp: proto::ServerFrame = recv_or_eof(conn, "QueryPeerAudit").await?;
            match resp.body {
                Some(proto::server_frame::Body::QueryPeerAudit(q)) => Ok(peer_audit_to_json(&q)),
                Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
                other => Err(anyhow!("unexpected response to QueryPeerAudit: {other:?}")),
            }
        }
    }
}

/// `more` is `null` when the serving seat does not say.
fn peer_audit_to_json(q: &proto::QueryPeerAuditLogResponse) -> Value {
    let entries: Vec<Value> = q
        .entries
        .iter()
        .map(|e| {
            let mut v = audit_entry_to_json(e);
            if let Value::Object(map) = &mut v {
                map.insert(
                    "origin_device_uuid".to_string(),
                    Value::String(q.origin_device_uuid.clone()),
                );
            }
            v
        })
        .collect();
    json!({
        "origin_device_uuid": q.origin_device_uuid,
        "entries": entries,
        "more": q.more,
    })
}

/// The fleet-view read (byzantion/4.2, tag 97): THIS seat's RAM view,
/// rendered per peer with presence + staleness. Views/pools counts keep the
/// summary scannable; the pool rows carry the routable facts.
async fn fleet_dispatch(conn: &mut Connection, cmd: &cli::FleetCommand) -> anyhow::Result<Value> {
    match cmd {
        cli::FleetCommand::View => {
            let frame = proto::ClientFrame {
                request_id: 3,
                body: Some(proto::client_frame::Body::QueryFleetView(
                    proto::QueryFleetViewRequest {},
                )),
            };
            conn.send(&frame).await.context("send QueryFleetView")?;
            let resp: proto::ServerFrame = recv_or_eof(conn, "QueryFleetView").await?;
            match resp.body {
                Some(proto::server_frame::Body::QueryFleetView(q)) => {
                    let peers: Vec<Value> = q
                        .peers
                        .iter()
                        .map(|p| {
                            let pools: Vec<Value> = p
                                .pools
                                .iter()
                                .map(|pool| {
                                    json!({
                                        "model_variant_id": pool.model_variant_id,
                                        "node": pool.node,
                                        "backend_instance": pool.backend_instance,
                                        "enabled": pool.enabled,
                                    })
                                })
                                .collect();
                            json!({
                                "device_uuid": p.device_uuid,
                                "present": p.present,
                                "rtt_ms": if p.rtt_ms == 0 { Value::Null } else { json!(p.rtt_ms) },
                                "fetched_at": p.fetched_at,
                                "age_secs": p.age_secs,
                                "views": p.views.len(),
                                "pools": pools,
                            })
                        })
                        .collect();
                    Ok(json!({ "peers": peers }))
                }
                Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
                other => Err(anyhow!("unexpected response to QueryFleetView: {other:?}")),
            }
        }
        cli::FleetCommand::Status => {
            let frame = proto::ClientFrame {
                request_id: 3,
                body: Some(proto::client_frame::Body::QueryMeshStatus(
                    proto::QueryMeshStatusRequest {},
                )),
            };
            conn.send(&frame).await.context("send QueryMeshStatus")?;
            let resp: proto::ServerFrame = recv_or_eof(conn, "QueryMeshStatus").await?;
            match resp.body {
                Some(proto::server_frame::Body::QueryMeshStatus(s)) => Ok(mesh_status_json(&s)),
                Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
                other => Err(anyhow!("unexpected response to QueryMeshStatus: {other:?}")),
            }
        }
    }
}

/// Render the tag-98 report (byzantion/6.1) — the operator's pre-app read
/// and the mesh lane's assertion surface. Endpoint ids render lowercase hex
/// (the supervisor's log convention); empty wire strings render as null so
/// "no transition observed" and "unmeasured" read explicitly.
fn mesh_status_json(s: &proto::QueryMeshStatusResponse) -> Value {
    if !s.enabled {
        return json!({ "enabled": false });
    }
    let nullable = |v: &str| {
        if v.is_empty() { Value::Null } else { json!(v) }
    };
    let members: Vec<Value> = s
        .members
        .iter()
        .map(|m| {
            json!({
                "device_uuid": m.device_uuid,
                "endpoint_id": hex(&m.endpoint_id),
                "capability_pubkey": hex(&m.capability_pubkey),
                // The INSTALLED binding's words — what the fleet currently
                // signs for this member, from the snapshot.
                "key_binding_words": key_binding_words_json(&m.endpoint_id, &m.capability_pubkey),
                "user_id": m.user_id,
                "not_after": m.not_after,
            })
        })
        .collect();
    let relays = s.relays.as_ref().map(|r| {
        json!({
            "authorized": r.authorized.iter().map(|a| json!({
                "name": a.name,
                "url": a.url,
                "roles": a.roles,
                "region": nullable(&a.region),
            })).collect::<Vec<_>>(),
            "selection": if r.selection_present { json!(r.selection) } else { Value::Null },
            // byzantion/10.5a: the advisory entitlement health rides both
            // row kinds — the CLI renders the wire verbatim (nullable
            // absence like every other tag-98 sentinel), classification
            // stays the app's concern.
            "effective": r.effective.iter().map(|e| json!({
                "name": e.name,
                "url": e.url,
                "gated": e.gated,
                "gate_reason": nullable(&e.gate_reason),
                "tier": if e.tier == 0 { Value::Null } else { json!(e.tier) },
                "tier_expiry": nullable(&e.tier_expiry),
            })).collect::<Vec<_>>(),
            "bootstrap_active": r.bootstrap_active,
            "staged_rebind": r.staged_rebind,
            // byzantion/10.5a as-built: the epoch-0 bootstrap rows — the
            // separate list, mirroring the wire's provenance split.
            "bootstrap": r.bootstrap.iter().map(|b| json!({
                "url": b.url,
                "gated": b.gated,
                "gate_reason": nullable(&b.gate_reason),
                "tier": if b.tier == 0 { Value::Null } else { json!(b.tier) },
                "tier_expiry": nullable(&b.tier_expiry),
            })).collect::<Vec<_>>(),
        })
    });
    let peers: Vec<Value> = s
        .peers
        .iter()
        .map(|p| {
            json!({
                "device_uuid": p.device_uuid,
                "endpoint_id": hex(&p.endpoint_id),
                "presence": p.presence,
                "gone_reason": nullable(&p.gone_reason),
                "last_transition_at": nullable(&p.last_transition_at),
                "rtt_ms": if p.rtt_ms == 0 { Value::Null } else { json!(p.rtt_ms) },
                "path_kind": nullable(&p.path_kind),
                "relay_url": nullable(&p.relay_url),
                "advertises_inference": p.advertises_inference,
            })
        })
        .collect();
    let coordinator = s.coordinator.as_ref().map(|c| {
        json!({
            "serving": c.serving,
            "served_epoch": c.served_epoch,
            "connections": c.connections.iter().map(|conn| json!({
                "endpoint_id": hex(&conn.endpoint_id),
                "origin": conn.origin,
                "connected": conn.connected,
                "has_installed_list": conn.has_installed_list,
            })).collect::<Vec<_>>(),
        })
    });
    // The key-binding cross-surface (gortyn/1.1): live = the keys proxd
    // actually loaded; installed = this seat's own row in the snapshot.
    // Divergence = a rotation is pending its ceremony — exactly the state
    // the pre-approval words comparison exists to catch.
    let live_words = key_binding_words_json(&s.endpoint_id, &s.local_capability_pubkey);
    let installed_words = s
        .members
        .iter()
        .find(|m| !s.device_uuid.is_empty() && m.device_uuid == s.device_uuid)
        .map(|m| key_binding_words_json(&m.endpoint_id, &m.capability_pubkey))
        .unwrap_or(Value::Null);
    let rotation_pending = match (&live_words, &installed_words) {
        (Value::String(live), Value::String(installed)) => json!(live != installed),
        _ => Value::Null,
    };
    json!({
        "enabled": true,
        "device_uuid": nullable(&s.device_uuid),
        "endpoint_id": hex(&s.endpoint_id),
        "installed_epoch": s.installed_epoch,
        "key_binding": {
            "live_words": live_words,
            "installed_words": installed_words,
            "rotation_pending": rotation_pending,
        },
        "members": members,
        "relays": relays,
        "peers": peers,
        "coordinator": coordinator,
        "last_host_resume": s.last_host_resume.as_ref().map(|r| json!({
            "resumed_at": r.resumed_at,
            "slept_secs": r.slept_secs,
        })),
    })
}

/// The key-binding words for an (endpoint_id, capability_pubkey) pair off the
/// wire, or null when either half is not exactly 32 bytes — an empty
/// capability slot means no capability key enrolled: no words, never an
/// empty-segment rendering.
fn key_binding_words_json(endpoint_id: &[u8], capability_pubkey: &[u8]) -> Value {
    match (
        <&[u8; 32]>::try_from(endpoint_id),
        <&[u8; 32]>::try_from(capability_pubkey),
    ) {
        (Ok(endpoint), Ok(capability)) => json!(
            proxenos_mesh_cert::key_binding_confirmation_words(endpoint, capability)
        ),
        _ => Value::Null,
    }
}

use proxenos_types::hex;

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

/// Send `$frame`, await one server frame, and match it. On the expected
/// `$variant($binding)` run `$ok`; map a `Body::Error` via `server_error`;
/// anything else is an "unexpected response" bail. `$ctx` (an RPC name literal)
/// is reused for the send context, the recv label, and the error text.
macro_rules! send_and_match {
    ($conn:expr, $frame:expr, $ctx:literal, $variant:path, $binding:ident => $ok:expr $(,)?) => {{
        $conn.send(&$frame).await.context(concat!("send ", $ctx))?;
        let resp = recv_or_eof($conn, $ctx).await?;
        match resp.body {
            Some($variant($binding)) => $ok,
            Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
            other => Err(anyhow!(
                concat!("unexpected response to ", $ctx, ": {:?}"),
                other
            )),
        }
    }};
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
    let payload = match e.payload_bytes_left_out {
        None => decode_payload(&e.event_kind, &e.payload),
        Some(size) => json!({ "payload_bytes_left_out": size }),
    };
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
    // payload type ahead of this binary. The first four gortyn kinds are
    // decoded because the real-fleet evidence is read THROUGH this binary
    // (gortyn/2.4): a ceremony's read-back (`mesh.snapshot_installed`,
    // `grant.set_installed`, `grant.set_rejected`) and the ssh flow rows,
    // whose `dial_kind` / `path_kind` are the observable proofs — a
    // length-only stub is exactly what the 2.3 collection could not read.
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
        "mesh.snapshot_installed" => {
            match audit_proto::MeshSnapshotInstalledPayload::decode(bytes) {
                Ok(p) => json!({
                    "epoch": p.epoch,
                    "members": p.members,
                    "authority_key_hex": p.authority_key_hex,
                    "source": p.source,
                    "peer_device_uuid": p.peer_device_uuid,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "grant.set_installed" => match audit_proto::GrantSetInstalledPayload::decode(bytes) {
            Ok(p) => json!({
                "seq": p.seq,
                "issued_at_unix": p.issued_at_unix,
                "records_verified": p.records_verified,
                "dropped_unverifiable": p.dropped_unverifiable,
                "dropped_duplicate_ids": p.dropped_duplicate_ids,
                "refresh_interval_secs": p.refresh_interval_secs,
                "scope_device_uuid": p.scope_device_uuid,
                "seat_device_uuid": p.seat_device_uuid,
                "authority_key_hex": p.authority_key_hex,
                "revoked_grant_ids": p.revoked_grant_ids,
                "source": p.source,
                "peer_device_uuid": p.peer_device_uuid,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "grant.set_rejected" => match audit_proto::GrantSetRejectedPayload::decode(bytes) {
            Ok(p) => json!({
                "reason": p.reason,
                "source": p.source,
                "current_seq": p.current_seq,
                "candidate_seq": p.candidate_seq,
                "peer_device_uuid": p.peer_device_uuid,
                "suppressed": p.suppressed,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "ssh.stream_closed" => match audit_proto::SshStreamClosedPayload::decode(bytes) {
            Ok(p) => json!({
                "peer_device_uuid": p.peer_device_uuid,
                "direction": p.direction,
                "target_service": p.target_service,
                "bytes_up": p.bytes_up,
                "bytes_down": p.bytes_down,
                "duration_ms": p.duration_ms,
                "path_kind": p.path_kind,
                "clean": p.clean,
                "dial_kind": p.dial_kind,
            }),
            Err(_) => unknown_payload(bytes),
        },
        // gortyn/3.4: the m34 evidence is read THROUGH this binary too — the
        // door rows, the verdict rows, the egress chain, the exec brackets and
        // the launch provenance (`docs/prds/gortyn/phase-3-ssh-agent-brokering.md`
        // 3.4). proto3 `optional` fields are written as the Option itself:
        // `None` renders `null`, never a default — `key_covered` absent means
        // no coverage check ran, `Some(false)` means one ran and said no, and
        // the validator's DOGFOOD.container_off criterion is exactly that
        // distinction.
        "agent.request" => match audit_proto::AgentRequestPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "connection_id": p.connection_id,
                "message_type": p.message_type,
                "outcome": p.outcome,
                "reason": p.reason,
                "detail": p.detail,
                "key_fingerprint": p.key_fingerprint,
                "sign_kind": p.sign_kind,
                "user": p.user,
                "service": p.service,
                "namespace": p.namespace,
                "destination_fingerprint": p.destination_fingerprint,
                "bound_by": p.bound_by,
                "derived_device_uuid": p.derived_device_uuid,
                "key_covered": p.key_covered,
                "tainted": p.tainted,
                "posture": p.posture,
                "grant_id": p.grant_id,
                "advisory_denial": p.advisory_denial,
                "duration_us": p.duration_us,
                "identities_answered": p.identities_answered,
                "identities_withheld": p.identities_withheld,
                "client_capability": p.client_capability,
                "bind_attempt": p.bind_attempt,
                "is_forwarding": p.is_forwarding,
                "presence_capability": p.presence_capability,
                "peer_device_uuid": p.peer_device_uuid,
                "direction": p.direction,
                "correlation_id": p.correlation_id,
                "peer_attested_sandbox_id": p.peer_attested_sandbox_id,
                "peer_attested_recipe_content_hash": p.peer_attested_recipe_content_hash,
                "forward_capability": p.forward_capability,
                "request_index": p.request_index,
                "suppressed": p.suppressed,
                // gortyn/4.6: the m46 validator refuses a harvest without
                // this key — it is the served close row's only attribution.
                "presenting_endpoint_id": p.presenting_endpoint_id,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "agent.connection_closed" => match audit_proto::AgentConnectionClosedPayload::decode(bytes)
        {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "connection_id": p.connection_id,
                "reason": p.reason,
                "requests": p.requests,
                "duration_us": p.duration_us,
                "peer_device_uuid": p.peer_device_uuid,
                "direction": p.direction,
                "correlation_id": p.correlation_id,
                // The key-holding seat leaves `peer_device_uuid` empty on its
                // close row by design (it holds no snapshot there), so the
                // presenting endpoint is what names the dialer.
                "presenting_endpoint_id": p.presenting_endpoint_id,
            }),
            Err(_) => unknown_payload(bytes),
        },
        // gortyn/phase-6: the runtime-approval appends ride both verdict kinds,
        // rendered like every `optional` above — `null` for absent, never a
        // default. `counted: null` on a denial is Q01's "no claim about a
        // spend" (a `ledger_unavailable`), which a flagship reader must not
        // see as `false`; `approved` exists only on an approved-then-lapsed
        // denial.
        "grant.allowed" => match audit_proto::GrantAllowedPayload::decode(bytes) {
            Ok(p) => json!({
                "grant_id": p.grant_id,
                "class": p.class,
                "enforcement_point": p.enforcement_point,
                "counted": p.counted,
                "advisory": p.advisory,
                "peer_device_uuid": p.peer_device_uuid,
                "human_in_loop": p.human_in_loop,
                "factor_kind": opt_string(&p.factor_kind),
                "factor_policy": opt_string(&p.factor_policy),
                "factor_key_fp": opt_string(&p.factor_key_fp),
                "factor_registration": opt_string(&p.factor_registration),
                "approval_wait_ms": p.approval_wait_ms,
                "approval_timeout_secs": p.approval_timeout_secs,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "grant.denied" => match audit_proto::GrantDeniedPayload::decode(bytes) {
            Ok(p) => json!({
                "reason": p.reason,
                "class": p.class,
                "enforcement_point": p.enforcement_point,
                "advisory": p.advisory,
                "peer_device_uuid": p.peer_device_uuid,
                "presenting_endpoint_id": p.presenting_endpoint_id,
                "suppressed": p.suppressed,
                "human_in_loop": p.human_in_loop,
                "factor_kind": opt_string(&p.factor_kind),
                "factor_policy": opt_string(&p.factor_policy),
                "factor_key_fp": opt_string(&p.factor_key_fp),
                "factor_registration": opt_string(&p.factor_registration),
                "approval_wait_ms": p.approval_wait_ms,
                "approval_timeout_secs": p.approval_timeout_secs,
                "grant_id": opt_string(&p.grant_id),
                "counted": p.counted,
                "approval_backoff_secs": p.approval_backoff_secs,
                "approved": p.approved,
                "factor_failure": p.factor_failure,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "grant.posture_resolved" => match audit_proto::GrantPostureResolvedPayload::decode(bytes) {
            Ok(p) => json!({
                "posture": p.posture,
                "max_set_staleness_secs": p.max_set_staleness_secs,
                "subject_user": p.subject_user,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "grant.set_aging" => match audit_proto::GrantSetAgingPayload::decode(bytes) {
            Ok(p) => json!({
                "seq": p.seq,
                "issued_at_unix": p.issued_at_unix,
                "age_secs": p.age_secs,
                "effective_ceiling_secs": p.effective_ceiling_secs,
                "ceiling_source": p.ceiling_source,
                "cert_not_after_unix": p.cert_not_after_unix,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "network.connection_attempted" => {
            match audit_proto::NetworkConnectionAttemptedPayload::decode(bytes) {
                Ok(p) => json!({
                    "sandbox_id": p.sandbox_id,
                    "recipe_id": p.recipe_id,
                    "destination_host": p.destination_host,
                    "destination_port": p.destination_port,
                    "protocol": p.protocol,
                    "event_id": p.event_id,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "network.connection_allowed" => {
            match audit_proto::NetworkConnectionAllowedPayload::decode(bytes) {
                Ok(p) => json!({
                    "event_id": p.event_id,
                    "policy_capability_id": p.policy_capability_id,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "network.connection_denied" => {
            match audit_proto::NetworkConnectionDeniedPayload::decode(bytes) {
                Ok(p) => json!({
                    "event_id": p.event_id,
                    "denial_reason": p.denial_reason,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "network.connection_closed" => {
            match audit_proto::NetworkConnectionClosedPayload::decode(bytes) {
                Ok(p) => json!({
                    "event_id": p.event_id,
                    "bytes_uploaded": p.bytes_uploaded,
                    "bytes_downloaded": p.bytes_downloaded,
                    "duration_ms": p.duration_ms,
                    "clean_close": p.clean_close,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "sandbox.created" => match audit_proto::SandboxCreatedPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "kind": p.kind,
                "owner_user": p.owner_user,
                "owning_task": p.owning_task,
                "authorizing_capability": p.authorizing_capability,
                "effective_cpu_millicores": p.effective_cpu_millicores,
                "label": p.label,
                "recipe_content_hash": p.recipe_content_hash,
                "mounts": mount_records_to_json(&p.mounts),
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.create_failed" => match audit_proto::SandboxCreateFailedPayload::decode(bytes) {
            Ok(p) => json!({
                "spec_kind": p.spec_kind,
                "reason": p.reason,
                "detail": p.detail,
                "authorizing_capability": p.authorizing_capability,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.exec_started" => match audit_proto::SandboxExecStartedPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "argv_hash": p.argv_hash,
                "authorizing_capability": p.authorizing_capability,
                "wall_time_ms": p.wall_time_ms,
                "tty": p.tty,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.exec_completed" => match audit_proto::SandboxExecCompletedPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "argv_hash": p.argv_hash,
                "exit_code": p.exit_code,
                "wall_time_elapsed_ms": p.wall_time_elapsed_ms,
                "peak_memory_bytes": p.peak_memory_bytes,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.exec_failed" => match audit_proto::SandboxExecFailedPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "argv_hash": p.argv_hash,
                "reason": p.reason,
                "detail": p.detail,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.signal_sent" => match audit_proto::SandboxSignalSentPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "signal": p.signal,
                "authorizing_capability": p.authorizing_capability,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.destroyed" => match audit_proto::SandboxDestroyedPayload::decode(bytes) {
            Ok(p) => json!({
                "sandbox_id": p.sandbox_id,
                "reason": p.reason,
                "authorizing_capability": p.authorizing_capability,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "sandbox.unexpected_termination" => {
            match audit_proto::SandboxUnexpectedTerminationPayload::decode(bytes) {
                Ok(p) => json!({
                    "sandbox_id": p.sandbox_id,
                    "termination_reason": p.termination_reason,
                    "exit_code": p.exit_code,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "sandbox.orphan_reconciled" => {
            match audit_proto::SandboxOrphanReconciledPayload::decode(bytes) {
                Ok(p) => json!({
                    "sandbox_id": p.sandbox_id,
                    "reason": p.reason,
                }),
                Err(_) => unknown_payload(bytes),
            }
        }
        "recipe.launched" => match audit_proto::RecipeLaunchedPayload::decode(bytes) {
            Ok(p) => json!({
                "recipe_id": p.recipe_id,
                "name": p.name,
                "sandbox_id": p.sandbox_id,
                "lifecycle_capability_id": p.lifecycle_capability_id,
                "network_policy_capability_id": p.network_policy_capability_id,
                "exec_capability_id": p.exec_capability_id,
                "recipe_content_hash": p.recipe_content_hash,
                "kind_requested": p.kind_requested,
                "mounts": mount_records_to_json(&p.mounts),
                "agent_instructions_result": p.agent_instructions_result,
                "agent_instructions_exit_code": p.agent_instructions_exit_code,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "recipe.registered" => match audit_proto::RecipeRegisteredPayload::decode(bytes) {
            Ok(p) => json!({
                "recipe_id": p.recipe_id,
                "name": p.name,
                "recipe_version": p.recipe_version,
                "recipe_content_hash": p.recipe_content_hash,
                "kind_requested": p.kind_requested,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "recipe.removed" => match audit_proto::RecipeRemovedPayload::decode(bytes) {
            Ok(p) => json!({
                "recipe_id": p.recipe_id,
                "name": p.name,
                "recipe_content_hash": p.recipe_content_hash,
            }),
            Err(_) => unknown_payload(bytes),
        },
        "recipe.updated" => match audit_proto::RecipeUpdatedPayload::decode(bytes) {
            Ok(p) => json!({
                "recipe_id": p.recipe_id,
                "name": p.name,
                "prior_content_hash": p.prior_content_hash,
                "recipe_content_hash": p.recipe_content_hash,
                "changed_fields": p.changed_fields,
                "changes": p.changes.iter().map(|c| json!({
                    "field": c.field,
                    "old_value": c.old_value,
                    "new_value": c.new_value,
                    "added": c.added,
                    "removed": c.removed,
                })).collect::<Vec<_>>(),
            }),
            Err(_) => unknown_payload(bytes),
        },
        _ => unknown_payload(bytes),
    }
}

/// The shared mount record on `sandbox.created` and `recipe.launched`
/// (`MountRecordProto` — backend truth since byzantion/9.1).
fn mount_records_to_json(mounts: &[audit_proto::MountRecordProto]) -> Vec<Value> {
    mounts
        .iter()
        .map(|m| {
            json!({
                "guest_path": m.guest_path,
                "host_path": m.host_path,
                "read_write": m.read_write,
                "realization": m.realization,
                "role": m.role,
            })
        })
        .collect()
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
        cli::CapCommand::ArmAgentForward { seat } => cap_arm_agent_forward(conn, seat).await,
    }
}

fn decode_b64(s: &str) -> anyhow::Result<Vec<u8>> {
    B64.decode(s).context("--grant-base64 is not valid base64")
}

async fn cap_list(conn: &mut Connection, scope: &str) -> anyhow::Result<Value> {
    let caps = list_capabilities(conn, scope).await?;
    Ok(Value::Array(caps.iter().map(summary_to_json).collect()))
}

/// The tag-21 read itself, so the arm verb can work on the summaries rather
/// than re-parsing the JSON [`cap_list`] prints.
async fn list_capabilities(
    conn: &mut Connection,
    scope: &str,
) -> anyhow::Result<Vec<proto::CapabilitySummary>> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: scope.to_string(),
            },
        )),
    };
    send_and_match!(
        conn,
        frame,
        "ListCapabilities",
        proto::server_frame::Body::ListCapabilities,
        r => Ok(r.capabilities)
    )
}

async fn cap_get(conn: &mut Connection, capability_id: &str) -> anyhow::Result<Value> {
    let (summary, payload) = get_capability(conn, capability_id).await?;
    Ok(json!({
        "summary": summary.as_ref().map(summary_to_json).unwrap_or(Value::Null),
        "grant_payload_base64": B64.encode(&payload),
    }))
}

/// The tag-22 read itself. `CapabilitySummary` carries no payload, so this is
/// the ONLY way to see what a capability actually grants.
async fn get_capability(
    conn: &mut Connection,
    capability_id: &str,
) -> anyhow::Result<(Option<proto::CapabilitySummary>, Vec<u8>)> {
    let frame = proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::GetCapability(
            proto::GetCapabilityRequest {
                capability_id: capability_id.to_string(),
            },
        )),
    };
    send_and_match!(
        conn,
        frame,
        "GetCapability",
        proto::server_frame::Body::GetCapability,
        r => Ok((r.summary, r.grant_payload))
    )
}

async fn cap_issue(
    conn: &mut Connection,
    grant_payload: Vec<u8>,
    binding: &str,
    expires_at: &str,
    label: &str,
) -> anyhow::Result<Value> {
    let capability_id = issue_capability(conn, grant_payload, binding, expires_at, label).await?;
    Ok(json!({ "capability_id": capability_id }))
}

/// The tag-23 write itself, returning the new row's id.
async fn issue_capability(
    conn: &mut Connection,
    grant_payload: Vec<u8>,
    binding: &str,
    expires_at: &str,
    label: &str,
) -> anyhow::Result<String> {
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
    send_and_match!(
        conn,
        frame,
        "IssueCapability",
        proto::server_frame::Body::IssueCapability,
        r => Ok(r.capability_id)
    )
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
    send_and_match!(
        conn,
        frame,
        "AttenuateCapability",
        proto::server_frame::Body::AttenuateCapability,
        r => Ok(json!({
            "capability_id": r.capability_id,
        }))
    )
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
    send_and_match!(
        conn,
        frame,
        "RevokeCapability",
        proto::server_frame::Body::RevokeCapability,
        r => Ok(json!({
            "cascade_count": r.cascade_count,
        }))
    )
}

// =============================================================================
// The host ssh-agent door's arm verb (gortyn/4.4)
// =============================================================================

/// The two `grant_kind` discriminants worth fetching a payload for.
///
/// This is a FETCH filter, not the decision: `CapabilitySummary` carries no
/// payload, so every candidate still goes through `cap get`, and what decides
/// whether a half qualifies is the DECODED grant below. The daemon derives
/// `grant_kind` from the payload it stored, so no row can be in one set and
/// not the other — narrowing here only avoids a `cap get` per unrelated row.
const ARM_KINDS: [&str; 2] = ["agent_forward", "agent_brokering"];

/// The label both halves carry.
///
/// DESCRIPTIVE ONLY. Nothing selects on it — not this client, and not the
/// daemon's `pick_pair`, which reads the grant. It exists so `cap list` shows
/// an operator what they armed and what `cap revoke` will disarm. The tag-28
/// half carries the seat of whichever door armed it FIRST while covering every
/// seat, which is exactly why it cannot be trusted as a selector.
fn arm_label(seat: &str) -> String {
    format!("ssh-agent-forward:{seat}")
}

/// The tag-29 half: `AgentForward` over the exact one-element target set.
///
/// One element, never the empty set: an empty `target_device_uuids` is the
/// lattice BOTTOM, which `is_at_most_as_permissive_as` finds vacuously covered
/// by anything — the daemon's selector says so in as many words.
fn agent_forward_grant(seat: &str) -> Vec<u8> {
    cap_proto::CapabilityGrantProto {
        variant: Some(cap_proto::capability_grant_proto::Variant::AgentForward(
            cap_proto::AgentForwardGrant {
                target_device_uuids: vec![seat.to_string()],
            },
        )),
    }
    .encode_to_vec()
}

/// The tag-28 half: `AgentBrokering`, carrying no seat — presence, with the
/// approval axis at its default `deny` (gortyn/phase-6: the host door is a
/// forwarding door and never asks a human). The encoding is the legacy unit
/// grant's, byte for byte.
fn agent_brokering_grant() -> Vec<u8> {
    cap_proto::CapabilityGrantProto {
        variant: Some(cap_proto::capability_grant_proto::Variant::AgentBrokering(
            cap_proto::AgentBrokeringGrant::default(),
        )),
    }
    .encode_to_vec()
}

/// Does this stored payload authorize forwarding to `seat`?
///
/// CONTAINMENT, not equality, because that is the question the door asks:
/// `AgentForward{[seat]}.is_at_most_as_permissive_as(held)`. A half minted for
/// three seats covers this one, and re-arming under it would leave a second
/// tag-29 row the operator did not ask for.
///
/// An undecodable payload is not a qualifying half — it is somebody else's row
/// and reusing it is the one mistake that cannot be undone by a revoke.
fn forward_half_covers(payload: &[u8], seat: &str) -> bool {
    match cap_proto::CapabilityGrantProto::decode(payload).map(|g| g.variant) {
        Ok(Some(cap_proto::capability_grant_proto::Variant::AgentForward(g))) => {
            g.target_device_uuids.iter().any(|u| u == seat)
        }
        _ => false,
    }
}

/// Is this stored payload the presence half?
fn is_brokering_half(payload: &[u8]) -> bool {
    matches!(
        cap_proto::CapabilityGrantProto::decode(payload).map(|g| g.variant),
        Ok(Some(
            cap_proto::capability_grant_proto::Variant::AgentBrokering(_)
        ))
    )
}

/// One live User-bound row, with the payload `cap get` returned for it.
#[derive(Debug, Clone)]
struct HalfRow {
    id: String,
    /// Reported in refusals so an operator can see what they are being told
    /// to revoke. Never read as a selector — see [`arm_label`].
    label: String,
    /// RFC 3339, or `""` for none. Compared only against empty: this client
    /// has no clock and no time crate, and an expiry it cannot evaluate is
    /// the one thing it must not quietly build a door on.
    expires_at: String,
    payload: Vec<u8>,
}

/// What one half of the pair is, for this seat, right now.
#[derive(Debug)]
enum Half<'a> {
    /// Nothing qualifies; issue it.
    Missing,
    /// A qualifying half is already live; reuse its id.
    Reuse(&'a HalfRow),
    /// A qualifying half carries an expiry. Refuse, naming it: issuing a
    /// second would leave duplicate authority, while reusing one would
    /// build the door on a row that
    /// may already be dead or die tonight.
    Expiring(&'a HalfRow),
}

/// Every row whose CONTENT qualifies, lowest id first.
///
/// The order is by id for determinism alone. The DOOR picks the oldest by
/// `(issued_at, id)`; this client is not choosing which half serves a request,
/// only whether a qualifying one exists — and it has no way to compare two
/// RFC 3339 strings as instants (variable-width fractional seconds make the
/// column's lexical order differ from its time order).
fn qualifying_halves(rows: &[HalfRow], covers: impl Fn(&[u8]) -> bool) -> Vec<&HalfRow> {
    let mut hits: Vec<&HalfRow> = rows.iter().filter(|r| covers(&r.payload)).collect();
    hits.sort_by(|a, b| a.id.cmp(&b.id));
    hits
}

/// [`Half`] for one side of the pair. An expiring qualifier wins over a
/// perpetual one: the refusal must name every row that would confuse a reader
/// of `cap list`, and an operator who revokes it gets a clean arm on re-run.
fn judge_half<'a>(rows: &'a [HalfRow], covers: impl Fn(&[u8]) -> bool) -> Half<'a> {
    let hits = qualifying_halves(rows, covers);
    if let Some(dated) = hits.iter().find(|r| !r.expires_at.is_empty()) {
        return Half::Expiring(dated);
    }
    match hits.first() {
        Some(row) => Half::Reuse(row),
        None => Half::Missing,
    }
}

/// The copyable disarm line for a row.
fn revoke_hint(row: &HalfRow) -> String {
    format!(
        "proxenos-test-client cap revoke {}   (label {:?})",
        row.id, row.label
    )
}

/// The live User-bound rows of the two arm kinds, with their payloads.
///
/// `user:live` — not `user` — is what keeps this a handful of rows rather than
/// every capability the owner has ever held, and it is also the ONE
/// revocation filter on this path: nothing below re-checks `revoked`, so a
/// revoked half must not come back here.
async fn arm_candidate_rows(conn: &mut Connection) -> anyhow::Result<Vec<HalfRow>> {
    let summaries = list_capabilities(conn, "user:live")
        .await
        .context("list the owner's live user-bound capabilities")?;
    let mut rows = Vec::new();
    for summary in summaries
        .iter()
        .filter(|s| ARM_KINDS.contains(&s.grant_kind.as_str()))
    {
        let (_, payload) = get_capability(conn, &summary.id)
            .await
            .with_context(|| format!("read capability {}", summary.id))?;
        rows.push(HalfRow {
            id: summary.id.clone(),
            label: summary.label.clone(),
            expires_at: summary.expires_at.clone(),
            payload,
        });
    }
    Ok(rows)
}

/// Arm the host ssh-agent door for `seat` — the operator step the daemon's
/// unarmed-door WARN prints verbatim.
///
/// # The guard is PER HALF
///
/// The tag-28 half carries no seat, so one live `AgentBrokering` qualifies for
/// every seat the operator ever arms. Issuing both unconditionally would leave
/// duplicate tag-28 authority; refusing while
/// EITHER half is live would force disarming seat A to arm seat B. So each
/// half is judged on its own, whichever is missing is issued, and the refusal
/// fires only when both are already live.
///
/// # Tag 29 first
///
/// The forward half is the one whose CONTENT can be refused (an unknown grant
/// variant on an older daemon). Issuing it first means a refusal leaves
/// nothing behind. If the second issue fails, the first is NOT rolled back:
/// the error names the half that landed, and a re-run reuses it and completes
/// the pair — a compensating revoke would be a second write on a path that
/// just proved it cannot write.
async fn cap_arm_agent_forward(conn: &mut Connection, seat: &str) -> anyhow::Result<Value> {
    let rows = arm_candidate_rows(conn).await?;
    let forward = judge_half(&rows, |payload| forward_half_covers(payload, seat));
    let presence = judge_half(&rows, is_brokering_half);

    for (kind, half) in [("agent_forward", &forward), ("agent_brokering", &presence)] {
        if let Half::Expiring(row) = half {
            return Err(anyhow!(
                "the live {kind} half {} expires at {} and this client cannot judge an \
                 expiry. Revoke it and re-arm:\n  {}",
                row.id,
                row.expires_at,
                revoke_hint(row)
            ));
        }
    }

    if let (Half::Reuse(_), Half::Reuse(_)) = (&forward, &presence) {
        // The daemon selects from a SET, not the two representatives above.
        // Manual issuance or concurrent arms can leave several qualifiers.
        let forward_rows = qualifying_halves(&rows, |payload| forward_half_covers(payload, seat));
        let presence_rows = qualifying_halves(&rows, is_brokering_half);
        let hints = |rows: Vec<&HalfRow>| {
            rows.into_iter()
                .map(revoke_hint)
                .collect::<Vec<_>>()
                .join("\n  ")
        };
        return Err(anyhow!(
            "the door is already armed for {seat}; to disarm it, revoke ALL agent_forward \
             rows listed for this seat, OR ALL agent_brokering rows. Revoking a grant \
             also affects other seats it covers; agent_brokering covers every seat.\n\n\
             agent_forward:\n  {}\n\nagent_brokering:\n  {}",
            hints(forward_rows),
            hints(presence_rows),
        ));
    }

    let label = arm_label(seat);
    let (forward_id, forward_state) = match &forward {
        Half::Reuse(row) => (row.id.clone(), "reused"),
        _ => (
            issue_capability(conn, agent_forward_grant(seat), "user", "", &label)
                .await
                .context("issue the tag-29 agent_forward half")?,
            "issued",
        ),
    };
    let (presence_id, presence_state) = match &presence {
        Half::Reuse(row) => (row.id.clone(), "reused"),
        _ => (
            issue_capability(conn, agent_brokering_grant(), "user", "", &label)
                .await
                .with_context(|| {
                    format!(
                        "issue the tag-28 agent_brokering half. The agent_forward half \
                         {forward_id} is {forward_state} and stands; re-run this command to \
                         complete the pair"
                    )
                })?,
            "issued",
        ),
    };

    Ok(json!({
        "seat": seat,
        "label": label,
        "agent_forward": {
            "capability_id": forward_id,
            "state": forward_state,
        },
        "agent_brokering": {
            "capability_id": presence_id,
            "state": presence_state,
        },
    }))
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
    send_and_match!(
        conn,
        frame,
        "EnrollCredential",
        proto::server_frame::Body::EnrollCredential,
        r => Ok(json!({
            "credential_id": r.credential_id,
        }))
    )
}

async fn cred_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 31,
        body: Some(proto::client_frame::Body::ListCredentials(
            proto::ListCredentialsRequest {},
        )),
    };
    send_and_match!(
        conn,
        frame,
        "ListCredentials",
        proto::server_frame::Body::ListCredentials,
        r => Ok(json!({
            "credentials": r.credentials.iter().map(credential_to_json).collect::<Vec<_>>(),
        }))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetCredentialMetadata",
        proto::server_frame::Body::GetCredentialMetadata,
        r => match r.metadata {
            Some(m) => Ok(credential_to_json(&m)),
            None => Ok(json!(null)),
        }
    )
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
    send_and_match!(
        conn,
        frame,
        "RotateCredential",
        proto::server_frame::Body::RotateCredential,
        _r => Ok(json!({"ok": true}))
    )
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
    send_and_match!(
        conn,
        frame,
        "RevokeCredential",
        proto::server_frame::Body::RevokeCredential,
        _r => Ok(json!({"ok": true}))
    )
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
            send_and_match!(
                conn,
                frame,
                "IssueHandle",
                proto::server_frame::Body::IssueHandle,
                r => Ok(json!({
                    "handle_id": r.handle_id,
                }))
            )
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
            send_and_match!(
                conn,
                frame,
                "RevokeHandle",
                proto::server_frame::Body::RevokeHandle,
                _r => Ok(json!({"ok": true}))
            )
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
            bind,
        } => {
            // ONE mapping, loud on an unknown kind — a catch-all here would
            // be the silent tier movement the isolation contract forbids
            // (byzantion/8.3); build_spec_payload takes the mapped enum so
            // there is no second string list to drift.
            let kind_requested = match kind.as_str() {
                "native-vm" => sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm,
                "wasm" => sbx::SandboxKindRequestProto::SandboxKindRequestWasm,
                other => {
                    return Err(anyhow!(
                        "--kind must be one of native-vm | wasm (got {other:?})"
                    ));
                }
            };
            let mounts = bind
                .iter()
                .map(|b| parse_bind(b))
                .collect::<anyhow::Result<Vec<_>>>()?;
            let spec_payload = build_spec_payload(
                kind_requested,
                *memory_bytes,
                *cpu_millicores,
                *wall_time_ms,
                label,
                name_hint,
                mounts,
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
        #[cfg(unix)]
        cli::SandboxCommand::Attach {
            sandbox,
            exec_cap,
            argv,
            tmux,
            env,
            cwd,
            term,
            raw_output,
            raw,
        } => {
            let env = attach_env(env, tmux.is_some());
            sandbox_attach(
                conn,
                sandbox,
                exec_cap.as_deref(),
                argv,
                tmux.as_deref(),
                env,
                cwd,
                term.as_deref(),
                *raw_output,
                *raw,
            )
            .await
        }
        cli::SandboxCommand::Signal {
            sandbox_id,
            signal,
            lifecycle_cap,
        } => {
            let cap = match lifecycle_cap {
                Some(c) => c.clone(),
                None => sandbox_lifecycle_cap(conn).await?,
            };
            sandbox_signal(conn, sandbox_id, signal, &cap).await
        }
        cli::SandboxCommand::Destroy {
            sandbox_id,
            reason,
            lifecycle_cap,
        } => {
            let cap = match lifecycle_cap {
                Some(c) => c.clone(),
                None => sandbox_lifecycle_cap(conn).await?,
            };
            sandbox_destroy(conn, sandbox_id, reason, &cap).await
        }
        cli::SandboxCommand::List { include_terminated } => {
            sandbox_list(conn, *include_terminated).await
        }
        cli::SandboxCommand::Get { sandbox_id } => sandbox_get(conn, sandbox_id).await,
    }
}

/// Parse a `--bind host:guest:ro|rw` value into a Bind mount
/// (byzantion/9.2). The mode and the guest path split from the RIGHT so
/// a Windows host path's drive colon survives; guest paths are absolute
/// and colon-free by convention.
fn parse_bind(value: &str) -> anyhow::Result<sbx::MountProto> {
    let err = || anyhow!("--bind must be host:guest:ro|rw (got {value:?})");
    let (rest, mode) = value.rsplit_once(':').ok_or_else(err)?;
    let readonly = match mode {
        "ro" => true,
        "rw" => false,
        _ => return Err(err()),
    };
    let (host, guest) = rest.rsplit_once(':').ok_or_else(err)?;
    if host.is_empty() || guest.is_empty() {
        return Err(err());
    }
    Ok(sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::Bind(sbx::BindMountProto {
            host: host.to_string(),
            guest: guest.to_string(),
            readonly,
        })),
    })
}

/// Build a minimal `SandboxSpecProto` payload. Env/networking are left
/// at their inert defaults — enough to exercise the create RPC
/// end-to-end; mounts carry any `--bind` binds (byzantion/9.2); richer
/// specs are a daemon-side concern.
fn build_spec_payload(
    kind_requested: sbx::SandboxKindRequestProto,
    memory_bytes: u64,
    cpu_millicores: u32,
    wall_time_ms: u64,
    label: &str,
    name_hint: &str,
    mounts: Vec<sbx::MountProto>,
) -> Vec<u8> {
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
        mounts,
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: label.to_string(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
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
    send_and_match!(
        conn,
        frame,
        "SandboxCreate",
        proto::server_frame::Body::SandboxCreate,
        r => Ok(json!({
            "sandbox_id": r.sandbox_id,
            "kind": r.kind,
            "effective_cpu_millicores": r.effective_cpu_millicores,
        }))
    )
}

async fn sandbox_exec(
    conn: &mut Connection,
    sandbox_id: &str,
    command_payload: Vec<u8>,
    exec_capability_id: &str,
) -> anyhow::Result<Value> {
    let report = sandbox_exec_report(conn, sandbox_id, command_payload, exec_capability_id).await?;
    Ok(execution_report_to_json(&report))
}

/// One tag-45 exec, returning the decoded report (the exec driver reads the
/// report itself; `sandbox exec` renders it).
async fn sandbox_exec_report(
    conn: &mut Connection,
    sandbox_id: &str,
    command_payload: Vec<u8>,
    exec_capability_id: &str,
) -> anyhow::Result<sbx::ExecutionReportProto> {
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
    send_and_match!(
        conn,
        frame,
        "SandboxExec",
        proto::server_frame::Body::SandboxExec,
        r => sbx::ExecutionReportProto::decode(r.report_payload.as_slice())
            .context("decode ExecutionReport")
    )
}

/// Restores the saved termios on every exit path (incl. panics in
/// this thread's unwind) so an attach never leaves the operator's
/// terminal raw.
#[cfg(unix)]
struct RawModeGuard {
    saved: rustix::termios::Termios,
}

#[cfg(unix)]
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

#[cfg(unix)]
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

/// Where the closing record goes: stdout, except under `sandbox attach
/// --raw`, whose stdout carries only the guest program's bytes.
fn record_to_stderr(command: &cli::Command) -> bool {
    #[cfg(unix)]
    if let cli::Command::Sandbox(cli::SandboxCommand::Attach { raw, .. }) = command {
        return *raw;
    }
    let _ = command;
    false
}

/// Whether the command still owes the daemon a `CloseSession`. An attach
/// that returned Ok switched the connection to the PTY relay (every refusal
/// before the switch is an Err), and the daemon ends the session itself when
/// the relay ends: its attach arm leaves the dispatch loop and the teardown
/// closes the session. So no answer to a `CloseSession` ever comes, and a
/// client ended by a signal while the daemon is stuck (t13/151) would wait
/// for one forever.
fn owes_close_session(command: &cli::Command) -> bool {
    #[cfg(unix)]
    if let cli::Command::Sandbox(cli::SandboxCommand::Attach { .. }) = command {
        return false;
    }
    let _ = command;
    true
}

/// `sandbox attach --raw` turns the guest's echo and the output filter off,
/// which is for a program reading stdout, never a person's screen. Refused
/// before the daemon is contacted, so no request is sent and nothing is
/// minted.
fn refuse_raw_attach_on_terminal(command: &cli::Command) -> anyhow::Result<()> {
    #[cfg(unix)]
    if let cli::Command::Sandbox(cli::SandboxCommand::Attach { raw: true, .. }) = command {
        use std::os::fd::AsFd;
        anyhow::ensure!(
            !rustix::termios::isatty(std::io::stdout().as_fd()),
            "--raw is for programs: it turns the guest's echo and line editing off, and the \
             output filter with them; attach without --raw to use a terminal"
        );
    }
    let _ = command;
    Ok(())
}

/// The argv an attach runs. `--tmux` starts or rejoins a named session
/// whose server is named by `socket` ([`tmux_socket_args`]); the session
/// name, already checked by clap (`cli::tmux_session_name`), lands in that
/// name. `-u`: the client is UTF-8 whatever the guest's locale says (it
/// has none by default), or tmux draws non-ASCII as `_`. Without `--tmux`,
/// `--arg`, else the app terminal's `/bin/sh`.
#[cfg(unix)]
fn attach_argv(argv: &[String], tmux: Option<(&str, [String; 2])>) -> Vec<String> {
    if let Some((session, [flag, socket])) = tmux {
        return vec![
            "tmux".into(),
            "-u".into(),
            flag,
            socket,
            "new-session".into(),
            "-A".into(),
            "-s".into(),
            session.into(),
        ];
    }
    if argv.is_empty() {
        return vec!["/bin/sh".into()];
    }
    argv.to_vec()
}

/// How `--tmux` names the session's server on a sandbox of `kind`, the
/// discriminant the daemon reports (`proxenos_sandbox::codec::kind_str`,
/// append-only; matched as the stored string, so a kind this client has
/// never heard of is refused rather than guessed): the two tmux arguments
/// before `new-session`. Each guest root is read-only, so the socket goes
/// in the tier's writable tmpfs.
/// - On Linux (the Firecracker guest's backend `/tmp`; a stored
///   `native_linux` row too): `-L proxenos-<session>`. tmux then keeps the socket
///   in its own `$TMUX_TMPDIR/tmux-<uid>/` (`/tmp/tmux-0/`), which it
///   creates 0700 and refuses to use unless the caller owns it and no one
///   else can enter it. A fixed `-S` path in the 1777 `/tmp` skipped those
///   checks.
/// - In the AVF guest: `-S /run/proxenos-tmux-<session>.sock`. `/` and
///   `/tmp` are read-only there (docs/future/0151); `/run` is its writable
///   tmpfs (`/run/proxenos` is the platform's).
/// - The Windows HCS guest image ships no tmux.
///
/// Pinned assumption: one uid per guest. Every exec and attach runs as
/// guest root (uid 0) on every tier, so the workload shares `tmux-0/` with
/// the operator's session and can pre-create the socket a later
/// `new-session -A` rejoins (disclosed; the output filter stays on). What
/// `-L` adds is the cross-uid half: should a workload ever run as another
/// uid, tmux's owner and mode checks keep it out of root's directory.
#[cfg(unix)]
fn tmux_socket_args(kind: &str, session: &str) -> anyhow::Result<[String; 2]> {
    match kind {
        "native_macos_vm" => Ok(["-S".into(), format!("/run/proxenos-tmux-{session}.sock")]),
        "native_linux" | "native_linux_vm" => Ok(["-L".into(), format!("proxenos-{session}")]),
        "native_windows_vm" => Err(anyhow!(
            "--tmux is unavailable on a native_windows_vm sandbox: the Windows (HCS) guest \
             image ships no tmux. Attach without --tmux."
        )),
        other => Err(anyhow!(
            "--tmux is unavailable on a {other:?} sandbox: only the macOS and Linux guests \
             ship tmux"
        )),
    }
}

/// The env an attach sends. Under `--tmux`, `LANG=C.UTF-8` unless the
/// operator set LANG: no locale reaches the guest otherwise, and the shell
/// tmux starts in the pane would read non-ASCII input as bytes. (C.UTF-8 is
/// built into trixie's glibc, `libc-bin`, so every guest image has it.)
#[cfg(unix)]
fn attach_env(env: &[String], tmux: bool) -> Vec<String> {
    let mut env = env.to_vec();
    if tmux && !env.iter().any(|e| e.starts_with("LANG=")) {
        env.push("LANG=C.UTF-8".into());
    }
    env
}

/// Resolve an attach target — a UUID, a unique UUID prefix (4+ hex
/// chars), an exact name, or failing those the name a sandbox was
/// launched under — to the RUNNING sandbox it names. Both RPCs are
/// owner-scoped, so only the caller's own sandboxes can match. Names carry
/// an id suffix, but nothing makes them unique: an ambiguous target is an
/// error listing the candidates, never a guess.
#[cfg(unix)]
async fn resolve_attach_target(
    conn: &mut Connection,
    target: &str,
) -> anyhow::Result<proto::SandboxSummary> {
    if uuid::Uuid::parse_str(target).is_ok() {
        let frame = proto::ClientFrame {
            request_id: 44,
            body: Some(proto::client_frame::Body::SandboxGet(
                proto::SandboxGetRequest {
                    sandbox_id: target.to_string(),
                },
            )),
        };
        let summary = send_and_match!(
            conn,
            frame,
            "SandboxGet",
            proto::server_frame::Body::SandboxGet,
            r => Ok(r.sandbox)
        )?
        .ok_or_else(|| anyhow!("no sandbox {target}"))?;
        anyhow::ensure!(
            summary.terminated_at.is_empty(),
            "sandbox {} already terminated ({})",
            summary.id,
            summary.termination_reason
        );
        return Ok(summary);
    }
    let frame = proto::ClientFrame {
        request_id: 43,
        body: Some(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest {
                include_terminated: false,
            },
        )),
    };
    let running = send_and_match!(
        conn,
        frame,
        "SandboxList",
        proto::server_frame::Body::SandboxList,
        r => Ok(r.sandboxes)
    )?;
    let mut matched = match_attach_target(running, target);
    match matched.len() {
        0 => Err(anyhow!(
            "no running sandbox named {target:?} (or launched as {target:?}), and none whose id starts {target:?} (see `sandbox list`)"
        )),
        1 => Ok(matched.remove(0)),
        n => {
            let listing: Vec<String> = matched
                .iter()
                .map(|s| format!("  {}  {}  created {}", s.id, s.name, s.created_at))
                .collect();
            Err(anyhow!(
                "{target:?} matches {n} running sandboxes; pass one id:\n{}",
                listing.join("\n")
            ))
        }
    }
}

/// The running sandboxes `target` names (`resolve_attach_target`), in two
/// tiers. First an exact name or an id prefix: 4+ characters, hex only (a
/// hyphen would let `8f31-` read as a prefix and a name at once). Only if
/// that finds nothing, the name a sandbox was launched under: the backends
/// name a sandbox `<name_hint>-<first 8 of its id>`, so `hermes-fn` finds
/// `hermes-fn-8f314de0`, and a user's own `hermes-fn-deadbeef` with another
/// id does not.
#[cfg(unix)]
fn match_attach_target(
    running: Vec<proto::SandboxSummary>,
    target: &str,
) -> Vec<proto::SandboxSummary> {
    let prefix = target.to_ascii_lowercase();
    let is_prefix = prefix.len() >= 4 && prefix.bytes().all(|b| b.is_ascii_hexdigit());
    let (direct, rest): (Vec<_>, Vec<_>) = running
        .into_iter()
        .partition(|s| s.name == target || (is_prefix && s.id.starts_with(&prefix)));
    if !direct.is_empty() {
        return direct;
    }
    rest.into_iter()
        .filter(|s| {
            s.id.get(..8)
                .is_some_and(|short| s.name == format!("{target}-{short}"))
        })
        .collect()
}

/// The `TERM` the guest PTY gets: the host's, except Ghostty's and kitty's
/// own names, `xterm-ghostty` and `xterm-kitty`. trixie's `ncurses-term`
/// (in every Unix guest image) ships `ghostty`, `kitty` and `kitty-direct`
/// but neither `xterm-*` alias, so tmux and full-screen programs could not
/// start under those names. They get `xterm-256color`, the usual fallback
/// on a remote host without the terminal's own entry; `--term` picks
/// another (`ghostty`, say).
#[cfg(unix)]
fn guest_term(host_term: &str) -> String {
    match host_term {
        "xterm-ghostty" | "xterm-kitty" => "xterm-256color".to_string(),
        other => other.to_string(),
    }
}

/// Names the capability lattice treats as covering OTHER names
/// (`glob_pattern_is_subset`, proxenos-capabilities `grant.rs`). A
/// self-minted exec capability for such a name would reach past this
/// sandbox, so the client refuses to mint one and asks for `--exec-cap`.
#[cfg(unix)]
fn name_is_wildcard(name: &str) -> bool {
    matches!(name, "*" | "**" | "/**") || name.ends_with("/**")
}

/// `SandboxExec` over exactly one sandbox name (grant oneof tag 7).
#[cfg(unix)]
fn sandbox_exec_grant(name: &str) -> Vec<u8> {
    cap_proto::CapabilityGrantProto {
        variant: Some(cap_proto::capability_grant_proto::Variant::SandboxExec(
            cap_proto::SandboxExecGrant {
                sandbox_patterns: vec![name.to_string()],
            },
        )),
    }
    .encode_to_vec()
}

/// `sandbox attach` (v1.0/8.1): send the tag-91 request, then — after
/// the OK mode-switches the connection — relay the local terminal
/// against the in-sandbox PTY until the child exits. Raw mode applies
/// only when stdin is a tty (scripted/piped use skips it and sends
/// 0x0 geometry); Ctrl-C is byte 0x03 to the guest line discipline.
///
/// With no `--exec-cap` the client mints its own `SandboxExec`, scoped to
/// the sandbox's name and bound to THIS session, so it is revoked when the
/// client exits — the app terminal's pattern (ADR 0007 scoped minting).
/// It adds no authority: the session already holds the owner's seeded
/// `CapabilityIssue`, and the daemon checks ownership, then the exec
/// capability, before the mode switch, exactly as for any attach. Never a
/// user binding: that would outlive the client.
#[cfg(unix)]
#[allow(clippy::too_many_arguments)] // a 1:1 CLI-flag mapper, not an API
async fn sandbox_attach(
    conn: &mut Connection,
    target: &str,
    exec_capability_id: Option<&str>,
    argv: &[String],
    tmux: Option<&str>,
    env: Vec<String>,
    cwd: &str,
    term: Option<&str>,
    raw_output: bool,
    raw: bool,
) -> anyhow::Result<Value> {
    use std::io::Write as _;
    use std::os::fd::AsFd;

    let summary = resolve_attach_target(conn, target).await?;
    let stdin_is_tty = rustix::termios::isatty(std::io::stdin().as_fd());
    // `--raw` with a terminal stdout never gets here: `main` refuses it
    // before connecting (`refuse_raw_attach_on_terminal`).
    let stdout_is_tty = rustix::termios::isatty(std::io::stdout().as_fd());
    let sandbox_id = summary.id.as_str();
    // The socket depends on the tier; a tier without tmux is refused
    // here, before anything is minted or the terminal changes.
    let argv = match tmux {
        Some(session) => attach_argv(
            argv,
            Some((session, tmux_socket_args(&summary.kind, session)?)),
        ),
        None => attach_argv(argv, None),
    };
    // A fresh nonce per run: the guest program starts only after the
    // marker, so it cannot print the marker to fake readiness.
    let nonce = format!("PXR{}", uuid::Uuid::new_v4().simple());
    let argv = if raw {
        attach_raw::wrap_argv(&nonce, &argv)
    } else {
        argv
    };
    // Before anything is minted or the terminal changes: a short prefix or
    // a launch name can match a sandbox other than the one meant.
    eprintln!("attaching to {} ({})", summary.id, summary.name);
    let minted;
    let exec_capability_id = match exec_capability_id {
        Some(id) => id,
        None => {
            anyhow::ensure!(
                !name_is_wildcard(&summary.name),
                "sandbox name {:?} is a wildcard pattern; a capability minted for it would cover other sandboxes — pass --exec-cap",
                summary.name
            );
            minted = issue_capability(
                conn,
                sandbox_exec_grant(&summary.name),
                "session",
                "",
                "cli-terminal",
            )
            .await?;
            minted.as_str()
        }
    };

    let (rows, cols) = if stdin_is_tty {
        local_winsize().unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    let term = match term {
        Some(t) => t.to_string(),
        None => guest_term(&std::env::var("TERM").unwrap_or_default()),
    };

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
    // AttachClientFrame / AttachServerFrame. The signal handlers go in
    // BEFORE raw mode: a SIGTERM, SIGINT, SIGHUP or SIGQUIT from outside
    // (in raw mode ^C is a byte, not a signal) would otherwise kill the
    // client with the terminal still raw. Each ends the loop instead, so
    // the epilogue and the termios restore below run.
    use tokio::signal::unix::{SignalKind, signal};
    let mut winch = signal(SignalKind::window_change()).context("install SIGWINCH handler")?;
    let mut sigterm = signal(SignalKind::terminate()).context("install SIGTERM handler")?;
    let mut sigint = signal(SignalKind::interrupt()).context("install SIGINT handler")?;
    let mut sighup = signal(SignalKind::hangup()).context("install SIGHUP handler")?;
    let mut sigquit = signal(SignalKind::quit()).context("install SIGQUIT handler")?;
    let raw_mode = if stdin_is_tty {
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

    let (resize_tx, resize_rx) = tokio::sync::watch::channel((rows, cols));
    // Resizes go to the relay's writer; a signal ends the relay.
    let local_end = async {
        loop {
            tokio::select! {
                _ = winch.recv() => {
                    if let Some(size) = local_winsize() {
                        resize_tx.send_replace(size);
                    }
                }
                _ = sigterm.recv() => return "SIGTERM",
                _ = sigint.recv() => return "SIGINT",
                _ = sighup.recv() => return "SIGHUP",
                _ = sigquit.recv() => return "SIGQUIT",
            }
        }
    };
    let attach_relay::Relayed {
        end,
        relay,
        alt_screen,
    } = attach_relay::relay(
        conn,
        stdin_rx,
        resize_rx,
        local_end,
        &mut std::io::stdout(),
        attach_relay::Mode {
            raw,
            raw_output,
            stdin_is_tty,
            nonce: &nonce,
        },
    )
    .await;
    // The attach ended another way while the marker was awaited (a peer
    // close, a signal, a refusal marker, the deadline): what the guest
    // printed is reported, as a later marker would have reported it. An
    // exit before the marker took it into its refusal (`on_exit`).
    if let Some(relay) = relay.as_ref()
        && !relay.held().is_empty()
    {
        eprintln!("{}", attach_raw::dropped_report(relay.held()));
    }

    // Put the terminal back BEFORE the summary prints: modes first (they
    // ride the output stream), then the line discipline. Not a filtering
    // decision, so `--raw-output` gets it too. A tee'd session (stdout a
    // pipe, stdin the terminal) still reaches a terminal, hence either.
    // Not under --raw (no observer is built): its stdout carries only the
    // program's bytes, which these would corrupt.
    if let Some(alt_screen) = alt_screen.as_ref()
        && (stdout_is_tty || stdin_is_tty)
    {
        let mut out = std::io::stdout().lock();
        let _ = out
            .write_all(&attach_tty::reset_epilogue(alt_screen.alt_screen()))
            .and_then(|()| out.flush());
    }
    drop(raw_mode);
    Ok(match end {
        attach_relay::End::Exit(e) => json!({
            "sandbox_id": sandbox_id,
            "exit_code": e.exit_code,
            "signal": e.signal,
            "exit_status": attach_tty::exit_status(e.exit_code, e.signal),
        }),
        attach_relay::End::Detached(reason) => detached_record(
            sandbox_id,
            &reason,
            relay.as_ref().is_some_and(|r| !r.admits_stdin()),
        ),
        attach_relay::End::RawRefused(refused, exit) => {
            raw_refusal_record(sandbox_id, &refused, exit.as_ref())
        }
    })
}

/// The record for a session that ended without the program's status.
/// `before_ready` says a `--raw` attach ended this way while the marker was
/// still awaited, so the program never started; that is not a refusal
/// (the guest refused nothing), so `refused` stays for the guest's own.
#[cfg(unix)]
fn detached_record(sandbox_id: &str, reason: &str, before_ready: bool) -> Value {
    let mut record = json!({
        "sandbox_id": sandbox_id,
        "detached": true,
        "reason": reason,
        "exit_status": attach_tty::DETACHED_STATUS,
    });
    if before_ready {
        record["before_ready"] = json!(true);
    }
    record
}

/// The record for a `--raw` handshake the guest refused. The program never
/// ran, so the status is the one for a session that ended without the
/// program's own (255, `attach`'s documented contract), and `reason` says
/// why; the session's own exit rides along when there was one. A refusal
/// marker (no `stty`, `stty` failed) ends the attach before the session's
/// exit is read, so that record carries none.
#[cfg(unix)]
fn raw_refusal_record(
    sandbox_id: &str,
    refused: &attach_raw::RawError,
    exit: Option<&proto::AttachExit>,
) -> Value {
    let mut record = json!({
        "sandbox_id": sandbox_id,
        "refused": true,
        "reason": refused.to_string(),
        "exit_status": attach_tty::DETACHED_STATUS,
    });
    if let Some(e) = exit {
        record["exit_code"] = json!(e.exit_code);
        record["signal"] = json!(e.signal);
    }
    record
}

/// The local terminal's size: from stdin (the terminal the operator types
/// in), else the controlling terminal, so `attach … | tee log` still sizes
/// the guest PTY right.
#[cfg(unix)]
fn local_winsize() -> Option<(u32, u32)> {
    use std::os::fd::AsFd;
    let ws = match rustix::termios::tcgetwinsize(std::io::stdin().as_fd()) {
        Ok(ws) => ws,
        Err(_) => {
            let tty = std::fs::File::open("/dev/tty").ok()?;
            rustix::termios::tcgetwinsize(tty.as_fd()).ok()?
        }
    };
    Some((u32::from(ws.ws_row), u32::from(ws.ws_col)))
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
    send_and_match!(
        conn,
        frame,
        "SandboxSignal",
        proto::server_frame::Body::SandboxSignal,
        _r => Ok(json!({"ok": true}))
    )
}

/// Discover the calling session's owner `sandbox_lifecycle` capability id,
/// the `pool_manage_cap` pattern. A launch's lifecycle capability is bound to
/// the launching session and dies with it, so a one-shot CLI could not end a
/// sandbox whose launcher had exited (future/0073's orphan). Every owner
/// session holds its own lifecycle capability, and destroy and signal check
/// the owner plus SOME held lifecycle capability, not the creator's: this adds
/// no authority — the app's Destroy has always used its own session's. It
/// takes the first live one, the rule the app's `session_cap` and this
/// client's `pool_manage_cap` and `recipe_manage_cap` use; a one-shot CLI
/// process's session holds exactly the seeded owner capabilities, so that is
/// the owner's.
async fn sandbox_lifecycle_cap(conn: &mut Connection) -> anyhow::Result<String> {
    let frame = proto::ClientFrame {
        request_id: 49,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".to_string(),
            },
        )),
    };
    conn.send(&frame)
        .await
        .context("send ListCapabilities (sandbox_lifecycle discovery)")?;
    let resp = recv_or_eof(conn, "ListCapabilities").await?;
    match resp.body {
        Some(proto::server_frame::Body::ListCapabilities(r)) => r
            .capabilities
            .iter()
            .find(|c| c.grant_kind == "sandbox_lifecycle" && !c.revoked)
            .map(|c| c.id.clone())
            .ok_or_else(|| {
                anyhow!("no sandbox_lifecycle capability in this session (are you the owner?)")
            }),
        Some(proto::server_frame::Body::Error(e)) => Err(server_error(&e)),
        other => Err(anyhow!(
            "unexpected response to ListCapabilities: {other:?}"
        )),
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
    send_and_match!(
        conn,
        frame,
        "SandboxDestroy",
        proto::server_frame::Body::SandboxDestroy,
        _r => Ok(json!({"ok": true}))
    )
}

async fn sandbox_list(conn: &mut Connection, include_terminated: bool) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 43,
        body: Some(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest { include_terminated },
        )),
    };
    send_and_match!(
        conn,
        frame,
        "SandboxList",
        proto::server_frame::Body::SandboxList,
        r => Ok(Value::Array(
            r.sandboxes.iter().map(sandbox_summary_to_json).collect(),
        ))
    )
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
    send_and_match!(
        conn,
        frame,
        "SandboxGet",
        proto::server_frame::Body::SandboxGet,
        r => Ok(r
            .sandbox
            .as_ref()
            .map(sandbox_summary_to_json)
            .unwrap_or(Value::Null))
    )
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
        "recipe_content_hash": s.recipe_content_hash,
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
        // null: not captured, or a daemon too old to say.
        "stdout_left_out_bytes": r.stdout_left_out_bytes,
        "stderr_left_out_bytes": r.stderr_left_out_bytes,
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
    send_and_match!(
        conn,
        frame,
        "ListRecentNetworkEvents",
        proto::server_frame::Body::ListRecentNetworkEvents,
        r => Ok(Value::Array(
            r.events.iter().map(network_event_to_json).collect(),
        ))
    )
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
    send_and_match!(
        conn,
        frame,
        "RemoveBackend",
        proto::server_frame::Body::RemoveBackend,
        _r => Ok(json!({ "ok": true }))
    )
}

async fn backend_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 72,
        body: Some(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest { capability_id },
        )),
    };
    send_and_match!(
        conn,
        frame,
        "ListBackends",
        proto::server_frame::Body::ListBackends,
        r => Ok(Value::Array(
            r.backends
                .iter()
                .map(backend_instance_summary_json)
                .collect(),
        ))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetBackend",
        proto::server_frame::Body::GetBackend,
        r => Ok(r
            .backend
            .as_ref()
            .map(backend_instance_to_json)
            .unwrap_or(Value::Null))
    )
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
    send_and_match!(
        conn,
        frame,
        "ListPools",
        proto::server_frame::Body::ListPools,
        r => Ok(Value::Array(
            r.pools.iter().map(pool_summary_json).collect(),
        ))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetPool",
        proto::server_frame::Body::GetPool,
        r => Ok(r.pool.as_ref().map(pool_to_json).unwrap_or(Value::Null))
    )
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
    send_and_match!(
        conn,
        frame,
        "ListRoutablePools",
        proto::server_frame::Body::ListRoutablePools,
        r => Ok(Value::Array(
            r.pools.iter().map(pool_summary_json).collect(),
        ))
    )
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
        return send_and_match!(
            conn,
            frame,
            "SubmitCalibratePool",
            proto::server_frame::Body::SubmitCalibratePool,
            r => Ok(json!({
                "job_id": r.job_id,
                "kind": "pool_calibrate",
            }))
        );
    }
    let frame = proto::ClientFrame {
        request_id: 86,
        body: Some(proto::client_frame::Body::CalibratePool(request)),
    };
    send_and_match!(
        conn,
        frame,
        "CalibratePool",
        proto::server_frame::Body::CalibratePool,
        r => Ok(json!({
            "ok": true,
            "pool_id": pool_id,
            "throughput": r.sample.as_ref().map(throughput_to_json),
        }))
    )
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
    send_and_match!(
        conn,
        frame,
        "SetPoolEnablement",
        proto::server_frame::Body::SetPoolEnablement,
        _r => Ok(json!({ "ok": true, "enabled": enabled }))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetClassOverride",
        proto::server_frame::Body::GetClassOverride,
        r => Ok(json!({
            "model_variant_id": model,
            "class": if r.present { json!(capability_class_str(r.class)) } else { Value::Null },
        }))
    )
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
    send_and_match!(
        conn,
        frame,
        "SetClassOverride",
        proto::server_frame::Body::SetClassOverride,
        _r => Ok(json!({ "ok": true }))
    )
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
        cli::BackendKindArg::LmStudio => P::BackendKindLmStudio,
        cli::BackendKindArg::LlamaCpp => P::BackendKindLlamaCpp,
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
        P::BackendKindLmStudio => "lm_studio",
        P::BackendKindLlamaCpp => "llama_cpp",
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
            harness,
            base_url,
            model,
            credential,
            interactive,
            agent_brokering,
            agent_forward,
            agent_approval,
            ssh,
            ssh_private,
        } => {
            recipe_register(
                conn,
                name,
                *harness,
                base_url.as_deref(),
                model.as_deref(),
                credential.as_deref(),
                *interactive,
                *agent_brokering,
                agent_forward.as_deref(),
                *agent_approval,
                ssh,
                ssh_private,
            )
            .await
        }
        cli::RecipeCommand::Remove { recipe_id } => recipe_remove(conn, recipe_id).await,
        cli::RecipeCommand::List { include_disabled } => recipe_list(conn, *include_disabled).await,
        cli::RecipeCommand::Get { recipe_id } => recipe_get(conn, recipe_id).await,
        cli::RecipeCommand::Policy { recipe_id } => recipe_policy(conn, recipe_id).await,
        cli::RecipeCommand::AllowPrivate {
            recipe_id,
            host,
            off,
        } => recipe_allow_private(conn, recipe_id, host, !*off).await,
        cli::RecipeCommand::Launch {
            recipe_id,
            workspace,
            harness,
            submit_async,
            exec,
            exec_wall_ms,
            keep,
        } => {
            recipe_launch(
                conn,
                recipe_id,
                workspace.as_deref(),
                harness.as_deref(),
                *submit_async,
                &ExecDriver {
                    steps: exec,
                    wall_time_ms: *exec_wall_ms,
                    keep: *keep,
                },
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)] // a 1:1 CLI-flag mapper, not an API
async fn recipe_register(
    conn: &mut Connection,
    name: &str,
    harness: cli::HarnessArg,
    base_url: Option<&str>,
    model: Option<&str>,
    credential: Option<&str>,
    interactive: bool,
    agent_brokering: bool,
    agent_forward: Option<&str>,
    agent_approval: cli::AgentApprovalArg,
    ssh: &[String],
    ssh_private: &[String],
) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let recipe = build_registered_recipe(
        name,
        harness,
        base_url,
        model,
        credential,
        interactive,
        agent_brokering,
        agent_forward,
        agent_approval,
        ssh,
        ssh_private,
    )?;
    register_built_recipe(conn, &capability_id, &recipe).await
}

/// The pure half of `recipe register`: the flags → the validated descriptor.
/// Split out so the flag mapping is testable without a daemon.
#[allow(clippy::too_many_arguments)] // a 1:1 CLI-flag mapper, not an API
fn build_registered_recipe(
    name: &str,
    harness: cli::HarnessArg,
    base_url: Option<&str>,
    model: Option<&str>,
    credential: Option<&str>,
    interactive: bool,
    agent_brokering: bool,
    agent_forward: Option<&str>,
    agent_approval: cli::AgentApprovalArg,
    ssh: &[String],
    ssh_private: &[String],
) -> anyhow::Result<proxenos_recipes::HarnessRecipe> {
    // Build the descriptor client-side from the selected built-in harness; the
    // daemon ignores the descriptor's id and assigns a server-side one.
    let credential_id = credential
        .map(|c| {
            c.parse::<uuid::Uuid>()
                .map(proxenos_recipes::CredentialId)
                .map_err(|e| anyhow!("--credential must be a credential UUID: {e}"))
        })
        .transpose()?;
    // Pi / OpenCode (v1.0/phase-11) / Hermes: brokered, keyless,
    // OpenAI-compatible — they take none of Claude Code's variant knobs.
    // `--model` overrides the brokered alias; everything else is rejected
    // loudly. Hermes is registerable here but is NOT a seeded default.
    let mut recipe = if let cli::HarnessArg::Pi
    | cli::HarnessArg::Opencode
    | cli::HarnessArg::Hermes = harness
    {
        let value =
            clap::ValueEnum::to_possible_value(&harness).expect("no HarnessArg variant is skipped");
        let flag = value.get_name();
        if base_url.is_some() {
            return Err(anyhow!(
                "--harness {flag} is broker-only; do not pass --base-url"
            ));
        }
        if credential.is_some() {
            return Err(anyhow!(
                "--harness {flag} is keyless (brokered inference strips client \
                 auth at ingress); do not pass --credential"
            ));
        }
        if interactive {
            return Err(anyhow!("--interactive is claude-code only"));
        }
        let mut r = match harness {
            cli::HarnessArg::Pi => proxenos_recipes::pi_broker_recipe(),
            cli::HarnessArg::Opencode => proxenos_recipes::opencode_broker_recipe(),
            cli::HarnessArg::Hermes => proxenos_recipes::hermes_broker_recipe(),
            cli::HarnessArg::ClaudeCode => unreachable!("guarded by the outer match"),
        };
        r.name = name.to_string();
        if let Some(m) = model {
            r.endpoint_config.model_override = Some(m.to_string());
        }
        r.validate()
            .map_err(|e| anyhow!("the built-in harness recipe is invalid: {e}"))?;
        r
    } else if interactive {
        // The interactive-broker variant (future/0030): broker-only (reject
        // --base-url) and credential-required (claude's own startup auth gate
        // needs the key — see claude_code_interactive_broker_variant).
        if base_url.is_some() {
            return Err(anyhow!(
                "--interactive is broker-only; do not pass --base-url \
                 (interactive claude brokers inference to a local pool)"
            ));
        }
        let credential_id = credential_id.ok_or_else(|| {
            anyhow!("--interactive requires --credential (an enrolled sk-ant-api key id)")
        })?;
        // Surface the air-gap caveat at the point the variant is chosen (PR #41
        // review): unlike the keyless `claude -p` flagship, the interactive-broker
        // pane is NOT sealed — it opens egress to api.anthropic.com +
        // platform.claude.com and injects a real ANTHROPIC_API_KEY for
        // interactive claude's hardcoded startup preflight/auth gate. Only the
        // MAIN inference brokers to a local pool. (future/0030)
        eprintln!(
            "warning: the interactive-broker recipe is NOT air-gapped — it opens egress to \
             api.anthropic.com + platform.claude.com and uses a real ANTHROPIC_API_KEY for \
             interactive claude's startup preflight/auth. Only the main inference brokers to a \
             local pool; the terminal pane is not sealed. The built-in `claude-code` recipe needs \
             neither the key nor these hosts."
        );
        let r =
            proxenos_recipes::claude_code_interactive_broker_variant(name, model, credential_id)
                .map_err(|e| anyhow!("could not build the interactive recipe variant: {e}"))?;
        r.validate()
            .map_err(|e| anyhow!("the interactive recipe variant is invalid: {e}"))?;
        r
    } else {
        let r = proxenos_recipes::claude_code_variant(name, base_url, model, credential_id)
            .map_err(|e| anyhow!("could not build the recipe variant: {e}"))?;
        r.validate()
            .map_err(|e| anyhow!("the recipe variant is invalid: {e}"))?;
        r
    };
    recipe.agent_brokering = agent_brokering;
    // gortyn/4.3: absent is this seat's own upstream, so the field carries
    // `None` rather than an empty string — the codec's own distinction.
    recipe.agent_forward_target = agent_forward.map(str::to_owned);
    // gortyn/phase-6: the rung rides the descriptor as declared. The
    // `validate()` below refuses `prompt` without brokering or beside a
    // forward target — the same rule the daemon runs again at registration.
    recipe.agent_approval = match agent_approval {
        cli::AgentApprovalArg::Deny => proxenos_recipes::AgentApproval::Deny,
        cli::AgentApprovalArg::Prompt => proxenos_recipes::AgentApproval::Prompt,
    };
    // The builders' policies are validated already; a validated destination
    // pushed onto a validated policy stays valid, and `validate()` re-checks
    // the whole descriptor below regardless.
    recipe
        .network_policy
        .allowed_destinations
        .extend(ssh_destinations("--ssh", ssh)?);
    recipe.network_policy.allowed_destinations.extend(
        ssh_destinations("--ssh-private", ssh_private)?
            .into_iter()
            .map(|d| d.with_private_addresses(true)),
    );
    recipe.validate()?;
    Ok(recipe)
}

/// `--ssh HOST[:PORT]` → one `Ssh` destination each (gortyn/3.4). A bare
/// host carries NO port so the policy admits the scheme default (22) —
/// the ADR 0037 shape; a nonstandard port is explicit. The split is on the
/// LAST colon and a host still holding one is refused: an IPv6 literal
/// would parse as host `::1` port `2222` or `::` port `1`, and neither is
/// what was typed.
fn ssh_destinations(
    flag: &str,
    specs: &[String],
) -> anyhow::Result<Vec<proxenos_recipes::AllowedDestination>> {
    specs
        .iter()
        .map(|spec| {
            let (host, ports) = match spec.rsplit_once(':') {
                Some((host, port)) => {
                    let port: u16 = port
                        .parse()
                        .map_err(|e| anyhow!("{flag} {spec}: port {port:?} is not a u16: {e}"))?;
                    (host, vec![port])
                }
                None => (spec.as_str(), vec![]),
            };
            if host.contains(':') {
                return Err(anyhow!(
                    "{flag} {spec}: IPv6 literals are not accepted — use a hostname"
                ));
            }
            let pattern = proxenos_recipes::DnsHostPattern::parse(host)
                .map_err(|e| anyhow!("{flag} {spec}: {e}"))?;
            proxenos_recipes::AllowedDestination::new(
                pattern,
                ports,
                vec![proxenos_recipes::Protocol::Ssh],
            )
            .map_err(|e| anyhow!("{flag} {spec}: {e}"))
        })
        .collect()
}

/// Encode a built-in recipe descriptor, register it (the daemon ignores the
/// descriptor's id and assigns a server-side one), and return the realized
/// descriptor via a follow-up get (the register response carries only the id).
async fn register_built_recipe(
    conn: &mut Connection,
    capability_id: &str,
    recipe: &proxenos_recipes::HarnessRecipe,
) -> anyhow::Result<Value> {
    let recipe = proxenos_recipes::codec::recipe_to_proto(recipe);
    let frame = proto::ClientFrame {
        request_id: 80,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: capability_id.to_string(),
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
    send_and_match!(
        conn,
        frame,
        "RemoveRecipe",
        proto::server_frame::Body::RemoveRecipe,
        r => Ok(remove_json(&r))
    )
}

/// `recipe remove`'s output (release-readiness T13, R-8): the harness folder
/// the daemon kept, by its OWN collection, when it has one.
fn remove_json(r: &proto::RemoveRecipeResponse) -> Value {
    if r.kept_harness_folder.is_empty() {
        json!({ "ok": true })
    } else {
        json!({
            "ok": true,
            "kept_harness_folder": r.kept_harness_folder,
            "note": "the recipe's harness folder is kept on disk; delete it yourself when it is no longer wanted"
        })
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
    send_and_match!(
        conn,
        frame,
        "ListRecipes",
        proto::server_frame::Body::ListRecipes,
        r => Ok(Value::Array(
            r.recipes.iter().map(recipe_summary_json).collect(),
        ))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetRecipe",
        proto::server_frame::Body::GetRecipe,
        r => Ok(r
            .recipe
            .as_ref()
            .map(recipe_summary_json)
            .unwrap_or(Value::Null))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetNetworkPolicyForRecipe",
        proto::server_frame::Body::GetNetworkPolicyForRecipe,
        r => Ok(r
            .policy
            .as_ref()
            .map(network_policy_json)
            .unwrap_or(Value::Null))
    )
}

/// `recipe allow-private` (future/0158): load the recipe, set the opt-in on
/// every destination whose host pattern is exactly `host` (parsed, so the
/// spelling normalizes as stored patterns do), and write it back in place
/// with `UpdateRecipe`, compare-and-swap on the loaded descriptor's hash —
/// the recipe keeps its id, and the update passes the store's write doors.
async fn recipe_allow_private(
    conn: &mut Connection,
    recipe_id: &str,
    host: &str,
    allow: bool,
) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    let pattern =
        proxenos_recipes::DnsHostPattern::parse(host).map_err(|e| anyhow!("host {host:?}: {e}"))?;
    let frame = proto::ClientFrame {
        request_id: 83,
        body: Some(proto::client_frame::Body::GetRecipe(
            proto::GetRecipeRequest {
                capability_id: capability_id.clone(),
                recipe_id: recipe_id.to_string(),
            },
        )),
    };
    let loaded = send_and_match!(
        conn,
        frame,
        "GetRecipe",
        proto::server_frame::Body::GetRecipe,
        r => r.recipe.ok_or_else(|| anyhow!("GetRecipe returned no descriptor"))
    )?;
    let mut recipe = proxenos_recipes::codec::proto_to_recipe(loaded)?;
    let expected = proxenos_recipes::content_hash(&recipe)?;
    let mut changed = 0usize;
    for destination in &mut recipe.network_policy.allowed_destinations {
        if destination.host_pattern == pattern {
            destination.allow_private_addresses = allow;
            changed += 1;
        }
    }
    if changed == 0 {
        return Err(anyhow!(
            "recipe {recipe_id} has no destination whose host pattern is {host:?}"
        ));
    }
    let frame = proto::ClientFrame {
        request_id: 104,
        body: Some(proto::client_frame::Body::UpdateRecipe(
            proto::UpdateRecipeRequest {
                capability_id,
                recipe: Some(proxenos_recipes::codec::recipe_to_proto(&recipe)),
                expected_content_hash: expected,
            },
        )),
    };
    send_and_match!(
        conn,
        frame,
        "UpdateRecipe",
        proto::server_frame::Body::UpdateRecipe,
        r => Ok(json!({
            "recipe_id": recipe_id,
            "host": host,
            "allow_private_addresses": allow,
            "destinations_changed": changed,
            "recipe_content_hash": r.recipe_content_hash,
        }))
    )
}

/// The `--exec` steps of a `recipe launch` (gortyn/3.4): the one-session
/// driver the m34 dogfood runs through. Empty `steps` ⇒ the plain launch.
struct ExecDriver<'a> {
    steps: &'a [String],
    wall_time_ms: u64,
    keep: bool,
}

/// How long the FIRST step retries `not_found` while the in-guest
/// entrypoint completes its control-channel handshake (the live rig's
/// `sandbox_exec_when_ready` contract). A later `not_found` means the
/// sandbox is gone and fails fast.
const EXEC_READY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);
const EXEC_READY_POLL: std::time::Duration = std::time::Duration::from_millis(200);

async fn recipe_launch(
    conn: &mut Connection,
    recipe_id: &str,
    workspace: Option<&str>,
    harness: Option<&str>,
    submit_async: bool,
    driver: &ExecDriver<'_>,
) -> anyhow::Result<Value> {
    let capability_id = recipe_manage_cap(conn).await?;
    // Both roles are optional at the CLI (byzantion/9.5). The daemon decides
    // per role: on a Linux or Windows VM-floor recipe a supplied workspace
    // binds as a share (omitted ⇒ guest tmpfs scratch) while a supplied
    // harness path is REFUSED, since that role is always VM-private there.
    // Off the VM floor the workspace still needs its path, and an omitted
    // harness path becomes the recipe's managed harness folder (0141 B-lite).
    // The daemon is the one enforcement point, not this client.
    let mut mounts = Vec::new();
    if let Some(w) = workspace {
        mounts.push(proto::RecipeLaunchMount {
            role: recipesproto::MountRoleProto::MountRoleWorkspace as i32,
            host_path: w.to_string(),
        });
    }
    if let Some(w) = harness {
        mounts.push(proto::RecipeLaunchMount {
            role: recipesproto::MountRoleProto::MountRoleHarness as i32,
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
        return send_and_match!(
            conn,
            frame,
            "SubmitLaunchRecipe",
            proto::server_frame::Body::SubmitLaunchRecipe,
            r => Ok(json!({
                "job_id": r.job_id,
                "kind": "recipe_launch",
            }))
        );
    }
    let frame = proto::ClientFrame {
        request_id: 84,
        body: Some(proto::client_frame::Body::LaunchRecipe(request)),
    };
    let launched = send_and_match!(
        conn,
        frame,
        "LaunchRecipe",
        proto::server_frame::Body::LaunchRecipe,
        r => Ok(r)
    )?;
    // The launch succeeded all the same, so this changes no exit status.
    if let Some(line) = install_failure_line(&launched) {
        eprintln!("{line}");
    }
    if driver.steps.is_empty() {
        return launch_response_to_json(&launched);
    }
    drive_exec_steps(conn, &launched, driver).await
}

/// Run every `--exec` step in order over the open session, then destroy
/// unless `--keep`. A nonzero exit is a REPORT (the step ran); a transport
/// or daemon error is recorded on the step and the run continues, so the
/// record always names every step that was asked for. The verdict is
/// `all_steps_ok`, which `main` folds into the exit status.
async fn drive_exec_steps(
    conn: &mut Connection,
    launched: &proto::LaunchRecipeResponse,
    driver: &ExecDriver<'_>,
) -> anyhow::Result<Value> {
    // Decode launch metadata before running anything: a malformed setup report
    // must not erase the transcript after side effects have already happened.
    let launch = launch_response_to_json(launched)?;
    let mut steps = Vec::with_capacity(driver.steps.len());
    let mut all_ok = true;
    for (index, step) in driver.steps.iter().enumerate() {
        let argv = exec_step_argv(step);
        let started_ns = unix_nanos();
        let outcome = loop {
            let payload = build_exec_command_payload(argv.clone(), driver.wall_time_ms);
            match sandbox_exec_report(
                conn,
                &launched.sandbox_id,
                payload,
                &launched.exec_capability_id,
            )
            .await
            {
                Ok(report) => break Ok(report),
                Err(e)
                    if index == 0
                        && e.to_string().contains("code=not_found")
                        && unix_nanos().saturating_sub(started_ns)
                            < EXEC_READY_DEADLINE.as_nanos() as u64 =>
                {
                    tokio::time::sleep(EXEC_READY_POLL).await;
                }
                Err(e) => break Err(e),
            }
        };
        let ended_ns = unix_nanos();
        all_ok &= matches!(&outcome, Ok(r) if r.has_exit_code && r.exit_code == 0);
        let outcome = outcome.map_err(|e| e.to_string());
        steps.push(exec_step_to_json(
            &argv,
            outcome.as_ref(),
            started_ns,
            ended_ns,
        ));
    }
    let cleanup_error = if driver.keep {
        None
    } else {
        sandbox_destroy(
            conn,
            &launched.sandbox_id,
            "recipe launch --exec driver finished",
            &launched.lifecycle_capability_id,
        )
        .await
        .err()
        .map(|error| error.to_string())
    };
    let mut record = json!({
        "launch": launch,
        "steps": steps,
        "destroyed": !driver.keep && cleanup_error.is_none(),
        "kept": driver.keep,
        "all_steps_ok": all_ok && cleanup_error.is_none(),
    });
    if let Some(error) = cleanup_error {
        record["cleanup_error"] = json!(error);
    }
    Ok(record)
}

/// Each `--exec` value is ONE shell command, run verbatim under `sh -c`
/// (the live rig's `recipe_sh` shape): the m34 steps carry nested quoting
/// (`claude -p '…' --output-format stream-json`) that a word-splitter would
/// mangle, and `-c` rather than `-lc` keeps a login profile from clobbering
/// the env the daemon injected.
fn exec_step_argv(step: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), step.into()]
}

/// One step's record: the argv as run, the report (or the error that
/// replaced it) and the host-side bracket, in Unix ns. stdout/stderr stay
/// base64, `sandbox exec`'s contract: no byte of the report is changed. Of a
/// very long output the report holds the end, and the two `left_out` keys say
/// how much is missing before it.
fn exec_step_to_json(
    argv: &[String],
    outcome: Result<&sbx::ExecutionReportProto, &String>,
    started_ns: u64,
    ended_ns: u64,
) -> Value {
    let mut record = match outcome {
        Ok(report) => execution_report_to_json(report),
        Err(_) => json!({
            "exit_code": Value::Null,
            "termination_reason": Value::Null,
            "stdout_base64": Value::Null,
            "stderr_base64": Value::Null,
            "wall_time_elapsed_ms": Value::Null,
            "peak_memory_bytes": Value::Null,
            "stdout_left_out_bytes": Value::Null,
            "stderr_left_out_bytes": Value::Null,
        }),
    };
    record["argv"] = json!(argv);
    record["error"] = match outcome {
        Ok(_) => Value::Null,
        Err(e) => Value::String(e.clone()),
    };
    record["started_ns"] = json!(started_ns);
    record["ended_ns"] = json!(ended_ns);
    record
}

fn unix_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// Why the launch's agent instructions were not installed, in one line, or `None`
/// when it ran or the recipe has none (`future/0214`). The end of the command's
/// own output goes along, without characters that could steer a terminal.
fn install_failure_line(r: &proto::LaunchRecipeResponse) -> Option<String> {
    let report = r
        .agent_instructions_report
        .as_ref()
        .filter(|n| n.result != "ran")?;
    let printed = [&report.stderr, &report.stdout]
        .into_iter()
        .find_map(|out| {
            let out = String::from_utf8_lossy(out);
            let last = out.lines().rev().find(|l| !l.trim().is_empty())?;
            Some(last.replace(char::is_control, " "))
        })
        .unwrap_or_default();
    let why: Vec<String> = [
        report.exit_code.map(|code| format!("exit code {code}")),
        Some(report.detail.clone()),
        Some(printed),
    ]
    .into_iter()
    .flatten()
    .filter(|s| !s.is_empty())
    .collect();
    Some(format!(
        "Agent instructions not installed: {}",
        why.join(": ")
    ))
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
        // null = the recipe has no agent instructions.
        "agent_instructions_report": r.agent_instructions_report.as_ref().map(|n| json!({
            "result": n.result,
            "exit_code": n.exit_code,
            "detail": n.detail,
            "stdout_base64": B64.encode(&n.stdout),
            "stderr_base64": B64.encode(&n.stderr),
        })),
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
    send_and_match!(
        conn,
        frame,
        "JobStatus",
        proto::server_frame::Body::JobStatus,
        r => {
            let job = r.job.ok_or_else(|| anyhow!("JobStatus carried no job"))?;
            job_to_json(&job)
        }
    )
}

async fn job_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let frame = proto::ClientFrame {
        request_id: 95,
        body: Some(proto::client_frame::Body::JobList(proto::JobListRequest {})),
    };
    send_and_match!(
        conn,
        frame,
        "JobList",
        proto::server_frame::Body::JobList,
        r => {
            let jobs: Vec<Value> = r
                .jobs
                .iter()
                .map(job_to_json)
                .collect::<anyhow::Result<_>>()?;
            Ok(json!({ "jobs": jobs }))
        }
    )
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
    // byzantion/8.3: the tier is a first-class recipe property (the seeds
    // request the VM floor) — surfaced so `recipe list`/`get` show it. The
    // UNSPECIFIED zero is the VM (sandbox.proto's decode rule); an unknown
    // future value renders a placeholder, never a wrong tier.
    let kind_requested = match sbx::SandboxKindRequestProto::try_from(r.kind_requested) {
        Ok(sbx::SandboxKindRequestProto::SandboxKindRequestWasm) => "wasm",
        Ok(sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm)
        | Ok(sbx::SandboxKindRequestProto::SandboxKindRequestUnspecified) => "native_vm",
        Err(_) => "<unknown kind>",
    };
    json!({
        "id": r.id,
        "name": r.name,
        "recipe_version": r.recipe_version,
        "enabled": r.enabled,
        "kind_requested": kind_requested,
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
        // gortyn/3.2's opt-in, surfaced at 3.4 so a registered recipe's
        // brokering posture is readable from the CLI's own output.
        "agent_brokering": r.agent_brokering,
        // gortyn/4.3: null = this seat's upstream agent; a uuid = the seat
        // whose keys the sandbox's signing requests cross the mesh to. The
        // descriptor here is the PROTO, where absent is the empty string —
        // `opt_string` restores the domain's own distinction.
        "agent_forward_target": opt_string(&r.agent_forward_target),
        // gortyn/phase-6: the door's approval rung. Absent on the wire is
        // `deny` (the zero); a rung this client does not know renders a
        // placeholder, never a wrong rung — the daemon refuses one at decode.
        "agent_approval": match cap_proto::AgentApprovalProto::try_from(r.agent_approval) {
            Ok(cap_proto::AgentApprovalProto::AgentApprovalDeny) => "deny",
            Ok(cap_proto::AgentApprovalProto::AgentApprovalPrompt) => "prompt",
            Err(_) => "<unknown rung>",
        },
        // future/0214: null = no agent instructions; a null text in it = the
        // default text of the proxd that launches, "" = none. off = the recipe
        // keeps them, and a launch installs nothing.
        "agent_instructions": r.agent_instructions.as_ref().map(|n| json!({
            "command": n.command,
            "text": n.text,
            "off": n.off,
        })),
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
        // release-readiness 0142 (PRD ux.md W-A): the full descriptor, so
        // what the app's editor would replace is readable before a save. The
        // wire's zero sentinels (`pids_max`, `wasm_fuel` 0 = unset) render
        // null rather than a limit nobody set. The env list keeps its order
        // and every entry verbatim (its values are operator-written config,
        // never credentials: those ride `credential_handles`).
        "limits": r.limits.as_ref().map(|l| json!({
            "memory_bytes": l.memory_bytes,
            "cpu_millicores": l.cpu_millicores,
            "pids_max": (l.pids_max != 0).then_some(l.pids_max),
            "wall_time_ms": l.wall_time_ms,
            "wasm_fuel": (l.wasm_fuel != 0).then_some(l.wasm_fuel),
            "wasm_epoch_deadline_ms":
                (l.wasm_epoch_deadline_ms != 0).then_some(l.wasm_epoch_deadline_ms),
        })),
        "extra_env": r
            .extra_env
            .iter()
            .map(|e| json!({ "name": e.name, "value": e.value }))
            .collect::<Vec<_>>(),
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
            // gortyn/3.2: the declared protocols are what the egress proxy
            // admits under (ADR 0037) — the S8 transcript must show them.
            let protocols: Vec<&str> = d
                .protocols
                .iter()
                .map(|p| match cap_proto::ProtocolProto::try_from(*p) {
                    Ok(cap_proto::ProtocolProto::ProtocolHttps) => "https",
                    Ok(cap_proto::ProtocolProto::ProtocolHttp) => "http",
                    Ok(cap_proto::ProtocolProto::ProtocolSsh) => "ssh",
                    Ok(cap_proto::ProtocolProto::ProtocolTcp) => "tcp",
                    _ => "unspecified",
                })
                .collect();
            json!({
                "host": host,
                "ports": d.ports,
                "protocols": protocols,
                // future/0158: absent on the wire means false.
                "allow_private_addresses": d.allow_private_addresses.unwrap_or(false),
            })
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
        Ok(recipesproto::MountRoleProto::MountRoleWorkspace) => "workspace",
        Ok(recipesproto::MountRoleProto::MountRoleHarness) => "harness",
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
    send_and_match!(
        conn,
        frame,
        "RouteDryRun",
        proto::server_frame::Body::RouteDryRun,
        r => Ok(route_outcome_json(&r))
    )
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
    send_and_match!(
        conn,
        frame,
        "SetRouteAlias",
        proto::server_frame::Body::SetRouteAlias,
        _r => Ok(json!({ "ok": true }))
    )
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
    send_and_match!(
        conn,
        frame,
        "RemoveRouteAlias",
        proto::server_frame::Body::RemoveRouteAlias,
        r => Ok(json!({ "ok": true, "existed": r.existed }))
    )
}

async fn route_alias_list(conn: &mut Connection) -> anyhow::Result<Value> {
    let capability_id = pool_manage_cap(conn).await?;
    let frame = proto::ClientFrame {
        request_id: 89,
        body: Some(proto::client_frame::Body::ListRouteAliases(
            proto::ListRouteAliasesRequest { capability_id },
        )),
    };
    send_and_match!(
        conn,
        frame,
        "ListRouteAliases",
        proto::server_frame::Body::ListRouteAliases,
        r => Ok(Value::Array(
            r.aliases.iter().map(route_alias_json).collect(),
        ))
    )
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
    send_and_match!(
        conn,
        frame,
        "GetRouteAlias",
        proto::server_frame::Body::GetRouteAlias,
        r => Ok(match (r.present, &r.alias) {
            (true, Some(a)) => route_alias_json(a),
            _ => Value::Null,
        })
    )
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
        "network_distance": e.network_distance,
        "total": e.total,
    })
}

fn route_candidate_json(c: &routingproto::RouteCandidateProto) -> Value {
    let mut v = json!({
        "pool_id": c.pool_id,
        "score": c.score,
        "explanation": c.explanation.as_ref().map(route_explanation_json),
    });
    // byzantion/4.1 remote attribution: rendered only for remote candidates,
    // so local dry-run output is byte-identical to the pre-fleet client.
    if !c.remote_device_uuid.is_empty() {
        v["remote_device_uuid"] = json!(c.remote_device_uuid);
        v["remote_node_name"] = json!(c.remote_node_name);
    }
    v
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
        P::FilterStagePeerUnreachable => "peer_unreachable",
        P::FilterStageCapabilityGate => "capability_gate",
        P::FilterStageUnspecified => "unspecified",
    }
}

#[cfg(test)]
mod arm_agent_forward_tests {
    //! gortyn/4.4 C7: the two halves the arm verb writes, and the rule that
    //! decides whether an existing row is one of them.
    //!
    //! These are the PURE half of `cap arm-agent-forward` — the payload
    //! bytes and the selection — so they run on every lane, including the
    //! Windows one where the door itself does not exist.

    use super::*;

    /// The same canonical uuid the recipe codec's round-trip test and the
    /// clap parse test use, so a reader can follow one seat through every
    /// layer.
    const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    const OTHER_SEAT: &str = "1b2c3d4e-5f6a-4b8c-9d0e-1f2a3b4c5d6e";

    fn row(id: &str, label: &str, expires_at: &str, payload: Vec<u8>) -> HalfRow {
        HalfRow {
            id: id.to_string(),
            label: label.to_string(),
            expires_at: expires_at.to_string(),
            payload,
        }
    }

    /// An `SshDial` grant over the same uuid set — the tag-27 near twin of
    /// the forward half. Identical inner shape, different tag, and it would
    /// issue perfectly cleanly.
    fn ssh_dial_grant(seat: &str) -> Vec<u8> {
        cap_proto::CapabilityGrantProto {
            variant: Some(cap_proto::capability_grant_proto::Variant::SshDial(
                cap_proto::SshDialGrant {
                    target_device_uuids: vec![seat.to_string()],
                },
            )),
        }
        .encode_to_vec()
    }

    /// The forward half is the tag-29 SINGLETON.
    ///
    /// The leading bytes are asserted, not just the decode: `SshDialGrant`
    /// and `AgentForwardGrant` have the same inner shape, so a grant built
    /// on the wrong `Variant` decodes fine as ITSELF and only the field tag
    /// tells them apart — 29<<3|2 = 234 = `0xea 0x01`, against tag 27's
    /// `0xda 0x01`.
    #[test]
    fn the_forward_half_is_the_tag_29_singleton() {
        let bytes = agent_forward_grant(SEAT);
        assert_eq!(
            &bytes[..2],
            &[0xea, 0x01],
            "the forward half must be field 29, not a neighbouring grant"
        );
        match cap_proto::CapabilityGrantProto::decode(&bytes[..])
            .expect("the half this client just built decodes")
            .variant
        {
            Some(cap_proto::capability_grant_proto::Variant::AgentForward(g)) => {
                // EXACTLY one element: the empty set is the lattice bottom,
                // which every AgentForward capability vacuously covers.
                assert_eq!(g.target_device_uuids, vec![SEAT.to_string()]);
            }
            other => panic!("expected AgentForward, got {other:?}"),
        }
        assert!(forward_half_covers(&bytes, SEAT));
        assert!(!forward_half_covers(&bytes, OTHER_SEAT));
        assert!(
            !forward_half_covers(&ssh_dial_grant(SEAT), SEAT),
            "a dial grant over the same seat is not a forwarding half"
        );
        assert!(
            !forward_half_covers(b"not a grant at all", SEAT),
            "an undecodable payload is nobody's half"
        );
    }

    /// The presence half is the tag-28 UNIT — three bytes, no seat.
    #[test]
    fn the_presence_half_is_the_tag_28_unit() {
        let bytes = agent_brokering_grant();
        assert_eq!(
            bytes,
            vec![0xe2, 0x01, 0x00],
            "field 28, length-delimited, empty — the same bytes the codec's \
             own tag-28 pin asserts"
        );
        assert!(is_brokering_half(&bytes));
        assert!(!is_brokering_half(&agent_forward_grant(SEAT)));
        assert!(!is_brokering_half(&ssh_dial_grant(SEAT)));
        assert!(
            !forward_half_covers(&bytes, SEAT),
            "the presence half names no seat, so it covers none"
        );
    }

    /// Halves are selected by CONTENT, never by the label.
    ///
    /// The fixture is adversarial in both directions: the row carrying the
    /// label this verb writes grants a DIFFERENT seat, and the row that
    /// actually covers the seat was labelled by hand. A selector reading
    /// `label == format!("ssh-agent-forward:{seat}")` would pick exactly the
    /// wrong one of the two and arm a door onto somebody else's keys.
    #[test]
    fn halves_are_selected_by_content_not_label() {
        let rows = [
            row(
                "00000000-0000-0000-0000-0000000000a1",
                &arm_label(SEAT),
                "",
                agent_forward_grant(OTHER_SEAT),
            ),
            row(
                "00000000-0000-0000-0000-0000000000a2",
                "an operator's own words",
                "",
                agent_forward_grant(SEAT),
            ),
            row(
                "00000000-0000-0000-0000-0000000000a3",
                &arm_label(OTHER_SEAT),
                "",
                agent_brokering_grant(),
            ),
        ];

        let hits = qualifying_halves(&rows, |p| forward_half_covers(p, SEAT));
        assert_eq!(
            hits.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["00000000-0000-0000-0000-0000000000a2"],
            "the misleading label must neither add nor remove a candidate"
        );

        // The presence half carries ANOTHER seat's label and still qualifies:
        // tag 28 names no seat, which is the whole reason the guard is per
        // half.
        let hits = qualifying_halves(&rows, is_brokering_half);
        assert_eq!(
            hits.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["00000000-0000-0000-0000-0000000000a3"]
        );

        // Several qualifying rows come back lowest-id first, deterministically.
        let many = [
            row(
                "00000000-0000-0000-0000-0000000000b2",
                "",
                "",
                agent_brokering_grant(),
            ),
            row(
                "00000000-0000-0000-0000-0000000000b1",
                "",
                "",
                agent_brokering_grant(),
            ),
        ];
        assert_eq!(
            qualifying_halves(&many, is_brokering_half)
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "00000000-0000-0000-0000-0000000000b1",
                "00000000-0000-0000-0000-0000000000b2"
            ]
        );
    }

    /// The three verdicts, and the expiry rule.
    ///
    /// A qualifying half carrying an expiry is neither reused nor ignored:
    /// this client has no clock, so it refuses and names the row. An
    /// expiry-blind selector would reuse it and build the door on a row that
    /// may already be dead.
    #[test]
    fn a_qualifying_half_carrying_an_expiry_is_refused_not_reused() {
        let none: [HalfRow; 0] = [];
        assert!(matches!(
            judge_half(&none, is_brokering_half),
            Half::Missing
        ));

        let perpetual = [row(
            "00000000-0000-0000-0000-0000000000c1",
            "",
            "",
            agent_brokering_grant(),
        )];
        match judge_half(&perpetual, is_brokering_half) {
            Half::Reuse(r) => assert_eq!(r.id, "00000000-0000-0000-0000-0000000000c1"),
            other => panic!("expected Reuse, got {other:?}"),
        }

        let dated = [row(
            "00000000-0000-0000-0000-0000000000c2",
            "",
            "2026-12-01T00:00:00Z",
            agent_brokering_grant(),
        )];
        match judge_half(&dated, is_brokering_half) {
            Half::Expiring(r) => assert_eq!(r.expires_at, "2026-12-01T00:00:00Z"),
            other => panic!("expected Expiring, got {other:?}"),
        }

        // An expiring qualifier is named even when a perpetual one exists:
        // the refusal's job is to leave `cap list` unambiguous.
        let mixed = [
            row(
                "00000000-0000-0000-0000-0000000000c3",
                "",
                "",
                agent_brokering_grant(),
            ),
            row(
                "00000000-0000-0000-0000-0000000000c4",
                "",
                "2026-12-01T00:00:00Z",
                agent_brokering_grant(),
            ),
        ];
        assert!(matches!(
            judge_half(&mixed, is_brokering_half),
            Half::Expiring(_)
        ));

        // An expiry on an UNRELATED row changes nothing.
        let unrelated = [
            row(
                "00000000-0000-0000-0000-0000000000c5",
                "",
                "",
                agent_brokering_grant(),
            ),
            row(
                "00000000-0000-0000-0000-0000000000c6",
                "",
                "2026-12-01T00:00:00Z",
                agent_forward_grant(OTHER_SEAT),
            ),
        ];
        assert!(matches!(
            judge_half(&unrelated, is_brokering_half),
            Half::Reuse(_)
        ));
    }
}

#[cfg(test)]
mod register_kind_tests {
    //! `recipe register` requests the VM on every harness branch,
    //! `--interactive` included.

    use super::*;
    use cli::HarnessArg;
    use proxenos_recipes::SandboxKindRequest;

    #[test]
    fn a_registered_recipe_requests_the_vm_on_every_branch() {
        for (harness, interactive) in [
            (HarnessArg::ClaudeCode, false),
            (HarnessArg::ClaudeCode, true),
            (HarnessArg::Pi, false),
            (HarnessArg::Opencode, false),
            (HarnessArg::Hermes, false),
        ] {
            // The interactive variant requires an enrolled credential's id.
            let credential = interactive.then_some("00000000-0000-4000-8000-000000000001");
            let recipe = build_registered_recipe(
                "t",
                harness,
                None,
                None,
                credential,
                interactive,
                false,
                None,
                cli::AgentApprovalArg::Deny,
                &[],
                &[],
            )
            .unwrap_or_else(|e| panic!("{harness:?} interactive={interactive}: {e}"));
            assert_eq!(
                recipe.kind_requested,
                SandboxKindRequest::NativeVm,
                "{harness:?} interactive={interactive}"
            );
        }
    }
}

#[cfg(test)]
mod register_instructions_tests {
    //! No agent is forgotten (future/0214): every recipe that `recipe register`
    //! builds and every seeded one tells its agent where refusals are written.

    use super::*;
    use cli::HarnessArg;
    use proxenos_recipes::{AGENT_INSTRUCTIONS_PRESETS, AgentInstructions, HarnessRecipe};

    /// The shipped command for `agent`, with proxd's default text.
    fn instructions_for(agent: &str) -> Option<AgentInstructions> {
        let preset = AGENT_INSTRUCTIONS_PRESETS
            .iter()
            .find(|p| p.agent == agent)?;
        Some(AgentInstructions {
            command: preset.command.into(),
            text: None,
            off: false,
        })
    }

    fn register(harness: HarnessArg, base_url: Option<&str>, interactive: bool) -> HarnessRecipe {
        build_registered_recipe(
            "t",
            harness,
            base_url,
            None,
            interactive.then_some("00000000-0000-4000-8000-000000000001"),
            interactive,
            false,
            None,
            cli::AgentApprovalArg::Deny,
            &[],
            &[],
        )
        .unwrap_or_else(|e| panic!("{harness:?} {base_url:?} interactive={interactive}: {e}"))
    }

    #[test]
    fn every_built_in_recipe_carries_the_instructions_of_its_agent() {
        for &harness in <HarnessArg as clap::ValueEnum>::value_variants() {
            // A new harness does not compile here until its agent has a command.
            let agent = match harness {
                HarnessArg::ClaudeCode => "Claude Code",
                HarnessArg::Pi => "Pi",
                HarnessArg::Opencode => "OpenCode",
                HarnessArg::Hermes => "Hermes",
            };
            let instructions = instructions_for(agent);
            assert!(instructions.is_some(), "{agent} has a command");
            assert_eq!(
                register(harness, None, false).agent_instructions,
                instructions,
                "{agent}"
            );
            if matches!(harness, HarnessArg::ClaudeCode) {
                let direct = register(harness, Some("https://api.anthropic.com"), false);
                assert_eq!(direct.agent_instructions, instructions, "--base-url");
                let interactive = register(harness, None, true);
                assert_eq!(
                    interactive.agent_instructions, instructions,
                    "--interactive"
                );
            }
        }
        for seed in proxenos_recipes::seeded_recipes() {
            let agent = match &*seed.recipe.name {
                "claude-code" => "Claude Code",
                "pi" => "Pi",
                "opencode" => "OpenCode",
                other => panic!("name the agent of the seeded recipe {other}"),
            };
            assert_eq!(
                seed.recipe.agent_instructions,
                instructions_for(agent),
                "{}",
                seed.sentinel
            );
        }
    }
}

#[cfg(test)]
mod register_approval_tests {
    //! `recipe register --agent-approval` (gortyn/phase-6): the rung lands
    //! on the built descriptor as declared, the recipe rule refuses `prompt`
    //! where no local door could ask (no brokering; a forward target), and
    //! `recipe get` renders the rung from the proto.

    use super::*;
    use cli::{AgentApprovalArg, HarnessArg};
    use proxenos_recipes::AgentApproval;

    const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    fn build(
        harness: HarnessArg,
        brokering: bool,
        forward: Option<&str>,
        rung: AgentApprovalArg,
    ) -> anyhow::Result<proxenos_recipes::HarnessRecipe> {
        build_registered_recipe(
            "t",
            harness,
            None,
            None,
            None,
            false,
            brokering,
            forward,
            rung,
            &[],
            &[],
        )
    }

    #[test]
    fn register_approval_lands_as_declared_and_refuses_where_nothing_can_ask() {
        for harness in [
            HarnessArg::ClaudeCode,
            HarnessArg::Pi,
            HarnessArg::Opencode,
            HarnessArg::Hermes,
        ] {
            // `deny` is legal on every recipe, brokered or not.
            for brokering in [false, true] {
                let r = build(harness, brokering, None, AgentApprovalArg::Deny).unwrap();
                assert_eq!(r.agent_approval, AgentApproval::Deny, "{harness:?}");
            }
            let r = build(harness, true, None, AgentApprovalArg::Prompt).unwrap();
            assert_eq!(r.agent_approval, AgentApproval::Prompt, "{harness:?}");

            let err = build(harness, false, None, AgentApprovalArg::Prompt)
                .expect_err("prompt without brokering")
                .to_string();
            assert!(
                err.contains("agent_approval prompt requires agent_brokering"),
                "{harness:?}: {err}"
            );
            let err = build(
                harness,
                true,
                Some(FORWARD_TARGET),
                AgentApprovalArg::Prompt,
            )
            .expect_err("prompt beside a forward target")
            .to_string();
            assert!(
                err.contains("agent_approval prompt is refused beside agent_forward_target"),
                "{harness:?}: {err}"
            );
            // A forwarding recipe keeps `deny`: the refusal is the rung's,
            // not the forward's.
            let r = build(harness, true, Some(FORWARD_TARGET), AgentApprovalArg::Deny).unwrap();
            assert_eq!(r.agent_approval, AgentApproval::Deny, "{harness:?}");
        }
    }

    #[test]
    fn recipe_json_prints_limits_and_extra_env() {
        let r = recipesproto::HarnessRecipeProto {
            limits: Some(sbx::ResourceLimitsProto {
                memory_bytes: 34_359_738_368,
                cpu_millicores: 4000,
                pids_max: 0,
                wall_time_ms: 14_400_000,
                wasm_fuel: 0,
                wasm_epoch_deadline_ms: 0,
            }),
            extra_env: vec![
                recipesproto::RecipeEnvEntryProto {
                    name: "TMPDIR".into(),
                    value: "/run".into(),
                },
                recipesproto::RecipeEnvEntryProto {
                    name: "LANG".into(),
                    value: "C.UTF-8".into(),
                },
            ],
            agent_instructions: Some(recipesproto::AgentInstructionsProto {
                command: "place it".into(),
                text: None,
                off: true,
            }),
            ..Default::default()
        };
        let j = recipe_summary_json(&r);
        assert_eq!(
            j["agent_instructions"],
            json!({ "command": "place it", "text": null, "off": true }),
            "a null text is the default one, and off is always there"
        );
        assert_eq!(
            j["limits"],
            json!({
                "memory_bytes": 34_359_738_368u64,
                "cpu_millicores": 4000,
                "pids_max": null,
                "wall_time_ms": 14_400_000u64,
                "wasm_fuel": null,
                "wasm_epoch_deadline_ms": null,
            })
        );
        assert_eq!(
            j["extra_env"],
            json!([
                { "name": "TMPDIR", "value": "/run" },
                { "name": "LANG", "value": "C.UTF-8" },
            ])
        );
        let bare = recipe_summary_json(&recipesproto::HarnessRecipeProto::default());
        assert_eq!(bare["limits"], Value::Null);
        assert_eq!(bare["extra_env"], json!([]));
        assert_eq!(bare["agent_instructions"], Value::Null);
    }

    #[test]
    fn recipe_json_renders_the_rung_and_never_a_wrong_one() {
        let proto_with = |rung: i32| recipesproto::HarnessRecipeProto {
            agent_approval: rung,
            ..Default::default()
        };
        assert_eq!(
            recipe_summary_json(&proto_with(0))["agent_approval"],
            "deny"
        );
        assert_eq!(
            recipe_summary_json(&proto_with(1))["agent_approval"],
            "prompt"
        );
        assert_eq!(
            recipe_summary_json(&proto_with(7))["agent_approval"],
            "<unknown rung>"
        );
    }

    /// A recipe with no kind is shown as what the daemon decodes it to.
    #[test]
    fn recipe_json_shows_a_kind_left_out_as_the_platforms_own() {
        for (wire, shown) in [
            (0, "native_vm"),
            (1, "<unknown kind>"),
            (99, "<unknown kind>"),
        ] {
            let r = recipesproto::HarnessRecipeProto {
                kind_requested: wire,
                ..Default::default()
            };
            assert_eq!(recipe_summary_json(&r)["kind_requested"], shown, "{wire}");
        }
    }
}

#[cfg(test)]
mod ssh_destination_tests {
    //! `--ssh HOST[:PORT]` (gortyn/3.4): the ADR 0037 shape — a bare host
    //! carries no port (the policy admits the scheme default 22), a
    //! nonstandard port is explicit, and the row lands in the descriptor
    //! the content hash covers.

    use super::*;
    use proxenos_recipes::{AllowedDestination, DnsHostPattern, Protocol};

    fn row(d: &AllowedDestination) -> (String, Vec<u16>, Vec<Protocol>) {
        let host = match &d.host_pattern {
            DnsHostPattern::Exact(h) => h.clone(),
            DnsHostPattern::SubdomainGlob(h) => format!("*.{h}"),
            other => panic!("unexpected host pattern {other:?}"),
        };
        (host, d.ports.clone(), d.protocols.clone())
    }

    #[test]
    fn ssh_destinations_parses_host_and_host_port_and_refuses_bad_specs() {
        let ok = ssh_destinations(
            "--ssh",
            &[
                "github.com".into(),
                "localhost:2222".into(),
                "*.corp.example".into(),
            ],
        )
        .unwrap();
        let rows: Vec<_> = ok.iter().map(row).collect();
        assert_eq!(
            rows,
            [
                ("github.com".to_string(), vec![], vec![Protocol::Ssh]),
                ("localhost".to_string(), vec![2222], vec![Protocol::Ssh]),
                ("*.corp.example".to_string(), vec![], vec![Protocol::Ssh]),
            ]
        );
        assert!(ssh_destinations("--ssh", &[]).unwrap().is_empty());
        for bad in ["x:0", "x:abc", "x:1:2", "::1", "[::1]:22", ":22", "x:", ""] {
            let err = ssh_destinations("--ssh", &[bad.to_string()])
                .expect_err(bad)
                .to_string();
            assert!(err.starts_with("--ssh "), "{bad}: {err}");
        }
    }

    /// `--ssh-private` (future/0158) lands as an `Ssh` row with the
    /// private-address opt-in set, beside a plain `--ssh` row without it, and
    /// the JSON view prints the bit for both (absent on the wire = false).
    #[test]
    fn ssh_private_rows_carry_the_opt_in_and_the_view_prints_it() {
        let r = build_registered_recipe(
            "t",
            cli::HarnessArg::ClaudeCode,
            None,
            None,
            None,
            false,
            false,
            None,
            cli::AgentApprovalArg::Deny,
            &["github.com".into()],
            &["nas.lan.example:2222".into()],
        )
        .unwrap();
        let ssh: Vec<_> = r
            .network_policy
            .allowed_destinations
            .iter()
            .filter(|d| d.protocols == [Protocol::Ssh])
            .map(|d| (row(d).0, d.allow_private_addresses))
            .collect();
        assert_eq!(
            ssh,
            [
                ("github.com".to_string(), false),
                ("nas.lan.example".to_string(), true),
            ]
        );
        let wire = proxenos_recipes::codec::recipe_to_proto(&r)
            .network_policy
            .expect("a registered recipe carries its policy");
        let view = network_policy_json(&wire);
        let printed: Vec<_> = view["allowed_destinations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| (d["host"].clone(), d["allow_private_addresses"].clone()))
            .collect();
        assert!(
            printed.contains(&(json!("nas.lan.example"), json!(true))),
            "{view}"
        );
        assert!(
            printed.contains(&(json!("github.com"), json!(false))),
            "{view}"
        );
    }

    /// Nothing else in the tree pins that the recipe hash moves with the
    /// policy — the m34 record relies on it (each seat's hash is recorded,
    /// thor's differs from odin's BY DESIGN because of its extra `--ssh`).
    #[test]
    fn ssh_destinations_change_the_recipe_content_hash() {
        let plain = proxenos_recipes::claude_code_variant("m34", None, None, None).unwrap();
        let mut with_ssh = proxenos_recipes::claude_code_variant("m34", None, None, None).unwrap();
        with_ssh
            .network_policy
            .allowed_destinations
            .extend(ssh_destinations("--ssh", &["localhost:2222".into()]).unwrap());
        with_ssh.validate().unwrap();
        assert_ne!(
            proxenos_recipes::content_hash(&plain).unwrap(),
            proxenos_recipes::content_hash(&with_ssh).unwrap()
        );
    }
}

#[cfg(test)]
mod exec_driver_tests {
    //! `recipe launch --exec` (gortyn/3.4): one step = one `sh -c` argv and
    //! one record carrying the report or the error, plus the host bracket.

    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn exec_driver_keeps_completed_steps_when_destroy_fails() {
        for disconnect in [false, true] {
            let (client, server) = tokio::net::UnixStream::pair().unwrap();
            let mut conn = Connection::from_uds_server(client).unwrap();
            let mut peer = Connection::from_uds_server(server).unwrap();
            let serving = tokio::spawn(async move {
                for index in 0..2 {
                    let request: proto::ClientFrame = peer.recv().await.unwrap().unwrap();
                    assert!(matches!(
                        request.body,
                        Some(proto::client_frame::Body::SandboxExec(_))
                    ));
                    peer.send(&proto::ServerFrame {
                        request_id: request.request_id,
                        body: Some(proto::server_frame::Body::SandboxExec(
                            proto::SandboxExecResponse {
                                report_payload: sbx::ExecutionReportProto {
                                    has_exit_code: true,
                                    exit_code: 0,
                                    has_stdout: true,
                                    stdout: format!("step {index}").into_bytes(),
                                    ..Default::default()
                                }
                                .encode_to_vec(),
                            },
                        )),
                    })
                    .await
                    .unwrap();
                }
                let request: proto::ClientFrame = peer.recv().await.unwrap().unwrap();
                assert!(matches!(
                    request.body,
                    Some(proto::client_frame::Body::SandboxDestroy(_))
                ));
                if !disconnect {
                    peer.send(&proto::ServerFrame {
                        request_id: request.request_id,
                        body: Some(proto::server_frame::Body::Error(proto::Error {
                            code: "unavailable".into(),
                            message: "cleanup failed".into(),
                        })),
                    })
                    .await
                    .unwrap();
                }
            });
            let steps = ["printf first".into(), "printf second".into()];
            let launched = proto::LaunchRecipeResponse {
                sandbox_id: "sandbox".into(),
                ..Default::default()
            };
            let record = drive_exec_steps(
                &mut conn,
                &launched,
                &ExecDriver {
                    steps: &steps,
                    wall_time_ms: 1000,
                    keep: false,
                },
            )
            .await
            .expect("cleanup failure must preserve the transcript");
            serving.await.unwrap();
            assert_eq!(record["steps"].as_array().unwrap().len(), 2);
            for index in 0..2 {
                assert_eq!(record["steps"][index]["exit_code"], 0);
                assert_eq!(
                    record["steps"][index]["stdout_base64"],
                    B64.encode(format!("step {index}"))
                );
            }
            assert_eq!(record["destroyed"], false);
            assert_eq!(
                record["all_steps_ok"], false,
                "the CLI must exit unsuccessfully"
            );
            assert!(!record["cleanup_error"].as_str().unwrap().is_empty());
        }
    }

    #[test]
    fn exec_step_record_carries_argv_report_and_timestamps() {
        let argv = exec_step_argv("printf two; exit 3");
        assert_eq!(argv, ["/bin/sh", "-c", "printf two; exit 3"]);
        let report = sbx::ExecutionReportProto {
            has_exit_code: true,
            exit_code: 3,
            termination_reason: String::new(),
            has_stdout: true,
            stdout: b"two".to_vec(),
            has_stderr: true,
            stderr: vec![],
            wall_time_elapsed_ms: 12,
            peak_memory_bytes: 4096,
            stdout_left_out_bytes: Some(7),
            stderr_left_out_bytes: None,
        };
        let v = exec_step_to_json(&argv, Ok(&report), 1_000, 2_000);
        assert_eq!(v["argv"], json!(["/bin/sh", "-c", "printf two; exit 3"]));
        assert_eq!(v["exit_code"], 3);
        assert_eq!(v["stdout_base64"], B64.encode(b"two"));
        assert_eq!(v.get("stdout_left_out_bytes"), Some(&json!(7)));
        assert_eq!(v.get("stderr_left_out_bytes"), Some(&Value::Null));
        assert_eq!(v["started_ns"], 1_000);
        assert_eq!(v["ended_ns"], 2_000);
        assert!(v["error"].is_null(), "{v}");

        let err = "daemon error: code=not_found message=gone".to_string();
        let failed = exec_step_to_json(&argv, Err(&err), 5, 9);
        let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(
            keys(&failed),
            keys(&v),
            "a failed step's record has every key"
        );
        let v = failed;
        assert!(v["exit_code"].is_null(), "{v}");
        assert!(v["stdout_base64"].is_null(), "{v}");
        assert_eq!(v["error"], err);
        assert_eq!(v["argv"], json!(argv));
        assert_eq!(
            (v["started_ns"].as_u64(), v["ended_ns"].as_u64()),
            (Some(5), Some(9))
        );
    }
}

#[cfg(test)]
mod bind_flag_tests {
    //! `--bind host:guest:ro|rw` parsing (byzantion/9.2): right-anchored
    //! splits so a Windows drive colon in the host path survives.

    use super::*;

    fn unpack(m: sbx::MountProto) -> sbx::BindMountProto {
        match m.mount {
            Some(sbx::mount_proto::Mount::Bind(b)) => b,
            other => panic!("expected a Bind mount, got {other:?}"),
        }
    }

    #[test]
    fn parses_rw_and_ro_binds() {
        let b = unpack(parse_bind("/home/op/proj:/workspace:rw").unwrap());
        assert_eq!(b.host, "/home/op/proj");
        assert_eq!(b.guest, "/workspace");
        assert!(!b.readonly);

        let b = unpack(parse_bind("/home/op/ref:/harness:ro").unwrap());
        assert!(b.readonly);
    }

    #[test]
    fn windows_drive_colon_survives() {
        let b = unpack(parse_bind(r"C:\Users\op\proj:/workspace:rw").unwrap());
        assert_eq!(b.host, r"C:\Users\op\proj");
        assert_eq!(b.guest, "/workspace");
        assert!(!b.readonly);
    }

    #[test]
    fn malformed_binds_are_refused() {
        for bad in [
            "",
            "/only-host",
            "/host:/guest",
            "/host:/guest:rwx",
            ":/guest:rw",
            "/host::rw",
        ] {
            assert!(parse_bind(bad).is_err(), "should refuse {bad:?}");
        }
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
                cli::BackendKindArg::LmStudio => "lm_studio",
                cli::BackendKindArg::LlamaCpp => "llama_cpp",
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

    /// The tag-98 rendering (byzantion/6.1): mesh-off is the one-key
    /// disabled shape; endpoint ids render lowercase hex; empty wire
    /// strings render null (explicit "never observed"/"unmeasured").
    #[test]
    fn mesh_status_json_renders_disabled_hex_and_nulls() {
        let disabled = mesh_status_json(&proto::QueryMeshStatusResponse::default());
        assert_eq!(disabled, serde_json::json!({ "enabled": false }));

        let s = proto::QueryMeshStatusResponse {
            enabled: true,
            device_uuid: "dev-a".to_string(),
            endpoint_id: vec![0xab, 0xcd],
            local_capability_pubkey: vec![],
            bound_addrs: vec![],
            last_host_resume: None,
            installed_epoch: 2,
            members: vec![],
            relays: None,
            peers: vec![proto::MeshPeerProto {
                device_uuid: "dev-b".to_string(),
                endpoint_id: vec![0x01],
                presence: "gone".to_string(),
                gone_reason: String::new(),
                last_transition_at: String::new(),
                rtt_ms: 0,
                path_kind: String::new(),
                relay_url: String::new(),
                advertises_inference: false,
            }],
            coordinator: Some(proto::MeshCoordinatorProto {
                serving: false,
                served_epoch: 2,
                connections: [Some(true), Some(false), None]
                    .map(|has_installed_list| proto::MeshCoordinatorConnProto {
                        endpoint_id: vec![0x02],
                        origin: "static".to_string(),
                        connected: true,
                        has_installed_list,
                    })
                    .to_vec(),
            }),
        };
        let v = mesh_status_json(&s);
        let has = |row: usize| &v["coordinator"]["connections"][row]["has_installed_list"];
        assert_eq!(has(0), true);
        assert_eq!(has(1), false);
        let unknown = &v["coordinator"]["connections"][2];
        assert_eq!(
            unknown.get("has_installed_list"),
            Some(&Value::Null),
            "not known renders null, never false"
        );
        assert_eq!(v["endpoint_id"], "abcd");
        assert_eq!(v["installed_epoch"], 2);
        assert!(
            v["key_binding"]["live_words"].is_null(),
            "no capability key renders null, never empty-segment words"
        );
        assert!(v["key_binding"]["rotation_pending"].is_null());
        let p = &v["peers"][0];
        assert_eq!(p["endpoint_id"], "01");
        assert_eq!(p["presence"], "gone");
        assert!(p["gone_reason"].is_null(), "empty renders null");
        assert!(p["last_transition_at"].is_null());
        assert!(p["rtt_ms"].is_null(), "0 = unmeasured renders null");
        assert!(p["path_kind"].is_null());
    }

    /// The key-binding cross-surface (gortyn/1.1): member rows and the live
    /// pair render 8 hyphen-joined words; a live pair differing from the
    /// seat's own installed row reads rotation_pending = true; an empty
    /// capability slot renders null.
    #[test]
    fn mesh_status_json_renders_key_binding_words_and_divergence() {
        let member = |uuid: &str, cap: u8| proto::MeshMemberProto {
            device_uuid: uuid.to_string(),
            endpoint_id: vec![0xaa; 32],
            capability_pubkey: vec![cap; 32],
            user_id: "operator".to_string(),
            not_after: "2027-01-01T00:00:00Z".to_string(),
        };
        let s = proto::QueryMeshStatusResponse {
            enabled: true,
            device_uuid: "dev-self".to_string(),
            endpoint_id: vec![0xaa; 32],
            // The live keyfile holds a key the snapshot does not yet bind —
            // the mid-rotation window.
            local_capability_pubkey: vec![0x22; 32],
            bound_addrs: vec![],
            last_host_resume: None,
            installed_epoch: 2,
            members: vec![member("dev-self", 0x11), {
                let mut bare = member("dev-peer", 0x33);
                bare.capability_pubkey = vec![];
                bare
            }],
            relays: None,
            peers: vec![],
            coordinator: None,
        };
        let v = mesh_status_json(&s);

        let live = v["key_binding"]["live_words"].as_str().expect("live words");
        assert_eq!(
            live.split('-').count(),
            8,
            "the key-binding family renders 8 words"
        );
        let installed = v["key_binding"]["installed_words"]
            .as_str()
            .expect("installed words");
        assert_ne!(
            live, installed,
            "distinct capability keys render distinct words"
        );
        assert_eq!(v["key_binding"]["rotation_pending"], true);
        assert_eq!(v["members"][0]["key_binding_words"], installed);
        assert!(
            v["members"][1]["key_binding_words"].is_null(),
            "an empty capability slot renders null"
        );

        // The settled state: live == installed, no divergence.
        let mut settled = s.clone();
        settled.local_capability_pubkey = vec![0x11; 32];
        let v = mesh_status_json(&settled);
        assert_eq!(v["key_binding"]["rotation_pending"], false);
        assert_eq!(v["key_binding"]["live_words"], installed);
    }
}

#[cfg(test)]
mod audit_payload_tests {
    //! `query-audit` renders the four kinds gortyn/2.4's real-fleet evidence
    //! is read through: a ceremony's read-back (`mesh.snapshot_installed`,
    //! `grant.set_installed`, `grant.set_rejected`) and the ssh flow rows.
    //! Splicing any arm back to the stub turns its assertions red — the rows
    //! would be unreadable on the fleet again, the 2.3 gap this closes.

    use super::*;

    fn answer(rows: u64, more: Option<bool>) -> proto::QueryAuditLogResponse {
        proto::QueryAuditLogResponse {
            entries: (1..=rows)
                .map(|sequence| proto::AuditEntry {
                    sequence,
                    ..Default::default()
                })
                .collect(),
            more,
        }
    }

    /// `query-audit` prints an array, so it says on stderr that entries may follow, and
    /// has its own exit status when the daemon, not `--limit`, ended the answer.
    #[test]
    fn query_audit_says_when_entries_may_follow() {
        let hint = Some("there may be more: go on with --since 2".to_string());
        for (rows, more, limit, says, cut) in [
            (2, Some(true), 2, &hint, false),
            (2, Some(true), 3, &hint, true),
            (2, Some(true), 0, &hint, true),
            (2, Some(false), 2, &None, false),
            (2, None, 3, &hint, false),
            (0, None, 3, &None, false),
        ] {
            let answer = answer(rows, more);
            assert_eq!(&more_hint(&answer), says, "{rows} {more:?}");
            let ended = ended_before_the_limit(&answer, limit);
            assert_eq!(ended, cut, "{rows} {more:?} {limit}");
        }
    }

    /// `peer audit` prints `more` as it came, `null` when the serving seat did not say,
    /// and the size of a payload that was left out in the payload's place.
    #[test]
    fn peer_audit_prints_more_and_the_size_of_a_payload_left_out() {
        for (more, printed) in [
            (Some(true), json!(true)),
            (Some(false), json!(false)),
            (None, Value::Null),
        ] {
            let mut entries = answer(1, None).entries;
            entries[0].payload_bytes_left_out = Some(9_000_000);
            let v = peer_audit_to_json(&proto::QueryPeerAuditLogResponse {
                origin_device_uuid: "a-device".into(),
                entries,
                more,
            });
            assert_eq!(v["more"], printed);
            assert_eq!(v["entries"][0]["origin_device_uuid"], "a-device");
            let payload = json!({ "payload_bytes_left_out": 9_000_000 });
            assert_eq!(v["entries"][0]["payload"], payload);
        }
    }

    #[test]
    fn decode_payload_renders_the_fleet_evidence_kinds_field_by_field() {
        let closed = audit_proto::SshStreamClosedPayload {
            peer_device_uuid: "c41d6486-5f89-4b3e-9e51-357baef8e1da".into(),
            direction: "dialed".into(),
            target_service: "ssh".into(),
            bytes_up: 12_526,
            bytes_down: 12_586,
            duration_ms: 20_437,
            path_kind: "relay".into(),
            clean: false,
            dial_kind: "cold".into(),
        };
        let v = decode_payload("ssh.stream_closed", &closed.encode_to_vec());
        assert_eq!(
            v["peer_device_uuid"],
            "c41d6486-5f89-4b3e-9e51-357baef8e1da"
        );
        assert_eq!(v["direction"], "dialed");
        assert_eq!(v["target_service"], "ssh");
        assert_eq!(v["bytes_up"], 12_526);
        assert_eq!(v["bytes_down"], 12_586);
        assert_eq!(v["duration_ms"], 20_437);
        assert_eq!(v["path_kind"], "relay");
        assert_eq!(v["clean"], false);
        assert_eq!(v["dial_kind"], "cold");
        assert!(v.get("raw_payload_bytes").is_none(), "{v}");

        let installed = audit_proto::GrantSetInstalledPayload {
            seq: 2,
            issued_at_unix: 1_789_000_000,
            records_verified: 4,
            dropped_unverifiable: 3,
            dropped_duplicate_ids: vec!["duplicate-a".into(), "duplicate-b".into()],
            refresh_interval_secs: 60,
            scope_device_uuid: "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b".into(),
            seat_device_uuid: "47a22b92-ecae-4dfc-8e0b-028ea98c47c9".into(),
            authority_key_hex: "04ab".into(),
            revoked_grant_ids: vec!["offload-hosted-fallback-mac-dev".into()],
            source: "peer".into(),
            peer_device_uuid: "seat-b".into(),
        };
        let v = decode_payload("grant.set_installed", &installed.encode_to_vec());
        assert_eq!(v["seq"], 2);
        assert_eq!(v["issued_at_unix"], 1_789_000_000);
        assert_eq!(v["records_verified"], 4);
        assert_eq!(v["dropped_unverifiable"], 3);
        assert_eq!(
            v["dropped_duplicate_ids"],
            json!(["duplicate-a", "duplicate-b"])
        );
        assert_eq!(v["refresh_interval_secs"], 60);
        assert_eq!(
            v["scope_device_uuid"],
            "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b"
        );
        assert_eq!(
            v["seat_device_uuid"],
            "47a22b92-ecae-4dfc-8e0b-028ea98c47c9"
        );
        assert_eq!(v["authority_key_hex"], "04ab");
        assert_eq!(
            v["revoked_grant_ids"],
            json!(["offload-hosted-fallback-mac-dev"])
        );
        assert_eq!(v["source"], "peer");
        assert_eq!(v["peer_device_uuid"], "seat-b");
        assert!(v.get("raw_payload_bytes").is_none(), "{v}");

        let rejected = audit_proto::GrantSetRejectedPayload {
            reason: "rollback_refused".into(),
            source: "peer".into(),
            current_seq: 2,
            candidate_seq: 1,
            peer_device_uuid: "seat-b".into(),
            suppressed: 3,
        };
        let v = decode_payload("grant.set_rejected", &rejected.encode_to_vec());
        assert_eq!(v["reason"], "rollback_refused");
        assert_eq!(v["source"], "peer");
        assert_eq!(v["current_seq"], 2);
        assert_eq!(v["candidate_seq"], 1);
        assert_eq!(v["peer_device_uuid"], "seat-b");
        assert_eq!(v["suppressed"], 3);

        let snapshot = audit_proto::MeshSnapshotInstalledPayload {
            epoch: 20,
            members: 9,
            authority_key_hex: "04ab".into(),
            source: "peer".into(),
            peer_device_uuid: "seat-b".into(),
        };
        let v = decode_payload("mesh.snapshot_installed", &snapshot.encode_to_vec());
        assert_eq!(v["epoch"], 20);
        assert_eq!(v["members"], 9);
        assert_eq!(v["authority_key_hex"], "04ab");
        assert_eq!(v["source"], "peer");
        assert_eq!(v["peer_device_uuid"], "seat-b");
    }

    /// The stub is still the answer for a kind this binary does not know
    /// and for bytes prost refuses (field 1 with wire type 7 is invalid):
    /// the daemon may ship a kind ahead of this binary.
    #[test]
    fn decode_payload_keeps_the_length_only_stub_for_unknown_kinds_and_bad_bytes() {
        assert_eq!(
            decode_payload("some.future_kind", b"abc"),
            json!({ "raw_payload_bytes": 3 })
        );
        assert_eq!(
            decode_payload("ssh.stream_closed", &[0x0f]),
            json!({ "raw_payload_bytes": 1 })
        );
    }

    fn no_stub(v: &Value) {
        assert!(v.get("raw_payload_bytes").is_none(), "{v}");
    }

    /// The door rows (gortyn/3.4). The four proto3 `optional` fields keep
    /// their PRESENCE: `None` renders `null` (no coverage check ran — the
    /// `off`-posture shape the DOGFOOD.container_off criterion reads),
    /// `Some(false)` renders `false`, and a zero count present renders `0`.
    ///
    /// gortyn/4.6: both kinds render `presenting_endpoint_id`, and render it
    /// even when EMPTY — the m46 validator tells a pre-4.6 client from an
    /// off-mesh row by the key's presence, so an absent key must never read
    /// as an empty one.
    #[test]
    fn decode_payload_renders_agent_kinds_and_keeps_optional_presence() {
        let unchecked = audit_proto::AgentRequestPayload {
            sandbox_id: "sb-1".into(),
            connection_id: "c-1".into(),
            presenting_endpoint_id: String::new(),
            message_type: 13,
            outcome: "served".into(),
            reason: String::new(),
            detail: String::new(),
            key_fingerprint: "SHA256:k".into(),
            sign_kind: "userauth".into(),
            user: "git".into(),
            service: "ssh-connection".into(),
            namespace: String::new(),
            destination_fingerprint: "SHA256:h".into(),
            bound_by: "both".into(),
            derived_device_uuid: String::new(),
            key_covered: None,
            tainted: false,
            posture: "off".into(),
            grant_id: String::new(),
            advisory_denial: String::new(),
            duration_us: 987,
            identities_answered: None,
            identities_withheld: Some(0),
            client_capability: "destination_bound".into(),
            bind_attempt: "verified".into(),
            is_forwarding: None,
            presence_capability: "cap-p".into(),
            peer_device_uuid: String::new(),
            direction: String::new(),
            correlation_id: String::new(),
            peer_attested_sandbox_id: String::new(),
            peer_attested_recipe_content_hash: String::new(),
            forward_capability: String::new(),
            request_index: None,
            suppressed: None,
        };
        let v = decode_payload("agent.request", &unchecked.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["sandbox_id"], "sb-1");
        assert_eq!(v["message_type"], 13);
        assert_eq!(v["outcome"], "served");
        assert_eq!(v["destination_fingerprint"], "SHA256:h");
        assert_eq!(v["bound_by"], "both");
        assert_eq!(v["posture"], "off");
        assert_eq!(v["duration_us"], 987);
        assert_eq!(v["client_capability"], "destination_bound");
        assert_eq!(v["bind_attempt"], "verified");
        assert_eq!(v["presence_capability"], "cap-p");
        assert!(v["key_covered"].is_null(), "absent must stay absent: {v}");
        assert!(v["identities_answered"].is_null(), "{v}");
        assert_eq!(v["identities_withheld"], 0, "present zero is a zero: {v}");
        assert!(v["is_forwarding"].is_null(), "{v}");
        assert_eq!(v["tainted"], false);
        assert!(
            v["request_index"].is_null(),
            "a local row carries no index: {v}"
        );
        assert!(v["suppressed"].is_null(), "no suppression accounting: {v}");
        assert_eq!(v["direction"], "", "a local row has no direction: {v}");
        assert_eq!(
            v["presenting_endpoint_id"], "",
            "a local row presents no endpoint, and says so: {v}"
        );

        // gortyn/4.2: a SERVED mesh row — index zero and a zero suppression
        // count are both real answers, so both must render as numbers rather
        // than as the absent they would be under an overloaded scalar.
        let served_over_the_mesh = audit_proto::AgentRequestPayload {
            direction: "served".into(),
            peer_device_uuid: "00000000-0000-4000-8000-0000000000aa".into(),
            correlation_id: "00000000-0000-4000-8000-0000000000bb".into(),
            peer_attested_sandbox_id: "00000000-0000-4000-8000-0000000000cc".into(),
            presenting_endpoint_id: "718e2d6d".into(),
            // gortyn/4.6 review F-69: distinct from every other string field,
            // so a render that maps the wrong field (or swaps these two) fails.
            peer_attested_recipe_content_hash: "recipe-hash-dd".into(),
            forward_capability: "cap-forward-ee".into(),
            request_index: Some(0),
            suppressed: Some(0),
            ..unchecked.clone()
        };
        let v = decode_payload("agent.request", &served_over_the_mesh.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["direction"], "served");
        assert_eq!(
            v["peer_device_uuid"],
            "00000000-0000-4000-8000-0000000000aa"
        );
        assert_eq!(v["correlation_id"], "00000000-0000-4000-8000-0000000000bb");
        assert_eq!(
            v["peer_attested_sandbox_id"],
            "00000000-0000-4000-8000-0000000000cc"
        );
        assert_eq!(v["request_index"], 0, "index zero is an index: {v}");
        assert_eq!(v["suppressed"], 0, "present zero is a zero: {v}");
        assert_eq!(v["presenting_endpoint_id"], "718e2d6d");
        assert_eq!(
            v["peer_attested_recipe_content_hash"], "recipe-hash-dd",
            "{v}"
        );
        assert_eq!(v["forward_capability"], "cap-forward-ee", "{v}");

        let refused = audit_proto::AgentRequestPayload {
            outcome: "refused".into(),
            reason: "no_matching_grant".into(),
            key_covered: Some(false),
            posture: "on".into(),
            identities_answered: Some(1),
            is_forwarding: Some(false),
            derived_device_uuid: "00000000-0000-4000-8000-000000005ea7".into(),
            ..unchecked
        };
        let v = decode_payload("agent.request", &refused.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["reason"], "no_matching_grant");
        assert_eq!(v["key_covered"], false, "checked-and-no is false: {v}");
        assert_eq!(v["identities_answered"], 1);
        assert_eq!(v["is_forwarding"], false);
        assert_eq!(
            v["derived_device_uuid"],
            "00000000-0000-4000-8000-000000005ea7"
        );

        let closed = audit_proto::AgentConnectionClosedPayload {
            sandbox_id: "sb-1".into(),
            connection_id: "c-1".into(),
            presenting_endpoint_id: String::new(),
            reason: "eof".into(),
            requests: 4,
            duration_us: 12_345,
            peer_device_uuid: String::new(),
            direction: String::new(),
            correlation_id: String::new(),
        };
        let v = decode_payload("agent.connection_closed", &closed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["connection_id"], "c-1");
        assert_eq!(v["reason"], "eof");
        assert_eq!(v["requests"], 4);
        assert_eq!(v["duration_us"], 12_345);
        assert_eq!(v["presenting_endpoint_id"], "", "{v}");

        // The key-holding seat's close row: no requester uuid by design, so
        // the presenting endpoint is the dialer's only name on it.
        let served_close = audit_proto::AgentConnectionClosedPayload {
            sandbox_id: String::new(),
            presenting_endpoint_id: "47a22b92".into(),
            reason: "mesh_closed".into(),
            direction: "served".into(),
            correlation_id: "00000000-0000-4000-8000-0000000000bb".into(),
            ..closed
        };
        let v = decode_payload("agent.connection_closed", &served_close.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["peer_device_uuid"], "");
        assert_eq!(v["direction"], "served");
        assert_eq!(v["correlation_id"], "00000000-0000-4000-8000-0000000000bb");
        assert_eq!(v["presenting_endpoint_id"], "47a22b92");
    }

    #[test]
    fn decode_payload_renders_grant_verdict_kinds() {
        let allowed = audit_proto::GrantAllowedPayload {
            grant_id: "ssh-signing-mac-dev-github".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            counted: false,
            advisory: false,
            peer_device_uuid: String::new(),
            ..Default::default()
        };
        let v = decode_payload("grant.allowed", &allowed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["grant_id"], "ssh-signing-mac-dev-github");
        assert_eq!(v["class"], "ssh-signing");
        assert_eq!(v["enforcement_point"], "ssh_signing");
        assert_eq!(v["counted"], false);
        assert_eq!(v["advisory"], false);
        // No ask made this row: every approval field renders `null`.
        for key in [
            "human_in_loop",
            "factor_kind",
            "factor_key_fp",
            "approval_wait_ms",
            "approval_timeout_secs",
        ] {
            assert!(v[key].is_null(), "{key} must render null when absent");
        }

        let denied = audit_proto::GrantDeniedPayload {
            reason: "no_matching_grant".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            advisory: true,
            peer_device_uuid: "peer".into(),
            presenting_endpoint_id: "ep".into(),
            suppressed: None,
            ..Default::default()
        };
        let v = decode_payload("grant.denied", &denied.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["reason"], "no_matching_grant");
        assert_eq!(v["advisory"], true);
        assert_eq!(v["peer_device_uuid"], "peer");
        assert_eq!(v["presenting_endpoint_id"], "ep");
        for key in ["grant_id", "counted", "approved", "factor_failure"] {
            assert!(v[key].is_null(), "{key} must render null when absent");
        }

        // gortyn/phase-6 (P6-17): the approval appends keep their presence.
        // A ledger fault at the spend names the allowance and makes NO claim
        // about a spend — `counted` renders `null`, never `false`.
        let ledger = audit_proto::GrantDeniedPayload {
            reason: "ledger_unavailable".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            human_in_loop: Some(true),
            grant_id: "github-push-mac-dev".into(),
            counted: None,
            approval_timeout_secs: Some(30),
            ..Default::default()
        };
        let v = decode_payload("grant.denied", &ledger.encode_to_vec());
        assert_eq!(v["grant_id"], "github-push-mac-dev");
        assert!(v["counted"].is_null(), "absent `counted` is not `false`");
        assert_eq!(v["human_in_loop"], true);
        assert_eq!(v["approval_timeout_secs"], 30);
        let lapsed = audit_proto::GrantDeniedPayload {
            reason: "approval_failed".into(),
            counted: Some(false),
            approved: Some(true),
            factor_kind: "macos_secure_enclave".into(),
            factor_failure: Some("not_matched".into()),
            approval_wait_ms: Some(0),
            approval_backoff_secs: Some(60),
            ..ledger.clone()
        };
        let v = decode_payload("grant.denied", &lapsed.encode_to_vec());
        assert_eq!(v["counted"], false, "a present false is rendered false");
        assert_eq!(v["approved"], true);
        assert_eq!(v["factor_kind"], "macos_secure_enclave");
        assert_eq!(v["factor_failure"], "not_matched");
        assert_eq!(v["approval_wait_ms"], 0, "a measured 0 ms is not null");
        assert_eq!(v["approval_backoff_secs"], 60);

        let posture = audit_proto::GrantPostureResolvedPayload {
            posture: "on".into(),
            max_set_staleness_secs: 7_776_000,
            subject_user: "u".into(),
        };
        let v = decode_payload("grant.posture_resolved", &posture.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["posture"], "on");
        assert_eq!(v["max_set_staleness_secs"], 7_776_000);
        assert_eq!(v["subject_user"], "u");

        let aging = audit_proto::GrantSetAgingPayload {
            seq: 4,
            issued_at_unix: 1_789_400_000,
            age_secs: 86_400,
            effective_ceiling_secs: 7_776_000,
            ceiling_source: "signer".into(),
            cert_not_after_unix: 1_791_992_417,
        };
        let v = decode_payload("grant.set_aging", &aging.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["seq"], 4);
        assert_eq!(v["age_secs"], 86_400);
        assert_eq!(v["ceiling_source"], "signer");
        assert_eq!(v["cert_not_after_unix"], 1_791_992_417u64);
    }

    #[test]
    fn decode_payload_renders_network_connection_kinds() {
        let attempted = audit_proto::NetworkConnectionAttemptedPayload {
            sandbox_id: "sb-1".into(),
            recipe_id: "r-1".into(),
            destination_host: "github.com".into(),
            destination_port: 22,
            protocol: "ssh".into(),
            event_id: "ev-1".into(),
        };
        let v = decode_payload("network.connection_attempted", &attempted.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["destination_host"], "github.com");
        assert_eq!(v["destination_port"], 22);
        assert_eq!(v["protocol"], "ssh");
        assert_eq!(v["event_id"], "ev-1");
        assert_eq!(v["recipe_id"], "r-1");

        let allowed = audit_proto::NetworkConnectionAllowedPayload {
            event_id: "ev-1".into(),
            policy_capability_id: "cap-n".into(),
        };
        let v = decode_payload("network.connection_allowed", &allowed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["event_id"], "ev-1");
        assert_eq!(v["policy_capability_id"], "cap-n");

        let denied = audit_proto::NetworkConnectionDeniedPayload {
            event_id: "ev-2".into(),
            denial_reason: "destination_not_in_policy".into(),
        };
        let v = decode_payload("network.connection_denied", &denied.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["denial_reason"], "destination_not_in_policy");

        let closed = audit_proto::NetworkConnectionClosedPayload {
            event_id: "ev-1".into(),
            bytes_uploaded: 3_000,
            bytes_downloaded: 4_000,
            duration_ms: 250,
            clean_close: true,
        };
        let v = decode_payload("network.connection_closed", &closed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["bytes_uploaded"], 3_000);
        assert_eq!(v["bytes_downloaded"], 4_000);
        assert_eq!(v["duration_ms"], 250);
        assert_eq!(v["clean_close"], true);
    }

    #[test]
    fn decode_payload_renders_sandbox_lifecycle_kinds() {
        let mount = audit_proto::MountRecordProto {
            guest_path: "/workspace".into(),
            host_path: "/tmp/w".into(),
            read_write: true,
            realization: "virtiofs".into(),
            role: String::new(),
        };
        let created = audit_proto::SandboxCreatedPayload {
            sandbox_id: "sb-1".into(),
            kind: "native_macos_vm".into(),
            owner_user: "u".into(),
            owning_task: String::new(),
            authorizing_capability: "cap-l".into(),
            effective_cpu_millicores: 2000,
            label: "m34".into(),
            mounts: vec![mount],
            recipe_content_hash: "abc".into(),
        };
        let v = decode_payload("sandbox.created", &created.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["kind"], "native_macos_vm");
        assert_eq!(v["effective_cpu_millicores"], 2000);
        assert_eq!(v["recipe_content_hash"], "abc");
        assert_eq!(v["mounts"][0]["guest_path"], "/workspace");
        assert_eq!(v["mounts"][0]["host_path"], "/tmp/w");
        assert_eq!(v["mounts"][0]["read_write"], true);
        assert_eq!(v["mounts"][0]["realization"], "virtiofs");
        assert_eq!(v["mounts"][0]["role"], "");

        let failed = audit_proto::SandboxCreateFailedPayload {
            spec_kind: "native_linux".into(),
            reason: "unavailable".into(),
            detail: "d".into(),
            authorizing_capability: "cap-l".into(),
        };
        let v = decode_payload("sandbox.create_failed", &failed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["spec_kind"], "native_linux");
        assert_eq!(v["reason"], "unavailable");

        let started = audit_proto::SandboxExecStartedPayload {
            sandbox_id: "sb-1".into(),
            argv_hash: "h1".into(),
            authorizing_capability: "cap-e".into(),
            wall_time_ms: 30_000,
            tty: false,
        };
        let v = decode_payload("sandbox.exec_started", &started.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["argv_hash"], "h1");
        assert_eq!(v["wall_time_ms"], 30_000);
        assert_eq!(v["tty"], false);

        let completed = audit_proto::SandboxExecCompletedPayload {
            sandbox_id: "sb-1".into(),
            argv_hash: "h1".into(),
            exit_code: 3,
            wall_time_elapsed_ms: 12,
            peak_memory_bytes: 4096,
        };
        let v = decode_payload("sandbox.exec_completed", &completed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["argv_hash"], "h1");
        assert_eq!(v["exit_code"], 3);
        assert_eq!(v["peak_memory_bytes"], 4096);

        let exec_failed = audit_proto::SandboxExecFailedPayload {
            sandbox_id: "sb-1".into(),
            argv_hash: "h2".into(),
            reason: "timeout".into(),
            detail: String::new(),
        };
        let v = decode_payload("sandbox.exec_failed", &exec_failed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["argv_hash"], "h2");
        assert_eq!(v["reason"], "timeout");

        let signal = audit_proto::SandboxSignalSentPayload {
            sandbox_id: "sb-1".into(),
            signal: "SIGTERM".into(),
            authorizing_capability: "cap-l".into(),
        };
        let v = decode_payload("sandbox.signal_sent", &signal.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["signal"], "SIGTERM");

        let destroyed = audit_proto::SandboxDestroyedPayload {
            sandbox_id: "sb-1".into(),
            reason: "driver finished".into(),
            authorizing_capability: "cap-l".into(),
        };
        let v = decode_payload("sandbox.destroyed", &destroyed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["reason"], "driver finished");
        assert_eq!(v["authorizing_capability"], "cap-l");

        let unexpected = audit_proto::SandboxUnexpectedTerminationPayload {
            sandbox_id: "sb-1".into(),
            termination_reason: "signaled".into(),
            exit_code: -1,
        };
        let v = decode_payload(
            "sandbox.unexpected_termination",
            &unexpected.encode_to_vec(),
        );
        no_stub(&v);
        assert_eq!(v["termination_reason"], "signaled");
        assert_eq!(v["exit_code"], -1);

        let orphan = audit_proto::SandboxOrphanReconciledPayload {
            sandbox_id: "sb-9".into(),
            reason: "daemon_restart".into(),
        };
        let v = decode_payload("sandbox.orphan_reconciled", &orphan.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["sandbox_id"], "sb-9");
        assert_eq!(v["reason"], "daemon_restart");
    }

    #[test]
    fn decode_payload_renders_recipe_launched_with_mounts() {
        let launched = audit_proto::RecipeLaunchedPayload {
            recipe_id: "r-1".into(),
            name: "m34".into(),
            sandbox_id: "sb-1".into(),
            lifecycle_capability_id: "cap-l".into(),
            network_policy_capability_id: "cap-n".into(),
            exec_capability_id: "cap-e".into(),
            mounts: vec![audit_proto::MountRecordProto {
                guest_path: "/harness".into(),
                host_path: String::new(),
                read_write: true,
                realization: "tmpfs".into(),
                role: "harness".into(),
            }],
            recipe_content_hash: "abc".into(),
            kind_requested: "native_vm".into(),
            agent_instructions_result: "failed".into(),
            agent_instructions_exit_code: Some(0),
        };
        let v = decode_payload("recipe.launched", &launched.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["name"], "m34");
        assert_eq!(v["exec_capability_id"], "cap-e");
        assert_eq!(v["recipe_content_hash"], "abc");
        assert_eq!(v["mounts"][0]["role"], "harness");
        assert_eq!(v["mounts"][0]["realization"], "tmpfs");
        assert_eq!(v["mounts"][0]["host_path"], "");
        assert_eq!(v["kind_requested"], "native_vm");
        assert_eq!(v["agent_instructions_result"], "failed");
        assert_eq!(
            v["agent_instructions_exit_code"], 0,
            "0 is a value, not an absence"
        );
    }

    /// future/0214: `recipe launch` says on stderr why the instructions were not
    /// installed, and nothing when the command ran or there is none. What it printed
    /// cannot steer the terminal.
    #[test]
    fn instructions_that_were_not_installed_are_one_plain_line() {
        let report =
            |result: &str, exit_code, detail: &str, stderr: &[u8]| proto::LaunchRecipeResponse {
                agent_instructions_report: Some(proto::AgentInstructionsReportProto {
                    result: result.into(),
                    exit_code,
                    detail: detail.into(),
                    stdout: Vec::new(),
                    stderr: stderr.to_vec(),
                }),
                ..Default::default()
            };
        assert_eq!(
            install_failure_line(&proto::LaunchRecipeResponse::default()),
            None
        );
        assert_eq!(
            install_failure_line(&report("ran", Some(0), "", b"hello")),
            None
        );
        assert_eq!(
            install_failure_line(&report(
                "failed",
                Some(1),
                "",
                b"first\nln: \x1b[2Jx: File exists\n\n"
            ))
            .as_deref(),
            Some("Agent instructions not installed: exit code 1: ln:  [2Jx: File exists")
        );
        assert_eq!(
            install_failure_line(&report("wall_clock", None, "it took too long", b"")).as_deref(),
            Some("Agent instructions not installed: it took too long")
        );
        let json = launch_response_to_json(&report("failed", Some(1), "", b"no")).unwrap();
        assert_eq!(json["agent_instructions_report"]["result"], "failed");
        assert_eq!(json["agent_instructions_report"]["exit_code"], 1);
        assert_eq!(
            json["agent_instructions_report"]["stderr_base64"],
            B64.encode("no")
        );
    }

    #[test]
    fn recipe_remove_names_the_kept_harness_folder() {
        let kept = remove_json(&proto::RemoveRecipeResponse {
            kept_harness_folder: "/h/.proxenos/recipes/x/harness".into(),
        });
        assert_eq!(
            kept["kept_harness_folder"],
            "/h/.proxenos/recipes/x/harness"
        );
        let none = remove_json(&proto::RemoveRecipeResponse::default());
        assert_eq!(none, json!({ "ok": true }));
    }

    #[test]
    fn decode_payload_renders_the_recipe_registry_kinds() {
        let registered = audit_proto::RecipeRegisteredPayload {
            recipe_id: "r-1".into(),
            name: "cc".into(),
            recipe_version: "1".into(),
            recipe_content_hash: "h1".into(),
            kind_requested: "native_vm".into(),
        };
        let v = decode_payload("recipe.registered", &registered.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["recipe_content_hash"], "h1");
        assert_eq!(v["kind_requested"], "native_vm");

        let removed = audit_proto::RecipeRemovedPayload {
            recipe_id: "r-1".into(),
            name: "cc".into(),
            recipe_content_hash: "h2".into(),
        };
        let v = decode_payload("recipe.removed", &removed.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["recipe_content_hash"], "h2");

        let updated = audit_proto::RecipeUpdatedPayload {
            recipe_id: "r-1".into(),
            name: "cc".into(),
            prior_content_hash: "h1".into(),
            recipe_content_hash: "h2".into(),
            changed_fields: vec!["kind_requested".into(), "name".into()],
            changes: vec![audit_proto::RecipeFieldChange {
                field: "kind_requested".into(),
                old_value: "native_vm".into(),
                new_value: "native".into(),
                added: vec![],
                removed: vec![],
            }],
        };
        let v = decode_payload("recipe.updated", &updated.encode_to_vec());
        no_stub(&v);
        assert_eq!(v["prior_content_hash"], "h1");
        assert_eq!(v["changed_fields"][1], "name");
        assert_eq!(v["changes"][0]["old_value"], "native_vm");
        assert_eq!(v["changes"][0]["new_value"], "native");
    }
}

#[cfg(all(test, unix))]
mod attach_tests {
    use super::*;

    /// A refused handshake exits 255 like any session that ended without the
    /// program's status, never with a code the program could have chosen.
    #[test]
    fn a_refused_handshake_records_why_and_exits_255() {
        let record = raw_refusal_record("sbx", &attach_raw::RawError::NoStty, None);
        assert_eq!(record["exit_status"], 255);
        assert_eq!(record["refused"], true);
        assert!(record["reason"].as_str().unwrap().contains("stty"));
        assert!(record.get("exit_code").is_none());
        // 127 (a shell's "not found") is a status the session's own exit
        // would give if it were used; -1 would map to 255 and hide that.
        let exit = proto::AttachExit {
            exit_code: 127,
            signal: 0,
        };
        let record = raw_refusal_record(
            "sbx",
            &attach_raw::RawError::EndedBeforeReady { output: Vec::new() },
            Some(&exit),
        );
        assert_eq!(
            record["exit_status"], 255,
            "the session's 127 is not the status"
        );
        assert_eq!(record["exit_code"], 127);
    }

    /// A `--raw` attach that ends before the marker (a peer close, a signal)
    /// says the program never started, and is still no refusal; any other
    /// detach keeps the record it had.
    #[test]
    fn a_detach_before_the_marker_says_the_program_never_started() {
        let record = detached_record("sbx", "SIGTERM received", true);
        assert_eq!(record["detached"], true);
        assert_eq!(record["before_ready"], true);
        assert_eq!(record["exit_status"], 255);
        assert!(record.get("refused").is_none());
        let record = detached_record("sbx", "detached with ~.", false);
        assert_eq!(record["detached"], true);
        assert!(record.get("before_ready").is_none());
        assert_eq!(record["exit_status"], 255);
    }

    /// Under `--raw` stdout is the guest program's alone, so the closing
    /// record goes to stderr; every other command keeps it on stdout.
    #[test]
    fn the_record_goes_to_stderr_only_under_raw() {
        let parse = |extra: &[&str]| {
            let mut argv = vec!["proxenos-test-client"];
            argv.extend_from_slice(extra);
            cli::Args::try_parse_from(argv).unwrap().command
        };
        assert!(record_to_stderr(&parse(&[
            "sandbox", "attach", "sbx", "--raw", "--arg", "prog"
        ])));
        assert!(!record_to_stderr(&parse(&[
            "sandbox", "attach", "sbx", "--arg", "prog"
        ])));
        assert!(!record_to_stderr(&parse(&["get-identity"])));
    }

    /// After an attach the daemon has closed the session itself, so the
    /// client sends no `CloseSession`; every other command still does.
    #[test]
    fn only_an_attach_skips_close_session() {
        let parse = |extra: &[&str]| {
            let mut argv = vec!["proxenos-test-client"];
            argv.extend_from_slice(extra);
            cli::Args::try_parse_from(argv).unwrap().command
        };
        let rows: [(&[&str], bool); 4] = [
            (&["sandbox", "attach", "sbx", "--arg", "prog"], false),
            (
                &["sandbox", "attach", "sbx", "--raw", "--arg", "prog"],
                false,
            ),
            (&["get-identity"], true),
            (&["open-session"], true),
        ];
        for (argv, owes) in rows {
            assert_eq!(owes_close_session(&parse(argv)), owes, "{argv:?}");
        }
    }

    #[test]
    fn attach_argv_defaults_tmux_and_explicit() {
        assert_eq!(attach_argv(&[], None), vec!["/bin/sh"]);
        assert_eq!(attach_argv(&["hermes".into()], None), vec!["hermes"]);
        let socket = |a: &str, b: &str| [a.to_string(), b.to_string()];
        assert_eq!(
            attach_argv(
                &[],
                Some(("main", socket("-S", "/run/proxenos-tmux-main.sock")))
            ),
            vec![
                "tmux",
                "-u",
                "-S",
                "/run/proxenos-tmux-main.sock",
                "new-session",
                "-A",
                "-s",
                "main"
            ]
        );
        assert_eq!(
            attach_argv(&[], Some(("work", socket("-L", "proxenos-work"))))[1..4],
            ["-u", "-L", "proxenos-work"]
        );
    }

    /// Linux names the server with `-L` (tmux's own 0700, owner-checked
    /// `tmux-<uid>/` directory), never a fixed path in the 1777 `/tmp`; the
    /// AVF guest keeps its `-S` path in `/run`.
    #[test]
    fn tmux_socket_args_follow_the_tier_and_refuse_one_without_tmux() {
        assert_eq!(
            tmux_socket_args("native_macos_vm", "main").unwrap(),
            ["-S", "/run/proxenos-tmux-main.sock"]
        );
        for linux in ["native_linux", "native_linux_vm"] {
            assert_eq!(
                tmux_socket_args(linux, "work").unwrap(),
                ["-L", "proxenos-work"],
                "{linux}"
            );
        }
        let windows = tmux_socket_args("native_windows_vm", "main")
            .unwrap_err()
            .to_string();
        assert!(
            windows.contains("native_windows_vm") && windows.contains("no tmux"),
            "{windows}"
        );
        for other in ["wasm_instance", "", "Native_Linux"] {
            let e = tmux_socket_args(other, "main").unwrap_err().to_string();
            assert!(e.contains(&format!("{other:?}")), "{e}");
        }
    }

    #[test]
    fn attach_env_adds_a_utf8_locale_for_tmux_only() {
        assert_eq!(attach_env(&[], true), vec!["LANG=C.UTF-8"]);
        assert!(attach_env(&[], false).is_empty());
        let mine = vec!["LANG=de_DE.UTF-8".to_string(), "X=1".to_string()];
        assert_eq!(attach_env(&mine, true), mine, "the operator's LANG wins");
    }

    fn summary(id: &str, name: &str) -> proto::SandboxSummary {
        proto::SandboxSummary {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    fn ids(v: Vec<proto::SandboxSummary>) -> Vec<String> {
        v.into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn attach_target_matches_name_prefix_then_launch_name() {
        let a = "8f314de0-1111-4111-8111-111111111111";
        let b = "3e40aa01-2222-4222-8222-222222222222";
        let running = || {
            vec![
                summary(a, "hermes-fn-8f314de0"),
                summary(b, "builder-3e40aa01"),
            ]
        };
        assert_eq!(
            ids(match_attach_target(running(), "hermes-fn-8f314de0")),
            [a]
        );
        assert_eq!(ids(match_attach_target(running(), "3e40")), [b]);
        assert_eq!(ids(match_attach_target(running(), "hermes-fn")), [a]);
        assert_eq!(ids(match_attach_target(running(), "builder")), [b]);
        assert!(match_attach_target(running(), "hermes").is_empty());
        // Hex only: a hyphen is not an id prefix.
        assert!(match_attach_target(running(), "8f314de0-").is_empty());
        assert!(match_attach_target(running(), "8f3").is_empty(), "under 4");
    }

    #[test]
    fn attach_target_launch_name_needs_the_sandboxs_own_id() {
        let a = "8f314de0-1111-4111-8111-111111111111";
        // Named like a launch of `hermes-fn`, but the suffix is not its id.
        let running = vec![summary(a, "hermes-fn-deadbeef")];
        assert!(match_attach_target(running, "hermes-fn").is_empty());
    }

    #[test]
    fn attach_target_a_direct_match_shadows_launch_names_and_ties_list() {
        let a = "8f314de0-1111-4111-8111-111111111111";
        let b = "aaaa0000-2222-4222-8222-222222222222";
        let c = "bbbb0000-3333-4333-8333-333333333333";
        // `hermes-fn` exactly, and a launch of `hermes-fn`: the exact one.
        let running = vec![summary(a, "hermes-fn"), summary(b, "hermes-fn-aaaa0000")];
        assert_eq!(ids(match_attach_target(running, "hermes-fn")), [a]);
        // Two launches of the same name: both, for the caller to list.
        let running = vec![
            summary(b, "hermes-fn-aaaa0000"),
            summary(c, "hermes-fn-bbbb0000"),
        ];
        assert_eq!(ids(match_attach_target(running, "hermes-fn")), [b, c]);
    }

    #[test]
    fn wildcard_names_are_refused_for_self_mint() {
        for w in ["*", "**", "/**", "a/**"] {
            assert!(name_is_wildcard(w), "{w:?} not treated as a wildcard");
        }
        for n in ["hermes-fn", "a*b", "builder-*x", "sbx-1"] {
            assert!(!name_is_wildcard(n), "{n:?} treated as a wildcard");
        }
    }

    #[test]
    fn self_minted_grant_is_sandbox_exec_over_exactly_the_name() {
        let g = cap_proto::CapabilityGrantProto::decode(sandbox_exec_grant("hermes-fn").as_slice())
            .unwrap();
        match g.variant {
            Some(cap_proto::capability_grant_proto::Variant::SandboxExec(e)) => {
                assert_eq!(e.sandbox_patterns, vec!["hermes-fn"]);
            }
            other => panic!("expected SandboxExec, got {other:?}"),
        }
    }

    #[test]
    fn guest_term_maps_only_the_names_debian_lacks() {
        assert_eq!(guest_term("xterm-ghostty"), "xterm-256color");
        assert_eq!(guest_term("xterm-kitty"), "xterm-256color");
        assert_eq!(guest_term("xterm-256color"), "xterm-256color");
        assert_eq!(guest_term("alacritty"), "alacritty");
        assert_eq!(guest_term(""), "");
    }
}

#[cfg(all(test, unix))]
mod sandbox_lifecycle_cap_tests {
    //! future/0073's orphan (release-readiness T13): with no
    //! `--lifecycle-cap`, `sandbox destroy` and `sandbox signal` use this
    //! session's own lifecycle capability, so a sandbox whose launcher exited
    //! can be ended from a later invocation.

    use super::*;

    fn cap(id: &str, kind: &str, revoked: bool) -> proto::CapabilitySummary {
        proto::CapabilitySummary {
            id: id.into(),
            grant_kind: kind.into(),
            binding: "session".into(),
            revoked,
            ..Default::default()
        }
    }

    /// Serve one `sandbox_dispatch` call: answer a `ListCapabilities` (when
    /// `held` is `Some`) with that list, then return the lifecycle capability
    /// id the destroy or signal request carried, or `None` if none came.
    async fn serve(
        mut peer: Connection,
        held: Option<Vec<proto::CapabilitySummary>>,
    ) -> Option<String> {
        if let Some(capabilities) = held {
            let request: proto::ClientFrame = peer.recv().await.unwrap().unwrap();
            assert!(matches!(
                request.body,
                Some(proto::client_frame::Body::ListCapabilities(ref r)) if r.scope == "session"
            ));
            peer.send(&proto::ServerFrame {
                request_id: request.request_id,
                body: Some(proto::server_frame::Body::ListCapabilities(
                    proto::ListCapabilitiesResponse { capabilities },
                )),
            })
            .await
            .unwrap();
        }
        let request: proto::ClientFrame = peer.recv().await.ok()??;
        let (cap, body) = match request.body {
            Some(proto::client_frame::Body::SandboxDestroy(r)) => (
                r.lifecycle_capability_id,
                proto::server_frame::Body::SandboxDestroy(proto::SandboxDestroyResponse {}),
            ),
            Some(proto::client_frame::Body::SandboxSignal(r)) => (
                r.lifecycle_capability_id,
                proto::server_frame::Body::SandboxSignal(proto::SandboxSignalResponse {}),
            ),
            other => panic!("expected a destroy or a signal, got {other:?}"),
        };
        peer.send(&proto::ServerFrame {
            request_id: request.request_id,
            body: Some(body),
        })
        .await
        .unwrap();
        Some(cap)
    }

    fn destroy(lifecycle_cap: Option<&str>) -> cli::SandboxCommand {
        cli::SandboxCommand::Destroy {
            sandbox_id: "11111111-1111-1111-1111-111111111111".into(),
            reason: "client_requested".into(),
            lifecycle_cap: lifecycle_cap.map(str::to_string),
        }
    }

    fn signal(lifecycle_cap: Option<&str>) -> cli::SandboxCommand {
        cli::SandboxCommand::Signal {
            sandbox_id: "11111111-1111-1111-1111-111111111111".into(),
            signal: "term".into(),
            lifecycle_cap: lifecycle_cap.map(str::to_string),
        }
    }

    async fn run(
        cmd: cli::SandboxCommand,
        held: Option<Vec<proto::CapabilitySummary>>,
    ) -> (anyhow::Result<Value>, Option<String>) {
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        let mut conn = Connection::from_uds_server(client).unwrap();
        let peer = Connection::from_uds_server(server).unwrap();
        let serving = tokio::spawn(serve(peer, held));
        let result = sandbox_dispatch(&mut conn, &cmd).await;
        drop(conn);
        (result, serving.await.unwrap())
    }

    #[tokio::test]
    async fn without_the_flag_both_doors_use_the_sessions_live_lifecycle_capability() {
        let held = || {
            Some(vec![
                cap("revoked-lc", "sandbox_lifecycle", true),
                cap("pool", "pool_manage", false),
                cap("live-lc", "sandbox_lifecycle", false),
            ])
        };
        for cmd in [destroy(None), signal(None)] {
            let (result, sent) = run(cmd, held()).await;
            result.unwrap();
            assert_eq!(sent.as_deref(), Some("live-lc"));
        }
    }

    #[tokio::test]
    async fn without_a_held_lifecycle_capability_nothing_is_sent() {
        let held = || {
            Some(vec![
                cap("revoked-lc", "sandbox_lifecycle", true),
                cap("pool", "pool_manage", false),
            ])
        };
        for cmd in [destroy(None), signal(None)] {
            let (result, sent) = run(cmd, held()).await;
            let err = result.unwrap_err().to_string();
            assert!(err.contains("no sandbox_lifecycle capability"), "{err}");
            assert_eq!(sent, None);
        }
    }

    #[tokio::test]
    async fn an_explicit_flag_is_sent_as_given_without_discovery() {
        for cmd in [destroy(Some("given")), signal(Some("given"))] {
            let (result, sent) = run(cmd, None).await;
            result.unwrap();
            assert_eq!(sent.as_deref(), Some("given"));
        }
    }
}
