// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The wire half: the three RPCs that turn an IPC connection into the
//! tag-102 byte relay, the relay pump itself, and the tag-103 read.
//!
//! The pump is the test-client's attach pump minus raw mode and SIGWINCH
//! (ssh owns the terminal; this process sees only ssh's transport bytes).
//! On Unix it KEEPS relaying after local stdin EOF: the wire has no
//! half-close frame, and tearing down on EOF would discard the target's
//! last bytes for a piped driver; the consequence for a manual driver is
//! that `dial` is not a netcat (README, future/0146). The relay ends,
//! silently with exit 255, when stdout is a pipe and no process holds its
//! read end any more (mio's write-closed readiness: `EPOLLERR` on Linux,
//! kqueue `EV_EOF` on macOS). At a normal exit OpenSSH closes that pipe
//! before it signals the ProxyCommand (measured on macOS 2026-11-10), so
//! this is the usual end of a session; it also ends, without waiting for
//! the target, the dial of an ssh that was killed or crashed and signals
//! nothing (owed t13/81). Whichever process held that read end counts
//! (ssh, or under ControlPersist its mux master); the dial's parent is not
//! consulted, so a healthy session is not cut.
//!
//! On Windows (2026-10-26, owed/gortyn/phase-8/04) local stdin EOF ENDS the
//! relay. No signal reaches a ProxyCommand whose ssh.exe died, so EOF is the
//! only notice this process gets: before, a dead ssh.exe left the dial
//! holding the mesh stream and the target's session open. The one shipped
//! driver there is Win32-OpenSSH, which closes the ProxyCommand's stdin
//! only when ssh.exe is exiting (after writing its DISCONNECT) or dead, so
//! no byte it still wants is dropped; a piped manual driver does lose the
//! target's later bytes, with exit 0 (README). On Windows any end of the
//! driver's input ends the relay, exit 0: EOF and a stdin read error alike
//! (std reports only some pipe-gone codes as EOF; the rest are the driver
//! going away too).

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
/// daemon closing the connection, a relay error, or ssh going away: on
/// Unix a stdout pipe losing its last reader, noticed with no write
/// (module docs); anywhere a stdout write failing (EPIPE: the writer
/// thread's exit is raced against the daemon read, but the write that
/// fails needs a byte from the target) — and on Windows the end of stdin
/// input (EOF or a read error), which is NOT an end on Unix (module docs).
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

    let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDOUT_QUEUE);
    let stdout_thread = std::thread::spawn(move || -> std::io::Result<()> {
        let mut out = std::io::stdout().lock();
        while let Some(chunk) = stdout_rx.blocking_recv() {
            out.write_all(&chunk)?;
            out.flush()?;
        }
        Ok(())
    });

    #[cfg(unix)]
    let watch_fd = stdout_watch_fd();
    #[cfg(unix)]
    let stdout_is_pipe = watch_fd.is_some();
    #[cfg(unix)]
    let reader_gone = stdout_reader_gone(watch_fd);
    #[cfg(not(unix))]
    let stdout_is_pipe = false;
    #[cfg(not(unix))]
    let reader_gone = std::future::pending::<()>();
    let end = relay_directions(conn, stdin_rx, stdout_tx, reader_gone).await;
    // `relay_directions` dropped its sender before returning. Drain every
    // queued output chunk before interpreting the final `closed` frame, so
    // the process never exits ahead of bytes that preceded it on the wire.
    let stdout = match stdout_thread.join() {
        Ok(Ok(())) => StdoutEnd::Drained,
        Ok(Err(e)) => StdoutEnd::Failed {
            kind: e.kind(),
            message: e.to_string(),
        },
        Err(_) => StdoutEnd::Panicked,
    };
    let (code, line) = relay_exit(&end, &stdout, stdout_is_pipe);
    if let Some(line) = line {
        eprintln!("proxenos-ssh: {line}");
    }
    code
}

/// How the stdout worker finished. A failure keeps its kind: only a
/// broken pipe is ever silenced (`relay_exit`).
enum StdoutEnd {
    Drained,
    Failed {
        kind: std::io::ErrorKind,
        message: String,
    },
    Panicked,
}

/// The exit code and the stderr line, if any, for how the relay ended, how
/// the stdout worker finished, and whether stdout is a pipe. Pure, so a
/// table pins it. `stdout_is_pipe` is `stdout_watch_fd().is_some()`: the
/// fstat that arms the watch AND its dup; a failed dup (EMFILE) counts as
/// not a pipe, so that path keeps its `stdout: Broken pipe` line
/// (rr-dial-leak-fix-4). It does not depend on the watch's registration.
///
/// "No process holds the read end of stdout's pipe" ends a session
/// SILENTLY, exit 255: OpenSSH closes the pipe before it signals the
/// ProxyCommand at every normal exit, so it is the usual end of a Unix
/// session, and a line there would follow every ssh (rr-dial-leak-fix-3).
/// It reaches the relay as the watch (`ReaderGone`) or as the stdout worker
/// stopping on a broken pipe (`StdoutStopped`), whichever arm wins the race
/// (rr-dial-leak-fix-4); a clean target close racing it is silent too. A
/// broken pipe on a pipe is silenced only on those ends: a relay fault or a
/// target error that coincides with it prints its OWN line, the diagnosis
/// (rr-dial-leak-fix-5). Any other write error keeps `stdout: <e>`, so does
/// a broken pipe on a stdout that is not a pipe, and a worker panic is
/// always reported.
fn relay_exit(end: &RelayEnd, stdout: &StdoutEnd, stdout_is_pipe: bool) -> (i32, Option<String>) {
    match stdout {
        StdoutEnd::Panicked => (EXIT_FAILURE, Some("stdout worker panicked".into())),
        StdoutEnd::Drained => end_exit(end),
        StdoutEnd::Failed {
            kind: std::io::ErrorKind::BrokenPipe,
            ..
        } if stdout_is_pipe => match end {
            // ssh went away, by either arm, or a clean close raced it.
            RelayEnd::ReaderGone | RelayEnd::StdoutStopped => (EXIT_FAILURE, None),
            RelayEnd::Closed(closed) if closed.reason == CLOSE_EOF => (EXIT_FAILURE, None),
            // A fault end: its own line, the diagnosis, not the stdout one.
            _ => end_exit(end),
        },
        StdoutEnd::Failed { message, .. } => (EXIT_FAILURE, Some(format!("stdout: {message}"))),
    }
}

/// How the relay's own end maps to an exit, as if stdout had drained.
fn end_exit(end: &RelayEnd) -> (i32, Option<String>) {
    match end {
        RelayEnd::Closed(closed) if closed.reason == CLOSE_EOF => (EXIT_OK, None),
        // The driver's input ended (EOF or a read error): a finished
        // driver, not a fault (module docs).
        RelayEnd::LocalEof => (EXIT_OK, None),
        RelayEnd::ReaderGone => (EXIT_FAILURE, None),
        RelayEnd::StdoutStopped => (EXIT_FAILURE, Some("stdout worker stopped".into())),
        RelayEnd::Closed(closed) => (
            EXIT_FAILURE,
            Some(format!(
                "relay closed: {} ({} B up, {} B down)",
                closed.reason, closed.bytes_up, closed.bytes_down
            )),
        ),
        RelayEnd::Failed(message) => (EXIT_FAILURE, Some(message.clone())),
    }
}

enum RelayEnd {
    Closed(proto::SshClosed),
    Failed(String),
    /// Windows only: local stdin input ended, EOF or a read error alike
    /// (module docs).
    LocalEof,
    /// The stdout worker stopped: its write failed, so it dropped its
    /// receiver. `relay_exit` decides by the failure's kind.
    StdoutStopped,
    /// Unix only: no process holds the read end of stdout's pipe any more
    /// (module docs). Silent, exit 255 (`relay_exit`).
    ReaderGone,
}

/// Whether stdout's kind can report its reader gone: a pipe only. A file,
/// `/dev/null`, a terminal or a socket arms nothing, which is the behaviour
/// before owed t13/81: its measurements cover pipes only, and OpenSSH
/// hands its ProxyCommand pipes.
#[cfg(unix)]
fn watches_reader_of(file_type: std::fs::FileType) -> bool {
    use std::os::unix::fs::FileTypeExt as _;
    file_type.is_fifo()
}

/// A close-on-exec dup of fd 1 when stdout is a pipe, else `None` (and on
/// any error: the watch is then unarmed, as before owed t13/81).
#[cfg(unix)]
fn stdout_watch_fd() -> Option<std::os::fd::OwnedFd> {
    use std::os::fd::AsFd as _;
    let file = std::fs::File::from(std::io::stdout().as_fd().try_clone_to_owned().ok()?);
    let kind = file.metadata().ok()?.file_type();
    watches_reader_of(kind).then(|| file.into())
}

/// Completes once no process holds the read end of the pipe whose write
/// end is `fd`; never for `None`, nor while a reader holds it, however full
/// the pipe. The registration is tokio's pipe `Sender`: WRITE interest only,
/// and the `_unchecked` constructor, because the checked one sets
/// `O_NONBLOCK`, which is per open file and would turn the stdout worker's
/// blocking writes into `WouldBlock` failures. The fd is never written
/// (`watches_reader_of` already checked it is a pipe). Every wake that is
/// not write-closed is cleared and awaited again: a wake per drained chunk,
/// not a spin. Clearing goes through `try_io` returning `WouldBlock`, the
/// one door tokio offers for it; it never clears a closed state (tokio keeps
/// `WRITE_CLOSED` as final). A failed registration leaves the watch unarmed.
#[cfg(unix)]
async fn stdout_reader_gone(fd: Option<std::os::fd::OwnedFd>) {
    use tokio::io::Interest;
    use tokio::net::unix::pipe::Sender;
    let Some(fd) = fd else {
        return std::future::pending().await;
    };
    let Ok(watch) = Sender::from_owned_fd_unchecked(fd) else {
        return std::future::pending().await;
    };
    loop {
        let Ok(ready) = watch.ready(Interest::WRITABLE).await else {
            return std::future::pending().await;
        };
        if ready.is_write_closed() {
            return;
        }
        let _ = watch.try_io(|| Err::<(), _>(std::io::ErrorKind::WouldBlock.into()));
    }
}

fn output_chunk_bound_error(size: usize) -> Option<String> {
    (size > CHUNK_MAX).then(|| {
        format!("relay: proxd sent an output chunk of {size} bytes; maximum is {CHUNK_MAX}")
    })
}

/// Pump each relay direction independently. Output backpressure may stop
/// further daemon reads (preserving frame order and a bounded queue), but it
/// cannot stop stdin frames from being sent in the other direction.
/// `reader_gone` completing ends the relay too: stdout's reader is gone
/// (`stdout_reader_gone` on Unix; never on Windows).
async fn relay_directions(
    conn: &mut Connection,
    mut stdin_rx: tokio::sync::mpsc::Receiver<Vec<u8>>,
    stdout_tx: tokio::sync::mpsc::Sender<Vec<u8>>,
    reader_gone: impl Future<Output = ()>,
) -> RelayEnd {
    let (mut daemon_tx, mut daemon_rx) = conn.split();
    let upstream = async {
        while let Some(chunk) = stdin_rx.recv().await {
            let frame = proto::SshClientFrame {
                body: Some(proto::ssh_client_frame::Body::StdinChunk(chunk)),
            };
            if let Err(e) = daemon_tx.send(&frame).await {
                return RelayEnd::Failed(format!("relay: {e}"));
            }
        }
        // The end of local stdin input (EOF or a read error): the relay's
        // end on Windows, deliberately not one on Unix (module docs).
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
                () = stdout_tx.closed() => return RelayEnd::StdoutStopped,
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
                            return RelayEnd::StdoutStopped;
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
    tokio::pin!(upstream, downstream, reader_gone);
    tokio::select! {
        biased;
        end = &mut downstream => end,
        end = &mut upstream => end,
        () = &mut reader_gone => RelayEnd::ReaderGone,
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
        let relay = tokio::spawn(async move {
            relay_directions(&mut conn, stdin_rx, stdout_tx, std::future::pending()).await
        });

        tokio::time::timeout(PATIENCE, async {
            while stdout_probe.capacity() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the first output frame never filled the queue");
        // `a` queued ⇒ `b` decoded and its send parked (doc above): the
        // backpressure is established, no sleep needed.
        stdin_tx.send(b"!".to_vec()).await.unwrap();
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

    /// The race arm, not the notice: once the stdout worker's receiver is
    /// gone, the relay ends while the server stays silent and stdin is at
    /// EOF (the upstream future pending forever). In production the worker
    /// drops it only after a failed write, which needs a target byte, so a
    /// dead ssh is noticed by the reader-gone watch instead
    /// (`relay_ends_when_stdout_s_reader_closes_under_a_silent_target`).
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
        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        drop(stdin_tx);
        let (stdout_tx, stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let relay = tokio::spawn(async move {
            relay_directions(&mut conn, stdin_rx, stdout_tx, std::future::pending()).await
        });

        drop(stdout_rx);
        let end = tokio::time::timeout(PATIENCE, relay)
            .await
            .expect("a dead stdout worker must end the relay while the target is silent")
            .unwrap();
        match end {
            RelayEnd::StdoutStopped => {}
            RelayEnd::Failed(message) => panic!("ended as a fault: {message}"),
            RelayEnd::Closed(_) => panic!("the silent server never sent a closed frame"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
            RelayEnd::ReaderGone => panic!("no watch is armed here"),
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
        let (_stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDOUT_QUEUE);
        let end = tokio::time::timeout(
            PATIENCE,
            relay_directions(&mut conn, stdin_rx, stdout_tx, std::future::pending()),
        )
        .await
        .expect("an oversize chunk must end the relay");
        match end {
            RelayEnd::Failed(message) => {
                assert!(message.contains("65537 bytes"), "{message}");
                assert!(message.contains("maximum is 65536"), "{message}");
            }
            RelayEnd::Closed(_) => panic!("the server never sent a closed frame"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
            RelayEnd::ReaderGone => panic!("no watch is armed here"),
            RelayEnd::StdoutStopped => panic!("the stdout worker is alive here"),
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
        let (_stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(STDOUT_QUEUE);
        let relay = tokio::spawn(async move {
            relay_directions(&mut conn, stdin_rx, stdout_tx, std::future::pending()).await
        });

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
            RelayEnd::ReaderGone => panic!("no watch is armed here"),
            RelayEnd::StdoutStopped => panic!("the stdout worker is alive here"),
        }
        server.await.unwrap();
    }

    // owed t13/81: stdout's reader gone. Every pin below runs the watch on a
    // pipe the TEST owns; the one real `fstat` + dup of fd 1 in `relay()`
    // (`stdout_watch_fd`) goes unobserved by them — the process-wide line.

    fn pipe() -> (std::io::PipeReader, std::os::fd::OwnedFd) {
        let (reader, writer) = std::io::pipe().unwrap();
        (reader, writer.into())
    }

    /// Fill the pipe until a write would block. Sets `O_NONBLOCK` on the
    /// shared open file, harmless here: the watch never writes.
    fn fill(writer: &std::os::fd::OwnedFd) -> usize {
        rustix::fs::fcntl_setfl(writer, rustix::fs::OFlags::NONBLOCK).unwrap();
        let chunk = [0u8; 4096];
        let mut total = 0;
        loop {
            match rustix::io::write(writer, &chunk) {
                Ok(n) => total += n,
                Err(rustix::io::Errno::AGAIN) => return total,
                Err(e) => panic!("fill: {e}"),
            }
        }
    }

    fn drain(reader: &mut std::io::PipeReader) {
        use std::io::Read as _;
        let mut buf = vec![0u8; 1 << 20];
        let _ = reader.read(&mut buf).unwrap();
    }

    /// Long enough for the spawned watch to register and park.
    const SETTLE: Duration = Duration::from_millis(50);

    /// Only a pipe arms the watch; every other stdout kind keeps the
    /// pre-t13/81 behaviour. A terminal is a character device, the
    /// `/dev/null` row's kind.
    #[test]
    fn the_watch_arms_for_a_pipe_and_nothing_else() {
        let kind =
            |fd: std::os::fd::OwnedFd| std::fs::File::from(fd).metadata().unwrap().file_type();
        let (_reader, writer) = pipe();
        let dir = tempfile::tempdir().unwrap();
        let file = std::fs::File::create(dir.path().join("out")).unwrap();
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let cases = [
            ("pipe", kind(writer), true),
            ("regular file", kind(file.into()), false),
            (
                "character device (/dev/null)",
                std::fs::metadata("/dev/null").unwrap().file_type(),
                false,
            ),
            ("socket", kind(socket.into()), false),
            (
                "directory",
                std::fs::metadata(dir.path()).unwrap().file_type(),
                false,
            ),
        ];
        for (what, file_type, armed) in cases {
            assert_eq!(watches_reader_of(file_type), armed, "{what}");
        }
    }

    /// The last reader's close is reported with no write: on an empty pipe
    /// (Linux `EPOLLOUT|EPOLLERR`) and on a full one (`EPOLLERR` alone, a
    /// dead ssh that left bytes unread), the watch registered and parked
    /// first.
    #[tokio::test]
    async fn the_watch_fires_when_the_last_reader_closes_an_empty_or_full_pipe() {
        for full in [false, true] {
            let (reader, writer) = pipe();
            if full {
                assert!(fill(&writer) > 0);
            }
            let watch = tokio::spawn(stdout_reader_gone(Some(writer)));
            tokio::time::sleep(SETTLE).await;
            assert!(
                !watch.is_finished(),
                "full={full}: fired with a live reader"
            );
            drop(reader);
            tokio::time::timeout(PATIENCE, watch)
                .await
                .unwrap_or_else(|_| panic!("full={full}: the reader's close was never reported"))
                .unwrap();
        }
    }

    /// Arming the watch leaves stdout's pipe BLOCKING. `O_NONBLOCK` lives on
    /// the open file the stdout worker writes through, so a registration that
    /// set it (tokio's checked `Sender::from_owned_fd` does) would turn a
    /// write into a pipe ssh is slow to drain into a `WouldBlock` failure and
    /// end a healthy session. The unchecked constructor's docs leave the mode
    /// to the caller, so this pins it rather than trusting a later tokio. The
    /// probe is a dup: same open file, same flags.
    #[tokio::test]
    async fn arming_the_watch_leaves_the_pipe_blocking() {
        let blocking = |fd: &std::os::fd::OwnedFd| {
            !rustix::fs::fcntl_getfl(fd)
                .unwrap()
                .contains(rustix::fs::OFlags::NONBLOCK)
        };
        let (reader, writer) = pipe();
        let probe = writer.try_clone().unwrap();
        assert!(blocking(&probe), "a fresh pipe starts blocking");
        let watch = tokio::spawn(stdout_reader_gone(Some(writer)));
        tokio::time::sleep(SETTLE).await;
        assert!(!watch.is_finished(), "fired with a live reader");
        assert!(
            blocking(&probe),
            "arming the watch set O_NONBLOCK on stdout's open file"
        );
        drop(reader);
        tokio::time::timeout(PATIENCE, watch)
            .await
            .expect("the reader's close was never reported")
            .unwrap();
    }

    /// A healthy reader is never mistaken for a gone one: writable edges from
    /// a draining reader are cleared and awaited again, and a full pipe with
    /// its reader alive (a slow ssh) reports nothing. Then the same watch
    /// fires on the close, so the quiet is not an unarmed watch.
    #[tokio::test]
    async fn the_watch_stays_quiet_while_a_reader_holds_the_pipe() {
        let (mut reader, writer) = pipe();
        let feed = writer.try_clone().unwrap();
        let watch = tokio::spawn(stdout_reader_gone(Some(writer)));
        for _ in 0..3 {
            fill(&feed);
            drain(&mut reader);
            tokio::time::sleep(SETTLE).await;
            assert!(!watch.is_finished(), "a writable edge ended the watch");
        }
        fill(&feed);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            !watch.is_finished(),
            "a full pipe with a live reader ended the watch"
        );
        drop(reader);
        tokio::time::timeout(PATIENCE, watch)
            .await
            .expect("the reader's close was never reported")
            .unwrap();
    }

    /// The t13/81 leak, at the relay: a silent target, stdin at EOF (the
    /// upstream future pending forever on Unix), the stdout worker ALIVE (so
    /// the EPIPE end cannot fire) — only the reader's close is left to end
    /// the relay, and it must.
    #[tokio::test]
    async fn relay_ends_when_stdout_s_reader_closes_under_a_silent_target() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (_, conn) = listener.accept().await.unwrap();
            let _ = release_rx.await;
            drop(conn);
        });

        let mut conn = Connection::connect(&socket).await.unwrap();
        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        drop(stdin_tx);
        let (stdout_tx, _stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let (reader, writer) = pipe();
        let relay = tokio::spawn(async move {
            relay_directions(
                &mut conn,
                stdin_rx,
                stdout_tx,
                stdout_reader_gone(Some(writer)),
            )
            .await
        });
        tokio::time::sleep(SETTLE).await;
        assert!(
            !relay.is_finished(),
            "the relay ended before the reader closed"
        );
        drop(reader);
        let end = tokio::time::timeout(PATIENCE, relay)
            .await
            .expect("stdout's reader closing must end the relay while the target is silent")
            .unwrap();
        match end {
            RelayEnd::ReaderGone => {}
            RelayEnd::Failed(message) => panic!("ended as a fault, not reader-gone: {message}"),
            RelayEnd::StdoutStopped => panic!("the stdout worker is alive here"),
            RelayEnd::Closed(_) => panic!("the silent server never sent a closed frame"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
        }
        release_tx.send(()).unwrap();
        server.await.unwrap();
    }

    /// future/0146's guarantee with the watch ARMED: stdin at EOF, the
    /// target silent for a beat while writable edges pass through stdout's
    /// pipe, and a reader still holding it — a later target byte still
    /// reaches stdout and the relay goes on to the target's own close.
    #[tokio::test]
    async fn an_armed_watch_does_not_end_a_relay_whose_stdout_still_has_a_reader() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let (speak_tx, speak_rx) = tokio::sync::oneshot::channel::<()>();
        let (close_tx, close_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (_, mut conn) = listener.accept().await.unwrap();
            speak_rx.await.unwrap();
            conn.send(&proto::SshServerFrame {
                body: Some(proto::ssh_server_frame::Body::OutputChunk(b"late".to_vec())),
            })
            .await
            .unwrap();
            close_rx.await.unwrap();
            conn.send(&proto::SshServerFrame {
                body: Some(proto::ssh_server_frame::Body::Closed(proto::SshClosed {
                    reason: CLOSE_EOF.into(),
                    bytes_up: 0,
                    bytes_down: 4,
                })),
            })
            .await
            .unwrap();
        });

        let mut conn = Connection::connect(&socket).await.unwrap();
        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        drop(stdin_tx);
        let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        let (mut reader, writer) = pipe();
        let feed = writer.try_clone().unwrap();
        let relay = tokio::spawn(async move {
            relay_directions(
                &mut conn,
                stdin_rx,
                stdout_tx,
                stdout_reader_gone(Some(writer)),
            )
            .await
        });
        for _ in 0..3 {
            fill(&feed);
            drain(&mut reader);
            tokio::time::sleep(SETTLE).await;
        }
        assert!(!relay.is_finished(), "the relay ended under a live reader");
        speak_tx.send(()).unwrap();
        let chunk = tokio::time::timeout(PATIENCE, stdout_rx.recv())
            .await
            .expect("the target's late byte never reached stdout")
            .expect("the relay ended before the target's late byte");
        assert_eq!(chunk, b"late");
        assert!(!relay.is_finished(), "the relay ended under a live reader");
        close_tx.send(()).unwrap();
        match tokio::time::timeout(PATIENCE, relay)
            .await
            .unwrap()
            .unwrap()
        {
            RelayEnd::Closed(closed) => assert_eq!(closed.reason, CLOSE_EOF),
            RelayEnd::Failed(message) => panic!("ended under a live reader: {message}"),
            RelayEnd::LocalEof => unreachable!("stdin EOF is not a relay end on Unix"),
            RelayEnd::ReaderGone => panic!("no watch is armed here"),
            RelayEnd::StdoutStopped => panic!("the stdout worker is alive here"),
        }
        drop(reader);
        server.await.unwrap();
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

    /// rr-dial-leak-fix-3/-4/-5: a broken pipe on a stdout pipe is SILENT,
    /// exit 255, only when the relay itself ended because ssh went away
    /// (either arm) or the target closed cleanly; a fault end prints its own
    /// line; any other write error, or a stdout that is not a pipe, keeps the
    /// stdout line; a panic is always reported. One row per end.
    #[test]
    fn relay_exit_table() {
        use std::io::ErrorKind;
        let closed = |reason: &str| {
            RelayEnd::Closed(proto::SshClosed {
                reason: reason.into(),
                bytes_up: 1,
                bytes_down: 2,
            })
        };
        let failed = |kind: ErrorKind, message: &str| StdoutEnd::Failed {
            kind,
            message: message.into(),
        };
        let broken = || failed(ErrorKind::BrokenPipe, "Broken pipe (os error 32)");
        let eio = || failed(ErrorKind::Other, "Input/output error (os error 5)");
        let fault = || RelayEnd::Failed("relay: connection reset".into());
        const PIPE: bool = true;
        const NOT_PIPE: bool = false;
        const BROKEN_LINE: Option<&str> = Some("stdout: Broken pipe (os error 32)");
        const EIO_LINE: Option<&str> = Some("stdout: Input/output error (os error 5)");
        let rows = vec![
            // Drained: each end's own exit.
            (
                "reader gone",
                RelayEnd::ReaderGone,
                StdoutEnd::Drained,
                PIPE,
                EXIT_FAILURE,
                None,
            ),
            (
                "worker stopped, drained",
                RelayEnd::StdoutStopped,
                StdoutEnd::Drained,
                PIPE,
                EXIT_FAILURE,
                Some("stdout worker stopped"),
            ),
            (
                "target eof",
                closed(CLOSE_EOF),
                StdoutEnd::Drained,
                PIPE,
                EXIT_OK,
                None,
            ),
            (
                "target error",
                closed("error"),
                StdoutEnd::Drained,
                PIPE,
                EXIT_FAILURE,
                Some("relay closed: error (1 B up, 2 B down)"),
            ),
            (
                "relay fault",
                fault(),
                StdoutEnd::Drained,
                PIPE,
                EXIT_FAILURE,
                Some("relay: connection reset"),
            ),
            (
                "windows input end",
                RelayEnd::LocalEof,
                StdoutEnd::Drained,
                NOT_PIPE,
                EXIT_OK,
                None,
            ),
            // Broken pipe on a pipe: silent on the ssh-gone and clean ends…
            (
                "reader gone + broken pipe",
                RelayEnd::ReaderGone,
                broken(),
                PIPE,
                EXIT_FAILURE,
                None,
            ),
            (
                "EPIPE arm won the race on a pipe: silent",
                RelayEnd::StdoutStopped,
                broken(),
                PIPE,
                EXIT_FAILURE,
                None,
            ),
            (
                "clean close raced the reader's close: silent",
                closed(CLOSE_EOF),
                broken(),
                PIPE,
                EXIT_FAILURE,
                None,
            ),
            // …and a fault end prints ITS line, not the stdout one.
            (
                "target error + broken pipe on a pipe: the end's line",
                closed("error"),
                broken(),
                PIPE,
                EXIT_FAILURE,
                Some("relay closed: error (1 B up, 2 B down)"),
            ),
            (
                "relay fault + broken pipe on a pipe: the end's line",
                fault(),
                broken(),
                PIPE,
                EXIT_FAILURE,
                Some("relay: connection reset"),
            ),
            // Broken pipe on a stdout that is not a pipe keeps the stdout line.
            (
                "EPIPE on a stdout that is not a pipe keeps its line",
                RelayEnd::StdoutStopped,
                broken(),
                NOT_PIPE,
                EXIT_FAILURE,
                BROKEN_LINE,
            ),
            (
                "target eof, not a pipe, broken pipe",
                closed(CLOSE_EOF),
                broken(),
                NOT_PIPE,
                EXIT_FAILURE,
                BROKEN_LINE,
            ),
            // Any other write error keeps the stdout line on every end.
            (
                "reader gone, any other write error keeps its line",
                RelayEnd::ReaderGone,
                eio(),
                PIPE,
                EXIT_FAILURE,
                EIO_LINE,
            ),
            (
                "other write error on a pipe keeps its line",
                RelayEnd::StdoutStopped,
                eio(),
                PIPE,
                EXIT_FAILURE,
                EIO_LINE,
            ),
            (
                "target error + other write error",
                closed("error"),
                eio(),
                PIPE,
                EXIT_FAILURE,
                EIO_LINE,
            ),
            // A panic is always reported.
            (
                "reader gone, a panic still reported",
                RelayEnd::ReaderGone,
                StdoutEnd::Panicked,
                PIPE,
                EXIT_FAILURE,
                Some("stdout worker panicked"),
            ),
        ];
        for (what, end, stdout, is_pipe, code, line) in rows {
            assert_eq!(
                relay_exit(&end, &stdout, is_pipe),
                (code, line.map(String::from)),
                "{what}"
            );
        }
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
