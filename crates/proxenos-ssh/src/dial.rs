// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The wire half: the three RPCs that turn an IPC connection into the
//! tag-102 byte relay, the relay pump itself, and the tag-103 read.
//!
//! The pump is the test-client's attach pump minus raw mode and SIGWINCH
//! (ssh owns the terminal; this process sees only ssh's transport bytes).
//! On Unix it KEEPS relaying after local stdin EOF: the wire has no
//! half-close frame, and tearing down on EOF would discard the target's
//! last bytes for a piped driver. Under OpenSSH the ProxyCommand's lifetime
//! is signal-terminated at session end, so nothing lingers; the consequence
//! for a manual driver is that `dial` is not a netcat (README,
//! future/0146).
//!
//! On Windows (2026-10-26, owed/gortyn/phase-8/04) local stdin EOF ENDS the
//! relay. No signal reaches a ProxyCommand whose ssh.exe died, so EOF is the
//! only notice this process gets: before, a dead ssh.exe left the dial
//! holding the mesh stream and the target's session open. The one shipped
//! driver there is Win32-OpenSSH, which closes the ProxyCommand's stdin
//! only when ssh.exe is exiting (after writing its DISCONNECT) or dead, so
//! no byte it still wants is dropped; a piped manual driver does lose the
//! target's later bytes, with exit 0 (README). A stdin read fault is not
//! EOF: on Windows it ends the relay as a failure, on Unix it parks as EOF
//! does.

use std::future::Future;
use std::io::Write as _;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;

/// This client's read size and the door's post-switch chunk bound in BOTH
/// directions — the workspace's ONE `proxenos_types::SSH_CHUNK_MAX`, shared
/// with the daemon so the two ends cannot drift: an oversize chunk ends the
/// relay, so the reader never produces one.
const CHUNK_MAX: usize = proxenos_types::SSH_CHUNK_MAX;
/// Backpressure depth from stdin to the daemon: at most 16 × 64 KiB in
/// flight before the reading thread blocks ssh's writes.
const STDIN_QUEUE: usize = 16;
/// Backpressure depth from the daemon to stdout. The writer lives on its own
/// thread so a full ssh read pipe cannot stop the independent stdin direction.
const STDOUT_QUEUE: usize = 16;
/// ONE deadline over daemon connection and the three pre-switch RPCs. A
/// busy pipe or hung daemon must fail rather than hang ssh's connect forever.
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

/// The one budget over daemon connection and every pre-switch RPC, minted
/// HERE: each door invokes its connect closure inside `work`, so a caller
/// has no way to connect outside it (a convention in `main.rs` was the
/// previous shape, and nothing enforced it). The relay is deliberately
/// outside — a session runs for hours. `endpoint` names the daemon in the
/// refusal: the fast-failure path already named it; the timeout path did
/// not.
async fn before_preswitch_deadline<T>(
    endpoint: &str,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(PRESWITCH_TIMEOUT, work)
        .await
        .map_err(|_| {
            anyhow!("no connection or answer from proxd at {endpoint} within {PRESWITCH_TIMEOUT:?}")
        })?
}

/// The ProxyCommand: connect → session → SshDial capability → tag 102 →
/// relay. `connect` runs INSIDE the pre-switch budget; `endpoint` is its
/// name for the timeout refusal. Returns the process exit code; every
/// pre-switch failure is an `Err` (the caller prints it and exits 255).
pub async fn dial(
    endpoint: &str,
    connect: impl AsyncFnOnce() -> Result<Connection>,
    uuid: &str,
) -> Result<i32> {
    let mut conn = before_preswitch_deadline(endpoint, async {
        let mut conn = connect().await?;
        open_session(&mut conn).await?;
        let capability_id = issue_dial_capability(&mut conn, uuid).await?;
        switch_to_relay(&mut conn, uuid, &capability_id).await?;
        Ok(conn)
    })
    .await?;
    Ok(relay(&mut conn).await)
}

/// The KnownHostsCommand: connect → session → tag 103 → one line per pin,
/// wholly inside the pre-switch budget. The `*` host pattern is scoped to
/// this command invocation, whose daemon query is already bound to `uuid`;
/// it matches aliases and non-default ports without putting OpenSSH's
/// unescaped `%H` token into a shell command. Empty output is "no pin yet"
/// — exit 0.
pub async fn known_hosts(
    endpoint: &str,
    connect: impl AsyncFnOnce() -> Result<Connection>,
    uuid: &str,
) -> Result<i32> {
    before_preswitch_deadline(endpoint, async {
        let mut conn = connect().await?;
        open_session(&mut conn).await?;
        let lines = query_known_hosts(&mut conn, uuid).await?;
        let mut out = std::io::stdout().lock();
        for line in &lines {
            writeln!(out, "* {line}").context("write stdout")?;
        }
        out.flush().context("flush stdout")?;
        // Best effort: the daemon closes the session with the connection
        // anyway.
        let _ = close_session(&mut conn).await;
        Ok::<(), anyhow::Error>(())
    })
    .await?;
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

/// Tag 103: `lines` are key-only `"<type> <base64>"` payloads; [`known_hosts`]
/// renders each with its invocation-local wildcard pattern.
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
/// (stdout EPIPE: the writer thread's exit is raced against the daemon
/// read, so it ends the relay at once even when the target is silent) —
/// and on Windows stdin EOF, which is NOT an end on Unix (module docs).
async fn relay(conn: &mut Connection) -> i32 {
    let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<StdinRead>(STDIN_QUEUE);
    std::thread::spawn(move || pump_stdin(std::io::stdin().lock(), &stdin_tx));

    let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDOUT_QUEUE);
    let stdout_thread = std::thread::spawn(move || -> std::io::Result<()> {
        let mut out = std::io::stdout().lock();
        while let Some(chunk) = stdout_rx.blocking_recv() {
            out.write_all(&chunk)?;
            out.flush()?;
        }
        Ok(())
    });

    let end = relay_directions(conn, stdin_rx, stdout_tx).await;
    // `relay_directions` dropped its sender before returning. Drain every
    // queued output chunk before interpreting the final `closed` frame, so
    // the process never exits ahead of bytes that preceded it on the wire.
    match stdout_thread.join() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            eprintln!("proxenos-ssh: stdout: {e}");
            return EXIT_FAILURE;
        }
        Err(_) => {
            eprintln!("proxenos-ssh: stdout worker panicked");
            return EXIT_FAILURE;
        }
    }

    match end {
        RelayEnd::Closed(closed) if closed.reason == CLOSE_EOF => EXIT_OK,
        // ssh closed its end: a finished driver, not a fault.
        RelayEnd::LocalEof => EXIT_OK,
        RelayEnd::Closed(closed) => {
            eprintln!(
                "proxenos-ssh: relay closed: {} ({} B up, {} B down)",
                closed.reason, closed.bytes_up, closed.bytes_down
            );
            EXIT_FAILURE
        }
        RelayEnd::Failed(message) => {
            eprintln!("proxenos-ssh: {message}");
            EXIT_FAILURE
        }
    }
}

/// One read from local stdin, as the reading thread hands it to the pump;
/// the channel closing is EOF.
type StdinRead = std::io::Result<Vec<u8>>;

/// The stdin thread's loop, over any reader so the fault path is testable
/// without a process. Returns at EOF (the channel then closes), after
/// handing on a read fault, or when the pump is gone.
fn pump_stdin(mut input: impl std::io::Read, tx: &tokio::sync::mpsc::Sender<StdinRead>) {
    let mut buf = vec![0u8; CHUNK_MAX];
    loop {
        match input.read(&mut buf) {
            Ok(0) => return,
            // A read fault is passed on, not folded into EOF: on Windows EOF
            // is a clean end, and a fault must not read as one.
            Err(e) => {
                let _ = tx.blocking_send(Err(e));
                return;
            }
            Ok(n) => {
                if tx.blocking_send(Ok(buf[..n].to_vec())).is_err() {
                    return;
                }
            }
        }
    }
}

enum RelayEnd {
    Closed(proto::SshClosed),
    Failed(String),
    /// Windows only: local stdin reached EOF (module docs).
    LocalEof,
}

fn output_chunk_bound_error(size: usize) -> Option<String> {
    (size > CHUNK_MAX).then(|| {
        format!("relay: proxd sent an output chunk of {size} bytes; maximum is {CHUNK_MAX}")
    })
}

/// Platform-neutral tests (the Windows lane runs these too); the
/// fake-listener rig below is Unix-only.
/// Pump each relay direction independently. Output backpressure may stop
/// further daemon reads (preserving frame order and a bounded queue), but it
/// cannot stop stdin frames from being sent in the other direction.
async fn relay_directions(
    conn: &mut Connection,
    mut stdin_rx: tokio::sync::mpsc::Receiver<StdinRead>,
    stdout_tx: tokio::sync::mpsc::Sender<Vec<u8>>,
) -> RelayEnd {
    let (mut daemon_tx, mut daemon_rx) = conn.split();
    let upstream = async {
        while let Some(read) = stdin_rx.recv().await {
            let chunk = match read {
                Ok(chunk) => chunk,
                // A stdin fault ends the relay as a failure on Windows,
                // where EOF is a clean end; Unix parks on it as on EOF,
                // as before (module docs).
                Err(e) if cfg!(windows) => return RelayEnd::Failed(format!("stdin: {e}")),
                Err(_) => break,
            };
            let frame = proto::SshClientFrame {
                body: Some(proto::ssh_client_frame::Body::StdinChunk(chunk)),
            };
            if let Err(e) = daemon_tx.send(&frame).await {
                return RelayEnd::Failed(format!("relay: {e}"));
            }
        }
        // Local stdin EOF: the relay's end on Windows, deliberately not one
        // on Unix (module docs).
        if cfg!(windows) {
            RelayEnd::LocalEof
        } else {
            std::future::pending::<RelayEnd>().await
        }
    };
    let downstream = async {
        loop {
            // Race the daemon read against the stdout worker's death: the
            // worker drops its receiver on EPIPE (ssh went away), and a
            // silent target would otherwise keep this future parked in
            // `recv` — the ProxyCommand lingering forever, holding an
            // admitted mesh stream. `Sender::closed` completes only when
            // the receiver is gone, which only the worker's error path does.
            let received = tokio::select! {
                biased;
                () = stdout_tx.closed() => {
                    return RelayEnd::Failed("stdout worker stopped".into());
                }
                received = daemon_rx.recv::<proto::SshServerFrame>() => received,
            };
            match received {
                Ok(Some(frame)) => match frame.body {
                    Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => {
                        // Residual: the frame was already decoded under the
                        // generic 16 MiB IPC frame cap before this check, so
                        // the enforced peak is ~17 MiB (one decoded frame +
                        // sixteen queued 64 KiB chunks), not ~1 MiB.
                        if let Some(message) = output_chunk_bound_error(chunk.len()) {
                            return RelayEnd::Failed(message);
                        }
                        if stdout_tx.send(chunk).await.is_err() {
                            return RelayEnd::Failed("stdout worker stopped".into());
                        }
                    }
                    Some(proto::ssh_server_frame::Body::Closed(closed)) => {
                        return RelayEnd::Closed(closed);
                    }
                    // An empty body: a newer daemon's frame this client does
                    // not know; ignore rather than die.
                    None => {}
                },
                Ok(None) => {
                    return RelayEnd::Failed(
                        "proxd closed the relay without a closed frame".into(),
                    );
                }
                Err(e) => return RelayEnd::Failed(format!("relay: {e}")),
            }
        }
    };
    tokio::pin!(upstream, downstream);
    tokio::select! {
        biased;
        end = &mut downstream => end,
        end = &mut upstream => end,
    }
}

#[cfg(all(test, unix))]
mod relay_tests {
    use super::*;
    use proxenos_ipc::Listener;
    use std::time::Duration;

    const PATIENCE: Duration = Duration::from_secs(2);

    /// Fill the output queue before offering stdin. The second output frame
    /// then keeps the downstream future pending; stdin must still cross on
    /// the independently polled upstream future before output is drained.
    ///
    /// Deterministic without a sleep: the server writes both frames in ONE
    /// task poll (its first write parks once for readiness, the second
    /// finds it set), so the relay's first read takes both. After queuing
    /// `a` (the observable: capacity 0) the relay decodes `b` from the same
    /// read buffer without yielding and parks in `send(b)` — a serial pump
    /// is stuck there BEFORE stdin is offered, whichever branch its select
    /// favours. A permit held from before the spawn is NOT an instrument:
    /// the stdin chunk is queued before the daemon frames are readable, so
    /// a serial pump forwards it before it ever blocks.
    #[tokio::test]
    async fn relay_keeps_stdin_flowing_while_stdout_is_backpressured() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let (stdin_seen_tx, stdin_seen_rx) = tokio::sync::oneshot::channel();
        let (close_tx, close_rx) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (_, mut conn) = listener.accept().await.unwrap();
            for byte in *b"ab" {
                conn.send(&proto::SshServerFrame {
                    body: Some(proto::ssh_server_frame::Body::OutputChunk(vec![byte])),
                })
                .await
                .unwrap();
            }
            let frame = conn
                .recv::<proto::SshClientFrame>()
                .await
                .unwrap()
                .expect("stdin frame");
            assert!(matches!(
                frame.body,
                Some(proto::ssh_client_frame::Body::StdinChunk(ref chunk)) if chunk == b"!"
            ));
            stdin_seen_tx.send(()).unwrap();
            close_rx.await.unwrap();
            conn.send(&proto::SshServerFrame {
                body: Some(proto::ssh_server_frame::Body::Closed(proto::SshClosed {
                    reason: CLOSE_EOF.into(),
                    bytes_up: 1,
                    bytes_down: 2,
                })),
            })
            .await
            .unwrap();
        });

        let mut conn = Connection::connect(&socket).await.unwrap();
        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel(1);
        let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel(1);
        let stdout_probe = stdout_tx.clone();
        let relay =
            tokio::spawn(async move { relay_directions(&mut conn, stdin_rx, stdout_tx).await });

        tokio::time::timeout(PATIENCE, async {
            while stdout_probe.capacity() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the first output frame never filled the queue");
        // `a` queued ⇒ `b` decoded and its send parked (doc above): the
        // backpressure is established, no sleep needed.
        stdin_tx.send(Ok(b"!".to_vec())).await.unwrap();
        tokio::time::timeout(PATIENCE, stdin_seen_rx)
            .await
            .expect("stdout backpressure stopped stdin from reaching the daemon")
            .unwrap();

        assert_eq!(stdout_rx.recv().await.unwrap(), b"a");
        assert_eq!(stdout_rx.recv().await.unwrap(), b"b");
        close_tx.send(()).unwrap();
        assert!(matches!(relay.await.unwrap(), RelayEnd::Closed(_)));
        server.await.unwrap();
    }

    /// ssh going away is noticed WITHOUT the target's help: the stdout
    /// worker's receiver is dropped while the server stays silent and stdin
    /// is at EOF (the upstream future is pending forever), and the relay
    /// must still end. A relay that only learns at the next `OutputChunk`
    /// would hold the admitted mesh stream until the target next spoke.
    #[tokio::test]
    async fn relay_ends_when_the_stdout_worker_dies_under_a_silent_target() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (_, conn) = listener.accept().await.unwrap();
            // Silent: no frame, no close, until the test is over.
            let _ = release_rx.await;
            drop(conn);
        });

        let mut conn = Connection::connect(&socket).await.unwrap();
        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<StdinRead>(1);
        drop(stdin_tx);
        let (stdout_tx, stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let relay =
            tokio::spawn(async move { relay_directions(&mut conn, stdin_rx, stdout_tx).await });

        drop(stdout_rx);
        let end = tokio::time::timeout(PATIENCE, relay)
            .await
            .expect("a dead stdout worker must end the relay while the target is silent")
            .unwrap();
        match end {
            RelayEnd::Failed(message) => assert_eq!(message, "stdout worker stopped"),
            RelayEnd::Closed(_) => panic!("the silent server never sent a closed frame"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
        }
        release_tx.send(()).unwrap();
        server.await.unwrap();
    }

    /// The F9 bound at the WIRE, not the predicate: an `OutputChunk` one
    /// byte over `CHUNK_MAX` ends the relay naming the size, and NOTHING
    /// reaches the stdout queue. The server hangs up after the chunk, so a
    /// relay that let it through fails with a different message AND a
    /// queued chunk — either assertion catches a deleted call site.
    #[tokio::test]
    async fn an_oversize_output_chunk_ends_the_relay_before_the_stdout_queue() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let server = tokio::spawn(async move {
            let (_, mut conn) = listener.accept().await.unwrap();
            conn.send(&proto::SshServerFrame {
                body: Some(proto::ssh_server_frame::Body::OutputChunk(vec![
                    0u8;
                    CHUNK_MAX
                        + 1
                ])),
            })
            .await
            .unwrap();
        });

        let mut conn = Connection::connect(&socket).await.unwrap();
        let (_stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<StdinRead>(1);
        let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDOUT_QUEUE);
        let end = tokio::time::timeout(PATIENCE, relay_directions(&mut conn, stdin_rx, stdout_tx))
            .await
            .expect("an oversize chunk must end the relay");
        match end {
            RelayEnd::Failed(message) => {
                assert!(message.contains("65537 bytes"), "{message}");
                assert!(message.contains("maximum is 65536"), "{message}");
            }
            RelayEnd::Closed(_) => panic!("the server never sent a closed frame"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
        }
        // `Disconnected` is reported only for an EMPTY queue whose senders
        // are gone: the oversize chunk was never queued.
        assert!(
            matches!(
                stdout_rx.try_recv(),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
            ),
            "the oversize chunk must not reach stdout"
        );
        server.await.unwrap();
    }

    /// The companion edge on the wire: exactly `CHUNK_MAX` is a legitimate
    /// full-sized frame — it reaches the stdout queue intact and the relay
    /// goes on to the `closed` frame.
    #[tokio::test]
    async fn an_exact_limit_output_chunk_reaches_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let server = tokio::spawn(async move {
            let (_, mut conn) = listener.accept().await.unwrap();
            conn.send(&proto::SshServerFrame {
                body: Some(proto::ssh_server_frame::Body::OutputChunk(vec![
                    7u8;
                    CHUNK_MAX
                ])),
            })
            .await
            .unwrap();
            conn.send(&proto::SshServerFrame {
                body: Some(proto::ssh_server_frame::Body::Closed(proto::SshClosed {
                    reason: CLOSE_EOF.into(),
                    bytes_up: 0,
                    bytes_down: CHUNK_MAX as u64,
                })),
            })
            .await
            .unwrap();
        });

        let mut conn = Connection::connect(&socket).await.unwrap();
        let (_stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<StdinRead>(1);
        let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDOUT_QUEUE);
        let relay =
            tokio::spawn(async move { relay_directions(&mut conn, stdin_rx, stdout_tx).await });

        let chunk = tokio::time::timeout(PATIENCE, stdout_rx.recv())
            .await
            .expect("the exact-limit chunk never reached stdout")
            .expect("the relay ended before queuing the exact-limit chunk");
        assert_eq!(chunk.len(), CHUNK_MAX);
        assert!(chunk.iter().all(|b| *b == 7));
        match tokio::time::timeout(PATIENCE, relay)
            .await
            .unwrap()
            .unwrap()
        {
            RelayEnd::Closed(closed) => assert_eq!(closed.reason, CLOSE_EOF),
            RelayEnd::Failed(message) => panic!("exact-limit chunk refused: {message}"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
        }
        server.await.unwrap();
    }
}

/// Windows' upstream ends (owed/gortyn/phase-8/04): stdin EOF is a clean
/// `LocalEof`; a stdin read fault is a `Failed` naming it, never the clean
/// end. The daemon stays silent and connected, so only the upstream future
/// can end the relay.
#[cfg(all(test, windows))]
mod windows_relay_tests {
    use super::*;
    use proxenos_ipc::Listener;
    use std::time::Duration;

    const PATIENCE: Duration = Duration::from_secs(5);

    async fn relay_against_a_silent_daemon(tag: &str, last: Option<StdinRead>) -> RelayEnd {
        let pipe = format!(r"\\.\pipe\proxenos-relay-{tag}-{}", std::process::id());
        let listener = Listener::bind_pipe(pipe.clone()).unwrap();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (_, conn) = listener.accept().await.unwrap();
            let _ = release_rx.await;
            drop(conn);
        });
        let mut conn = Connection::connect_pipe(&pipe).await.unwrap();
        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<StdinRead>(1);
        if let Some(read) = last {
            stdin_tx.send(read).await.unwrap();
        }
        drop(stdin_tx);
        let (stdout_tx, _stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let end = tokio::time::timeout(PATIENCE, relay_directions(&mut conn, stdin_rx, stdout_tx))
            .await
            .expect("the upstream end must end the relay against a silent daemon");
        release_tx.send(()).unwrap();
        server.await.unwrap();
        end
    }

    #[tokio::test]
    async fn stdin_eof_is_a_clean_local_end() {
        match relay_against_a_silent_daemon("eof", None).await {
            RelayEnd::LocalEof => {}
            RelayEnd::Failed(message) => panic!("EOF read as a failure: {message}"),
            RelayEnd::Closed(_) => panic!("the silent daemon never sent a closed frame"),
        }
    }

    #[tokio::test]
    async fn a_stdin_read_fault_is_a_failure_not_a_clean_end() {
        let fault = std::io::Error::other("injected stdin fault");
        match relay_against_a_silent_daemon("fault", Some(Err(fault))).await {
            RelayEnd::Failed(message) => assert_eq!(message, "stdin: injected stdin fault"),
            RelayEnd::LocalEof => panic!("a stdin fault read as a clean EOF"),
            RelayEnd::Closed(_) => panic!("the silent daemon never sent a closed frame"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The post-switch 64 KiB bound applies in both directions. The exact
    /// ceiling passes and one byte more produces the terminal-facing refusal;
    /// the `>` edge is load-bearing for legitimate full-sized frames. The
    /// wire-level twins in `relay_tests` pin the CALL SITE.
    #[test]
    fn output_chunk_bound_accepts_exactly_the_limit_and_refuses_one_more() {
        assert_eq!(output_chunk_bound_error(CHUNK_MAX), None);
        let message = output_chunk_bound_error(CHUNK_MAX + 1).expect("one byte over must refuse");
        assert!(message.contains("65537 bytes"), "{message}");
        assert!(message.contains("maximum is 65536"), "{message}");
    }

    /// The thread half of the stdin fault split: a reader fault reaches the
    /// pump as an `Err` after the bytes before it, never as a bare close
    /// (which the pump reads as EOF, the clean end on Windows).
    #[test]
    fn pump_stdin_hands_on_a_read_fault_instead_of_closing_as_eof() {
        struct FaultAfter(Option<Vec<u8>>);
        impl std::io::Read for FaultAfter {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match self.0.take() {
                    Some(bytes) => {
                        buf[..bytes.len()].copy_from_slice(&bytes);
                        Ok(bytes.len())
                    }
                    None => Err(std::io::Error::other("injected stdin fault")),
                }
            }
        }
        let (tx, mut rx) = tokio::sync::mpsc::channel::<StdinRead>(4);
        pump_stdin(FaultAfter(Some(b"ab".to_vec())), &tx);
        drop(tx);
        assert_eq!(rx.blocking_recv().unwrap().unwrap(), b"ab");
        let fault = rx
            .blocking_recv()
            .expect("the fault must reach the pump, not a close");
        assert_eq!(fault.unwrap_err().to_string(), "injected stdin fault");
        assert!(rx.blocking_recv().is_none());
    }

    /// And EOF is a bare close, with nothing after the bytes.
    #[test]
    fn pump_stdin_closes_at_eof() {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<StdinRead>(4);
        pump_stdin(&b"ab"[..], &tx);
        drop(tx);
        assert_eq!(rx.blocking_recv().unwrap().unwrap(), b"ab");
        assert!(rx.blocking_recv().is_none());
    }

    const UUID: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    const ENDPOINT: &str = "/nowhere/proxd.sock";
    const BOUNDED_REFUSAL: &str =
        "no connection or answer from proxd at /nowhere/proxd.sock within 30s";

    /// A connect that never completes (a permanently busy pipe) is bounded
    /// by the door ITSELF: `start_paused` runs the 30 s budget in zero
    /// wall-clock time, and the outer bound of twice the budget makes a door
    /// that connected outside its budget fail here instead of hanging.
    #[tokio::test(start_paused = true)]
    async fn dial_bounds_a_connect_that_never_completes() {
        let outcome = tokio::time::timeout(
            2 * PRESWITCH_TIMEOUT,
            dial(ENDPOINT, async || std::future::pending().await, UUID),
        )
        .await
        .expect("the dial door must bound its own connect");
        let error = outcome.expect_err("a connect that never completes must fail");
        assert_eq!(error.to_string(), BOUNDED_REFUSAL);
    }

    /// The known-hosts door is wholly inside the budget: same instrument.
    #[tokio::test(start_paused = true)]
    async fn known_hosts_bounds_a_connect_that_never_completes() {
        let outcome = tokio::time::timeout(
            2 * PRESWITCH_TIMEOUT,
            known_hosts(ENDPOINT, async || std::future::pending().await, UUID),
        )
        .await
        .expect("the known-hosts door must bound its own connect");
        let error = outcome.expect_err("a connect that never completes must fail");
        assert_eq!(error.to_string(), BOUNDED_REFUSAL);
    }
}
