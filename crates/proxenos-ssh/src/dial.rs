// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The wire half: the three RPCs that turn an IPC connection into the
//! tag-102 byte relay, the relay pump itself, and the tag-103 read.
//!
//! The pump is the test-client's attach pump minus raw mode and SIGWINCH
//! (ssh owns the terminal; this process sees only ssh's transport bytes).
//! It KEEPS relaying after local stdin EOF: the wire has no half-close
//! frame, and tearing down on EOF would discard the target's last bytes
//! for a piped driver. Under OpenSSH the ProxyCommand's lifetime is
//! signal-terminated at session end, so nothing lingers; the consequence
//! for a manual driver is that `dial` is not a netcat (README).

use std::io::Write as _;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;

/// This client's read size and the door's post-switch chunk bound in BOTH
/// directions (`SSH_CHUNK_MAX` on the daemon side): an oversize chunk ends
/// the relay, so the reader never produces one.
const CHUNK_MAX: usize = 64 * 1024;
/// Backpressure depth from stdin to the daemon: at most 16 × 64 KiB in
/// flight before the reading thread blocks ssh's writes.
const STDIN_QUEUE: usize = 16;
/// ONE deadline over the three pre-switch RPCs. A hung daemon must fail
/// the ProxyCommand rather than hang ssh's connect forever.
const PRESWITCH_TIMEOUT: Duration = Duration::from_secs(30);
/// `SshClosed.reason` for a clean target close — the one zero exit.
const CLOSE_EOF: &str = "eof";

pub const EXIT_OK: i32 = 0;
/// ssh reports "proxy command exited with status 255" — the same status
/// ssh itself uses for a failed connection.
pub const EXIT_FAILURE: i32 = 255;

/// A daemon refusal, rendered exactly `proxenos-ssh: <code>: <message>`
/// on stderr (ssh inherits the ProxyCommand's stderr — this line is what
/// the operator reads when a dial is refused; future/0096).
#[derive(Debug)]
struct DaemonError {
    code: String,
    message: String,
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DaemonError {}

/// The ProxyCommand: session → SshDial capability → tag 102 → relay.
/// Returns the process exit code; every pre-switch failure is an `Err`
/// (the caller prints it and exits 255).
pub async fn dial(conn: &mut Connection, uuid: &str) -> Result<i32> {
    tokio::time::timeout(PRESWITCH_TIMEOUT, async {
        open_session(conn).await?;
        let capability_id = issue_dial_capability(conn, uuid).await?;
        switch_to_relay(conn, uuid, &capability_id).await
    })
    .await
    .map_err(|_| anyhow!("no answer from proxd within {PRESWITCH_TIMEOUT:?}"))??;
    Ok(relay(conn).await)
}

/// The KnownHostsCommand: session → tag 103 → one line per pin. The `*`
/// host pattern is scoped to this command invocation, whose daemon query is
/// already bound to `uuid`; it matches aliases and non-default ports without
/// putting OpenSSH's unescaped `%H` token into a shell command. Empty output
/// is "no pin yet" — exit 0.
pub async fn known_hosts(conn: &mut Connection, uuid: &str) -> Result<i32> {
    tokio::time::timeout(PRESWITCH_TIMEOUT, async {
        open_session(conn).await?;
        let lines = query_known_hosts(conn, uuid).await?;
        let mut out = std::io::stdout().lock();
        for line in &lines {
            writeln!(out, "* {line}").context("write stdout")?;
        }
        out.flush().context("flush stdout")?;
        // Best effort: the daemon closes the session with the connection
        // anyway.
        let _ = close_session(conn).await;
        Ok::<(), anyhow::Error>(())
    })
    .await
    .map_err(|_| anyhow!("no answer from proxd within {PRESWITCH_TIMEOUT:?}"))??;
    Ok(EXIT_OK)
}

async fn open_session(conn: &mut Connection) -> Result<()> {
    let frame = proto::ClientFrame {
        request_id: 1,
        body: Some(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "proxenos-ssh".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: String::new(),
            },
        )),
    };
    conn.send(&frame).await.context("send OpenSession")?;
    match answer(conn, "OpenSession").await?.body {
        Some(proto::server_frame::Body::OpenSession(_)) => Ok(()),
        Some(proto::server_frame::Body::Error(e)) => Err(daemon_error(e)),
        other => bail!("unexpected answer to OpenSession: {other:?}"),
    }
}

/// Mint the per-dial `SshDial { [uuid] }` capability, session-bound, no
/// expiry (the session ends with this process), labelled for the audit
/// trail (`capability.issued`).
async fn issue_dial_capability(conn: &mut Connection, uuid: &str) -> Result<String> {
    let grant = CapabilityGrant::SshDial {
        target_device_uuids: vec![uuid.to_string()],
    };
    let frame = proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::IssueCapability(
            proto::IssueCapabilityRequest {
                grant_payload: encode_grant(&grant),
                binding: "session".into(),
                expires_at: String::new(),
                label: "proxenos-ssh dial".into(),
            },
        )),
    };
    conn.send(&frame).await.context("send IssueCapability")?;
    match answer(conn, "IssueCapability").await?.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => Ok(r.capability_id),
        Some(proto::server_frame::Body::Error(e)) => Err(daemon_error(e)),
        other => bail!("unexpected answer to IssueCapability: {other:?}"),
    }
}

/// Tag 102. The OK IS the mode switch: after it the connection carries
/// `SshClientFrame` / `SshServerFrame` and never returns to RPC mode.
async fn switch_to_relay(conn: &mut Connection, uuid: &str, capability_id: &str) -> Result<()> {
    let frame = proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::SshDial(proto::SshDialRequest {
            target_device_uuid: uuid.to_string(),
            // "" ⇒ "ssh": the closed TARGET_SERVICES vocabulary.
            target_service: String::new(),
            dial_capability_id: capability_id.to_string(),
        })),
    };
    conn.send(&frame).await.context("send SshDial")?;
    match answer(conn, "SshDial").await?.body {
        Some(proto::server_frame::Body::SshDial(_)) => Ok(()),
        Some(proto::server_frame::Body::Error(e)) => Err(daemon_error(e)),
        other => bail!("unexpected answer to SshDial: {other:?}"),
    }
}

/// Tag 103: `lines` are `"<type> <base64>"`, the caller prefixes the token.
async fn query_known_hosts(conn: &mut Connection, uuid: &str) -> Result<Vec<String>> {
    let frame = proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::SshKnownHosts(
            proto::SshKnownHostsRequest {
                host: uuid.to_string(),
            },
        )),
    };
    conn.send(&frame).await.context("send SshKnownHosts")?;
    match answer(conn, "SshKnownHosts").await?.body {
        Some(proto::server_frame::Body::SshKnownHosts(r)) => Ok(r.lines),
        Some(proto::server_frame::Body::Error(e)) => Err(daemon_error(e)),
        other => bail!("unexpected answer to SshKnownHosts: {other:?}"),
    }
}

async fn close_session(conn: &mut Connection) -> Result<()> {
    let frame = proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::CloseSession(
            proto::CloseSessionRequest {},
        )),
    };
    conn.send(&frame).await?;
    let _ = answer(conn, "CloseSession").await?;
    Ok(())
}

async fn answer(conn: &mut Connection, what: &str) -> Result<proto::ServerFrame> {
    conn.recv()
        .await
        .with_context(|| format!("receive the answer to {what}"))?
        .ok_or_else(|| anyhow!("proxd closed the connection before answering {what}"))
}

fn daemon_error(e: proto::Error) -> anyhow::Error {
    DaemonError {
        code: e.code,
        message: e.message,
    }
    .into()
}

/// The post-switch pump. Runs until the daemon's `closed` frame, the
/// daemon closing the connection, a relay error, or ssh going away
/// (stdout EPIPE) — NOT until stdin EOF (module docs).
async fn relay(conn: &mut Connection) -> i32 {
    let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDIN_QUEUE);
    std::thread::spawn(move || {
        use std::io::Read as _;
        let mut stdin = std::io::stdin().lock();
        let mut buf = vec![0u8; CHUNK_MAX];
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

    // `stdin_rx` retires to None on local EOF so the select stops polling a
    // closed receiver; the inbound arm keeps running.
    let mut stdin_rx = Some(stdin_rx);
    enum Step {
        Inbound(Result<Option<proto::SshServerFrame>, proxenos_ipc::IpcError>),
        Stdin(Option<Vec<u8>>),
    }
    loop {
        let step = tokio::select! {
            inbound = conn.recv::<proto::SshServerFrame>() => Step::Inbound(inbound),
            chunk = async {
                match stdin_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => Step::Stdin(chunk),
        };
        match step {
            Step::Inbound(Ok(Some(frame))) => match frame.body {
                Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => {
                    let mut out = std::io::stdout().lock();
                    if let Err(e) = out.write_all(&chunk).and_then(|()| out.flush()) {
                        // ssh went away: nothing left to relay to.
                        eprintln!("proxenos-ssh: stdout: {e}");
                        return EXIT_FAILURE;
                    }
                }
                Some(proto::ssh_server_frame::Body::Closed(closed)) => {
                    if closed.reason == CLOSE_EOF {
                        return EXIT_OK;
                    }
                    eprintln!(
                        "proxenos-ssh: relay closed: {} ({} B up, {} B down)",
                        closed.reason, closed.bytes_up, closed.bytes_down
                    );
                    return EXIT_FAILURE;
                }
                // An empty body: a newer daemon's frame this client does
                // not know; ignore rather than die.
                None => {}
            },
            Step::Inbound(Ok(None)) => {
                eprintln!("proxenos-ssh: proxd closed the relay without a closed frame");
                return EXIT_FAILURE;
            }
            Step::Inbound(Err(e)) => {
                eprintln!("proxenos-ssh: relay: {e}");
                return EXIT_FAILURE;
            }
            Step::Stdin(Some(chunk)) => {
                let frame = proto::SshClientFrame {
                    body: Some(proto::ssh_client_frame::Body::StdinChunk(chunk)),
                };
                if let Err(e) = conn.send(&frame).await {
                    eprintln!("proxenos-ssh: relay: {e}");
                    return EXIT_FAILURE;
                }
            }
            Step::Stdin(None) => stdin_rx = None,
        }
    }
}
