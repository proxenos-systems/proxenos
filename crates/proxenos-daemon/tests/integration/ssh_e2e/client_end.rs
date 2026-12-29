// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! How a guest client's end reaches its destination through a real Firecracker
//! (owed/release-readiness/t13/218). The VMM passes a one-sided vsock shutdown on
//! to nobody, so the guest's relay sends the end as data
//! (`proxenos_sandbox`'s `pieces.rs`), and must not close its own socket early:
//! 8 s after a close the guest's kernel resets the connection, and the VMM then
//! drops what the host side has not read. When the destination ends first, the VMM
//! ends both directions, and the tunnel closes although its client is still there:
//! an ordinary end, and audited as one. The guest's kernel lets it close at once
//! only when the relay has read every byte by then
//! (docs/architecture/sandboxing.md), so the client confirms the answer first.

#![cfg(target_os = "linux")]

use super::g1::{Exec, G1Rig, Posture, Tier, rows_of};
use crate::common::{destroy_live_vms, sandbox_destroy};
use anyhow::{Context as _, Result, ensure};
use prost::Message as _;
use proxenos_audit::{AuditLog as _, AuditQuery};
use proxenos_proto::audit::NetworkConnectionClosedPayload;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpSocket, TcpStream};

const GUEST_JS: &str = include_str!("client_end.js");

/// Longer than those 8 s, with room for a slow machine.
const STALL: Duration = Duration::from_secs(12);

/// How long the client of the farewell stays open after its destination closed.
const HELD_MS: u64 = 8_000;

/// The destination, by the first word of a tunnel: answers a question only after
/// its end, answers a farewell and closes once the client has confirmed the answer,
/// sends a download without end, and keeps every other tunnel unread. `downloads`
/// counts those that are open.
async fn accept_all(
    listener: TcpListener,
    unread: Arc<Mutex<Vec<TcpStream>>>,
    downloads: Arc<AtomicUsize>,
) {
    while let Ok((mut tunnel, _)) = listener.accept().await {
        let (unread, downloads) = (unread.clone(), downloads.clone());
        tokio::spawn(async move {
            let mut word = [0u8; 8];
            let _ = tunnel.peek(&mut word).await;
            match &word {
                b"question" => {
                    let mut asked = Vec::new();
                    if tunnel.read_to_end(&mut asked).await.is_ok() {
                        let _ = tunnel.write_all(b"after the end").await;
                    }
                }
                b"farewell" => {
                    let _ = tunnel.read_exact(&mut word).await;
                    let _ = tunnel.write_all(b"so long").await;
                    let _ = tunnel.read_exact(&mut [0u8; b"got it".len()]).await;
                }
                b"download" => {
                    downloads.fetch_add(1, Ordering::Relaxed);
                    while tunnel.write_all(&[0u8; 64 * 1024]).await.is_ok() {}
                    downloads.fetch_sub(1, Ordering::Relaxed);
                }
                _ => unread.lock().unwrap().push(tunnel),
            }
        });
    }
}

/// What the destination read of one upload, and whether it saw the end.
struct Arrived {
    announced: usize,
    bytes: usize,
    ended: bool,
}

/// Reads one upload to its end, or until nothing has come for 10 s.
async fn read_upload(mut tunnel: TcpStream) -> Option<(usize, Arrived)> {
    let mut head = Vec::new();
    let mut bytes = 0;
    let mut buf = vec![0u8; 64 * 1024];
    let ended = loop {
        match tokio::time::timeout(Duration::from_secs(10), tunnel.read(&mut buf)).await {
            Ok(Ok(0)) => break true,
            Ok(Ok(n)) => {
                if head.len() < 64 {
                    head.extend_from_slice(&buf[..n.min(64)]);
                }
                bytes += n;
            }
            Ok(Err(_)) | Err(_) => break false,
        }
    };
    let head = String::from_utf8_lossy(&head).into_owned();
    let (id, announced) = head.lines().next()?.split_once(' ')?;
    Some((
        id.parse().ok()?,
        Arrived {
            announced: announced.parse().ok()?,
            bytes,
            ended,
        },
    ))
}

async fn guest_part(rig: &mut G1Rig, part: &str) -> Result<Exec> {
    let script = format!(
        "node /harness/client_end.js {} {} {part}",
        rig.host, rig.sshd.port
    );
    let ran = rig.exec(&script, 120_000).await?;
    ensure!(
        ran.exit == 0,
        "{part}: exit {}: {}{}",
        ran.exit,
        ran.stdout,
        ran.stderr
    );
    Ok(ran)
}

/// Waits until `count` is `want`, 20 s at most; returns what it is then.
async fn settles(count: &AtomicUsize, want: usize) -> usize {
    for _ in 0..200 {
        if count.load(Ordering::Relaxed) == want {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    count.load(Ordering::Relaxed)
}

/// Prints this machine's processor times, as `client_end.js` does the guest's, or why
/// they cannot be read.
fn print_processor_times(when: &str) {
    let stat = std::fs::read_to_string("/proc/stat").unwrap_or_else(|error| error.to_string());
    let all = stat.lines().next().unwrap_or_default();
    eprintln!("CLIENT-END MACHINE {when} {all}");
}

/// The threads of the guest's PID 1, the relay's among them.
async fn guest_threads(rig: &mut G1Rig) -> Result<usize> {
    let status = rig
        .exec("grep '^Threads:' /proc/1/status", 10_000)
        .await?
        .stdout;
    status
        .split_whitespace()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .with_context(|| format!("no thread count in {status:?}"))
}

/// Boots one Firecracker guest. Needs what the other tests of this tier need, and
/// skips without it (`PROXENOS_REQUIRE_FIRECRACKER_TIER` makes that a failure).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_firecracker_clients_end_reaches_its_destination() -> Result<()> {
    let _serial = crate::common::serial_guard().await;
    let test_name = "a_firecracker_clients_end_reaches_its_destination";
    if let Some(reason) = super::g1::host_tools_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    let Some(mut rig) =
        G1Rig::boot("client-end-fc", Tier::Firecracker, test_name, Posture::Off).await?
    else {
        return Ok(());
    };
    let outcome: Result<()> = async {
        // The destination takes the place of the rig's sshd, whose port the
        // egress policy allows. A small receive buffer: less to fill.
        rig.sshd.stop().await?;
        let socket = TcpSocket::new_v4()?;
        socket.set_reuseaddr(true)?;
        socket.set_recv_buffer_size(4096)?;
        socket.bind(format!("{}:{}", rig.host, rig.sshd.port).parse()?)?;
        let unread: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let downloads: Arc<AtomicUsize> = Arc::default();
        let accepting = tokio::spawn(accept_all(
            socket.listen(64)?,
            unread.clone(),
            downloads.clone(),
        ));
        let ready = rig
            .exec(
                &format!("cat > /harness/client_end.js <<'GUEST'\n{GUEST_JS}GUEST"),
                20_000,
            )
            .await?;
        ensure!(ready.exit == 0, "set-up: {}", ready.stderr);

        // Clients that leave with bytes unread leave nothing behind.
        let before = guest_threads(&mut rig).await?;
        print_processor_times("BEFORE");
        let downloaded = guest_part(&mut rig, "download").await;
        print_processor_times("AFTER");
        for line in downloaded?.stdout.lines() {
            eprintln!("CLIENT-END {line}");
        }
        let mut after = guest_threads(&mut rig).await?;
        for _ in 0..20 {
            if after == before {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            after = guest_threads(&mut rig).await?;
        }
        eprintln!("CLIENT-END threads of the guest's PID 1: {before} before, {after} after");
        let left_open = settles(&downloads, 0).await;

        // Nor does a program that was started while such a client's tunnel was
        // open, and that outlives it, keep the tunnel.
        let script = format!(
            "node /harness/client_end.js {} {} linger </dev/null >/dev/null 2>&1 &",
            rig.host, rig.sshd.port
        );
        rig.exec(&script, 20_000).await?;
        let lingering = settles(&downloads, left_open + 1)
            .await
            .saturating_sub(left_open);
        let program = rig
            .exec("sleep 90 </dev/null >/dev/null 2>&1 & echo $!", 20_000)
            .await?
            .stdout;
        let kept = settles(&downloads, left_open)
            .await
            .saturating_sub(left_open);
        let program = rig
            .exec(&format!("kill -0 {}", program.trim_end()), 20_000)
            .await?;
        eprintln!(
            "CLIENT-END downloads: {left_open} left open; then {lingering} open, {kept} kept by a \
             program that runs: {}",
            program.exit == 0
        );

        // What clients sent before they were gone arrives whole, and so does
        // their end, at a destination that reads late.
        let sent = guest_part(&mut rig, "upload").await?.stdout;
        tokio::time::sleep(STALL).await;
        let mut reading = tokio::task::JoinSet::new();
        for tunnel in std::mem::take(&mut *unread.lock().unwrap()) {
            reading.spawn(read_upload(tunnel));
        }
        let mut arrived = HashMap::new();
        while let Some(read) = reading.join_next().await {
            arrived.extend(read?);
        }
        let mut taken = 0;
        let mut short = Vec::new();
        for line in sent.lines() {
            eprintln!("CLIENT-END {line}");
            let Some(sent) = line.strip_prefix("SENT ") else {
                continue;
            };
            let id: usize = sent.split(' ').next().unwrap_or_default().parse()?;
            let got = arrived
                .get(&id)
                .with_context(|| format!("tunnel {id} never reached the destination"))?;
            let got_line = format!(
                "tunnel {id}: {} of {} bytes, ended {}",
                got.bytes, got.announced, got.ended
            );
            eprintln!("CLIENT-END GOT {got_line}");
            if sent.ends_with(" taken") {
                taken += 1;
                if got.bytes != got.announced || !got.ended {
                    short.push(got_line);
                }
            }
        }

        // A living client that only ended its sending half gets its answer.
        let answer = guest_part(&mut rig, "question").await?.stdout;
        eprintln!("CLIENT-END {}", answer.trim_end());

        // A destination that closes first, with its client still open.
        let farewell = guest_part(&mut rig, "farewell").await?.stdout;
        eprintln!("CLIENT-END {}", farewell.trim_end());
        accepting.abort();

        let sandbox_id = rig.launch.sandbox_id.clone();
        sandbox_destroy(
            &mut rig.daemon,
            &sandbox_id,
            &rig.launch.lifecycle_capability_id,
        )
        .await?;
        let (_store, audit) = rig.daemon.shutdown_and_open_audit().await?;
        let entries = audit.query(AuditQuery::default()).await?;
        let closed = rows_of(&entries, "network.connection_closed", &sandbox_id)
            .map(|e| NetworkConnectionClosedPayload::decode(&e.payload[..]))
            .collect::<Result<Vec<_>, _>>()?;
        let farewells: Vec<_> = closed
            .iter()
            .filter(|r| r.bytes_uploaded == 14 && r.bytes_downloaded == 7)
            .collect();
        eprintln!(
            "CLIENT-END {} tunnels closed, {} clean; the farewell's: {farewells:?}",
            closed.len(),
            closed.iter().filter(|r| r.clean_close).count()
        );

        ensure!(
            after == before,
            "clients that left in the middle of a download hold the relay's threads: \
             {before} before, {after} after 20 s"
        );
        ensure!(
            left_open == 0,
            "{left_open} downloads are still open 20 s after their clients left"
        );
        ensure!(
            lingering == 1 && program.exit == 0,
            "want one open download and a program that outlives it: {lingering}, exit {}",
            program.exit
        );
        ensure!(
            kept == 0,
            "a program that was started meanwhile keeps the tunnel of a client that left"
        );
        ensure!(taken > 0, "the relay took no upload whole");
        ensure!(
            short.is_empty(),
            "the relay took these whole, the destination did not get them: {short:?}"
        );
        ensure!(
            answer.trim_end() == "ANSWER after the end",
            "the destination answers after the client's end: {answer:?}"
        );
        ensure!(
            farewell.trim_end() == "FAREWELL so long",
            "the destination answers and closes: {farewell:?}"
        );
        ensure!(
            matches!(farewells[..], [row] if row.clean_close && row.duration_ms < HELD_MS),
            "want one clean close with 14 bytes up and 7 down, before its client left; \
             got {farewells:?}"
        );
        Ok(())
    }
    .await;
    if outcome.is_err() {
        destroy_live_vms(&mut rig.daemon).await;
    }
    outcome
}
