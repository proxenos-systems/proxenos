// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/2.3 P2-13: the local baseline rigs over the two-real-`proxd`
//! pair in `rig.rs`. They MEASURE and RECORD — every assert is causal (a
//! fact the rig's construction guarantees), never a latency bound (the
//! house rule: targets are proposed from baselines, not asserted by
//! tests). The numbers land under `PROXENOS_SPIKE_EVIDENCE_DIR` for the
//! collection runner (`tools/gortyn-m23/`); the default gate run keeps
//! the knobs small and writes nothing.

use super::rig::*;
use crate::common::{
    issue_capability_on, locate_proxenos_ssh_bin, open_attach_session, serial_guard,
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use prost::Message as _;
use proxenos_capabilities::{CapabilityGrant, encode_grant};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// The one line every session carries; its echo is the session's end.
const LINE: &[u8] = b"hello\n";
/// The label on the test-driven dial's mint — distinguishable in the
/// `capability.issued` trail from the client's own `proxenos-ssh dial`.
const IPC_DIAL_LABEL: &str = "g5 ipc dial";

/// `PROXENOS_BASELINE_SAMPLES` / `PROXENOS_BASELINE_BOOTS`: a positive
/// integer, else the default (the gate's small run; the runner sets 30/5).
pub(super) fn knob(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or(default)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn us(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// Nearest-rank percentiles in the caller's unit (`p95` at N = 30 is the
/// second-largest sample; at N ≤ 20 it is the max). Empty ⇒ `{n: 0}`.
pub(super) fn stats(values: &[f64]) -> serde_json::Value {
    if values.is_empty() {
        return serde_json::json!({ "n": 0 });
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let rank = |p: f64| sorted[((p * sorted.len() as f64).ceil() as usize).max(1) - 1];
    serde_json::json!({
        "p50": rank(0.50),
        "p95": rank(0.95),
        "max": sorted[sorted.len() - 1],
        "n": sorted.len(),
    })
}

/// Delay until `target_phase` recurs relative to an observed poll. Setup can
/// cross a cadence boundary, so the fixed phase delay used by the first rig
/// would wrap late samples into a different phase.
fn wait_to_poll_phase(elapsed: Duration, period: Duration, target_phase: Duration) -> Duration {
    assert!(!period.is_zero() && target_phase < period);
    let period_ns = period.as_nanos();
    let current_ns = elapsed.as_nanos() % period_ns;
    let target_ns = target_phase.as_nanos();
    let wait_ns = if current_ns <= target_ns {
        target_ns - current_ns
    } else {
        period_ns - current_ns + target_ns
    };
    Duration::from_nanos(u64::try_from(wait_ns).expect("one poll fits in u64 nanoseconds"))
}

fn poll_phase(elapsed: Duration, period: Duration) -> Duration {
    Duration::from_nanos(
        u64::try_from(elapsed.as_nanos() % period.as_nanos())
            .expect("one poll fits in u64 nanoseconds"),
    )
}

#[test]
fn g4_delivery_phase_scheduler_wraps_to_the_same_phase_of_the_next_poll() {
    let poll = Duration::from_secs(1);
    assert_eq!(
        wait_to_poll_phase(Duration::from_millis(990), poll, Duration::from_millis(966)),
        Duration::from_millis(976),
        "a missed late phase wraps to that phase next poll, not one whole phase after now"
    );
}

fn short_hostname() -> String {
    let raw = gethostname::gethostname().to_string_lossy().into_owned();
    raw.split('.').next().unwrap_or(&raw).to_owned()
}

/// `ssh -V` (it prints to stderr); `""` when OpenSSH is absent.
fn ssh_version() -> String {
    std::process::Command::new("ssh")
        .arg("-V")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_owned())
        .unwrap_or_default()
}

struct TimedClientRun {
    run: ClientRun,
    /// The origin shared by both client durations; retained so the caller can
    /// report the interval between starts instead of loop overhead after exit.
    started_at: Instant,
    /// Spawn → the first stdout byte (the stand-in's banner: the dial and
    /// the splice, not the client's own write). `None` if no byte came.
    spawn_to_first_byte: Option<Duration>,
    spawn_to_exit: Duration,
}

/// `rig::run_client` with the stopwatch, bounded by `CLIENT_PATIENCE`.
async fn run_client_timed(
    bin: &Path,
    state_dir: &Path,
    host: &str,
    stdin: &[u8],
) -> Result<TimedClientRun> {
    let spawned = Instant::now();
    let mut child = tokio::process::Command::new(bin)
        .arg("--state-dir")
        .arg(state_dir)
        // HOME is the dialer's state dir, which holds no `.ssh`: `dial` reads
        // `~/.ssh/config.d/proxenos` for its stale-include warning, and this
        // machine's own include must not add a line to a stderr assertion.
        .env("HOME", state_dir)
        .args(["dial", host])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("spawn proxenos-ssh")?;
    let mut child_stdin = child.stdin.take().expect("piped stdin");
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let input = stdin.to_vec();
    let feed = tokio::spawn(async move {
        let _ = child_stdin.write_all(&input).await;
        drop(child_stdin);
    });
    let errs = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        buf
    });
    let (out, first, status) = tokio::time::timeout(CLIENT_PATIENCE, async {
        let mut out = Vec::new();
        let mut first = None;
        let mut chunk = [0u8; 4096];
        loop {
            match stdout.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    first.get_or_insert_with(|| spawned.elapsed());
                    out.extend_from_slice(&chunk[..n]);
                }
            }
        }
        let status = child.wait().await;
        (out, first, status)
    })
    .await
    .map_err(|_| anyhow!("proxenos-ssh dial {host} did not exit within {CLIENT_PATIENCE:?}"))?;
    let status = status.context("await proxenos-ssh")?;
    let spawn_to_exit = spawned.elapsed();
    let _ = feed.await;
    let stderr = errs.await.unwrap_or_default();
    Ok(TimedClientRun {
        run: ClientRun {
            code: status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        },
        started_at: spawned,
        spawn_to_first_byte: first,
        spawn_to_exit,
    })
}

struct IpcDial {
    started_at: Instant,
    /// Connect + `OpenSession`.
    session: Duration,
    /// `IssueCapability(SshDial)` — a store write per dial.
    mint: Duration,
    /// Tag 102 sent → `SshDialResponse`: the door's whole pre-switch
    /// ladder (the mesh dial or the warm open, the handshake, the target's
    /// admission, the served host keys, the pin check).
    dial: Duration,
    /// `SshDialResponse` → the first `OutputChunk` (the banner: one
    /// target→dialer leg after the splice).
    first_output: Duration,
    /// `stdin_chunk` sent → `closed{eof}` (dialer→target, the stand-in's
    /// echo, its close, the door's EOF).
    echo: Duration,
    total: Duration,
    output: Vec<u8>,
    closed: proto::SshClosed,
}

/// The door driven from the test itself: connect → `OpenSession` →
/// `IssueCapability(SshDial)` → tag 102 → `SshDialResponse` (the
/// dial-complete stamp: the door answers it after the pin check, before
/// the relay) → the stand-in's banner → one `stdin_chunk` → its echo →
/// `closed{eof}`. The client's whole-process number decomposes into
/// these phases. One fresh connection: the mode switch never returns to
/// RPC, so `LiveDaemon::conn` stays the management connection.
async fn ipc_dial_timed(dialer_state: &Path, stdin: &[u8]) -> Result<IpcDial> {
    let socket_path = std::fs::read_to_string(dialer_state.join("socket-path"))
        .context("the dialer's socket-path discovery file")?;
    let socket_path = Path::new(socket_path.trim()).to_path_buf();
    tokio::time::timeout(PATIENCE, async move {
        let started = Instant::now();
        let (mut conn, mut rid) = open_attach_session(&socket_path).await?;
        let session = started.elapsed();

        let t = Instant::now();
        let grant = encode_grant(&CapabilityGrant::SshDial {
            target_device_uuids: vec![TARGET.to_owned()],
        });
        let capability_id =
            issue_capability_on(&mut conn, &mut rid, &grant, IPC_DIAL_LABEL).await?;
        let mint = t.elapsed();

        let t = Instant::now();
        conn.send(&proto::ClientFrame {
            request_id: rid,
            body: Some(proto::client_frame::Body::SshDial(proto::SshDialRequest {
                target_device_uuid: TARGET.to_owned(),
                target_service: String::new(),
                dial_capability_id: capability_id,
            })),
        })
        .await?;
        let resp: proto::ServerFrame = conn
            .recv()
            .await?
            .ok_or_else(|| anyhow!("eof on SshDial"))?;
        match resp.body {
            Some(proto::server_frame::Body::SshDial(_)) => {}
            Some(proto::server_frame::Body::Error(e)) => {
                bail!("tag 102 refused {}: {}", e.code, e.message)
            }
            other => bail!("unexpected answer to SshDial: {other:?}"),
        }
        let dial = t.elapsed();

        let t = Instant::now();
        let mut output = Vec::new();
        let mut first_output = None;
        let mut sent = None;
        let closed = loop {
            let frame: proto::SshServerFrame = conn
                .recv()
                .await?
                .ok_or_else(|| anyhow!("proxd closed the relay without a closed frame"))?;
            match frame.body {
                Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => {
                    output.extend_from_slice(&chunk);
                    if first_output.is_none() {
                        first_output = Some(t.elapsed());
                        // The banner is in hand: now the one line.
                        conn.send(&proto::SshClientFrame {
                            body: Some(proto::ssh_client_frame::Body::StdinChunk(stdin.to_vec())),
                        })
                        .await?;
                        sent = Some(Instant::now());
                    }
                }
                Some(proto::ssh_server_frame::Body::Closed(closed)) => break closed,
                None => {}
            }
        };
        let first_output =
            first_output.ok_or_else(|| anyhow!("the relay closed before any output"))?;
        let echo = sent.expect("stamped with the first output").elapsed();
        Ok(IpcDial {
            started_at: started,
            session,
            mint,
            dial,
            first_output,
            echo,
            total: started.elapsed(),
            output,
            closed,
        })
    })
    .await
    .map_err(|_| anyhow!("the IPC-driven dial did not finish within {PATIENCE:?}"))?
}

/// Give every sequential G5 session a distinct audit byte signature while
/// keeping the first sample's historical six-byte line. The audit row does
/// not retain payload content, so distinct lengths are the only way for the
/// order join to detect a shifted or duplicated row.
fn g5_line(ordinal: usize) -> Vec<u8> {
    let mut line = vec![b'x'; 5 + ordinal];
    line.push(b'\n');
    line
}

fn validate_g5_rows(
    boot: usize,
    dialed: &[audit_proto::SshStreamClosedPayload],
    served: &[audit_proto::SshStreamClosedPayload],
    lines: &[Vec<u8>],
) -> Result<()> {
    ensure!(
        dialed.len() == lines.len() && served.len() == lines.len(),
        "boot {boot}: expected {} paired rows, got {} dialed and {} served",
        lines.len(),
        dialed.len(),
        served.len()
    );
    ensure!(
        lines.windows(2).all(|pair| pair[0].len() < pair[1].len()),
        "boot {boot}: G5 line signatures must be unique and ordered"
    );

    for (index, ((dialed_row, served_row), line)) in
        dialed.iter().zip(served).zip(lines).enumerate()
    {
        let ordinal = index + 1;
        let expected_kind = if index == 0 { "cold" } else { "warm" };
        let bytes_up = line.len() as u64;
        let bytes_down = (STUB_BANNER.len() + line.len()) as u64;
        // Two ensures, two disjoint messages: a row that does not carry ITS
        // session's byte signature is a misjoin; a row that carries it but
        // the wrong dial_kind is a reclassified cohort. The unit test below
        // tells them apart by these words.
        ensure!(
            dialed_row.direction == "dialed"
                && dialed_row.peer_device_uuid == TARGET
                && dialed_row.bytes_up == bytes_up
                && dialed_row.bytes_down == bytes_down
                && dialed_row.clean
                && dialed_row.path_kind == "direct",
            "boot {boot} dial #{ordinal}: byte signature {bytes_up}/{bytes_down} on a clean direct dialed row required, got {dialed_row:?}"
        );
        ensure!(
            dialed_row.dial_kind == expected_kind,
            "boot {boot} dial #{ordinal}: dial_kind expected {expected_kind}, the row says {:?}",
            dialed_row.dial_kind
        );
        ensure!(
            served_row.direction == "served"
                && served_row.peer_device_uuid == DIALER
                && served_row.bytes_up == bytes_up
                && served_row.bytes_down == bytes_down
                && served_row.clean
                && served_row.dial_kind.is_empty(),
            "boot {boot} served #{ordinal}: expected paired {bytes_up}/{bytes_down} clean signature and no dial_kind, got {served_row:?}"
        );
    }
    Ok(())
}

#[test]
fn g5_join_rejects_reclassification_and_shifted_rows() {
    let lines = (0..3).map(g5_line).collect::<Vec<_>>();
    let mut dialed = lines
        .iter()
        .enumerate()
        .map(|(index, line)| audit_proto::SshStreamClosedPayload {
            direction: "dialed".into(),
            peer_device_uuid: TARGET.into(),
            bytes_up: line.len() as u64,
            bytes_down: (STUB_BANNER.len() + line.len()) as u64,
            clean: true,
            path_kind: "direct".into(),
            dial_kind: if index == 0 { "cold" } else { "warm" }.into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let served = lines
        .iter()
        .map(|line| audit_proto::SshStreamClosedPayload {
            direction: "served".into(),
            peer_device_uuid: DIALER.into(),
            bytes_up: line.len() as u64,
            bytes_down: (STUB_BANNER.len() + line.len()) as u64,
            clean: true,
            path_kind: "direct".into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    validate_g5_rows(0, &dialed, &served, &lines).expect("the intended sequence is valid");

    dialed[1].dial_kind = "cold".into();
    let reclassified = validate_g5_rows(0, &dialed, &served, &lines)
        .unwrap_err()
        .to_string();
    assert!(
        reclassified.contains("dial_kind expected warm")
            && !reclassified.contains("byte signature"),
        "a later cold dial invalidates the warm series as a COHORT fault, not a join fault: {reclassified}"
    );
    dialed[1].dial_kind = "warm".into();
    dialed.swap(1, 2);
    let shifted = validate_g5_rows(0, &dialed, &served, &lines)
        .unwrap_err()
        .to_string();
    assert!(
        shifted.contains("byte signature") && !shifted.contains("dial_kind expected"),
        "distinct byte signatures detect a shifted order join as a JOIN fault, not a cohort fault: {shifted}"
    );
}

/// **G5 — warm stream-open and cold dial, direct, through the REAL door
/// and the REAL client.** Per boot (a fresh pair — no connection to the
/// target can pre-exist): `PROXENOS_BASELINE_SAMPLES` client dials, #1
/// the cold sample and #2..N the warm series on the cached registry
/// connection, each timed spawn → first byte (the stand-in's banner) and
/// spawn → exit; then ONE dial driven over IPC from the test, phased at
/// the wire (connect/session, mint, tag 102 → `SshDialResponse`, banner,
/// echo). The rows are joined by order (rows append at each guard's
/// drop, sessions are sequential, the audit query is sequence-ascending)
/// and every row must carry its session's unique one-line byte signature —
/// the line up, the banner + its echo down, clean — so a shifted order join
/// fails. `dial_kind` and `path_kind` come from the row, never inferred.
/// Causal asserts only: N+1 paired rows and mints per boot; dial #1 `cold`;
/// every later client and IPC dial `warm`; every row `direct`.
#[tokio::test]
async fn g5_warm_and_cold_dials_through_the_real_door_and_client() -> Result<()> {
    let _serial = serial_guard().await;
    let Some(client) = locate_proxenos_ssh_bin() else {
        eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
        return Ok(());
    };
    let samples = knob("PROXENOS_BASELINE_SAMPLES", 3);
    let boots = knob("PROXENOS_BASELINE_BOOTS", 1);
    ensure!(
        samples >= 2,
        "PROXENOS_BASELINE_SAMPLES must be ≥ 2: dial #1 is the cold sample, the rest the warm series"
    );
    let sshd_port = spawn_banner_echo_close_sshd().await?;
    let mut rows = Vec::new();
    let (mut cold_first, mut cold_exit, mut warm_first, mut warm_exit) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut ipc: std::collections::BTreeMap<&str, Vec<f64>> = Default::default();
    let mut ipc_kinds: std::collections::BTreeMap<String, usize> = Default::default();

    for boot in 0..boots {
        let mut pair = boot_pair(
            client.clone(),
            sshd_port,
            &format!("{HOST_KEY_ONE} root@target\n"),
        )
        .await?;
        let lines = (0..=samples).map(g5_line).collect::<Vec<_>>();
        let mut client_runs: Vec<(Option<Duration>, TimedClientRun)> = Vec::with_capacity(samples);
        let mut previous_start: Option<Instant> = None;
        for i in 1..=samples {
            let line = &lines[i - 1];
            let timed =
                run_client_timed(&pair.client, &pair.dialer_state, &pair.host, line).await?;
            let spawn_gap = previous_start.map(|start| timed.started_at.duration_since(start));
            previous_start = Some(timed.started_at);
            ensure!(
                timed.run.code == 0,
                "boot {boot} dial #{i}: code {} stderr {:?}",
                timed.run.code,
                timed.run.stderr
            );
            ensure!(
                timed.run.stdout.as_bytes() == [STUB_BANNER, line].concat(),
                "boot {boot} dial #{i}: stdout {:?}",
                timed.run.stdout
            );
            client_runs.push((spawn_gap, timed));
        }
        let ipc_line = &lines[samples];
        let ipc_run = ipc_dial_timed(&pair.dialer_state, ipc_line).await?;
        let ipc_spawn_gap = previous_start.map(|start| ipc_run.started_at.duration_since(start));
        let expected_ipc_output = [STUB_BANNER, ipc_line].concat();
        ensure!(
            ipc_run.closed.reason == "eof",
            "the IPC-driven session ends on the target's close: {:?}",
            ipc_run.closed
        );
        ensure!(
            ipc_run.output == expected_ipc_output,
            "the IPC-driven session saw the banner and its echo: {:?}",
            String::from_utf8_lossy(&ipc_run.output)
        );

        let (dialed, issued, served) = closed_rows(&mut pair).await?;
        let n = samples + 1;
        ensure!(
            dialed.len() == n,
            "boot {boot}: {n} dialed rows ({samples} client dials + the IPC dial): {dialed:?}"
        );
        ensure!(
            served.len() == n,
            "boot {boot}: {n} served rows on the target: {served:?}"
        );
        ensure!(
            issued.len() == n
                && issued
                    .iter()
                    .filter(|p| p.label == "proxenos-ssh dial")
                    .count()
                    == samples
                && issued.iter().filter(|p| p.label == IPC_DIAL_LABEL).count() == 1,
            "boot {boot}: one SshDial mint per dial ({samples} by the client, 1 by the test): {issued:?}"
        );
        validate_g5_rows(boot, &dialed, &served, &lines)?;

        for (i, ((spawn_gap, timed), row)) in client_runs.iter().zip(&dialed).enumerate() {
            let first = timed
                .spawn_to_first_byte
                .ok_or_else(|| anyhow!("boot {boot} dial #{}: no first byte", i + 1))?;
            let (first_ms, exit_ms) = (ms(first), ms(timed.spawn_to_exit));
            if i == 0 {
                cold_first.push(first_ms);
                cold_exit.push(exit_ms);
            } else {
                warm_first.push(first_ms);
                warm_exit.push(exit_ms);
            }
            rows.push(serde_json::json!({
                "boot": boot,
                "index": i + 1,
                "source": "client",
                "dial_kind": row.dial_kind,
                "path_kind": row.path_kind,
                "client_spawn_to_first_byte_ms": first_ms,
                "client_spawn_to_exit_ms": exit_ms,
                "spawn_to_previous_spawn_ms": spawn_gap.map(ms),
                "stream_duration_ms": row.duration_ms,
                "bytes_up": row.bytes_up,
                "bytes_down": row.bytes_down,
            }));
        }
        let ipc_row = &dialed[samples];
        *ipc_kinds.entry(ipc_row.dial_kind.clone()).or_default() += 1;
        for (phase, d) in [
            ("session_us", ipc_run.session),
            ("mint_us", ipc_run.mint),
            ("dial_us", ipc_run.dial),
            ("first_output_us", ipc_run.first_output),
            ("echo_us", ipc_run.echo),
            ("total_us", ipc_run.total),
        ] {
            ipc.entry(phase).or_default().push(us(d) as f64);
        }
        rows.push(serde_json::json!({
            "boot": boot,
            "index": samples + 1,
            "source": "ipc",
            "dial_kind": ipc_row.dial_kind,
            "path_kind": ipc_row.path_kind,
            "ipc_session_us": us(ipc_run.session),
            "ipc_mint_us": us(ipc_run.mint),
            "ipc_dial_us": us(ipc_run.dial),
            "ipc_first_output_us": us(ipc_run.first_output),
            "ipc_echo_us": us(ipc_run.echo),
            "ipc_total_us": us(ipc_run.total),
            "spawn_to_previous_spawn_ms": ipc_spawn_gap.map(ms),
            "stream_duration_ms": ipc_row.duration_ms,
            "bytes_up": ipc_row.bytes_up,
            "bytes_down": ipc_row.bytes_down,
        }));
    }

    let ipc_stats: serde_json::Map<String, serde_json::Value> = ipc
        .iter()
        .map(|(phase, values)| ((*phase).to_owned(), stats(values)))
        .collect();
    emit_evidence(
        "g5.json",
        &serde_json::json!({
            "leg": "g5-warm-cold-direct",
            "host": short_hostname(),
            "os": std::env::consts::OS,
            "ssh_version": ssh_version(),
            "boots": boots,
            "samples_per_boot": samples,
            "samples": rows,
            "client_cold": stats(&cold_first),
            "client_cold_exit": stats(&cold_exit),
            "client_warm": stats(&warm_first),
            "client_warm_exit": stats(&warm_exit),
            "ipc": ipc_stats,
            "ipc_dial_kinds": ipc_kinds,
            "notes": [
                "client_* series are ms (spawn → the stand-in's banner = dial-complete + one target→dialer leg; spawn → exit = the whole ProxyCommand life, one line echoed); ipc_* are µs, phased at the wire from a second connection of the test process",
                "the rig requires the intended series exactly: the first client dial after each fresh boot is cold; all subsequent client dials and the IPC dial are warm; an idle/swept reconnect invalidates the sample instead of being reclassified",
                "spawn_to_previous_spawn_ms is the interval between consecutive operation starts, not loop overhead after the preceding process exited",
                "p50/p95/max are nearest-rank over the series (at N = 30, p95 is the second-largest sample)",
                "direct only: loopback iroh; the relay column is 2.4's on the real pair",
                "no latency is asserted — the asserts are the paired row counts, exact cold→warm dial-kind sequence, every row direct, and the unique per-session byte signatures",
            ],
        }),
    );
    Ok(())
}

/// **G4 — the real-pair delivery sample: a FILE-delivered revocation ends
/// a HELD client session.** The phase C5 cannot see: the target's REAL
/// grant-set file poller (`snapshot_poll_secs = SNAPSHOT_POLL_SECS`) picks
/// the seq-2k set up, installs it, fires the wake, the sweep closes the
/// served connection, the door ends the relay, the client exits. Per
/// sample (one pair, `PROXENOS_BASELINE_SAMPLES` of them): the grant at
/// seq 2k−1 (seq 1 is the boot's) confirmed installed over tag 99 → a
/// held `proxenos-ssh dial` against the never-closing echo stand-in, one
/// line in and its echo out (the session is live; stdin stays open) → the
/// EMPTY seq-2k set prepared outside the clock → align its write to phase
/// `(k−1)·poll/N` of the observed file-poll cadence → `t0` → write → client
/// exits → `delivery_to_client_exit_ms`. Causal asserts: the client exits
/// NON-ZERO within `PATIENCE` with ONE stderr line naming the relay close
/// (the connection was closed under it — a fault, never `closed{eof}`);
/// no payload after the echo; the target audit carries `grant.set_installed`
/// at every seq 1..=2N in order, each even install revoking `g-e2e-ssh`;
/// N dialed rows, each 6/6 and `clean == false`, N served rows; every dial
/// `cold` (each follows a revocation that closed the connection). No
/// ordering is assumed between the client's exit and the audit rows —
/// both are awaited (the exit within `PATIENCE`, the rows after shutdown).
#[tokio::test]
async fn g4_a_file_delivered_revocation_ends_a_held_client_session() -> Result<()> {
    let _serial = serial_guard().await;
    let Some(client) = locate_proxenos_ssh_bin() else {
        eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
        return Ok(());
    };
    let samples = knob("PROXENOS_BASELINE_SAMPLES", 3);
    let poll = Duration::from_secs(SNAPSHOT_POLL_SECS);
    let sshd_port = spawn_echo_held_sshd().await?;
    let mut pair = boot_pair(client, sshd_port, &format!("{HOST_KEY_ONE} root@target\n")).await?;

    let mut rows = Vec::new();
    let mut delivery_ms = Vec::new();
    let mut anchor_uncertainty_ms = Vec::new();
    let mut poll_anchor = pair.grant_poll_anchor;
    for k in 1..=samples {
        let (grant_seq, revoke_seq) = (2 * k as u64 - 1, 2 * k as u64);
        if k > 1 {
            let grant = grant_set_bytes(&pair.root, &pair.subject_user, grant_seq, true);
            let grant_delivery_started = Instant::now();
            std::fs::write(&pair.grant_set_path, grant)?;
            poll_anchor =
                wait_grant_seq(&mut pair.target, grant_seq, grant_delivery_started).await?;
        }
        let mut held = spawn_client_held(&pair.client, &pair.dialer_state, &pair.host)?;
        held.stdin.write_all(LINE).await.context("write the line")?;
        let mut echo = vec![0u8; LINE.len()];
        tokio::time::timeout(PATIENCE, held.stdout.read_exact(&mut echo))
            .await
            .map_err(|_| anyhow!("sample {k}: the echo did not return within {PATIENCE:?}"))?
            .context("read the echo")?;
        ensure!(
            echo == LINE,
            "sample {k}: echo {:?}",
            String::from_utf8_lossy(&echo)
        );

        // The anchor is a tag-99 OBSERVATION of the install, late by at most
        // one polling interval; an anchor coarser than the poll period would
        // make the phase placement meaningless, so the run is void then
        // (an instrument-validity bound, not a latency gate).
        ensure!(
            poll_anchor.uncertainty < poll,
            "sample {k}: the tag-99 anchor's resolution {:?} is coarser than the {poll:?} poll — the phase placement is void",
            poll_anchor.uncertainty
        );
        let revocation = grant_set_bytes(&pair.root, &pair.subject_user, revoke_seq, false);
        let revocation_prepared = Instant::now();
        let phase_target = poll.mul_f64((k - 1) as f64 / samples as f64);
        tokio::time::sleep(wait_to_poll_phase(
            poll_anchor.observed.elapsed(),
            poll,
            phase_target,
        ))
        .await;
        let phase_offset = poll_phase(poll_anchor.observed.elapsed(), poll);
        let t_delivery = Instant::now();
        ensure!(
            revocation_prepared <= t_delivery,
            "sample {k}: fixture signing completes before the delivery→exit clock starts"
        );
        std::fs::write(&pair.grant_set_path, &revocation)?;
        let status = tokio::time::timeout(PATIENCE, held.child.wait())
            .await
            .map_err(|_| {
                anyhow!(
                    "sample {k}: the client did not exit within {PATIENCE:?} after the seq-{revoke_seq} delivery"
                )
            })?
            .context("await the held client")?;
        let delivery_to_exit = t_delivery.elapsed();
        let code = status.code().unwrap_or(-1);
        let mut rest = Vec::new();
        held.stdout.read_to_end(&mut rest).await?;
        let mut err = Vec::new();
        held.stderr.read_to_end(&mut err).await?;
        let stderr = String::from_utf8_lossy(&err).into_owned();
        ensure!(
            code != 0,
            "sample {k}: a revocation closes the connection under the session — a fault, never a clean exit: code {code} stderr {stderr:?}"
        );
        ensure!(
            stderr.lines().count() == 1 && stderr.contains("relay closed:"),
            "sample {k}: ONE stderr line naming the relay close: {stderr:?}"
        );
        ensure!(
            rest.is_empty(),
            "sample {k}: no payload after the teardown: {:?}",
            String::from_utf8_lossy(&rest)
        );
        delivery_ms.push(ms(delivery_to_exit));
        anchor_uncertainty_ms.push(ms(poll_anchor.uncertainty));
        rows.push(serde_json::json!({
            "index": k,
            "grant_seq": grant_seq,
            "revoke_seq": revoke_seq,
            "phase_target_ms": ms(phase_target),
            "phase_offset_ms": ms(phase_offset),
            "anchor_uncertainty_ms": ms(poll_anchor.uncertainty),
            "delivery_to_client_exit_ms": ms(delivery_to_exit),
            "client_exit_code": code,
            "client_stderr": stderr.trim_end(),
        }));
    }

    let (dialer_entries, target_entries) = audit_entries(&mut pair).await?;
    let installed: Vec<audit_proto::GrantSetInstalledPayload> = target_entries
        .iter()
        .filter(|e| e.event_kind == "grant.set_installed")
        .map(|e| audit_proto::GrantSetInstalledPayload::decode(e.payload.as_slice()))
        .collect::<Result<_, _>>()?;
    let seqs: Vec<u64> = installed.iter().map(|p| p.seq).collect();
    ensure!(
        seqs == (1..=2 * samples as u64).collect::<Vec<_>>(),
        "the target installed every set in order: {seqs:?}"
    );
    for p in &installed {
        if p.seq % 2 == 0 {
            ensure!(
                p.revoked_grant_ids == ["g-e2e-ssh"] && p.records_verified == 0,
                "seq {}: the empty set revokes the grant by omission: {p:?}",
                p.seq
            );
        } else {
            ensure!(
                p.records_verified == 1,
                "seq {}: the grant set carries the one record: {p:?}",
                p.seq
            );
        }
    }
    let decode_closed = |entries: &[proxenos_audit::AuditEntry]| -> Result<Vec<_>> {
        entries
            .iter()
            .filter(|e| e.event_kind == "ssh.stream_closed")
            .map(|e| {
                audit_proto::SshStreamClosedPayload::decode(e.payload.as_slice())
                    .context("decode ssh.stream_closed")
            })
            .collect()
    };
    let dialed = decode_closed(&dialer_entries)?;
    let served = decode_closed(&target_entries)?;
    ensure!(
        dialed.len() == samples && served.len() == samples,
        "one dialed and one served row per sample: {dialed:?} {served:?}"
    );
    ensure!(
        dialed.iter().all(|p| p.direction == "dialed"
            && p.peer_device_uuid == TARGET
            && p.bytes_up == LINE.len() as u64
            && p.bytes_down == LINE.len() as u64
            && !p.clean
            && p.path_kind == "direct"),
        "every dialed row: one line each way, NOT clean (the connection was closed under it), direct: {dialed:?}"
    );
    ensure!(
        dialed.iter().all(|p| p.dial_kind == "cold"),
        "the boot's first dial and every re-dial after a revocation closed the connection dial: {dialed:?}"
    );
    ensure!(
        served.iter().all(|p| p.direction == "served"
            && p.peer_device_uuid == DIALER
            && p.bytes_up == LINE.len() as u64
            && p.bytes_down == LINE.len() as u64),
        "every served row carries the line each way: {served:?}"
    );

    emit_evidence(
        "g4-delivery.json",
        &serde_json::json!({
            "leg": "g4-delivery-real-pair",
            "gate": "G4, delivery→teardown (the poll/push-bound phase C5's in-process runs exclude)",
            "host": short_hostname(),
            "os": std::env::consts::OS,
            "snapshot_poll_secs": SNAPSHOT_POLL_SECS,
            "n": samples,
            "anchor_poll_ms": GRANT_SEQ_POLL.as_millis() as u64,
            "anchor_uncertainty_max_ms": anchor_uncertainty_ms.iter().copied().fold(0.0_f64, f64::max),
            "samples": rows,
            "delivery_to_client_exit": stats(&delivery_ms),
            "installed_seqs": seqs,
            "dialed_rows": dialed.iter().map(|p| serde_json::json!({
                "dial_kind": p.dial_kind, "path_kind": p.path_kind, "clean": p.clean,
                "duration_ms": p.duration_ms,
            })).collect::<Vec<_>>(),
            "served_clean": served.iter().map(|p| p.clean).collect::<Vec<_>>(),
            "notes": [
                "delivery_to_client_exit_ms = the seq-2k EMPTY set written to the target's grant-set file → the held proxenos-ssh process exits: file poll (≤ snapshot_poll_secs) + install + wake + sweep + the door's close frame + process exit",
                "phase_target_ms is the stratified (k−1)·poll/N target; phase_offset_ms is the observed write phase relative to the preceding tag-99 OBSERVATION of the install, with setup folded modulo the poll cadence — that observation is late by at most the row's anchor_uncertainty_ms (from the start of file delivery, or the start of the last tag-99 query that returned negative, through the positive response; polled every anchor_poll_ms), so the true phase is at most that much LATER than recorded",
                "no latency is asserted — the asserts are the non-zero exit within PATIENCE, the one stderr line, the installed seqs and revocations, the row counts and the per-row signature",
            ],
        }),
    );
    Ok(())
}

/// The probe's keystroke count: 200 at 100 ms = 20 s of steady typing.
const PROBE_SAMPLES: u32 = 200;
const PROBE_INTERVAL_MS: u32 = 100;

fn workspace_root() -> Result<PathBuf> {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !root.join("Cargo.lock").exists() {
        ensure!(
            root.pop(),
            "workspace root not found above CARGO_MANIFEST_DIR"
        );
    }
    Ok(root)
}

fn probe_output_path(temporary_dir: &Path, evidence_dir: Option<&Path>, name: &str) -> PathBuf {
    evidence_dir.unwrap_or(temporary_dir).join(name)
}

#[test]
fn g6_raw_probe_outputs_follow_the_evidence_custody_path() {
    let temporary = Path::new("temporary");
    let evidence = Path::new("evidence");
    assert_eq!(
        probe_output_path(temporary, None, "samples.jsonl"),
        temporary.join("samples.jsonl")
    );
    assert_eq!(
        probe_output_path(temporary, Some(evidence), "samples.jsonl"),
        evidence.join("samples.jsonl"),
        "a collection run must place raw samples outside the self-deleting TempDir"
    );
}

fn marginal_bytes_per_keystroke(control: u64, sampled: u64, keystrokes: u64) -> Result<f64> {
    ensure!(
        keystrokes > 0,
        "the byte model needs at least one keystroke"
    );
    let marginal = sampled.checked_sub(control).ok_or_else(|| {
        anyhow!("sampled session bytes {sampled} are below the zero-input control {control}")
    })?;
    Ok(marginal as f64 / keystrokes as f64)
}

#[test]
fn g6_byte_model_subtracts_fixed_session_overhead() {
    assert_eq!(
        marginal_bytes_per_keystroke(1_000, 1_500, 10).unwrap(),
        50.0,
        "the marginal coefficient excludes the zero-input session's fixed bytes"
    );
    assert!(marginal_bytes_per_keystroke(1_501, 1_500, 10).is_err());
}

/// **G6 — the local twin of the relay-RTT harness (opt-in, DIRECT only).**
/// The C7 probe pointed at a stock `ssh -F <cfg> target cat` through the
/// REAL ProxyCommand over the local pair (the 2.2 live rig: a real sshd,
/// the `enable`-derived include), `PROBE_SAMPLES` keystrokes at
/// `PROBE_INTERVAL_MS`; the dialed audit row supplies what the probe
/// cannot see — `path_kind` and the door's own byte tallies — and the
/// two merge into `g6-local.json` in the M1.4 pair-stats shape
/// (`direct: {median_ms, p95_ms, n}`, `relay: null`). A preceding
/// zero-input `ssh target cat` control separates fixed SSH session bytes
/// from the sampled session's marginal bytes per keystroke. 2.3 records
/// DIRECT only; the relay column is 2.4's on the real pair through fsn1.
/// Behind `PROXENOS_LIVE_SSH_TESTS` (needs OpenSSH + sshd) and a `node`
/// or `bun` on PATH; `skip:` with the reason otherwise. Causal asserts:
/// the probe survived with nothing lost (a loopback pair drops nothing);
/// exactly two paired rows carrying bytes both ways; control cold, sampled
/// warm, both direct; sampled bytes exceed control. No RTT is asserted.
#[tokio::test]
async fn g6_rtt_probe_over_the_local_pair() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = live_ssh_skip_reason() {
        eprintln!("skip: {reason}");
        return Ok(());
    }
    let Some(client) = locate_proxenos_ssh_bin() else {
        eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
        return Ok(());
    };
    let Some(runtime) = which("node").or_else(|| which("bun")) else {
        eprintln!(
            "skip: neither node nor bun on PATH (rtt-probe.mjs is a Node-compatible ES module)"
        );
        return Ok(());
    };
    let probe = workspace_root()?.join("tools/gortyn-m23/rtt-probe.mjs");
    ensure!(probe.is_file(), "the probe is at {}", probe.display());
    let user = std::env::var("USER").context("USER is unset")?;

    let live = TempDir::new()?;
    let sshd = spawn_live_sshd(live.path(), "").await?;
    let mut pair = boot_pair(client, sshd.port, &sshd.host_key_pub_contents).await?;
    let config = enable_derived_ssh_config(&pair, live.path(), &sshd.client_key, &user).await?;

    let control = run_openssh("ssh", &config, &["target", "cat"], b"").await?;
    ensure!(
        control.code == 0 && control.stdout.is_empty(),
        "the zero-input SSH control exits cleanly without output: code {} stdout {:?} stderr {:?}",
        control.code,
        String::from_utf8_lossy(&control.stdout),
        control.stderr
    );

    let evidence_dir = std::env::var_os("PROXENOS_SPIKE_EVIDENCE_DIR").map(PathBuf::from);
    if let Some(dir) = &evidence_dir {
        ensure!(
            dir.is_dir(),
            "PROXENOS_SPIKE_EVIDENCE_DIR is not a directory: {}",
            dir.display()
        );
    }
    let samples_path =
        probe_output_path(live.path(), evidence_dir.as_deref(), "g6-rtt-samples.jsonl");
    let phases_path =
        probe_output_path(live.path(), evidence_dir.as_deref(), "g6-rtt-phases.jsonl");
    let run = tokio::time::timeout(
        PATIENCE * 2,
        tokio::process::Command::new(&runtime)
            .arg(&probe)
            .args(["--interval", &PROBE_INTERVAL_MS.to_string()])
            .args(["--samples", &PROBE_SAMPLES.to_string()])
            .args(["--relay", "none"])
            .arg("--out")
            .arg(&samples_path)
            .arg("--phases")
            .arg(&phases_path)
            .arg("--")
            .arg("ssh")
            .arg("-F")
            .arg(&config)
            .args(["target", "cat"])
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| anyhow!("the probe did not finish within {:?}", PATIENCE * 2))??;
    let stdout = String::from_utf8_lossy(&run.stdout);
    let summary: serde_json::Value =
        serde_json::from_str(stdout.lines().last().ok_or_else(|| {
            anyhow!(
                "the probe printed no summary: {}",
                String::from_utf8_lossy(&run.stderr)
            )
        })?)
        .context("the probe's summary line is JSON")?;
    ensure!(
        run.status.success() && summary["survived"] == true,
        "the probe's session survived: status {:?} summary {summary} stderr {}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    let keystrokes = summary["keystrokes"].as_u64().unwrap_or(0);
    ensure!(
        keystrokes == u64::from(PROBE_SAMPLES) && summary["echoes_lost"] == 0,
        "a loopback pair echoes every keystroke: {summary}"
    );
    ensure!(
        summary["exit"]["code"] == 0,
        "ssh exits 0 after the probe closes stdin (cat's EOF): {summary}"
    );
    for (label, path) in [("samples", &samples_path), ("phases", &phases_path)] {
        let metadata = std::fs::metadata(path)
            .with_context(|| format!("the probe retained its raw {label} at {}", path.display()))?;
        ensure!(
            metadata.len() > 0,
            "the probe's raw {label} file is non-empty: {}",
            path.display()
        );
    }

    let (dialed, issued, served) = closed_rows(&mut pair).await?;
    ensure!(
        dialed.len() == 2 && served.len() == 2 && issued.len() == 2,
        "one zero-input control and one sampled SSH session through the door: {dialed:?} {served:?} {issued:?}"
    );
    let control_row = &dialed[0];
    let row = &dialed[1];
    // `clean` is RECORDED, never required: a real OpenSSH session ends with
    // the client tearing the connection down under its ProxyCommand, which
    // the door sees as a non-clean close (every dialed row of the M2.2 live
    // transcripts and of the first G6 collection says `clean: false`). The
    // causal facts are the bytes each way, the direct path and the pairing.
    ensure!(
        [control_row, row]
            .iter()
            .all(|row| row.direction == "dialed"
                && row.peer_device_uuid == TARGET
                && row.bytes_up > 0
                && row.bytes_down > 0
                && row.path_kind == "direct"),
        "both dialed rows are direct sessions with bytes each way: {dialed:?}"
    );
    ensure!(
        control_row.dial_kind == "cold" && row.dial_kind == "warm",
        "the control establishes the connection and the sampled session reuses it: {dialed:?}"
    );
    ensure!(
        served.iter().zip(&dialed).all(|(served_row, dialed_row)| {
            served_row.direction == "served"
                && served_row.peer_device_uuid == DIALER
                && served_row.bytes_up == dialed_row.bytes_up
                && served_row.bytes_down == dialed_row.bytes_down
                && served_row.dial_kind.is_empty()
        }),
        "the served rows pair by order and exact byte signature with no dial_kind: {served:?}"
    );
    let marginal_up = marginal_bytes_per_keystroke(control_row.bytes_up, row.bytes_up, keystrokes)?;
    let marginal_down =
        marginal_bytes_per_keystroke(control_row.bytes_down, row.bytes_down, keystrokes)?;

    emit_evidence(
        "g6-local.json",
        &serde_json::json!({
            "leg": "g6-local-direct",
            "gate": "G6, the local twin: DIRECT only — the relay column is 2.4's on the real pair through fsn1",
            "host": short_hostname(),
            "os": std::env::consts::OS,
            "ssh_version": ssh_version(),
            "runtime": summary["runtime"],
            "interval_ms": PROBE_INTERVAL_MS,
            "keystrokes": keystrokes,
            "echoed": summary["echoed"],
            "echoes_lost": summary["echoes_lost"],
            "direct": {
                "median_ms": summary["rtt_ms"]["p50"],
                "p95_ms": summary["rtt_ms"]["p95"],
                "max_ms": summary["rtt_ms"]["max"],
                "n": summary["rtt_ms"]["n"],
            },
            "relay": serde_json::Value::Null,
            "max_inter_echo_gap_ms": summary["max_inter_echo_gap_ms"],
            "path_kind": row.path_kind,
            "dial_kind": row.dial_kind,
            "control_dial_kind": control_row.dial_kind,
            "clean": row.clean,
            "control_clean": control_row.clean,
            "served_clean": served.iter().map(|p| p.clean).collect::<Vec<_>>(),
            "stream_duration_ms": row.duration_ms,
            "sampled_session_bytes_up": row.bytes_up,
            "sampled_session_bytes_down": row.bytes_down,
            "zero_input_control_bytes_up": control_row.bytes_up,
            "zero_input_control_bytes_down": control_row.bytes_down,
            "marginal_bytes_per_keystroke_up": marginal_up,
            "marginal_bytes_per_keystroke_down": marginal_down,
            "served_sampled_bytes_up": served[1].bytes_up,
            "served_sampled_bytes_down": served[1].bytes_down,
            "raw_samples_file": "g6-rtt-samples.jsonl",
            "raw_phases_file": "g6-rtt-phases.jsonl",
            "cost_model": {
                "formula": "relay-carried SSH bytes per session ≈ zero-input control bytes up+down + keystrokes × (marginal_bytes_per_keystroke_up + marginal_bytes_per_keystroke_down); the door's transport-layer tallies include KEX, MAC and padding, and the relay budget is the provider allowance (ADR 0028, H3c) — 2.4 fills the relay column and per-seat monthly figure",
                "filled_in": "2.4",
            },
            "notes": [
                "a zero-input SSH session with the same remote command measures fixed KEX/session bytes; the probe is the second stream, so control dial_kind is cold and sampled dial_kind is warm",
                "collection mode retains the probe's line-level RTT samples and phase marks beside this aggregate; the default gate keeps them in its temporary directory",
                "bytes are the door's own dialed-row tallies (client→target up, target→client down), not the probe's payload count; marginal coefficients subtract the fixed control before division",
                "no RTT is asserted — the asserts are survived, nothing lost, two paired rows, cold→warm, direct, and sampled bytes not below control",
            ],
        }),
    );
    Ok(())
}
