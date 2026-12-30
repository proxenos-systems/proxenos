// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! PTY attach (v1.0/8.5) — the in-app terminal over the tag-91 mode
//! switch.
//!
//! The tag-91 OK turns its connection into a raw bidirectional PTY
//! pipe, so the app's long-lived session connection can never carry an
//! attach. Each terminal therefore rides its **own** connection +
//! session (the live-e2e pattern, `tests/common/mod.rs`): capabilities
//! are session-bound (`check_binding` rejects cross-session use), so
//! the attach session mints its own `SandboxExec` scoped to exactly
//! the target sandbox's name via its seeded `CapabilityIssue` — the
//! ADR-0007 scoped-minting pattern. Dropping the connection at
//! terminal close ends the session, which cascade-revokes the minted
//! capability: cleanup is structural. No new authority anywhere — the
//! daemon gates tag 91 exactly like exec, before the mode switch.
//!
//! Output bytes reach the frontend over a `tauri::ipc::Channel` with
//! **raw** payloads (`InvokeResponseBody::Raw` — an ArrayBuffer in the
//! WebView, fed to xterm.js verbatim; the 8.5 transport benchmark
//! picked raw over base64-events, numbers in the milestone commit).
//! Lifecycle (exit/disconnect) rides the [`ATTACH_EXIT_EVENT`] Tauri
//! event; stdin/resize are plain invokes (typing-rate payloads).

use crate::audit::query_all_and_left_out;
use crate::daemon::DaemonState;
use crate::types::{AppError, AttachExitEvent};
use prost::Message;
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_recipes::types::{MountRole, mount_role_str};
use std::collections::HashMap;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{Emitter, Manager};
use tokio::sync::{Mutex, mpsc};

/// The terminal-lifecycle Tauri event. The frontend listener name
/// lives in `app/src/lib/attach.svelte.ts` — keep the two in lockstep
/// (the payload type is the codegen'd `AttachExitEvent`).
pub const ATTACH_EXIT_EVENT: &str = "attach-exit";

enum PumpMsg {
    Stdin(Vec<u8>),
    Resize(u16, u16),
    Close,
}

pub(crate) struct AttachHandle {
    tx: mpsc::UnboundedSender<PumpMsg>,
}

/// Tauri-managed state: the open terminal sessions, by attach id.
#[derive(Default)]
pub struct AttachRegistry {
    sessions: Mutex<HashMap<String, AttachHandle>>,
}

/// One RPC round-trip on the attach connection (pre-mode-switch only;
/// this is deliberately NOT a `DaemonSession` — the connection stops
/// speaking `ServerFrame` the moment the attach OK arrives).
async fn rpc(
    conn: &mut Connection,
    rid: &mut u64,
    body: proto::client_frame::Body,
) -> Result<proto::server_frame::Body, AppError> {
    *rid += 1;
    conn.send(&proto::ClientFrame {
        request_id: *rid,
        body: Some(body),
    })
    .await
    .map_err(|e| AppError::local("io", format!("send on attach connection: {e}")))?;
    let resp: proto::ServerFrame = conn
        .recv()
        .await
        .map_err(|e| AppError::local("io", format!("recv on attach connection: {e}")))?
        .ok_or_else(|| AppError::local("io", "attach connection closed"))?;
    match resp.body {
        Some(proto::server_frame::Body::Error(e)) => Err(AppError {
            code: e.code,
            message: e.message,
        }),
        Some(body) => Ok(body),
        None => Err(AppError::local("io", "empty server frame")),
    }
}

/// Open a terminal: a fresh connection + session, a self-minted
/// `SandboxExec` for the sandbox's name, the tag-91 attach, then the
/// pump. Returns the attach id; output flows on `on_data`, lifecycle
/// on [`ATTACH_EXIT_EVENT`].
// A Tauri command's parameter list IS its invoke wire shape (three of
// the eight are injected state); folding args into a struct would be
// indirection for the linter's sake.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn attach_open(
    app: tauri::AppHandle,
    daemon: tauri::State<'_, DaemonState>,
    registry: tauri::State<'_, AttachRegistry>,
    sandbox_id: String,
    argv: Vec<String>,
    rows: u32,
    cols: u32,
    on_data: Channel<InvokeResponseBody>,
) -> Result<String, AppError> {
    let conn = open_attached(&daemon, sandbox_id, argv, rows, cols).await?;

    let attach_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::unbounded_channel();
    registry
        .sessions
        .lock()
        .await
        .insert(attach_id.clone(), AttachHandle { tx });
    spawn_pump(app, attach_id.clone(), conn, rx, on_data);
    Ok(attach_id)
}

/// Everything of [`attach_open`] that talks to the daemon: the returned
/// connection has switched to the terminal's bytes.
async fn open_attached(
    daemon: &DaemonState,
    sandbox_id: String,
    argv: Vec<String>,
    rows: u32,
    cols: u32,
) -> Result<Connection, AppError> {
    // The socket comes from the main session's discovery — a terminal
    // without a connected control plane has no context to live in. The
    // launches are read here too, before anything is opened or minted: a
    // failed read leaves nothing behind.
    let (socket_path, (launches, left_out)) = {
        let mut slot = daemon.lock().await;
        let session = slot
            .as_mut()
            .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
        let launches = query_all_and_left_out(session, "recipe.launched").await?;
        (session.socket_path().to_path_buf(), launches)
    };
    let working_dir = workspace_folder(&launches, left_out, &sandbox_id)?;

    let mut conn = Connection::connect(&socket_path).await.map_err(|e| {
        AppError::local(
            "io",
            format!("connect attach session at {}: {e}", socket_path.display()),
        )
    })?;
    let mut rid = 0u64;

    let open = rpc(
        &mut conn,
        &mut rid,
        proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
            client_name: "proxenos-app-terminal".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            client_host: String::new(),
        }),
    )
    .await?;
    let proto::server_frame::Body::OpenSession(_) = open else {
        return Err(AppError::local("io", "unexpected response to OpenSession"));
    };

    // The sandbox's name scopes the minted exec capability (get is
    // owner-scoped, so this also confirms the target exists and is
    // ours before any minting).
    let got = rpc(
        &mut conn,
        &mut rid,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.clone(),
        }),
    )
    .await?;
    let proto::server_frame::Body::SandboxGet(got) = got else {
        return Err(AppError::local("io", "unexpected response to SandboxGet"));
    };
    let summary = got
        .sandbox
        .ok_or_else(|| AppError::local("not_found", "sandbox not found"))?;
    if !summary.terminated_at.is_empty() {
        return Err(AppError::local(
            "not_found",
            format!(
                "sandbox already terminated ({})",
                summary.termination_reason
            ),
        ));
    }

    let grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name.clone()],
    };
    let issued = rpc(
        &mut conn,
        &mut rid,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: encode_grant(&grant),
            binding: "session".into(),
            expires_at: String::new(),
            label: "app-terminal".into(),
        }),
    )
    .await?;
    let proto::server_frame::Body::IssueCapability(issued) = issued else {
        return Err(AppError::local(
            "io",
            "unexpected response to IssueCapability",
        ));
    };

    // The mode switch: the empty OK is the last ServerFrame this
    // connection ever speaks.
    let ok = rpc(
        &mut conn,
        &mut rid,
        proto::client_frame::Body::SandboxAttach(proto::SandboxAttachRequest {
            sandbox_id,
            exec_capability_id: issued.capability_id,
            argv,
            env: vec![],
            working_dir,
            rows,
            cols,
            term: String::new(),
        }),
    )
    .await?;
    let proto::server_frame::Body::SandboxAttach(_) = ok else {
        return Err(AppError::local(
            "io",
            "unexpected response to SandboxAttach",
        ));
    };
    Ok(conn)
}

/// Where the sandbox's own launch put the workspace, which an edit of the
/// recipe since then does not change. Empty without one (a raw create, a
/// launch whose setup still runs or has failed, a recipe with no workspace):
/// the program then starts in the guest's `/`. Only the payload names the
/// sandbox, so an entry that does not decode, or came without its payload
/// (`left_out`), may be this one's: an error, unless its own entry is found.
fn workspace_folder(
    launches: &[proto::AuditEntry],
    left_out: bool,
    sandbox_id: &str,
) -> Result<String, AppError> {
    let mut unreadable = left_out;
    for e in launches {
        match audit_proto::RecipeLaunchedPayload::decode(e.payload.as_slice()) {
            Ok(p) if p.sandbox_id == sandbox_id => {
                let role = mount_role_str(MountRole::Workspace);
                let workspace = p.mounts.into_iter().find(|m| m.role == role);
                return Ok(workspace.map(|m| m.guest_path).unwrap_or_default());
            }
            Ok(_) => {}
            Err(_) => unreadable = true,
        }
    }
    if unreadable {
        return Err(AppError::local(
            "io",
            "a recipe.launched entry cannot be read, and none names this sandbox",
        ));
    }
    Ok(String::new())
}

/// The per-terminal pump: client messages out, PTY bytes in. Ends on
/// the guest Exit frame, a dead connection, or a Close — each path
/// emits [`ATTACH_EXIT_EVENT`], drops the registry entry, and drops
/// the connection (session close cascade-revokes the minted
/// capability; daemon-side disconnect is SIGHUP — no reattach in
/// v1.0, `docs/future/0019`).
fn spawn_pump(
    app: tauri::AppHandle,
    attach_id: String,
    mut conn: Connection,
    mut rx: mpsc::UnboundedReceiver<PumpMsg>,
    on_data: Channel<InvokeResponseBody>,
) {
    tauri::async_runtime::spawn(async move {
        let exit: (Option<i32>, Option<i32>) = loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(PumpMsg::Stdin(bytes)) => {
                        let frame = proto::AttachClientFrame {
                            body: Some(proto::attach_client_frame::Body::StdinChunk(bytes)),
                        };
                        if conn.send(&frame).await.is_err() {
                            break (None, None);
                        }
                    }
                    Some(PumpMsg::Resize(rows, cols)) => {
                        let frame = proto::AttachClientFrame {
                            body: Some(proto::attach_client_frame::Body::Resize(
                                proto::AttachResize {
                                    rows: u32::from(rows),
                                    cols: u32::from(cols),
                                },
                            )),
                        };
                        if conn.send(&frame).await.is_err() {
                            break (None, None);
                        }
                    }
                    Some(PumpMsg::Close) | None => break (None, None),
                },
                frame = conn.recv::<proto::AttachServerFrame>() => match frame {
                    Ok(Some(f)) => match f.body {
                        Some(proto::attach_server_frame::Body::OutputChunk(bytes)) => {
                            let _ = on_data.send(InvokeResponseBody::Raw(bytes));
                        }
                        Some(proto::attach_server_frame::Body::Exit(e)) => {
                            break (
                                Some(e.exit_code),
                                (e.signal != 0).then_some(e.signal),
                            );
                        }
                        None => {}
                    },
                    _ => break (None, None),
                },
            }
        };
        let state = app.state::<AttachRegistry>();
        state.sessions.lock().await.remove(&attach_id);
        let _ = app.emit(
            ATTACH_EXIT_EVENT,
            &AttachExitEvent {
                attach_id,
                exit_code: exit.0,
                signal: exit.1,
            },
        );
        // `conn` drops here: session closed, minted capability
        // cascade-revoked.
    });
}

/// Terminal keystrokes (xterm `onData` strings, UTF-8). Raw-mode
/// semantics live guest-side: Ctrl-C is just byte 0x03.
#[tauri::command]
pub async fn attach_stdin(
    registry: tauri::State<'_, AttachRegistry>,
    attach_id: String,
    data: String,
) -> Result<(), AppError> {
    let sessions = registry.sessions.lock().await;
    let handle = sessions
        .get(&attach_id)
        .ok_or_else(|| AppError::local("not_found", "no such terminal session"))?;
    handle
        .tx
        .send(PumpMsg::Stdin(data.into_bytes()))
        .map_err(|_| AppError::local("io", "terminal session ended"))
}

/// Propagate a terminal resize (→ `TIOCSWINSZ` in-guest).
#[tauri::command]
pub async fn attach_resize(
    registry: tauri::State<'_, AttachRegistry>,
    attach_id: String,
    rows: u16,
    cols: u16,
) -> Result<(), AppError> {
    let sessions = registry.sessions.lock().await;
    let handle = sessions
        .get(&attach_id)
        .ok_or_else(|| AppError::local("not_found", "no such terminal session"))?;
    handle
        .tx
        .send(PumpMsg::Resize(rows, cols))
        .map_err(|_| AppError::local("io", "terminal session ended"))
}

/// Close a terminal: the pump drops the connection (daemon-side
/// hangup, SIGHUP to the guest process). Idempotent.
#[tauri::command]
pub async fn attach_close(
    registry: tauri::State<'_, AttachRegistry>,
    attach_id: String,
) -> Result<(), AppError> {
    let sessions = registry.sessions.lock().await;
    if let Some(handle) = sessions.get(&attach_id) {
        let _ = handle.tx.send(PumpMsg::Close);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::DaemonSession;
    use std::sync::Arc;

    /// One `recipe.launched` entry: its sandbox, and each mount's role and
    /// guest path.
    fn launched(sandbox_id: &str, mounts: &[(&str, &str)]) -> proto::AuditEntry {
        let mounts = mounts
            .iter()
            .map(|(role, guest_path)| audit_proto::MountRecordProto {
                role: (*role).into(),
                guest_path: (*guest_path).into(),
                ..Default::default()
            })
            .collect();
        proto::AuditEntry {
            sequence: 1,
            payload: audit_proto::RecipeLaunchedPayload {
                sandbox_id: sandbox_id.into(),
                mounts,
                ..Default::default()
            }
            .encode_to_vec(),
            ..Default::default()
        }
    }

    /// What the stub daemon was asked on both connections, in order, and the
    /// start folder of the attach.
    #[derive(Default)]
    struct Asked {
        rpcs: Vec<&'static str>,
        working_dir: Option<String>,
    }

    /// The stub's answer. `launches` is its `recipe.launched` stream; `None`
    /// refuses to read it.
    fn answer(
        asked: &mut Asked,
        launches: Option<&[proto::AuditEntry]>,
        body: proto::client_frame::Body,
    ) -> proto::server_frame::Body {
        use proto::client_frame::Body as C;
        use proto::server_frame::Body as S;
        let refuse = |code: &str| {
            S::Error(proto::Error {
                code: code.into(),
                message: "refused by the stub".into(),
            })
        };
        match body {
            C::QueryAudit(q) => {
                asked.rpcs.push("query_audit");
                assert_eq!(q.event_kind_filter, "recipe.launched");
                match launches {
                    Some(entries) => S::QueryAudit(proto::QueryAuditLogResponse {
                        entries: entries.to_vec(),
                        more: Some(false),
                    }),
                    None => refuse("internal"),
                }
            }
            C::OpenSession(_) => {
                asked.rpcs.push("open_session");
                S::OpenSession(proto::OpenSessionResponse::default())
            }
            C::SandboxGet(r) => {
                asked.rpcs.push("sandbox_get");
                S::SandboxGet(proto::SandboxGetResponse {
                    sandbox: Some(proto::SandboxSummary {
                        id: r.sandbox_id,
                        name: "pi-1".into(),
                        ..Default::default()
                    }),
                })
            }
            C::IssueCapability(_) => {
                asked.rpcs.push("issue_capability");
                S::IssueCapability(proto::IssueCapabilityResponse {
                    capability_id: "exec".into(),
                })
            }
            C::SandboxAttach(r) => {
                asked.rpcs.push("sandbox_attach");
                asked.working_dir = Some(r.working_dir);
                S::SandboxAttach(proto::SandboxAttachResponse {})
            }
            _ => refuse("bad_request"),
        }
    }

    /// Opens a terminal in the sandbox `mine` against a stub daemon.
    async fn open(launches: Option<Vec<proto::AuditEntry>>) -> (Result<(), AppError>, Asked) {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("stub.sock");
        let listener = proxenos_ipc::Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let asked = Arc::new(std::sync::Mutex::new(Asked::default()));
        let seen = asked.clone();
        // The main session's connection, then the terminal's own.
        let stub = tokio::spawn(async move {
            let launches = Arc::new(launches);
            loop {
                let (_peer, mut conn) = listener.accept().await.unwrap();
                let (seen, launches) = (seen.clone(), launches.clone());
                tokio::spawn(async move {
                    while let Ok(Some(frame)) = conn.recv::<proto::ClientFrame>().await {
                        let body = answer(
                            &mut seen.lock().unwrap(),
                            launches.as_deref(),
                            frame.body.unwrap(),
                        );
                        let _ = conn
                            .send(&proto::ServerFrame {
                                request_id: frame.request_id,
                                body: Some(body),
                            })
                            .await;
                    }
                });
            }
        });
        let daemon = DaemonState::default();
        *daemon.lock().await = Some(DaemonSession::over_stub(
            Connection::connect(&socket).await.unwrap(),
            "main",
            socket,
            dir.path().to_path_buf(),
        ));
        let opened = open_attached(&daemon, "mine".into(), vec!["pi".into()], 24, 80).await;
        stub.abort();
        let asked = std::mem::take(&mut *asked.lock().unwrap());
        (opened.map(drop), asked)
    }

    /// owed release-readiness t4/22: a program that starts in the guest's `/`
    /// cannot write the person's files.
    #[tokio::test]
    async fn a_terminal_starts_in_the_workspace_of_its_own_launch() {
        let harness = ("harness", "/harness");
        for (what, launches, want) in [
            (
                "the usual workspace",
                vec![launched("mine", &[harness, ("workspace", "/workspace")])],
                "/workspace",
            ),
            (
                "a workspace elsewhere",
                vec![launched("mine", &[("workspace", "/project")])],
                "/project",
            ),
            (
                "another sandbox's entry on each side",
                vec![
                    launched("before", &[("workspace", "/before")]),
                    launched("mine", &[("workspace", "/workspace")]),
                    launched("after", &[("workspace", "/after")]),
                ],
                "/workspace",
            ),
            (
                "no workspace mount",
                vec![
                    launched("mine", &[harness]),
                    launched("other", &[("workspace", "/other")]),
                ],
                "",
            ),
            (
                "no launch entry, as after a raw create",
                vec![launched("other", &[("workspace", "/other")])],
                "",
            ),
        ] {
            let (opened, asked) = open(Some(launches)).await;
            opened.unwrap_or_else(|e| panic!("{what}: {}", e.message));
            assert_eq!(asked.working_dir.as_deref(), Some(want), "{what}");
        }
    }

    /// The launch entry is read first: when that fails, the person sees why,
    /// and no terminal session or capability is left behind.
    #[tokio::test]
    async fn a_failed_read_of_the_launches_opens_no_terminal() {
        let (opened, asked) = open(None).await;
        assert_eq!(asked.rpcs, ["query_audit"]);
        assert_eq!(opened.unwrap_err().code, "internal");
        assert_eq!(asked.working_dir, None);
    }

    /// An entry that does not decode, and one that came without its payload.
    fn unreadable() -> [(&'static str, proto::AuditEntry); 2] {
        let undecodable = proto::AuditEntry {
            sequence: 1,
            payload: vec![0xff],
            ..Default::default()
        };
        let left_out = proto::AuditEntry {
            sequence: 1,
            payload_bytes_left_out: Some(17_000_000),
            ..Default::default()
        };
        [("undecodable", undecodable), ("left out", left_out)]
    }

    /// An unreadable entry may be the sandbox's own: without a readable one of
    /// its own, no terminal opens in `/` in its place.
    #[tokio::test]
    async fn an_unreadable_launch_entry_is_not_taken_for_an_absent_one() {
        for (what, entry) in unreadable() {
            let other = launched("other", &[("workspace", "/other")]);
            let (opened, asked) = open(Some(vec![entry, other])).await;
            assert_eq!(asked.rpcs, ["query_audit"], "{what}");
            assert_eq!(opened.unwrap_err().code, "io", "{what}");
        }
    }

    /// An unreadable entry, before or after its own, does not stop the terminal
    /// of a sandbox whose own entry is there.
    #[tokio::test]
    async fn an_unreadable_launch_entry_stops_no_sandbox_with_its_own() {
        for (what, entry) in unreadable() {
            let mine = launched("mine", &[("workspace", "/workspace")]);
            for launches in [vec![entry.clone(), mine.clone()], vec![mine, entry]] {
                let (opened, asked) = open(Some(launches)).await;
                opened.unwrap_or_else(|e| panic!("{what}: {}", e.message));
                assert_eq!(asked.working_dir.as_deref(), Some("/workspace"), "{what}");
            }
        }
    }
}
