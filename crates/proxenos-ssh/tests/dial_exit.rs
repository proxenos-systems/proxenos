// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the real `proxenos-ssh dial` process does when its driver closes
//! stdin while the target is silent (owed/gortyn/phase-8/04): the state a
//! Windows ssh.exe leaves behind when it dies after its session, with the
//! target's sshd still waiting on the client.
//!
//! A stub daemon on each platform's IPC transport answers the three
//! pre-switch RPCs, sends one output chunk (which must reach the dial's
//! stdout before its stdin closes), and then never speaks. On Windows the
//! dial must then exit 0 and close its daemon connection; on Unix it must
//! keep relaying (the "not a netcat" contract, future/0146), so the same rig
//! pins both arms of the platform split. On Unix the driver then goes away
//! entirely (owed release-readiness/t13/81): the read end of the dial's
//! stdout pipe closes, nothing is signalled, and the dial must exit 255,
//! print nothing, and close its daemon connection on its own while the
//! target stays silent.

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use proxenos_ipc::{Connection, Listener};
use proxenos_proto::ipc as proto;

const UUID: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
/// How long the dial may take to reach the relay, and on Windows to exit
/// after stdin EOF.
const BOUND: Duration = Duration::from_secs(10);
/// Unix: how long the dial must still be relaying after stdin EOF. Short to
/// keep the gate fast: a dial that ended on EOF exits in milliseconds, well
/// inside it.
const UNIX_HOLD: Duration = Duration::from_millis(500);
/// What the silent target says once, after the switch.
const BANNER: &[u8] = b"SSH-2.0-stub\r\n";

/// Answers OpenSession, IssueCapability and SshDial: the three pre-switch
/// RPCs every stub here plays.
async fn answer_preswitch(conn: &mut Connection) {
    for _ in 0..3 {
        let frame = conn
            .recv::<proto::ClientFrame>()
            .await
            .expect("recv a pre-switch request")
            .expect("the dial hung up before the switch");
        let body = match frame.body {
            Some(proto::client_frame::Body::OpenSession(_)) => {
                proto::server_frame::Body::OpenSession(proto::OpenSessionResponse::default())
            }
            Some(proto::client_frame::Body::IssueCapability(_)) => {
                proto::server_frame::Body::IssueCapability(proto::IssueCapabilityResponse {
                    capability_id: "dial-cap".into(),
                })
            }
            Some(proto::client_frame::Body::SshDial(_)) => {
                proto::server_frame::Body::SshDial(proto::SshDialResponse {})
            }
            other => panic!("unexpected pre-switch request: {other:?}"),
        };
        conn.send(&proto::ServerFrame {
            request_id: frame.request_id,
            body: Some(body),
        })
        .await
        .expect("answer a pre-switch request");
    }
}

/// Answers the pre-switch RPCs, sends `BANNER`, reports the switch, then
/// stays silent until the client hangs up and reports that.
async fn serve_silent_target(
    mut conn: Connection,
    switched: tokio::sync::oneshot::Sender<()>,
    hung_up: tokio::sync::oneshot::Sender<()>,
) {
    answer_preswitch(&mut conn).await;
    conn.send(&proto::SshServerFrame {
        body: Some(proto::ssh_server_frame::Body::OutputChunk(BANNER.to_vec())),
    })
    .await
    .expect("send the banner");
    let _ = switched.send(());
    // The silent target: read (and drop) whatever the dial relays, never
    // answer, until the dial's side of the connection goes away.
    while let Ok(Some(_)) = conn.recv::<proto::SshClientFrame>().await {}
    let _ = hung_up.send(());
}

/// Answers the pre-switch RPCs, reports the switch, then STREAMS full-size
/// output chunks until the dial's side of the connection goes away.
#[cfg(unix)]
async fn serve_streaming_target(
    mut conn: Connection,
    switched: tokio::sync::oneshot::Sender<()>,
    hung_up: tokio::sync::oneshot::Sender<()>,
) {
    answer_preswitch(&mut conn).await;
    let _ = switched.send(());
    let chunk = vec![b'x'; proxenos_types::SSH_CHUNK_MAX];
    while conn
        .send(&proto::SshServerFrame {
            body: Some(proto::ssh_server_frame::Body::OutputChunk(chunk.clone())),
        })
        .await
        .is_ok()
    {}
    let _ = hung_up.send(());
}

fn spawn_dial(endpoint_flag: &str, endpoint: &str, home: &std::path::Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_proxenos-ssh"))
        .args([
            endpoint_flag,
            endpoint,
            "dial",
            "--",
            &format!("{UUID}.mesh"),
        ])
        // No `.ssh` under either: `dial`'s stale-include warning reads the
        // home directory, and this machine's own include must not matter.
        .env("HOME", home)
        .env("USERPROFILE", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn proxenos-ssh dial")
}

async fn exited_within(child: &mut Child, bound: Duration) -> Option<std::process::ExitStatus> {
    let deadline = tokio::time::Instant::now() + bound;
    loop {
        if let Some(status) = child.try_wait().expect("poll the dial") {
            return Some(status);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn stdin_eof_under_a_silent_target_ends_the_dial_on_windows_only() {
    let dir = tempfile::tempdir().unwrap();

    #[cfg(windows)]
    let (listener, flag, endpoint) = {
        let pipe = format!(r"\\.\pipe\proxenos-dial-exit-{}", std::process::id());
        let listener = Listener::bind_pipe(pipe.clone()).expect("bind the stub daemon's pipe");
        (listener, "--pipe", pipe)
    };
    #[cfg(unix)]
    let (listener, flag, endpoint) = {
        let socket = dir.path().join("daemon.sock");
        let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .expect("bind the stub daemon's socket");
        (listener, "--socket", socket.to_str().unwrap().to_owned())
    };

    let (switched_tx, switched_rx) = tokio::sync::oneshot::channel();
    let (hung_up_tx, mut hung_up_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (_, conn) = listener.accept().await.expect("accept the dial");
        serve_silent_target(conn, switched_tx, hung_up_tx).await;
    });

    let mut child = spawn_dial(flag, &endpoint, dir.path());
    let switch = tokio::time::timeout(BOUND, switched_rx).await;
    if !matches!(switch, Ok(Ok(()))) {
        let _ = child.kill();
        let out = child.wait_with_output().expect("collect the dial's output");
        panic!(
            "the dial never reached the relay: {:?}, stderr {:?}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // The target's output reaches stdout while the session is live.
    let mut stdout = child.stdout.take().expect("piped stdout");
    let banner = tokio::time::timeout(
        BOUND,
        tokio::task::spawn_blocking(move || {
            use std::io::Read as _;
            let mut got = vec![0u8; BANNER.len()];
            stdout.read_exact(&mut got).map(|()| (got, stdout))
        }),
    )
    .await;
    let Ok(banner) = banner else {
        // Killing the dial closes its stdout, which frees the parked reader;
        // otherwise the runtime's drop would wait on it and hide this panic.
        let _ = child.kill();
        panic!("the banner never reached the dial's stdout within {BOUND:?}");
    };
    let banner = banner.unwrap();
    let (got, mut stdout) = banner.expect("read the banner from the dial's stdout");
    assert_eq!(got, BANNER);

    // The driver goes away: its end of the dial's stdin closes.
    drop(child.stdin.take());

    if cfg!(windows) {
        let status = exited_within(&mut child, BOUND).await;
        if status.is_none() {
            let _ = child.kill();
        }
        let out = child.wait_with_output().expect("collect the dial's output");
        assert!(
            status.is_some_and(|s| s.success()),
            "on Windows, stdin EOF must end the dial with exit 0 within {BOUND:?}: {status:?}, \
             stderr {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        // Only after the dial's own exit: its stdout is then closed, so the
        // drain cannot block.
        let mut rest = Vec::new();
        std::io::Read::read_to_end(&mut stdout, &mut rest).expect("drain the dial's stdout");
        assert!(rest.is_empty(), "nothing after the banner: {rest:?}");
        tokio::time::timeout(BOUND, hung_up_rx)
            .await
            .expect("the dial's exit must close its daemon connection")
            .expect("the stub daemon ended without reporting");
        server.await.unwrap();
    } else {
        let status = exited_within(&mut child, UNIX_HOLD).await;
        assert!(
            status.is_none(),
            "on Unix the dial keeps relaying after stdin EOF (future/0146): exited {status:?}"
        );
        assert!(
            hung_up_rx.try_recv().is_err(),
            "on Unix the dial must still hold its daemon connection"
        );
        // The driver dies without a signal (a SIGKILLed ssh): the last
        // reader of the dial's stdout pipe goes away, and nothing else.
        drop(stdout);
        let status = exited_within(&mut child, BOUND).await;
        if status.is_none() {
            let _ = child.kill();
        }
        let out = child.wait_with_output().expect("collect the dial's output");
        assert_eq!(
            status.and_then(|s| s.code()),
            Some(255),
            "on Unix, stdout's reader closing must end the dial (exit 255) within {BOUND:?}, \
             with the target silent: {status:?}, stderr {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        // Silent (rr-dial-leak-fix-3): this is every normal OpenSSH session's
        // end too, so a line here would follow every ssh.
        assert!(
            out.stderr.is_empty(),
            "the reader-gone end must be silent: stderr {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        tokio::time::timeout(BOUND, hung_up_rx)
            .await
            .expect("the dial's exit must close its daemon connection")
            .expect("the stub daemon ended without reporting");
        server.await.unwrap();
    }
}

/// The race end to end (#843 review): the reader of the dial's stdout goes
/// away while the target is STREAMING, so the stdout worker's write fails
/// with a broken pipe at about the moment the watch sees the reader's close.
/// Whichever arm wins, the end is silent, exit 255 (rr-dial-leak-fix-4/-5),
/// and the daemon connection closes. Deterministic because both arms must
/// give the same result.
#[cfg(unix)]
#[tokio::test]
async fn a_streaming_target_whose_reader_goes_away_ends_the_dial_silently() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("daemon.sock");
    let listener = Listener::bind(socket.clone(), dir.path().join("socket-path"))
        .await
        .expect("bind the stub daemon's socket");
    let (switched_tx, switched_rx) = tokio::sync::oneshot::channel();
    let (hung_up_tx, hung_up_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (_, conn) = listener.accept().await.expect("accept the dial");
        serve_streaming_target(conn, switched_tx, hung_up_tx).await;
    });

    let mut child = spawn_dial("--socket", socket.to_str().unwrap(), dir.path());
    if !matches!(tokio::time::timeout(BOUND, switched_rx).await, Ok(Ok(()))) {
        let _ = child.kill();
        panic!("the dial never reached the relay");
    }
    // Read some of the stream so output is in flight, then drop the reader.
    let mut stdout = child.stdout.take().expect("piped stdout");
    let read = tokio::time::timeout(
        BOUND,
        tokio::task::spawn_blocking(move || {
            use std::io::Read as _;
            let mut got = vec![0u8; 1 << 20];
            stdout.read_exact(&mut got).map(|()| stdout)
        }),
    )
    .await;
    let Ok(read) = read else {
        let _ = child.kill();
        panic!("the stream never reached the dial's stdout within {BOUND:?}");
    };
    drop(
        read.unwrap()
            .expect("read the stream from the dial's stdout"),
    );

    let status = exited_within(&mut child, BOUND).await;
    if status.is_none() {
        let _ = child.kill();
    }
    let out = child.wait_with_output().expect("collect the dial's output");
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(255),
        "the reader going away mid-stream must end the dial (exit 255) within {BOUND:?}: \
         {status:?}, stderr {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "the end must be silent whichever arm saw it: stderr {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    tokio::time::timeout(BOUND, hung_up_rx)
        .await
        .expect("the dial's exit must close its daemon connection")
        .expect("the stub daemon ended without reporting");
    server.await.unwrap();
}
