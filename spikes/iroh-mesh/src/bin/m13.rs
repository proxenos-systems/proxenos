// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m13 — the byzantion/1.3 recorded live run: **daemon-side teardown on the
//! graduated code, with clean attribution**.
//!
//! Topology: three real mesh-built `proxd` instances (members a, d, and b as
//! the unaffected control) on one machine, separate state dirs, connected
//! through the standing fsn1 relay FROM CONFIG (not relay-forced — stated
//! honestly; relay-forcing was M1.1's claim). The attribution design is the
//! exact INVERSE of M1.1's: **the relay deliberately stays on epoch 1** — the
//! epoch-2 swap (d revoked) lands ONLY on daemon a's local `snapshot_path`,
//! so the revoked peer can still reach the relay and redial, and every
//! observed refusal/teardown is attributable to the DAEMON, not the relay.
//!
//! Sequence (the PRD M1.3 criteria list is the contract):
//! 1. keepalive — a↔b Up; SIGKILL b → a records Degraded →
//!    Gone{keepalive_timeout} within the configured bound; restart b →
//!    redial → Up.
//! 2. teardown — a↔d established BOTH directions; swap epoch-2 onto a's
//!    snapshot_path → both connections closed reason `revoked`; d's redial
//!    refused at a's admission; b unaffected throughout.
//!
//! The runner parses the daemons' stable `mesh`-target tracing events (the
//! observability contract) from piped stdout/stderr and computes every
//! criterion at runtime into `results/M1.3.jsonl` (deferred never masks
//! pass). Policy is stated per run: `AllowDevSoftware` (software roots —
//! the M1.2–M1.4 evidence posture; M1.5 is the first Production evidence).
//!
//! Run (from the spike dir, with `~/m12-artifacts` provisioned and a
//! mesh-built proxd):
//!
//! ```text
//! cargo build --manifest-path ../../Cargo.toml -p proxenos-daemon --features mesh
//! cargo run --bin m13 -- --proxd ../../target/debug/proxd
//! ```

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::ArtifactsDir;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// Snapshot poll cadence — the teardown-latency bound.
const POLL_SECS: u64 = 1;
/// Keepalive knobs: 2 s × 4 misses keeps the keepalive verdict WELL under
/// iroh's ~30 s QUIC idle timeout, so an abrupt loss is observed as
/// `keepalive_timeout` (with production 10 s × 4 the idle timeout would win —
/// the recorded crate-docs caveat).
const KA_SECS: u64 = 2;
const KA_DEGRADED: u32 = 2;
const KA_GONE: u32 = 4;

fn gone_bound() -> Duration {
    // Miss n lands at tick n+1 after the loss; one extra interval of slack
    // plus the poll cadence and a small constant absorbs scheduling jitter.
    Duration::from_secs((u64::from(KA_GONE) + 2) * KA_SECS + POLL_SECS + 3)
}

struct Flags(std::collections::HashMap<String, String>);

impl Flags {
    fn parse(args: &[String]) -> anyhow::Result<Self> {
        let mut map = std::collections::HashMap::new();
        let mut it = args.iter();
        while let Some(k) = it.next() {
            let key = k
                .strip_prefix("--")
                .ok_or_else(|| anyhow::anyhow!("expected --flag, got {k:?}"))?;
            let v = it
                .next()
                .ok_or_else(|| anyhow::anyhow!("--{key} needs a value"))?;
            map.insert(key.to_string(), v.clone());
        }
        Ok(Self(map))
    }
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
    fn require(&self, key: &str) -> anyhow::Result<&str> {
        self.get(key)
            .ok_or_else(|| anyhow::anyhow!("missing required --{key}"))
    }
}

/// Drop `\x1b[...m` style sequences so substring matching sees plain
/// `key=value` text (proxd's fmt subscriber colors piped output).
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// One supervised proxd instance: captured (ANSI-stripped) log lines plus
/// respawn support (the keepalive scenario restarts b on the same state dir).
struct Daemon {
    name: &'static str,
    proxd: PathBuf,
    state_dir: PathBuf,
    lines: Arc<Mutex<Vec<String>>>,
    child: Option<Child>,
}

impl Daemon {
    fn new(name: &'static str, proxd: &Path, state_dir: PathBuf) -> Self {
        Self {
            name,
            proxd: proxd.to_path_buf(),
            state_dir,
            lines: Arc::new(Mutex::new(Vec::new())),
            child: None,
        }
    }

    fn spawn(&mut self) -> anyhow::Result<()> {
        // `--backend memory` keeps the run off the OS keychain;
        // `info,mesh=debug` keeps the contract events at info while also
        // surfacing the debug-level dial-failure lines the refusal criterion
        // reads.
        let mut child = Command::new(&self.proxd)
            .arg("--state-dir")
            .arg(&self.state_dir)
            .arg("--backend")
            .arg("memory")
            .arg("--log-level")
            .arg("info,mesh=debug")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("spawn {} for daemon {}", self.proxd.display(), self.name))?;
        self.pump(child.stdout.take().expect("piped stdout"));
        self.pump(child.stderr.take().expect("piped stderr"));
        self.child = Some(child);
        Ok(())
    }

    fn pump(&self, stream: impl AsyncRead + Unpin + Send + 'static) {
        let lines = self.lines.clone();
        let name = self.name;
        tokio::spawn(async move {
            let mut reader = BufReader::new(stream).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let line = strip_ansi(&line);
                eprintln!("[{name}] {line}");
                lines.lock().unwrap().push(line);
            }
        });
    }

    /// Current line count — a mark to scope later scans/waits to "after this
    /// point in the log".
    fn mark(&self) -> usize {
        self.lines.lock().unwrap().len()
    }

    /// Wait until a line at-or-after `from` matches, or time out.
    async fn wait_line(
        &self,
        from: usize,
        what: &str,
        timeout: Duration,
        pred: impl Fn(&str) -> bool,
    ) -> anyhow::Result<String> {
        let t0 = Instant::now();
        let mut idx = from;
        loop {
            {
                let lines = self.lines.lock().unwrap();
                while idx < lines.len() {
                    if pred(&lines[idx]) {
                        return Ok(lines[idx].clone());
                    }
                    idx += 1;
                }
            }
            if t0.elapsed() > timeout {
                anyhow::bail!("[{}] timed out waiting for {what}", self.name);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Does any line at-or-after `from` match right now?
    fn any_since(&self, from: usize, pred: impl Fn(&str) -> bool) -> bool {
        self.lines.lock().unwrap()[from..].iter().any(|l| pred(l))
    }

    /// SIGKILL — the abrupt-loss scenario (no close frame reaches peers).
    async fn kill_abrupt(&mut self) -> anyhow::Result<()> {
        if let Some(child) = &mut self.child {
            child.kill().await.context("SIGKILL")?;
        }
        self.child = None;
        Ok(())
    }

    /// SIGTERM and wait (graceful daemon shutdown); escalate on a hang.
    async fn stop_graceful(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if let Some(pid) = child.id() {
            let _ = Command::new("kill")
                .arg("-TERM")
                .arg(pid.to_string())
                .status()
                .await;
        }
        if tokio::time::timeout(Duration::from_secs(20), child.wait())
            .await
            .is_err()
        {
            let _ = child.kill().await;
        }
    }
}

fn write_0600(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    f.write_all(bytes)?;
    Ok(())
}

/// Build one daemon's state dir: the provisioned identity (the hex secret
/// becomes `transport.key` — the documented seeding mechanism), the pinned
/// root, the epoch-1 snapshot, and a `[mesh]` config table whose peer dials
/// go through the relay (dial-by-EndpointId needs SOME addressing; the relay
/// URL is it, so a restarted peer is reachable regardless of its new port).
fn prep_state_dir(
    work: &Path,
    name: &str,
    artifacts: &ArtifactsDir,
    relay_url: &str,
    peers: &[&str],
) -> anyhow::Result<PathBuf> {
    let state_dir = work.join(name);
    let mesh_dir = state_dir.join("mesh");
    std::fs::create_dir_all(&mesh_dir)?;
    let secret_hex = std::fs::read_to_string(artifacts.secret_path(name))
        .with_context(|| format!("read {}", artifacts.secret_path(name).display()))?;
    write_0600(
        &mesh_dir.join("transport.key"),
        secret_hex.trim().as_bytes(),
    )?;
    std::fs::copy(artifacts.root_pub_path(), mesh_dir.join("root-pub.sec1"))?;
    std::fs::copy(artifacts.snapshot_path(1), mesh_dir.join("snapshot.bin"))?;
    let mut config = format!(
        "[mesh]\n\
         verifier_policy = \"allow-dev-software\"\n\
         relay_urls = [{relay_url:?}]\n\
         snapshot_poll_secs = {POLL_SECS}\n\
         keepalive_interval_secs = {KA_SECS}\n\
         keepalive_degraded_misses = {KA_DEGRADED}\n\
         keepalive_gone_misses = {KA_GONE}\n"
    );
    for peer_hex in peers {
        config.push_str(&format!(
            "\n[[mesh.peers]]\nendpoint_id = \"{peer_hex}\"\nrelay_url = {relay_url:?}\n"
        ));
    }
    std::fs::write(state_dir.join("config.toml"), config)?;
    Ok(state_dir)
}

/// Atomically land a snapshot on a daemon's `snapshot_path` (rename, so the
/// poll never reads a half-written file).
fn swap_snapshot(state_dir: &Path, from: &Path) -> anyhow::Result<()> {
    let dest = state_dir.join("mesh/snapshot.bin");
    let tmp = state_dir.join("mesh/snapshot.bin.swap");
    std::fs::copy(from, &tmp)?;
    std::fs::rename(&tmp, &dest)?;
    Ok(())
}

fn endpoint_hex(artifacts: &ArtifactsDir, name: &str) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(artifacts.endpoint_id_path(name))
        .with_context(|| format!("read {}", artifacts.endpoint_id_path(name).display()))?
        .trim()
        .to_lowercase())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = Flags::parse(&args)?;
    let proxd = PathBuf::from(flags.require("proxd")?);
    let artifacts = ArtifactsDir(PathBuf::from(match flags.get("artifacts") {
        Some(p) => p.to_string(),
        None => format!(
            "{}/m12-artifacts",
            std::env::var("HOME").context("HOME unset and --artifacts not given")?
        ),
    }));
    let relay_url = flags.get("relay-url").unwrap_or(DEFAULT_RELAY).to_string();
    let work = match flags.get("work") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join(format!("m13-{}", std::process::id())),
    };
    std::fs::create_dir_all(&work)?;

    let id_a = endpoint_hex(&artifacts, "a")?;
    let id_d = endpoint_hex(&artifacts, "d")?;
    let id_b = endpoint_hex(&artifacts, "b")?;

    // a dials d AND b; d dials a (so a holds BOTH directions with d);
    // b dials a (so a restarted-b recovery is immediate from b's side).
    let sd_a = prep_state_dir(&work, "a", &artifacts, &relay_url, &[&id_d, &id_b])?;
    let sd_d = prep_state_dir(&work, "d", &artifacts, &relay_url, &[&id_a])?;
    let sd_b = prep_state_dir(&work, "b", &artifacts, &relay_url, &[&id_a])?;

    let mut a = Daemon::new("a", &proxd, sd_a);
    let mut d = Daemon::new("d", &proxd, sd_d);
    let mut b = Daemon::new("b", &proxd, sd_b);

    let mut r = Results::new("M1.3");
    r.note(format!("proxd: {}", proxd.display()));
    r.note(format!("work: {}", work.display()));
    r.note(format!(
        "relay (from config, NOT relay-forced): {relay_url}; the relay stays on epoch 1 — \
         the epoch-2 swap lands ONLY on daemon a's snapshot_path (daemon-attributable \
         teardown, the inverse of M1.1)"
    ));
    r.note(format!(
        "knobs: poll={POLL_SECS}s keepalive={KA_SECS}s degraded={KA_DEGRADED} gone={KA_GONE} \
         (keepalive verdict deliberately under the ~30s QUIC idle timeout)"
    ));

    // --- Startup: all three daemons come up and name the resolved policy.
    a.spawn()?;
    d.spawn()?;
    b.spawn()?;
    let startup = Duration::from_secs(120); // first run unpacks base images
    let started_a = a
        .wait_line(0, "mesh_started", startup, |l| l.contains("mesh_started"))
        .await?;
    let started_d = d
        .wait_line(0, "mesh_started", startup, |l| l.contains("mesh_started"))
        .await?;
    let started_b = b
        .wait_line(0, "mesh_started", startup, |l| l.contains("mesh_started"))
        .await?;
    let policy_named = [&started_a, &started_d, &started_b]
        .iter()
        .all(|l| l.contains("policy=AllowDevSoftware"));
    r.assert_true("M1.3.policy_named", policy_named);
    r.record("M1.3.mesh_started_a", started_a.clone());

    // --- Establishment: a↔d BOTH directions; a↔b up.
    let conn_to = Duration::from_secs(90);
    a.wait_line(0, "we_dialed d registered", conn_to, |l| {
        l.contains("conn_registered") && l.contains(&id_d) && l.contains("direction=we_dialed")
    })
    .await?;
    a.wait_line(0, "they_dialed d registered", conn_to, |l| {
        l.contains("conn_registered") && l.contains(&id_d) && l.contains("direction=they_dialed")
    })
    .await?;
    a.wait_line(0, "presence up for b", conn_to, |l| {
        l.contains("presence_changed") && l.contains(&id_b) && l.contains("to=up")
    })
    .await?;

    // --- Scenario 1: keepalive. SIGKILL b (abrupt loss — no close frame).
    let kill_mark = a.mark();
    b.kill_abrupt().await?;
    let t_kill = Instant::now();
    a.wait_line(kill_mark, "presence degraded for b", gone_bound(), |l| {
        l.contains("presence_changed") && l.contains(&id_b) && l.contains("to=degraded")
    })
    .await?;
    let gone_line = a
        .wait_line(kill_mark, "presence gone for b", gone_bound(), |l| {
            l.contains("presence_changed") && l.contains(&id_b) && l.contains("to=gone")
        })
        .await?;
    let gone_elapsed = t_kill.elapsed();
    // The bound is the criterion; the REASON must be the keepalive verdict
    // (an idle-timeout transport_error would be honest but is not what this
    // scenario claims to prove).
    r.assert_true(
        "M1.3.abrupt_loss_gone_within_bound",
        gone_elapsed <= gone_bound() && gone_line.contains("keepalive_timeout"),
    );
    r.record(
        "M1.3.abrupt_loss_gone_elapsed_ms",
        gone_elapsed.as_millis() as u64,
    );
    r.record("M1.3.abrupt_loss_bound_ms", gone_bound().as_millis() as u64);

    // Restart b on the same state dir (same identity): presence recovers.
    let restart_mark = a.mark();
    b.spawn()?;
    a.wait_line(
        restart_mark,
        "presence up for b after restart",
        conn_to,
        |l| l.contains("presence_changed") && l.contains(&id_b) && l.contains("to=up"),
    )
    .await?;
    r.assert_true("M1.3.redial_after_restart_up", true);

    // --- Scenario 2: teardown. The epoch-2 swap (d revoked) lands ONLY on
    // a's snapshot_path; the relay and every other daemon stay on epoch 1.
    let swap_mark = a.mark();
    let d_mark = d.mark();
    swap_snapshot(&a.state_dir, &artifacts.snapshot_path(2))?;
    let installed = a
        .wait_line(swap_mark, "snapshot_installed epoch=2", conn_to, |l| {
            l.contains("snapshot_installed") && l.contains("epoch=2")
        })
        .await
        .is_ok();
    r.assert_true("M1.3.epoch2_installed", installed);

    let teardown_to = Duration::from_secs(30);
    let we_dialed_closed = a
        .wait_line(swap_mark, "we_dialed d closed revoked", teardown_to, |l| {
            l.contains("conn_closed")
                && l.contains(&id_d)
                && l.contains("direction=we_dialed")
                && l.contains("revoked")
        })
        .await
        .is_ok();
    r.assert_true("M1.3.we_dialed_closed_on_revoke", we_dialed_closed);
    let they_dialed_closed = a
        .wait_line(
            swap_mark,
            "they_dialed d closed revoked",
            teardown_to,
            |l| {
                l.contains("conn_closed")
                    && l.contains(&id_d)
                    && l.contains("direction=they_dialed")
                    && l.contains("revoked")
            },
        )
        .await
        .is_ok();
    r.assert_true("M1.3.they_dialed_closed_on_revoke", they_dialed_closed);

    // d OBSERVED the graceful close cause — code AND reason, verbatim.
    let cause_recorded = d
        .wait_line(
            d_mark,
            "d records peer_closed(code=2, revoked)",
            teardown_to,
            |l| {
                l.contains("conn_closed")
                    && l.contains("peer_closed(code=2")
                    && l.contains("revoked")
            },
        )
        .await
        .is_ok();
    r.assert_true("M1.3.graceful_close_cause_recorded", cause_recorded);

    // --- Refusal + the unaffected control: observe several redial rounds.
    // d's own set is DELIBERATELY stale (epoch 1 — the stale-map dialer), so
    // d keeps dialing a; a's admission must refuse every attempt. Evidence:
    // d shows dial activity, a admits nothing from d. b stays untouched.
    tokio::time::sleep(Duration::from_secs(15)).await;
    let d_attempted = d.any_since(d_mark, |l| {
        (l.contains("mesh dial failed") && l.contains(&id_a))
            || (l.contains("conn_registered") && l.contains(&id_a))
    });
    let a_admitted_d = a.any_since(swap_mark, |l| {
        l.contains("conn_registered") && l.contains(&id_d)
    });
    r.assert_true("M1.3.revoked_redial_refused", d_attempted && !a_admitted_d);
    r.record("M1.3.revoked_redial_attempt_observed", d_attempted);

    let b_disturbed = a.any_since(swap_mark, |l| {
        (l.contains("conn_closed") || l.contains("to=gone") || l.contains("to=degraded"))
            && l.contains(&id_b)
    });
    r.assert_true("M1.3.unrevoked_peer_unaffected", !b_disturbed);

    // --- Graceful shutdown of the fleet (also exercises close code 0 live).
    a.stop_graceful().await;
    d.stop_graceful().await;
    b.stop_graceful().await;

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}
