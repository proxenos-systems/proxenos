// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the real `proxenos-ssh dial` process does when its driver closes
//! stdin while the target is silent (owed/gortyn/phase-8/04): the state a
//! Windows ssh.exe leaves behind when it dies after its session, with the
//! target's sshd still waiting on the client.
//!
//! A stub daemon on each platform's IPC transport answers the three
//! pre-switch RPCs and then never speaks. On Windows the dial must exit 0
//! and close its daemon connection; on Unix it must keep relaying (the
//! "not a netcat" contract, future/0146), so the same rig pins both arms of
//! the platform split.

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use proxenos_ipc::{Connection, Listener};
use proxenos_proto::ipc as proto;

const UUID: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
/// How long the dial may take to reach the relay, and on Windows to exit
/// after stdin EOF.
const BOUND: Duration = Duration::from_secs(10);
/// Unix: how long the dial must still be relaying after stdin EOF. Shorter
/// than `BOUND` to keep the gate fast; a dial that ended on EOF exits in
/// milliseconds, well inside it.
const UNIX_HOLD: Duration = Duration::from_secs(2);

/// Answers OpenSession, IssueCapability and SshDial, reports the switch,
/// then stays silent until the client hangs up and reports that.
async fn serve_silent_target(
    mut conn: Connection,
    switched: tokio::sync::oneshot::Sender<()>,
    hung_up: tokio::sync::oneshot::Sender<()>,
) {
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
    let _ = switched.send(());
    // The silent target: read (and drop) whatever the dial relays, never
    // answer, until the dial's side of the connection goes away.
    while let Ok(Some(_)) = conn.recv::<proto::SshClientFrame>().await {}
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
        child.kill().expect("stop the held dial");
        let _ = child.wait();
        server.await.unwrap();
    }
}
