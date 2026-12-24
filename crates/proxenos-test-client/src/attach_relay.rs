// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The byte relay of a `sandbox attach`, once the connection carries
//! `AttachClientFrame` / `AttachServerFrame`.
//!
//! Two halves of the connection, two loops, one task: the writer sends
//! stdin, the end of input and resizes; the reader takes the guest's output
//! and exit, the `--raw` marker deadline and the local signals. A send that
//! waits on a full socket therefore never stops the output read. That holds
//! on the socket side only: the reader's write to stdout blocks, and the
//! runtime has one thread (`main`'s `current_thread`), so a full local
//! stdout holds the writer too. One loop doing both stalled a program that
//! echoes its input while the client was still sending
//! (owed/release-readiness/t13/147): the client waited on its send while the
//! daemon waited on its echo, and neither read.

use std::future::Future;
use std::io::Write;

use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;
use tokio::sync::{mpsc, watch};

use crate::{attach_filter, attach_raw, attach_tty};

/// How the attach was asked for.
pub struct Mode<'a> {
    /// `--raw`: input waits for the guest's marker, and the end of input
    /// sends nothing.
    pub raw: bool,
    /// `--raw-output`: no output filter.
    pub raw_output: bool,
    /// A person at a terminal: `~.` is scanned for, and the end of input
    /// sends nothing.
    pub stdin_is_tty: bool,
    /// The `--raw` marker's nonce.
    pub nonce: &'a str,
}

pub enum End {
    Exit(proto::AttachExit),
    Detached(String),
    // The exit, when the refusal is the session ending before the
    // marker: the error carries the child's status.
    RawRefused(attach_raw::RawError, Option<proto::AttachExit>),
}

/// How the relay ended, with the state the caller's epilogue reads.
pub struct Relayed {
    pub end: End,
    pub relay: Option<attach_raw::RawRelay>,
    pub alt_screen: Option<attach_tty::AltScreenObserver>,
}

/// Relay until the program exits, the connection ends, `~.`, or
/// `local_end` yields a signal's name.
///
/// `stdin` is the bounded queue the stdin reader fills; a send waiting on
/// the daemon holds it, then the pipe, so memory stays bounded. `resize`
/// carries the latest terminal size: every size set is sent, the same one
/// again included, and sizes set while a send is pending coalesce into the
/// latest (a watch keeps one value). Every exit drops the other loop where
/// it waits, with its borrow of the connection.
pub async fn relay<W: Write>(
    conn: &mut Connection,
    stdin: mpsc::Receiver<Vec<u8>>,
    resize: watch::Receiver<(u32, u32)>,
    local_end: impl Future<Output = &'static str>,
    out: &mut W,
    mode: Mode<'_>,
) -> Relayed {
    let mut relay = mode.raw.then(|| attach_raw::RawRelay::new(mode.nonce));
    // It feeds only the reset epilogue, which --raw skips.
    let mut alt_screen = (!mode.raw).then(attach_tty::AltScreenObserver::default);
    // Under --raw, input waits (in the channel, then the pipe) until the
    // guest says its terminal is raw. Only the reader sees the marker.
    let (admit_tx, mut admit_rx) = watch::channel(admits(relay.as_ref()));
    let (mut write, mut read) = conn.split();

    let writer = async {
        // `stdin` becomes None after local EOF so the loop stops polling a
        // closed receiver (output keeps relaying: a piped driver may close
        // stdin and still want the child's last words).
        let mut stdin = Some(stdin);
        let mut resize = Some(resize);
        // `~.` is the operator's way out; only a person at a terminal types
        // it, so piped input is never scanned for it.
        let mut escape = mode.stdin_is_tty.then(attach_tty::EscapeScanner::new);
        enum Input {
            Stdin(Option<Vec<u8>>),
            Resize(bool),
            Admitted,
        }
        loop {
            let admit = *admit_rx.borrow_and_update();
            let input = tokio::select! {
                chunk = async {
                    match stdin.as_mut() {
                        Some(rx) if admit => rx.recv().await,
                        _ => std::future::pending().await,
                    }
                } => Input::Stdin(chunk),
                changed = async {
                    match resize.as_mut() {
                        Some(rx) => rx.changed().await.is_ok(),
                        None => std::future::pending().await,
                    }
                } => Input::Resize(changed),
                _ = admit_rx.changed(), if !admit => Input::Admitted,
            };
            let frame = match input {
                Input::Stdin(Some(chunk)) => {
                    let (send, detach) = match escape.as_mut() {
                        Some(scanner) => {
                            let mut send = Vec::with_capacity(chunk.len());
                            let detach = scanner.scan(&chunk, &mut send);
                            (send, detach)
                        }
                        None => (chunk, false),
                    };
                    if !send.is_empty() {
                        let frame = proto::AttachClientFrame {
                            body: Some(proto::attach_client_frame::Body::StdinChunk(send)),
                        };
                        if let Err(e) = write.send(&frame).await {
                            return End::Detached(format!("sending input failed: {e}"));
                        }
                    }
                    if detach {
                        return End::Detached(ESCAPED.to_string());
                    }
                    continue;
                }
                Input::Stdin(None) => {
                    stdin = None;
                    // Piped input in cooked mode ends with ^D, or a shell
                    // reading the pipe would wait forever; `eof_bytes` says
                    // why --raw sends nothing.
                    let Some(eof) = attach_raw::eof_bytes(mode.raw, mode.stdin_is_tty) else {
                        continue;
                    };
                    let frame = proto::AttachClientFrame {
                        body: Some(proto::attach_client_frame::Body::StdinChunk(eof)),
                    };
                    if let Err(e) = write.send(&frame).await {
                        return End::Detached(format!("sending end-of-input failed: {e}"));
                    }
                    continue;
                }
                Input::Resize(false) => {
                    resize = None;
                    continue;
                }
                Input::Resize(true) => {
                    let Some(rx) = resize.as_mut() else { continue };
                    let (rows, cols) = *rx.borrow_and_update();
                    proto::AttachClientFrame {
                        body: Some(proto::attach_client_frame::Body::Resize(
                            proto::AttachResize { rows, cols },
                        )),
                    }
                }
                Input::Admitted => continue,
            };
            if let Err(e) = write.send(&frame).await {
                return End::Detached(format!("sending a resize failed: {e}"));
            }
        }
    };

    let reader = async {
        let mut filter = (!mode.raw_output).then(attach_filter::OutputFilter::new);
        let mut filtered = Vec::new();
        let marker_deadline = tokio::time::sleep(attach_raw::MARKER_DEADLINE);
        tokio::pin!(marker_deadline);
        tokio::pin!(local_end);
        enum Step {
            Inbound(Result<Option<proto::AttachServerFrame>, proxenos_ipc::IpcError>),
            MarkerDeadline,
            Signal(&'static str),
        }
        loop {
            let admit = admits(relay.as_ref());
            let step = tokio::select! {
                inbound = read.recv::<proto::AttachServerFrame>() => Step::Inbound(inbound),
                () = &mut marker_deadline, if !admit => Step::MarkerDeadline,
                name = &mut local_end => Step::Signal(name),
            };
            match step {
                Step::Inbound(Ok(Some(frame))) => match frame.body {
                    Some(proto::attach_server_frame::Body::OutputChunk(chunk)) => {
                        let chunk = match relay.as_mut() {
                            Some(relay) => {
                                let step = relay.on_output(&chunk);
                                if !step.dropped.is_empty() {
                                    eprintln!("{}", attach_raw::dropped_report(&step.dropped));
                                }
                                if let Some(e) = step.error {
                                    return End::RawRefused(e, None);
                                }
                                step.stdout
                            }
                            None => chunk,
                        };
                        if !admit && admits(relay.as_ref()) {
                            admit_tx.send_replace(true);
                        }
                        let bytes = match filter.as_mut() {
                            Some(f) => {
                                filtered.clear();
                                f.push(&chunk, &mut filtered);
                                &filtered
                            }
                            None => &chunk,
                        };
                        if let Some(alt_screen) = alt_screen.as_mut() {
                            alt_screen.observe(bytes);
                        }
                        if let Err(e) = out.write_all(bytes).and_then(|()| out.flush()) {
                            return End::Detached(format!("writing the output failed: {e}"));
                        }
                    }
                    Some(proto::attach_server_frame::Body::Exit(e)) => {
                        return match relay.as_mut().and_then(attach_raw::RawRelay::on_exit) {
                            Some(refused) => End::RawRefused(refused, Some(e)),
                            None => End::Exit(e),
                        };
                    }
                    None => {}
                },
                Step::Inbound(Ok(None)) => {
                    return End::Detached(
                        "the daemon closed the connection without the program's exit status \
                         (the sandbox or the daemon stopped, or the SandboxExec capability \
                         was revoked, had expired or could not be checked again)"
                            .to_string(),
                    );
                }
                Step::Inbound(Err(e)) => {
                    return End::Detached(format!("reading from the daemon failed: {e}"));
                }
                Step::MarkerDeadline => {
                    if let Some(e) = relay.as_ref().and_then(attach_raw::RawRelay::on_deadline) {
                        return End::RawRefused(e, None);
                    }
                }
                Step::Signal(name) => return End::Detached(format!("{name} received")),
            }
        }
    };

    // Neither half goes first: a reader that always finds output waiting
    // would spend each poll's budget before the writer was polled, holding
    // off input and `~.` for as long as the output lasts. When the program
    // exits, the daemon sends the exit frame and then closes, so a send in
    // flight can fail in the same poll. On a failed send the reader gets one
    // more poll, best effort: the exit, if the reader has already seen it,
    // is reported in place of the failed send. One poll turns no I/O driver,
    // so an exit not yet seen leaves the send's reason. Neither is pinned: a
    // pin could only race.
    let end = {
        tokio::pin!(reader);
        let first = tokio::select! {
            end = &mut reader => Ok(end),
            end = writer => Err(end),
        };
        match first {
            Ok(end) => end,
            Err(End::Detached(reason)) if reason != ESCAPED => tokio::select! {
                biased;
                end = &mut reader => end,
                () = std::future::ready(()) => End::Detached(reason),
            },
            Err(end) => end,
        }
    };
    Relayed {
        end,
        relay,
        alt_screen,
    }
}

/// The writer's one end that is not a failed send.
const ESCAPED: &str = "detached with ~.";

fn admits(relay: Option<&attach_raw::RawRelay>) -> bool {
    relay.is_none_or(attach_raw::RawRelay::admits_stdin)
}

/// The relay driven in-process against a fake daemon over a socket pair.
///
/// The signal exit is not driven here: a signal reaches the relay only
/// through the process-wide handlers `sandbox_attach` installs (rr-process-4),
/// and it ends the reader's `select!`, as the peer's close does, which these
/// do drive (`~.` ends the writer instead).
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use proto::attach_client_frame::Body as In;
    use proto::attach_server_frame::Body as Out;

    /// Well above the socket buffers of a Unix socket pair in both
    /// directions together (macOS about 8 KiB each way, Linux about
    /// 208 KiB), so a relay that stops reading while it sends cannot
    /// finish.
    const ECHO_BYTES: usize = 1 << 20;
    /// The stdin reader's chunk size.
    const CHUNK: usize = 4096;
    /// Far above a working relay's time for 1 MiB; a stall ends here as a
    /// failure, never a hang.
    const DEADLINE: Duration = Duration::from_secs(20);
    const NONCE: &str = "PXR0123456789abcdef0123456789abcdef";

    fn pair() -> (Connection, Connection) {
        let (client, daemon) = tokio::net::UnixStream::pair().expect("socket pair");
        (
            Connection::from_uds_with_cid(client, 0),
            Connection::from_uds_with_cid(daemon, 0),
        )
    }

    fn mode(raw: bool, stdin_is_tty: bool) -> Mode<'static> {
        Mode {
            raw,
            raw_output: true,
            stdin_is_tty,
            nonce: NONCE,
        }
    }

    fn input() -> Vec<u8> {
        (0..ECHO_BYTES).map(|i| (i % 251) as u8).collect()
    }

    async fn send_out(daemon: &mut Connection, body: Out) -> bool {
        let frame = proto::AttachServerFrame { body: Some(body) };
        daemon.send(&frame).await.is_ok()
    }

    /// The daemon relay's one-loop shape (`run_attach_relay` before
    /// owed/release-readiness/t13/151 split it), kept as the model: read one
    /// frame, then await the echo of its input before reading again. After
    /// `exit_after` bytes it sends the exit and keeps reading to the
    /// client's close, so the exit is never raced by a closed socket.
    async fn one_loop_echo_daemon(
        mut daemon: Connection,
        marker: Option<Vec<u8>>,
        exit_after: usize,
    ) {
        if let Some(marker) = marker
            && !send_out(&mut daemon, Out::OutputChunk(marker)).await
        {
            return;
        }
        let mut seen = 0;
        let mut exited = false;
        while let Ok(Some(frame)) = daemon.recv::<proto::AttachClientFrame>().await {
            let Some(In::StdinChunk(bytes)) = frame.body else {
                continue;
            };
            if exited {
                continue;
            }
            seen += bytes.len();
            if !send_out(&mut daemon, Out::OutputChunk(bytes)).await {
                return;
            }
            if seen >= exit_after {
                exited = true;
                let exit = proto::AttachExit {
                    exit_code: 0,
                    signal: 0,
                };
                if !send_out(&mut daemon, Out::Exit(exit)).await {
                    return;
                }
            }
        }
    }

    async fn feed(stdin: mpsc::Sender<Vec<u8>>, bytes: Vec<u8>) {
        for chunk in bytes.chunks(CHUNK) {
            if stdin.send(chunk.to_vec()).await.is_err() {
                return;
            }
        }
    }

    /// P1: 1 MiB of input, echoed by a daemon of the pre-split one-loop shape,
    /// all comes back and the relay ends on the exit, within the deadline.
    async fn echo_round_trip(raw: bool) {
        let (mut client, daemon) = pair();
        let marker = raw.then(|| format!("{NONCE}-READY").into_bytes());
        let daemon = tokio::spawn(one_loop_echo_daemon(daemon, marker, ECHO_BYTES));
        let (stdin_tx, stdin_rx) = mpsc::channel(16);
        let feeder = tokio::spawn(feed(stdin_tx, input()));
        let (_resize_tx, resize_rx) = watch::channel((0, 0));
        let mut out = Vec::new();
        let relayed = tokio::time::timeout(
            DEADLINE,
            relay(
                &mut client,
                stdin_rx,
                resize_rx,
                std::future::pending(),
                &mut out,
                mode(raw, false),
            ),
        )
        .await
        .unwrap_or_else(|_| {
            panic!(
                "the relay stalled: {} of {ECHO_BYTES} bytes echoed in {DEADLINE:?}",
                out.len()
            )
        });
        assert!(
            matches!(relayed.end, End::Exit(_)),
            "the relay ended without the exit"
        );
        assert!(
            out == input(),
            "the echo differs from the input ({} bytes)",
            out.len()
        );
        drop(client);
        daemon.await.expect("daemon task");
        feeder.await.expect("feeder task");
    }

    #[tokio::test]
    async fn p1_a_1_mib_echo_completes() {
        echo_round_trip(false).await;
    }

    #[tokio::test]
    async fn p1_a_1_mib_raw_echo_completes() {
        echo_round_trip(true).await;
    }

    /// The exit ends the relay while stdin is still open: the writer,
    /// waiting on stdin, is dropped.
    #[tokio::test]
    async fn ends_on_exit_with_stdin_open() {
        let (mut client, mut daemon) = pair();
        let (_stdin_tx, stdin_rx) = mpsc::channel(16);
        let (_resize_tx, resize_rx) = watch::channel((0, 0));
        let daemon = tokio::spawn(async move {
            let exit = proto::AttachExit {
                exit_code: 3,
                signal: 0,
            };
            send_out(&mut daemon, Out::Exit(exit)).await;
            while let Ok(Some(_)) = daemon.recv::<proto::AttachClientFrame>().await {}
        });
        let mut out = Vec::new();
        let relayed = tokio::time::timeout(
            DEADLINE,
            relay(
                &mut client,
                stdin_rx,
                resize_rx,
                std::future::pending(),
                &mut out,
                mode(false, false),
            ),
        )
        .await
        .expect("the relay did not end on the exit");
        assert!(matches!(relayed.end, End::Exit(e) if e.exit_code == 3));
        drop(client);
        daemon.await.expect("daemon task");
    }

    /// The daemon stops reading, the input backs up until the writer waits
    /// in its send (the queue stays full), then the daemon drops the
    /// connection: the relay ends, whichever half sees it first.
    #[tokio::test]
    async fn ends_on_peer_drop_mid_send() {
        let (mut client, daemon) = pair();
        let (stdin_tx, stdin_rx) = mpsc::channel(16);
        let (_resize_tx, resize_rx) = watch::channel((0, 0));
        let mut out = Vec::new();
        let drive = async move {
            let chunk = vec![b'x'; CHUNK];
            // A send that cannot complete for this long means the queue is
            // full and the writer is not taking from it: it waits in its
            // send to the daemon, which reads nothing.
            while tokio::time::timeout(Duration::from_millis(200), stdin_tx.send(chunk.clone()))
                .await
                .is_ok()
            {}
            drop(daemon);
            stdin_tx
        };
        let (relayed, _stdin_tx) = tokio::time::timeout(DEADLINE, async {
            tokio::join!(
                relay(
                    &mut client,
                    stdin_rx,
                    resize_rx,
                    std::future::pending(),
                    &mut out,
                    mode(false, false),
                ),
                drive,
            )
        })
        .await
        .expect("the relay did not end on the peer's close");
        let End::Detached(reason) = &relayed.end else {
            panic!("the relay did not end detached");
        };
        // The writer's failed send, or the reader's close or reset.
        assert!(
            reason.starts_with("sending input failed: ")
                || reason.starts_with("the daemon closed the connection without")
                || reason.starts_with("reading from the daemon failed: "),
            "not the peer's close: {reason}"
        );
    }

    /// `~.` at a terminal ends the relay through the writer; what came
    /// before it on the line was sent.
    #[tokio::test]
    async fn ends_on_escape() {
        let (mut client, mut daemon) = pair();
        let (stdin_tx, stdin_rx) = mpsc::channel(16);
        stdin_tx.send(b"ls\n~.".to_vec()).await.expect("queue");
        let (_resize_tx, resize_rx) = watch::channel((0, 0));
        let mut out = Vec::new();
        let relayed = tokio::time::timeout(
            DEADLINE,
            relay(
                &mut client,
                stdin_rx,
                resize_rx,
                std::future::pending(),
                &mut out,
                mode(false, true),
            ),
        )
        .await
        .expect("the relay did not end on ~.");
        assert!(matches!(&relayed.end, End::Detached(r) if r == "detached with ~."));
        drop(client);
        let mut sent = Vec::new();
        while let Ok(Some(frame)) = daemon.recv::<proto::AttachClientFrame>().await {
            if let Some(In::StdinChunk(bytes)) = frame.body {
                sent.extend(bytes);
            }
        }
        assert_eq!(sent, b"ls\n");
    }

    /// A size set on the watch reaches the daemon as a resize frame.
    #[tokio::test]
    async fn a_resize_reaches_the_daemon() {
        let (mut client, mut daemon) = pair();
        let (_stdin_tx, stdin_rx) = mpsc::channel(16);
        let (resize_tx, resize_rx) = watch::channel((0, 0));
        resize_tx.send_replace((40, 120));
        let daemon = tokio::spawn(async move {
            let frame = daemon.recv::<proto::AttachClientFrame>().await;
            let exit = proto::AttachExit {
                exit_code: 0,
                signal: 0,
            };
            send_out(&mut daemon, Out::Exit(exit)).await;
            while let Ok(Some(_)) = daemon.recv::<proto::AttachClientFrame>().await {}
            frame
        });
        let mut out = Vec::new();
        tokio::time::timeout(
            DEADLINE,
            relay(
                &mut client,
                stdin_rx,
                resize_rx,
                std::future::pending(),
                &mut out,
                mode(false, false),
            ),
        )
        .await
        .expect("the relay did not end on the exit");
        drop(client);
        let frame = daemon.await.expect("daemon task");
        let Ok(Some(proto::AttachClientFrame {
            body: Some(In::Resize(size)),
        })) = frame
        else {
            panic!("no resize frame: {frame:?}");
        };
        assert_eq!((size.rows, size.cols), (40, 120));
    }

    /// Two sizes set before the writer runs go out as ONE frame carrying
    /// the latest; a size set after that frame goes out as the next one,
    /// so the writer reads the watch each time and holds no older size.
    #[tokio::test]
    async fn resizes_coalesce_into_the_latest() {
        let (mut client, mut daemon) = pair();
        let (_stdin_tx, stdin_rx) = mpsc::channel(16);
        let (resize_tx, resize_rx) = watch::channel((0, 0));
        resize_tx.send_replace((40, 120));
        resize_tx.send_replace((50, 160));
        let daemon = tokio::spawn(async move {
            let first = daemon.recv::<proto::AttachClientFrame>().await;
            resize_tx.send_replace((60, 200));
            let second = daemon.recv::<proto::AttachClientFrame>().await;
            let sizes = vec![first, second];
            let exit = proto::AttachExit {
                exit_code: 0,
                signal: 0,
            };
            send_out(&mut daemon, Out::Exit(exit)).await;
            while let Ok(Some(_)) = daemon.recv::<proto::AttachClientFrame>().await {}
            sizes
        });
        let mut out = Vec::new();
        tokio::time::timeout(
            DEADLINE,
            relay(
                &mut client,
                stdin_rx,
                resize_rx,
                std::future::pending(),
                &mut out,
                mode(false, false),
            ),
        )
        .await
        .expect("the relay did not end on the exit");
        drop(client);
        let frames = daemon.await.expect("daemon task");
        let sizes: Vec<(u32, u32)> = frames
            .into_iter()
            .map(|frame| match frame {
                Ok(Some(proto::AttachClientFrame {
                    body: Some(In::Resize(size)),
                })) => (size.rows, size.cols),
                other => panic!("not a resize frame: {other:?}"),
            })
            .collect();
        assert_eq!(sizes, [(50, 160), (60, 200)]);
    }
}
