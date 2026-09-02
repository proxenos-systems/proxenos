// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m15 — the byzantion/1.5 recorded live run: **the iOS Secure-Enclave root
//! becomes real hardware — the FIRST run recorded under `Production`**
//! (every earlier milestone stated `AllowDevSoftware`).
//!
//! The m13 shape (spawn real mesh-built proxd, parse the stable
//! `mesh`-target events) plus a `verify` step over the ACTUAL phone-exported
//! artifacts. `verifier_policy` is ABSENT from every `[mesh]` table — the
//! Production default realized live for the first time. The stranger dials
//! DIRECT (loopback, no relay), so the refusal attributes to the daemon's
//! admission, not the relay (the M1.3 attribution discipline); the negative
//! control re-points daemon a at a self-contained SOFTWARE (`dev_software`)
//! provision in the same run — its validly-signed snapshot must install an
//! EMPTY membership and b's redial must be refused.
//!
//! Run order:
//!
//! ```text
//! # 0. Mac-side prep (device secrets never travel; the stranger gets NO cert):
//! cargo run --bin m15 -- prep --out ~/m15-artifacts
//! # 1. the phone ceremony (Proxenos Root on real SE hardware):
//! #    AirDrop provision-request.json -> import -> mint -> share
//! #    root-pub.sec1 + snapshot-1.bin back into ~/m15-artifacts
//! # 2. Mac-side verification of the ACTUAL exports (production crate,
//! #    Production policy — replaces on-device self-verify):
//! cargo run --bin m15 -- verify --artifacts ~/m15-artifacts
//! # 3. fsn1 redeployed with the SE root + verifier_policy = "production"
//! #    (the M1.2 recipe); fetch its journal to a file for the run.
//! # 4. the recorded run (writes results/M1.5.jsonl):
//! cargo build --manifest-path ../../Cargo.toml -p proxenos-daemon --features mesh
//! cargo run --bin m15 -- run --proxd ../../target/debug/proxd \
//!   --artifacts ~/m15-artifacts --fsn1-events ~/m15-artifacts/fsn1-journal.txt \
//!   --hardware "iPhone …, iOS …" --provenance "<build note>" \
//!   --archive "<archive ref>" --provision-note "<app status line + UX note>" \
//!   --restore-cmd "<ssh …>"   # fsn1 back to the software posture, recorded
//! ```

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use iroh_mesh_spike::m15::{ProvisionRequest, verify_parts};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_decode32, hex_encode, save_signed_snapshot};
use proxenos_mesh_cert::{CertPayload, MeshRoot};
use rand_core::{OsRng, RngCore};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// The daemon's presence ALPN (`proxenos-mesh`'s `PRESENCE_ALPN` — the crate
/// is not a spike dep; the bytes are the stable contract).
const PRESENCE_ALPN: &[u8] = b"proxenos/presence/1";
/// m13's fast-evidence knobs: quick snapshot poll + presence verdicts well
/// under iroh's ~30 s QUIC idle timeout.
const POLL_SECS: u64 = 1;
const KA_SECS: u64 = 2;
const KA_DEGRADED: u32 = 2;
const KA_GONE: u32 = 4;
/// Control-provision validity (the negative arm's dev_software certs).
const CONTROL_VALIDITY_SECS: u64 = 30 * 24 * 3600;

fn usage() -> ! {
    eprintln!(
        "usage:\n\
         m15 prep   --out <dir>\n\
         m15 verify --artifacts <dir>\n\
         m15 run    --proxd <path> --fsn1-events <file> --hardware <desc>\n\
        \x20         [--artifacts <dir>] [--control <dir>] [--relay-url <url>]\n\
        \x20         [--work <dir>] [--provenance <note>] [--archive <ref>]\n\
        \x20         [--provision-note <note>] [--restore-cmd <shell>]"
    );
    std::process::exit(2);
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

fn artifacts_flag(flags: &Flags, key: &str) -> anyhow::Result<ArtifactsDir> {
    Ok(ArtifactsDir(PathBuf::from(match flags.get(key) {
        Some(p) => p.to_string(),
        None => format!(
            "{}/m15-artifacts",
            std::env::var("HOME").context("HOME unset and --artifacts not given")?
        ),
    })))
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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

// =============================================================================
// prep — Mac-side device keys + the provisioning request + the software
// control provision. The m14 seeding pattern: secrets never travel; the
// phone sees only public {name, endpoint_id} pairs.
// =============================================================================

fn prep(flags: &Flags) -> anyhow::Result<()> {
    let out = artifacts_flag(flags, "out")?;
    std::fs::create_dir_all(&out.0)?;

    let mut members = Vec::new();
    let mut member_ids = Vec::new();
    for name in ["a", "b", "s"] {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let secret = iroh::SecretKey::from_bytes(&seed);
        let endpoint_id = *secret.public().as_bytes();
        write_0600(&out.secret_path(name), hex_encode(&seed).as_bytes())?;
        std::fs::write(out.endpoint_id_path(name), hex_encode(&endpoint_id))?;
        if name == "s" {
            println!(
                "s: endpoint_id={} (STRANGER — valid keys, deliberately NOT in the request)",
                hex_encode(&endpoint_id)
            );
        } else {
            members.push(serde_json::json!({
                "name": name,
                "endpoint_id": hex_encode(&endpoint_id),
            }));
            member_ids.push((name, endpoint_id));
            println!("{name}: endpoint_id={} (member)", hex_encode(&endpoint_id));
        }
    }
    let request = serde_json::json!({ "members": members });
    let request_path = out.0.join("provision-request.json");
    std::fs::write(&request_path, serde_json::to_vec_pretty(&request)?)?;

    // The self-contained SOFTWARE control provision (the negative arm): a
    // fresh dev_software root over the SAME member EndpointIds — no m14
    // leftovers. Its root key dies with this process, as ever.
    let control = out.0.join("control");
    std::fs::create_dir_all(&control)?;
    let root = MeshRoot::generate();
    std::fs::write(control.join("root-pub.sec1"), root.root_public_sec1())?;
    let now = now_unix();
    let certs: Vec<_> = member_ids
        .iter()
        .map(|(name, id)| {
            root.mint(CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: name.to_string(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: now + CONTROL_VALIDITY_SECS,
                format_version: 0, // stamped by mint
                capability_pubkey: vec![],
                transport_key_kind: 0, // stamped by mint
                not_before_unix: 0,
                key_provenance: 0,       // stamped by mint (dev_software)
                issuer_key_sec1: vec![], // stamped by mint
            })
        })
        .collect::<Result<_, _>>()?;
    save_signed_snapshot(
        &root.sign_snapshot(1, &certs, &[])?,
        &control.join("snapshot-1.bin"),
    )?;

    println!("\nwrote {}", request_path.display());
    println!(
        "wrote {} (dev_software control provision)",
        control.display()
    );
    println!(
        "\nnext: AirDrop provision-request.json to the phone (Proxenos Root ->\n\
         Create root -> Import provisioning request -> Mint), then share\n\
         root-pub.sec1 + snapshot-1.bin back into {} and run `m15 verify`.\n\
         The root private key exists ONLY in the phone's Secure Enclave.",
        out.0.display()
    );
    Ok(())
}

// =============================================================================
// verify — the Mac-side check of the ACTUAL phone exports (the production
// crate under Production; the consuming-side check is the claim that
// matters). Logic in src/m15.rs (unit-tested); this prints and exits.
// =============================================================================

fn load_and_verify(
    artifacts: &ArtifactsDir,
) -> anyhow::Result<iroh_mesh_spike::m15::VerifyOutcome> {
    let root_pub = artifacts.root_pub()?;
    let snapshot_bytes = std::fs::read(artifacts.snapshot_path(1))
        .with_context(|| format!("read {}", artifacts.snapshot_path(1).display()))?;
    let request_path = artifacts.0.join("provision-request.json");
    let request: ProvisionRequest = serde_json::from_slice(
        &std::fs::read(&request_path)
            .with_context(|| format!("read {}", request_path.display()))?,
    )?;
    verify_parts(&root_pub, &snapshot_bytes, &request, 1, now_unix())
}

fn verify_cmd(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = artifacts_flag(flags, "artifacts")?;
    let out = load_and_verify(&artifacts)?;
    println!("admitted_under_production      = {}", out.admitted);
    println!("provenance_all_se              = {}", out.provenance_all_se);
    println!("cert_fields_ok                 = {}", out.cert_fields_ok);
    println!("payload_format_identity        = {}", out.payload_identity);
    println!(
        "snapshot_payload_identity      = {}",
        out.snapshot_payload_identity
    );
    for d in &out.details {
        println!("  {d}");
    }
    if out.all_ok() {
        println!("VERIFY OK — the phone exports are Production-valid and format-identical");
        Ok(())
    } else {
        anyhow::bail!("verify FAILED (see flags above)");
    }
}

// =============================================================================
// run — the recorded live run (the m13 daemon shape).
// =============================================================================

/// One supervised proxd instance (the m13 pattern): captured (ANSI-stripped)
/// log lines plus respawn support (the negative arm restarts a).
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
        let mut child = Command::new(&self.proxd)
            .arg("--state-dir")
            .arg(&self.state_dir)
            .arg("--backend")
            .arg("memory")
            .arg("--log-level")
            .arg("info,mesh=debug")
            // The host IPC listener's default socket path is uid-scoped
            // (`${XDG_RUNTIME_DIR:-$TMPDIR}/proxenos-<uid>.sock`), so
            // co-located daemons would collide on ONE socket; a per-daemon
            // XDG_RUNTIME_DIR isolates them. The mesh never uses the host
            // listener — mesh behavior is unaffected.
            .env("XDG_RUNTIME_DIR", &self.state_dir)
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

    fn pid(&self) -> Option<u32> {
        self.child.as_ref().and_then(Child::id)
    }

    fn mark(&self) -> usize {
        self.lines.lock().unwrap().len()
    }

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

    fn any_since(&self, from: usize, pred: impl Fn(&str) -> bool) -> bool {
        self.lines.lock().unwrap()[from..].iter().any(|l| pred(l))
    }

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

/// Build one daemon's state dir from the SE artifacts. The `[mesh]` table
/// deliberately OMITS `verifier_policy` — absent = Production, the
/// fail-closed default this run realizes live for the first time.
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

fn endpoint_hex(artifacts: &ArtifactsDir, name: &str) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(artifacts.endpoint_id_path(name))
        .with_context(|| format!("read {}", artifacts.endpoint_id_path(name).display()))?
        .trim()
        .to_lowercase())
}

/// The daemon's bound UDP ports (macOS lsof) — the stranger's direct-dial
/// targets. iroh may bind v4 and v6 on different ports; return all.
fn lsof_udp_ports(pid: u32) -> anyhow::Result<Vec<u16>> {
    let out = std::process::Command::new("lsof")
        .args(["-nP", "-iUDP", "-a", "-p", &pid.to_string()])
        .output()
        .context("run lsof")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut ports = Vec::new();
    for line in text.lines() {
        if !line.contains("UDP") {
            continue;
        }
        if let Some(idx) = line.rfind(':')
            && let Ok(port) = line[idx + 1..].trim().parse::<u16>()
            && !ports.contains(&port)
        {
            ports.push(port);
        }
    }
    anyhow::ensure!(!ports.is_empty(), "no UDP sockets found for pid {pid}");
    Ok(ports)
}

/// The stranger's DIRECT dial: a raw iroh endpoint (no relay, no admission
/// hook of its own — pure dialer, so the observed refusal is attributable
/// to the DAEMON'S admission gate) at 127.0.0.1:<port>. Returns the
/// per-port outcome strings; a refusal surfaces the daemon's reason bytes
/// ("unauthorized: endpoint not in mesh membership").
async fn stranger_dial(
    secret: iroh::SecretKey,
    target_id: [u8; 32],
    ports: &[u16],
) -> anyhow::Result<String> {
    // The Minimal preset + relay Disabled: the stranger contacts no n0
    // infrastructure and no relay — the dial is loopback-direct only.
    let ep = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(secret)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .map_err(|e| anyhow::anyhow!("stranger bind: {e}"))?;
    let target = iroh::EndpointId::from_bytes(&target_id).context("stranger target id")?;
    let mut outcomes = Vec::new();
    for &port in ports {
        let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse()?;
        let ea = iroh::EndpointAddr::new(target).with_ip_addr(addr);
        let outcome = match tokio::time::timeout(Duration::from_secs(10), async {
            match ep.connect(ea, PRESENCE_ALPN).await {
                // The gate rejects AFTER the handshake: a dialer that gets a
                // connection sees it close with the daemon's reason.
                Ok(conn) => format!("connected-then: {:?}", conn.closed().await),
                Err(e) => format!("connect failed: {e:?}"),
            }
        })
        .await
        {
            Ok(s) => s,
            Err(_) => "timeout".to_string(),
        };
        let done = outcome.contains("unauthorized");
        outcomes.push(format!("port {port}: {outcome}"));
        if done {
            break;
        }
    }
    ep.close().await;
    Ok(outcomes.join(" | "))
}

async fn run(flags: &Flags) -> anyhow::Result<()> {
    let proxd = PathBuf::from(flags.require("proxd")?);
    let fsn1_events = PathBuf::from(flags.require("fsn1-events")?);
    let hardware = flags.require("hardware")?.to_string();
    let artifacts = artifacts_flag(flags, "artifacts")?;
    let control = match flags.get("control") {
        Some(p) => PathBuf::from(p),
        None => artifacts.0.join("control"),
    };
    let relay_url = flags.get("relay-url").unwrap_or(DEFAULT_RELAY).to_string();
    let work = match flags.get("work") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join(format!("m15-{}", std::process::id())),
    };
    std::fs::create_dir_all(&work)?;

    let mut r = Results::new("M1.5");
    r.note(format!("proxd: {}", proxd.display()));
    r.note(format!("work: {}", work.display()));
    r.note(format!(
        "relay (from config, NOT relay-forced): {relay_url}; verifier_policy ABSENT from every \
         [mesh] table — the Production default realized live; the FIRST run recorded under \
         Production"
    ));
    r.note(format!(
        "knobs: poll={POLL_SECS}s keepalive={KA_SECS}s degraded={KA_DEGRADED} gone={KA_GONE} \
         (m13's fast-evidence knobs)"
    ));
    r.record("M1.5.hardware", hardware.clone());
    if let Some(v) = flags.get("provenance") {
        r.record("M1.5.binary_provenance", v);
    }
    if let Some(v) = flags.get("archive") {
        r.record("M1.5.se_artifact_archive", v);
    }
    if let Some(v) = flags.get("provision-note") {
        r.record("M1.5.time_to_provision_note", v);
    }

    // --- (2) verify: the ACTUAL phone exports, production crate, Production.
    let v = load_and_verify(&artifacts)?;
    for d in &v.details {
        r.note(format!("verify: {d}"));
    }
    r.assert_true(
        "M1.5.se_artifacts_verified_production",
        v.admitted && v.provenance_all_se && v.cert_fields_ok && v.snapshot_payload_identity,
    );
    r.assert_true("M1.5.payload_format_identity", v.payload_identity);

    // --- (3) the relay's posture: its journal shows the SE snapshot loaded
    // under Production (the redeploy is the M1.2 recipe, done before this
    // run; the journal file is fetched by the operator/orchestrator).
    let events = std::fs::read_to_string(&fsn1_events)
        .with_context(|| format!("read {}", fsn1_events.display()))?;
    let relay_line = events.lines().find(|l| {
        (l.contains("membership snapshot loaded") || l.contains("snapshot change applied"))
            && l.contains("policy=Production")
            && l.contains("epoch=1")
    });
    r.assert_true("M1.5.relay_production_installed", relay_line.is_some());
    if let Some(line) = relay_line {
        r.record("M1.5.relay_event_line", line.trim());
    }

    // --- (4) two mac-local proxd under the ABSENT-policy config.
    let id_a = endpoint_hex(&artifacts, "a")?;
    let id_b = endpoint_hex(&artifacts, "b")?;
    let id_s = endpoint_hex(&artifacts, "s")?;
    let sd_a = prep_state_dir(&work, "a", &artifacts, &relay_url, &[&id_b])?;
    let sd_b = prep_state_dir(&work, "b", &artifacts, &relay_url, &[&id_a])?;
    let config_key_absent = ["a", "b"].iter().all(|n| {
        std::fs::read_to_string(work.join(n).join("config.toml"))
            .map(|c| !c.contains("verifier_policy"))
            .unwrap_or(false)
    });

    let mut a = Daemon::new("a", &proxd, sd_a);
    let mut b = Daemon::new("b", &proxd, sd_b);
    a.spawn()?;
    b.spawn()?;
    let startup = Duration::from_secs(120);
    let started_a = a
        .wait_line(0, "mesh_started", startup, |l| l.contains("mesh_started"))
        .await?;
    let started_b = b
        .wait_line(0, "mesh_started", startup, |l| l.contains("mesh_started"))
        .await?;
    let production_named =
        started_a.contains("policy=Production") && started_b.contains("policy=Production");
    r.assert_true(
        "M1.5.production_policy_named",
        production_named && config_key_absent,
    );
    r.record("M1.5.mesh_started_a", started_a.clone());

    // --- a↔b Up under the SE root.
    let conn_to = Duration::from_secs(90);
    a.wait_line(0, "presence up for b", conn_to, |l| {
        l.contains("presence_changed") && l.contains(&id_b) && l.contains("to=up")
    })
    .await?;
    b.wait_line(0, "presence up for a", conn_to, |l| {
        l.contains("presence_changed") && l.contains(&id_a) && l.contains("to=up")
    })
    .await?;
    r.assert_true("M1.5.se_admission_up", true);

    // --- (4b) the stranger: valid keys, NOT in the set, dialing DIRECT.
    let a_pid = a.pid().context("daemon a has no pid")?;
    let ports = lsof_udp_ports(a_pid)?;
    r.note(format!(
        "stranger direct-dial targets (a's UDP ports): {ports:?}"
    ));
    let stranger_secret = artifacts.secret("s")?;
    let target_a = hex_decode32(&id_a).context("id_a hex")?;
    let stranger_mark = a.mark();
    let outcome = stranger_dial(stranger_secret, target_a, &ports).await?;
    let refused_observed = outcome.contains("unauthorized");
    let a_admitted_s = a.any_since(stranger_mark, |l| {
        l.contains("conn_registered") && l.contains(&id_s)
    });
    r.assert_true("M1.5.stranger_refused", refused_observed && !a_admitted_s);
    r.record("M1.5.stranger_dial_outcome", outcome);

    // --- (5) the NEGATIVE control, same run: daemon a re-pointed at the
    // software control artifacts, policy still absent. The validly-signed
    // dev_software snapshot installs an EMPTY membership; b's redial is
    // refused by a's admission.
    let b_mark = b.mark();
    a.stop_graceful().await;
    std::fs::copy(
        control.join("root-pub.sec1"),
        a.state_dir.join("mesh/root-pub.sec1"),
    )
    .context("point a at the control root")?;
    std::fs::copy(
        control.join("snapshot-1.bin"),
        a.state_dir.join("mesh/snapshot.bin"),
    )
    .context("point a at the control snapshot")?;
    let a_mark = a.mark();
    a.spawn()?;
    let restarted = a
        .wait_line(a_mark, "mesh_started (control)", startup, |l| {
            l.contains("mesh_started")
        })
        .await?;
    // The startup install logs snapshot_installed{epoch, members}; the
    // mesh_started line repeats the counts. members=0 is the criterion.
    let members_zero = restarted.contains("policy=Production")
        && (restarted.contains("members=0")
            || a.any_since(a_mark, |l| {
                l.contains("snapshot_installed") && l.contains("members=0")
            }));
    r.record("M1.5.control_mesh_started", restarted.clone());

    // b keeps redialing a (static peer): observe attempts, and a must admit
    // nothing from b.
    tokio::time::sleep(Duration::from_secs(20)).await;
    let b_attempted = b.any_since(b_mark, |l| {
        (l.contains("mesh dial failed") && l.contains(&id_a))
            || (l.contains("conn_registered") && l.contains(&id_a))
    });
    let a_admitted_b = a.any_since(a_mark, |l| {
        l.contains("conn_registered") && l.contains(&id_b)
    });
    r.assert_true(
        "M1.5.dev_software_refused_under_production",
        members_zero && b_attempted && !a_admitted_b,
    );
    r.record("M1.5.control_members_zero", members_zero);
    r.record("M1.5.control_b_redial_attempted", b_attempted);

    // --- Graceful shutdown before the restore.
    a.stop_graceful().await;
    b.stop_graceful().await;

    // --- (6) restore fsn1 to the software posture (the ratified decision);
    // recorded, non-gating.
    match flags.get("restore-cmd") {
        Some(cmd) => {
            let status = std::process::Command::new("sh").arg("-c").arg(cmd).status();
            let ok = status.as_ref().map(|s| s.success()).unwrap_or(false);
            r.record("M1.5.fsn1_restored_to_software_posture", ok);
        }
        None => {
            r.record(
                "M1.5.fsn1_restored_to_software_posture",
                "operator-deferred (no --restore-cmd)",
            );
        }
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let cmd = args.remove(0);
    let flags = Flags::parse(&args)?;
    match cmd.as_str() {
        "prep" => prep(&flags),
        "verify" => verify_cmd(&flags),
        "run" => run(&flags).await,
        _ => usage(),
    }
}
