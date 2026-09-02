// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m24 — the byzantion/2.4 recorded run: **the durable-root graduation**
//! (PRD §2.4; the capstone — its close IS the phase close).
//!
//! Three phase-1 leftovers in ONE recorded run: the durable-root gap (the
//! SAME M1.5 Secure-Enclave root signs epochs 2 AND 3), automated
//! distribution under `Production` (the phone signs, agora distributes), and
//! the graduation trigger (fsn1 permanently SE + `Production` — no restore).
//!
//! Fleet (composition FIXED at milestone start): `mac` (Apple Silicon, home
//! LAN), `odin` + `frigg` (x86_64 Linux, same LAN — frigg replaces deck,
//! operator input 2026-07-05), `hetz` (the m22 Hetzner cx23, left up for
//! this run) — plus `agora` (ordinary member) and the publisher `pub`.
//! `hetz` is the epoch-3 OMITTED member (a re-mint without its cert, never a
//! revocation list — the revocation ceremony stays a phase non-goal).
//!
//! `verifier_policy` is ABSENT from every seat `[mesh]` table AND the agora
//! config — the `Production` default, live (`production_policy_named`). The
//! attribution discipline is m22's: seat snapshot files stay at the epoch-2
//! JOIN file, so every epoch-3 install must attribute `source=coordinator`;
//! the LONG poll (60 s) makes a sub-15 s install unambiguously
//! push-delivered. NO fault-inject phase in this run (m22's stamped inject
//! discharged the `snapshot_rejected` producer): ANY seat-side rejection is
//! run-invalidating here.
//!
//! Run order (operator phone legs interleave — the M1.5/2.3 loop):
//!
//! ```text
//! # 0. Mac-side prep (all six transport keys + BOTH v1 ceremony requests;
//! #    idempotent — re-running NEVER rotates keys or ceremony ids):
//! cargo run --bin m24 -- prep --out ~/m24-artifacts
//! # 1. ceremony 1 (operator): AirDrop request-epoch2.json -> Proxenos Root
//! #    -> the ONE-TIME loss path (confirm last-signed = 1) -> sign epoch 2
//! #    -> share root-pub.sec1 + snapshot-2.bin back into ~/m24-artifacts.
//! #    KEEP request-epoch2.json — step 4 replays that exact artifact.
//! #    Fingerprint comparison (runbook step 5), recorded:
//! cargo run --bin m24 -- phase --file ~/m24-fleet/phases.jsonl \
//!   --mark fingerprint_epoch2 --note "phone=<16hex> mac=<16hex>"
//! cargo run --bin m24 -- verify --artifacts ~/m24-artifacts --epoch 2
//! # 2. re-root: fsn1 atomic rollout (stop -> SE root-pub + snapshot-2 boot
//! #    + NEW transport.key + agora.toml MINUS verifier_policy -> start),
//! #    then seat bundles + fleet-up:
//! cargo run --bin m24 -- bundle --artifacts ~/m24-artifacts --out ~/m24-fleet
//! #    rsync each Linux bundle to box:~/m24/, scp the Odin-built proxd in,
//! #    ssh box '~/m24/start.sh'   (hetz: root; odin/frigg: user)
//! cargo run --bin m24 -- drive up --phases ~/m24-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd --state-dir ~/m24-fleet/mac/state \
//!   --log ~/m24-fleet/logs/mac.log --artifacts ~/m24-artifacts
//! # 3. ceremony 2 (operator): request-epoch3.json (the diff shows -hetz
//! #    against the now-SET baseline) -> sign epoch 3 -> snapshot-3.bin back;
//! #    fingerprint mark again; verify --epoch 3; then the automated loop:
//! cargo run --bin m24 -- drive publish --phases ~/m24-fleet/phases.jsonl \
//!   --artifacts ~/m24-artifacts
//! # 4. the monotonic guard, live (operator): re-import request-epoch2.json,
//! #    tap Approve & sign, record the refusal alert VERBATIM:
//! cargo run --bin m24 -- phase --file ~/m24-fleet/phases.jsonl \
//!   --mark replay_refused --note "<the alert text>"
//! # 5. graduation (PERMANENT): refresh fsn1's boot snapshot to snapshot-3
//! #    + restart + probe (the restart-durability evidence):
//! cargo run --bin m24 -- drive graduate --phases ~/m24-fleet/phases.jsonl \
//!   --restart-cmd "ssh -i ~/.ssh/proxenos-hetzner root@FSN1 systemctl restart proxenos-agora" \
//!   --artifacts ~/m24-artifacts
//! #    then retire the software-posture archive on-box (off-box copy first).
//! # 6. stop mac (`drive stop --pid-file ~/m24-fleet/mac.pid`), ssh stop.sh
//! #    on the boxes, collect logs + per-seat state dirs + the fsn1 journal
//! #    (`journalctl -u proxenos-agora -o cat --since <rollout>`) +
//! #    events.jsonl + the deployed agora.toml, then:
//! cargo run --bin m24 -- aggregate --logs ~/m24-fleet/logs \
//!   --phases ~/m24-fleet/phases.jsonl --artifacts ~/m24-artifacts \
//!   --collected ~/m24-fleet/collected --agora-journal ~/m24-fleet/fsn1-journal.log \
//!   --relay-events ~/m24-fleet/events.jsonl --agora-config ~/m24-fleet/agora.toml \
//!   --m15-root ~/m15-artifacts/root-pub.sec1 \
//!   --hardware "iPhone …, iOS …" --provenance "<build note>"
//! ```
//!
//! Every criterion is runtime-computed into `results/M2.4.jsonl` (deferred
//! never masks pass; policy AND hardware named per run).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc};
use iroh_mesh_spike::m15::ProvisionRequest;
use iroh_mesh_spike::m22::{Ev, boot_loads, parse_log, parse_relay_events};
use iroh_mesh_spike::m24::{
    MEMBERS, NODES, OMITTED, ceremony_request, epoch3_members, note_field, survivors, uuid_v4,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_encode, load_signed_snapshot};
use prost::Message as _;
use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
use proxenos_proto::audit as audit_proto;
use rand_core::{OsRng, RngCore};

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// The m22 knobs, unchanged: the LONG poll makes push attribution
/// unambiguous; keepalives are the shipped defaults.
const POLL_SECS: u64 = 60;
const PUSH_LATENCY_BOUND_SECS: f64 = 15.0;
const KA_SECS: u64 = 10;
const KA_DEGRADED: u32 = 2;
const KA_GONE: u32 = 4;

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
    fn get_or(&self, key: &str, default: &str) -> String {
        self.get(key).unwrap_or(default).to_string()
    }
    fn secs(&self, key: &str, default: u64) -> Duration {
        Duration::from_secs(
            self.get(key)
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(default),
        )
    }
}

fn now_unix() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn write_0600(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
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

fn write_executable(path: &Path, content: &str) -> anyhow::Result<()> {
    std::fs::write(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn stamp(phases: &Path, mark: &str, note: Option<&str>) -> anyhow::Result<f64> {
    stamp_at(phases, mark, now_unix(), note)
}

/// Stamp a mark at an EXPLICIT time (the publish stamps use the publisher
/// tool's own printed ts so latency math shares one clock source).
fn stamp_at(phases: &Path, mark: &str, unix: f64, note: Option<&str>) -> anyhow::Result<f64> {
    let mut rec = serde_json::json!({ "mark": mark, "unix": unix, "iso": iso_utc(unix) });
    if let Some(n) = note {
        rec["note"] = serde_json::Value::String(n.to_string());
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(phases)
        .with_context(|| format!("open {}", phases.display()))?;
    writeln!(f, "{rec}")?;
    println!("[{}] mark {mark}", iso_utc(unix));
    Ok(unix)
}

fn load_marks(phases: &Path) -> anyhow::Result<Marks> {
    let content =
        std::fs::read_to_string(phases).with_context(|| format!("read {}", phases.display()))?;
    let mut marks = Marks::default();
    for line in content.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value =
            serde_json::from_str(line).with_context(|| format!("parse phases line {line:?}"))?;
        let mark = v["mark"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("phases line without mark: {line}"))?;
        let unix = v["unix"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("phases line without unix: {line}"))?;
        marks.0.insert(mark.to_string(), unix);
    }
    Ok(marks)
}

/// The marks' notes (last stamp wins), for note-gated criteria (the replay
/// refusal text, the fingerprint pairs, the graduation probe RESULT).
fn load_mark_notes(phases: &Path) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let content = std::fs::read_to_string(phases)?;
    let mut notes = std::collections::HashMap::new();
    for line in content.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line)?;
        if let (Some(mark), Some(note)) = (v["mark"].as_str(), v["note"].as_str()) {
            notes.insert(mark.to_string(), note.to_string());
        }
    }
    Ok(notes)
}

fn countdown(what: &str, d: Duration) {
    let t0 = Instant::now();
    while t0.elapsed() < d {
        let left = d.saturating_sub(t0.elapsed());
        eprintln!(
            "[{}] {what}: {:>4}s remaining",
            iso_utc(now_unix()),
            left.as_secs()
        );
        std::thread::sleep(left.min(Duration::from_secs(30)));
    }
}

fn run_shell(cmd: &str) -> anyhow::Result<()> {
    eprintln!("[{}] $ {cmd}", iso_utc(now_unix()));
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .status()
        .with_context(|| format!("spawn {cmd:?}"))?;
    anyhow::ensure!(status.success(), "command failed ({status}): {cmd}");
    Ok(())
}

fn read_id(artifacts: &ArtifactsDir, device: &str) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(artifacts.endpoint_id_path(device))
        .with_context(|| format!("read {}", artifacts.endpoint_id_path(device).display()))?
        .trim()
        .to_lowercase())
}

/// The runbook's own fingerprint recipe over a file, LITERALLY
/// (`shasum -a 256 <file> | cut -c1-16`) — the Mac-side half of the
/// `qr_fingerprint_compared` evidence uses the exact command the runbook
/// names, not a reimplementation.
fn fingerprint16(path: &Path) -> anyhow::Result<String> {
    let out = std::process::Command::new("shasum")
        .arg("-a")
        .arg("256")
        .arg(path)
        .output()
        .context("spawn shasum")?;
    anyhow::ensure!(out.status.success(), "shasum failed on {}", path.display());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let hex: String = stdout.chars().take(16).collect();
    anyhow::ensure!(
        hex.len() == 16 && hex.chars().all(|c| c.is_ascii_hexdigit()),
        "unexpected shasum output: {stdout:?}"
    );
    Ok(hex)
}

// ---------------------------------------------------------------- prep ----

/// Mac-side prep: all six transport keys + BOTH v1 ceremony requests.
/// IDEMPOTENT — an existing secret is NEVER rotated (the requests and the
/// signed snapshots bind these EndpointIds) and an existing request file is
/// NEVER rewritten (a fresh `ceremony_id` would sever the replay-digest link
/// step 4 depends on).
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let out = ArtifactsDir(PathBuf::from(
        flags.get_or("out", &format!("{}/m24-artifacts", std::env::var("HOME")?)),
    ));
    std::fs::create_dir_all(&out.0)?;

    let mut ids: Vec<(String, String)> = Vec::new();
    for name in MEMBERS {
        let endpoint_hex = if out.secret_path(name).exists() {
            let id = *out.secret(name)?.public().as_bytes();
            let hex = hex_encode(&id);
            println!("{name}: endpoint_id={hex} (existing — preserved)");
            hex
        } else {
            let mut seed = [0u8; 32];
            OsRng.fill_bytes(&mut seed);
            let secret = iroh::SecretKey::from_bytes(&seed);
            let hex = hex_encode(secret.public().as_bytes());
            write_0600(&out.secret_path(name), hex_encode(&seed).as_bytes())?;
            std::fs::write(out.endpoint_id_path(name), &hex)?;
            println!("{name}: endpoint_id={hex} (member)");
            hex
        };
        // The endpoint-id convenience file always exists after prep.
        if !out.endpoint_id_path(name).exists() {
            std::fs::write(out.endpoint_id_path(name), &endpoint_hex)?;
        }
        ids.push((name.to_string(), endpoint_hex));
    }

    let epoch3: Vec<&str> = epoch3_members().collect();
    for (fname, member_names) in [
        ("request-epoch2.json", MEMBERS.to_vec()),
        ("request-epoch3.json", epoch3),
    ] {
        let path = out.0.join(fname);
        if path.exists() {
            println!("{fname}: existing — ceremony_id preserved");
            continue;
        }
        let mut id_bytes = [0u8; 16];
        OsRng.fill_bytes(&mut id_bytes);
        let members: Vec<(String, String)> = ids
            .iter()
            .filter(|(n, _)| member_names.contains(&n.as_str()))
            .cloned()
            .collect();
        let request = ceremony_request(&uuid_v4(id_bytes), &members);
        std::fs::write(&path, serde_json::to_vec_pretty(&request)?)?;
        println!("wrote {} ({} members)", path.display(), members.len());
    }

    println!(
        "\nnext: AirDrop request-epoch2.json to the phone (Proxenos Root ->\n\
         Import ceremony request -> the LOSS PATH: confirm last-signed = 1,\n\
         toggle, review the FULL member list -> Approve & sign), then share\n\
         root-pub.sec1 + snapshot-2.bin back into {} and run\n\
         `m24 verify --epoch 2`. KEEP request-epoch2.json byte-identical —\n\
         step 4 replays that exact artifact. The root private key exists\n\
         ONLY in the phone's Secure Enclave (the M1.5 root).",
        out.0.display()
    );
    Ok(())
}

// -------------------------------------------------------------- verify ----

/// The ceremony gate: the received export verifies with the production crate
/// under `Production` at the EXPECTED epoch, AND the issuer is byte-equal to
/// the archived M1.5 phone root (`same_root_as_m15` — checked here so a
/// wrong-root export aborts the run at step 1, not at aggregate).
fn verify_cmd(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(flags.get_or(
        "artifacts",
        &format!("{}/m24-artifacts", std::env::var("HOME")?),
    )));
    let epoch: u64 = flags.require("epoch")?.parse().context("--epoch")?;
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", std::env::var("HOME")?),
    ));

    let root_pub = artifacts.root_pub()?;
    let m15_bytes =
        std::fs::read(&m15_root).with_context(|| format!("read {}", m15_root.display()))?;
    let same_root = root_pub == m15_bytes;

    let snapshot_bytes = std::fs::read(artifacts.snapshot_path(epoch as u32))
        .with_context(|| format!("read {}", artifacts.snapshot_path(epoch as u32).display()))?;
    let request_path = artifacts.0.join(format!("request-epoch{epoch}.json"));
    // The v1 request's version/ceremony_id are app-contract fields; the
    // verify only needs the member set (serde ignores the extras).
    let request: ProvisionRequest = serde_json::from_slice(
        &std::fs::read(&request_path)
            .with_context(|| format!("read {}", request_path.display()))?,
    )?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out = iroh_mesh_spike::m15::verify_parts(&root_pub, &snapshot_bytes, &request, epoch, now)?;

    println!("same_root_as_m15               = {same_root}");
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
    println!(
        "mac fingerprint (runbook recipe) = {}",
        fingerprint16(&artifacts.root_pub_path())?
    );
    if out.all_ok() && same_root {
        println!(
            "VERIFY OK — epoch-{epoch} export is Production-valid, format-identical, \
             and signed by the SAME M1.5 SE root"
        );
        Ok(())
    } else {
        anyhow::bail!("verify FAILED (see flags above)");
    }
}

// -------------------------------------------------------------- bundle ----

/// Per-node seat bundles (the m22 shape, `Production` posture) + the fsn1
/// graduation file set. Runs AFTER ceremony 1 (the bundles embed the phone's
/// root-pub + the epoch-2 join snapshot).
fn bundle(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(flags.get_or(
        "artifacts",
        &format!("{}/m24-artifacts", std::env::var("HOME")?),
    )));
    let out = PathBuf::from(flags.require("out")?);
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    let agora_id = read_id(&artifacts, "agora")?;

    for node in NODES {
        let dir = out.join(node);
        let state = dir.join("state");
        let mesh = state.join("mesh");
        std::fs::create_dir_all(&mesh)?;

        let secret_hex = std::fs::read_to_string(artifacts.secret_path(node))
            .with_context(|| format!("read {}", artifacts.secret_path(node).display()))?;
        let key_path = mesh.join("transport.key");
        if key_path.exists() {
            std::fs::remove_file(&key_path)?;
        }
        write_0600(&key_path, secret_hex.trim().as_bytes())?;
        std::fs::copy(artifacts.root_pub_path(), mesh.join("root-pub.sec1"))?;
        // The epoch-2 JOIN file — required (an empty set cannot admit agora
        // dial-side), then deliberately left stale: epoch 3 arrives
        // coordinator-only (the attribution discipline).
        std::fs::copy(artifacts.snapshot_path(2), mesh.join("snapshot.bin"))?;

        // NO verifier_policy line: absent = Production — the run's
        // load-bearing posture (`production_policy_named` keys on it).
        // NO [[mesh.peers]]: dialing is DERIVED (membership ∩ directory).
        let config = format!(
            "[mesh]\n\
             relay_urls = [{relay:?}]\n\
             snapshot_poll_secs = {POLL_SECS}\n\
             keepalive_interval_secs = {KA_SECS}\n\
             keepalive_degraded_misses = {KA_DEGRADED}\n\
             keepalive_gone_misses = {KA_GONE}\n\
             \n\
             [[mesh.coordinators]]\n\
             endpoint_id = \"{agora_id}\"\n\
             relay_url = {relay:?}\n"
        );
        std::fs::write(state.join("config.toml"), config)?;

        if node != "mac" {
            // hetz runs as root (system manager); the LAN boxes as the user.
            let (mgr, userflag) = if node == "hetz" {
                ("systemctl", "")
            } else {
                ("systemctl --user", "--user ")
            };
            write_executable(
                &dir.join("start.sh"),
                &format!(
                    "#!/bin/sh\n\
                     # m24 {node} — (re)start proxd as a transient unit; the log APPENDS.\n\
                     set -eu\n\
                     BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                     {mgr} stop m24-proxd 2>/dev/null || true\n\
                     {mgr} reset-failed m24-proxd 2>/dev/null || true\n\
                     systemd-run {userflag}--collect --unit m24-proxd \\\n  \
                       sh -c \"exec '$BASE/proxd' --state-dir '$BASE/state' --backend memory \
                     --log-level info,mesh=debug >> '$BASE/{node}.log' 2>&1\"\n\
                     echo \"{node}: m24-proxd started (log: $BASE/{node}.log)\"\n"
                ),
            )?;
            write_executable(
                &dir.join("stop.sh"),
                &format!(
                    "#!/bin/sh\nset -eu\n{mgr} stop m24-proxd\necho \"{node}: m24-proxd stopped\"\n"
                ),
            )?;
        }
        println!("prepared {}", dir.display());
    }

    // The fsn1 graduation file set — the M1.2 atomic recipe's payload. The
    // deployed agora.toml is EDITED on-box (remove the verifier_policy line;
    // everything else — relay/ACME/events — stays), never composed fresh.
    let fsn1 = out.join("fsn1");
    std::fs::create_dir_all(&fsn1)?;
    std::fs::copy(artifacts.root_pub_path(), fsn1.join("root-pub.sec1"))?;
    std::fs::copy(artifacts.snapshot_path(2), fsn1.join("snapshot.bin"))?;
    let agora_key = fsn1.join("transport.key");
    if agora_key.exists() {
        std::fs::remove_file(&agora_key)?;
    }
    write_0600(
        &agora_key,
        std::fs::read_to_string(artifacts.secret_path("agora"))?
            .trim()
            .as_bytes(),
    )?;
    println!(
        "prepared {} (the graduation rollout payload)",
        fsn1.display()
    );

    println!(
        "\nnext:\n\
         1. fsn1 rollout (the M1.2 atomic recipe): systemctl stop proxenos-agora;\n\
        \x20   install fsn1/{{root-pub.sec1,snapshot.bin,transport.key}} into\n\
        \x20   /etc/proxenos-agora/ (0600 on transport.key); DELETE the\n\
        \x20   verifier_policy line from /etc/proxenos-agora/agora.toml;\n\
        \x20   systemctl start proxenos-agora; journal must show\n\
        \x20   'membership boot state loaded members=6 epoch=2 … Production'.\n\
         2. rsync each Linux bundle to box:~/m24/, scp the Odin-built mesh\n\
        \x20   proxd into each (~/m24/proxd), ssh box '~/m24/start.sh', then\n\
        \x20   `drive up` starts the mac seat and gates on fleet-up."
    );
    Ok(())
}

// --------------------------------------------------------------- drive ----

/// Spawn the mac seat, then GATE on fleet-up in its log: `mesh_started`,
/// `coordinator_connected`, and presence Up for every other seat.
fn drive_up(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let proxd = PathBuf::from(flags.require("proxd")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let log_path = PathBuf::from(flags.require("log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let wait = flags.secs("wait-secs", 300);
    let pid_file = flags.get_or(
        "pid-file",
        &format!(
            "{}/mac.pid",
            phases.parent().unwrap_or(Path::new(".")).display()
        ),
    );

    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let log_err = log.try_clone()?;
    let child = std::process::Command::new(&proxd)
        .arg("--state-dir")
        .arg(&state_dir)
        .arg("--backend")
        .arg("memory")
        .arg("--log-level")
        .arg("info,mesh=debug")
        // The host IPC socket is uid-scoped — a co-located daemon (the
        // dogfood selfhost proxd) would collide on ONE socket; a per-daemon
        // XDG_RUNTIME_DIR isolates them (the m15-recorded gotcha). The mesh
        // never uses the host listener.
        .env("XDG_RUNTIME_DIR", &state_dir)
        .stdout(log)
        .stderr(log_err)
        .spawn()
        .with_context(|| format!("spawn {}", proxd.display()))?;
    std::fs::write(&pid_file, child.id().to_string())?;
    eprintln!(
        "mac proxd pid {} (log: {}; pid file: {pid_file})",
        child.id(),
        log_path.display()
    );

    let peer_ids: Vec<(String, String)> = NODES
        .iter()
        .filter(|n| **n != "mac")
        .map(|n| Ok((n.to_string(), read_id(&artifacts, n)?)))
        .collect::<anyhow::Result<_>>()?;
    let t0 = Instant::now();
    loop {
        if t0.elapsed() > wait {
            anyhow::bail!(
                "fleet-up gate not reached within {}s — see {} (derived dialing \
                 must form presence to every seat; aborting visibly)",
                wait.as_secs(),
                log_path.display()
            );
        }
        // Parse, never substring-match (ANSI inside k=v pairs — the m13/m22
        // lesson).
        let content = std::fs::read_to_string(&log_path).unwrap_or_default();
        let events = parse_log("mac", &content);
        let started = events.iter().any(|e| e.event == "mesh_started");
        let coord = events.iter().any(|e| e.event == "coordinator_connected");
        let ups: Vec<&str> = peer_ids
            .iter()
            .filter(|(_, id)| {
                !events.iter().any(|e| {
                    e.event == "presence_changed" && e.f("peer") == id && e.f("to") == "up"
                })
            })
            .map(|(n, _)| n.as_str())
            .collect();
        if started && coord && ups.is_empty() {
            break;
        }
        eprintln!(
            "[{}] fleet-up gate: started={started} coordinator={coord} awaiting_up={ups:?}",
            iso_utc(now_unix())
        );
        std::thread::sleep(Duration::from_secs(5));
    }
    stamp(
        &phases,
        "fleet_up",
        Some("mac view: coordinator + 3 peers up (epoch-2 world)"),
    )?;
    println!(
        "fleet up (mac view; the aggregate re-verifies every seat). The mac \
         daemon KEEPS RUNNING across the drive phases — stop it at collect \
         time with `drive stop --pid-file {pid_file}`."
    );
    Ok(())
}

/// Parse a `ts_unix_ms=<n>` token out of a coord-publish output line.
fn ts_ms_of(line: &str) -> Option<f64> {
    line.split_whitespace()
        .find_map(|t| t.strip_prefix("ts_unix_ms=")?.parse::<u64>().ok())
        .map(|ms| ms as f64 / 1000.0)
}

/// Run coord-publish, echo its output, and return stdout.
fn run_publisher(cmd: &mut std::process::Command) -> anyhow::Result<String> {
    eprintln!("[{}] $ {cmd:?}", iso_utc(now_unix()));
    let out = cmd.output().context("spawn coord-publish")?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    Ok(stdout)
}

/// Publish epoch 3 (the phone's re-mint WITHOUT the omitted member) from the
/// Mac as the `pub` member under `Production`, stamp the publisher's own
/// timestamps, hold the observation window.
fn drive_publish(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let observe = flags.secs("observe-secs", 300);

    stamp(&phases, "publish_window_start", None)?;
    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("publish")
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(3))
            .arg("--secret")
            .arg(artifacts.secret_path("pub"))
            .arg("--root-pub")
            .arg(artifacts.root_pub_path())
            .arg("--agora-id")
            .arg(&agora_id)
            .arg("--relay-url")
            .arg(&relay)
            .arg("--policy")
            .arg("production"),
    )?;
    let sent = stdout
        .lines()
        .find(|l| l.starts_with("publish_sent"))
        .and_then(ts_ms_of)
        .ok_or_else(|| anyhow::anyhow!("coord-publish printed no publish_sent line"))?;
    let result = stdout
        .lines()
        .find(|l| l.starts_with("RESULT"))
        .ok_or_else(|| anyhow::anyhow!("coord-publish printed no RESULT line"))?
        .to_string();
    anyhow::ensure!(
        result.contains("publish installed epoch=3"),
        "epoch-3 publish did not install: {result}"
    );
    stamp_at(&phases, "publish_sent", sent, None)?;
    stamp_at(
        &phases,
        "publish_installed",
        ts_ms_of(&result).unwrap_or_else(now_unix),
        Some(&result),
    )?;
    countdown("distribution observation window", observe);
    stamp(&phases, "distribution_end", None)?;
    println!("distribution window recorded ({}s)", observe.as_secs());
    Ok(())
}

/// The graduation persistence leg: the operator-composed `--restart-cmd`
/// refreshes fsn1's boot snapshot to `snapshot-3.bin` and restarts agora
/// (the boot file is deployment-authored by design); the probe then claims
/// epoch 2 and must be served epoch 3 verified under `Production` — the
/// restart-durability half of `graduation_persisted`.
fn drive_graduate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let restart_cmd = flags.require("restart-cmd")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let wait = flags.secs("wait-secs", 20);

    run_shell(restart_cmd)?;
    stamp(&phases, "graduation_boot", Some(restart_cmd))?;
    countdown("agora boot (epoch-3 boot file)", wait);

    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("fetch")
            .arg("--claim-epoch")
            .arg("2")
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(3))
            .arg("--secret")
            .arg(artifacts.secret_path("pub"))
            .arg("--root-pub")
            .arg(artifacts.root_pub_path())
            .arg("--agora-id")
            .arg(&agora_id)
            .arg("--relay-url")
            .arg(&relay)
            .arg("--policy")
            .arg("production"),
    )?;
    let result = stdout
        .lines()
        .find(|l| l.starts_with("RESULT"))
        .ok_or_else(|| anyhow::anyhow!("coord-publish printed no RESULT line"))?
        .to_string();
    anyhow::ensure!(
        result.contains("fetch newer epoch=3 verified=true"),
        "graduation probe did not see epoch 3 after the restart: {result}"
    );
    stamp(&phases, "graduation_probe", Some(&result))?;
    println!("graduation persistence recorded: {result}");
    Ok(())
}

fn drive_stop(flags: &Flags) -> anyhow::Result<()> {
    let pid_file = flags.require("pid-file")?;
    let pid = std::fs::read_to_string(pid_file)?.trim().to_string();
    let _ = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(&pid)
        .status();
    println!("SIGTERM sent to mac proxd (pid {pid})");
    Ok(())
}

// ----------------------------------------------------------- aggregate ----

struct AuditRows {
    installed: Vec<audit_proto::MeshSnapshotInstalledPayload>,
    rejected: Vec<audit_proto::MeshSnapshotRejectedPayload>,
    removed: Vec<audit_proto::MeshPeerRemovedPayload>,
}

/// Read the mac seat's chain (`<state>/state.db`) — the three mesh.* kinds,
/// sequence order.
fn read_audit_rows(db: &Path) -> anyhow::Result<AuditRows> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT event_kind, payload FROM audit_entries \
         WHERE event_kind LIKE 'mesh.%' ORDER BY sequence",
    )?;
    let mut rows = AuditRows {
        installed: Vec::new(),
        rejected: Vec::new(),
        removed: Vec::new(),
    };
    let mut q = stmt.query([])?;
    while let Some(row) = q.next()? {
        let kind: String = row.get(0)?;
        let payload: Vec<u8> = row.get(1)?;
        match kind.as_str() {
            "mesh.snapshot_installed" => {
                rows.installed
                    .push(audit_proto::MeshSnapshotInstalledPayload::decode(
                        payload.as_slice(),
                    )?)
            }
            "mesh.snapshot_rejected" => {
                rows.rejected
                    .push(audit_proto::MeshSnapshotRejectedPayload::decode(
                        payload.as_slice(),
                    )?)
            }
            "mesh.peer_removed" => rows
                .removed
                .push(audit_proto::MeshPeerRemovedPayload::decode(
                    payload.as_slice(),
                )?),
            other => anyhow::bail!("unregistered mesh.* kind in the chain: {other}"),
        }
    }
    Ok(rows)
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[allow(clippy::too_many_lines)]
fn aggregate(flags: &Flags) -> anyhow::Result<()> {
    let logs_dir = PathBuf::from(flags.require("logs")?);
    let phases_path = PathBuf::from(flags.require("phases")?);
    let marks = load_marks(&phases_path)?;
    let notes = load_mark_notes(&phases_path)?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let collected = PathBuf::from(flags.require("collected")?);
    let journal = std::fs::read_to_string(flags.require("agora-journal")?)?;
    let relay_events =
        parse_relay_events(&std::fs::read_to_string(flags.require("relay-events")?)?);
    let agora_config = std::fs::read_to_string(flags.require("agora-config")?)?;
    let m15_root = std::fs::read(flags.get_or(
        "m15-root",
        &format!(
            "{}/m15-artifacts/root-pub.sec1",
            std::env::var("HOME").unwrap_or_default()
        ),
    ))?;

    let mut events: Vec<Ev> = Vec::new();
    let mut ids = std::collections::HashMap::new();
    for node in NODES {
        let log_path = logs_dir.join(format!("{node}.log"));
        let content = std::fs::read_to_string(&log_path)
            .with_context(|| format!("read {}", log_path.display()))?;
        events.extend(parse_log(node, &content));
        ids.insert(node.to_string(), read_id(&artifacts, node)?);
    }
    events.extend(parse_log("fsn1", &journal));
    let omitted_id = ids[OMITTED].clone();
    let root_pub = artifacts.root_pub()?;
    let root_pub_hex = hex_of(&root_pub);

    let publish_sent = marks.get("publish_sent")?;
    let distribution_end = marks.get("distribution_end")?;
    let graduation_boot = marks.get("graduation_boot")?;

    let mut r = Results::new("M2.4");
    r.note(
        "policy per run: Production — verifier_policy ABSENT from every seat [mesh] table AND \
         the agora config (the graduation posture, permanent; the M1.2/M1.5 trigger discharged)"
            .to_string(),
    );
    r.note(format!(
        "hardware named: the phone root = {} · mac (Apple Silicon, home LAN) · odin + frigg \
         (x86_64 Linux, same LAN) · hetz (Hetzner cx23 hel1, public — the m22 box) · agora on \
         fsn1 (Hetzner cx23, proxenos-agora service); epoch-3 omitted member: {OMITTED}",
        flags
            .get("hardware")
            .unwrap_or("(not named — see criteria)")
    ));
    r.note(format!(
        "attribution posture: consumer snapshot files = the epoch-2 join file, untouched \
         end-to-end; snapshot_poll_secs={POLL_SECS} (LONG — a <{PUSH_LATENCY_BOUND_SECS:.0}s \
         install is push-delivered); derived dialing (no static [[mesh.peers]]); NO fault-inject \
         phase in this run (m22 discharged the snapshot_rejected producer) — ANY seat-side \
         rejection is run-invalidating"
    ));
    r.note(
        "omission evidence model (the 2.2 live finding): the omitted side experiences the \
         survivors' sweep as keepalive death, and its refused redials name the enforcing \
         component — peer_closed(code=1, \"unauthorized: endpoint not in mesh membership\"); \
         the criterion keys on the code-1 refusals + no-survivor-registration"
            .to_string(),
    );
    r.note(
        "graduation permanence: fsn1's boot snapshot refreshed to the epoch-3 export \
         (deployment-authored by design) + restart — the standing posture is the SE root under \
         Production; the software-posture archive retired on-box (off-box copy pulled first); \
         NO restore path remains"
            .to_string(),
    );
    r.note(
        "epoch numbering: the phone's baseline was UNSET (the M1.5 root predates the store) — \
         epoch 2 signed via the ONE-TIME loss path (operator confirmed last-signed = 1); \
         epoch 3 signed against the now-SET baseline (the normal diff path, -hetz shown)"
            .to_string(),
    );
    for (flag, label) in [
        ("provenance", "binary provenance"),
        ("archive", "artifact archive"),
    ] {
        if let Some(v) = flags.get(flag) {
            r.note(format!("{label}: {v}"));
        }
    }
    for (mark, label) in [
        ("ceremony2_signed", "ceremony 1 (epoch 2)"),
        ("ceremony3_signed", "ceremony 2 (epoch 3)"),
        ("retirement_done", "software-posture retirement"),
    ] {
        if let Some(n) = notes.get(mark) {
            r.note(format!("{label}: {n}"));
        }
    }

    // --- 1. same_root_as_m15: the received root-pub byte-equals the archived
    // M1.5 phone export, AND both ceremony snapshots verify under Production
    // against THAT root at their claimed epochs (the durable-root claim).
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let root_equal = root_pub == m15_root;
    let epoch_of = |stage: u32| -> Option<u64> {
        let snap = load_signed_snapshot(&artifacts.snapshot_path(stage)).ok()?;
        AuthorizedSet::from_snapshot(&snap, &m15_root, now, VerifierPolicy::Production)
            .ok()
            .map(|s| s.epoch())
    };
    let snap2_epoch = epoch_of(2);
    let snap3_epoch = epoch_of(3);
    r.assert_true(
        "M2.4.same_root_as_m15",
        root_equal && snap2_epoch == Some(2) && snap3_epoch == Some(3),
    );
    r.record(
        "M2.4.same_root_detail",
        serde_json::json!({
            "root_pub_byte_equal": root_equal,
            "snapshot2_production_epoch_under_m15_root": snap2_epoch,
            "snapshot3_production_epoch_under_m15_root": snap3_epoch,
        }),
    );

    // --- 2. epoch2_fleet_rerooted: every seat boots the epoch-2 world —
    // mesh_started policy=Production epoch=2 members=6 + the file-source boot
    // install + the fleet-up gate reached.
    let mut rerooted = marks.0.contains_key("fleet_up");
    let mut reroot_detail = serde_json::Map::new();
    for node in NODES {
        let started = events.iter().any(|e| {
            e.node == node
                && e.event == "mesh_started"
                && e.f("policy") == "Production"
                && e.f("epoch") == "2"
                && e.f("members") == "6"
        });
        let boot_install = events.iter().any(|e| {
            e.node == node
                && e.event == "snapshot_installed"
                && e.f("epoch") == "2"
                && e.f("source") == "file"
        });
        rerooted &= started && boot_install;
        reroot_detail.insert(
            node.to_string(),
            serde_json::json!({"mesh_started_production_epoch2": started, "boot_install": boot_install}),
        );
    }
    r.assert_true("M2.4.epoch2_fleet_rerooted", rerooted);
    r.record(
        "M2.4.epoch2_reroot_detail",
        serde_json::Value::Object(reroot_detail),
    );

    // --- 3. production_policy_named: every mesh_started line names
    // Production; every agora boot line in the window names Production; the
    // verifier_policy KEY is absent from every collected config.
    let started: Vec<&Ev> = events
        .iter()
        .filter(|e| e.event == "mesh_started")
        .collect();
    let seats_started = NODES.iter().all(|n| started.iter().any(|e| e.node == *n));
    let all_named = started.iter().all(|e| e.f("policy") == "Production");
    let agora_boot_lines: Vec<&str> = journal
        .lines()
        .filter(|l| l.contains("membership boot state loaded"))
        .collect();
    let agora_named =
        !agora_boot_lines.is_empty() && agora_boot_lines.iter().all(|l| l.contains("Production"));
    let mut configs_clean = !agora_config.contains("verifier_policy");
    for node in NODES {
        let cfg = collected.join(node).join("config.toml");
        let content = std::fs::read_to_string(&cfg)
            .with_context(|| format!("read {} (collect the seat config)", cfg.display()))?;
        configs_clean &= !content.contains("verifier_policy");
    }
    r.assert_true(
        "M2.4.production_policy_named",
        seats_started && all_named && agora_named && configs_clean,
    );
    r.record(
        "M2.4.production_policy_detail",
        serde_json::json!({
            "seats_started": seats_started,
            "all_mesh_started_production": all_named,
            "agora_boot_lines": agora_boot_lines.len(),
            "agora_boots_all_production": agora_named,
            "verifier_policy_key_absent_everywhere": configs_clean,
        }),
    );

    // --- 4. epoch3_coordinator_distributed (per surviving seat) + push
    // latency (recorded).
    let mut latencies = serde_json::Map::new();
    for node in survivors() {
        let install = events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "snapshot_installed"
                    && e.f("epoch") == "3"
                    && e.f("source") == "coordinator"
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp);
        r.assert_true(
            &format!("M2.4.epoch3_coordinator_source_install_{node}"),
            install.is_some(),
        );
        if let Some(ts) = install {
            latencies.insert(
                node.to_string(),
                serde_json::json!(((ts - publish_sent) * 1000.0).round() / 1000.0),
            );
        }
    }
    r.record(
        "M2.4.push_latency_detail_s",
        serde_json::json!({
            "per_seat": latencies, "push_bound_s": PUSH_LATENCY_BOUND_SECS, "poll_s": POLL_SECS,
        }),
    );

    // --- 5. no_consumer_file_touches: collected snapshot files byte-identical
    // to the epoch-2 join file (ALL FOUR seats — the omitted one included);
    // every file-source install is a boot install of epoch 2; ZERO seat-side
    // rejections (no inject phase exists in this run).
    let join = std::fs::read(artifacts.snapshot_path(2))?;
    let mut files_ok = true;
    let mut file_installs_ok = true;
    let mut stray_rejections = 0usize;
    let mut touch_detail = serde_json::Map::new();
    for node in NODES {
        let path = collected.join(node).join("mesh").join("snapshot.bin");
        let same = std::fs::read(&path).map(|b| b == join).unwrap_or(false);
        files_ok &= same;
        touch_detail.insert(format!("{node}_file_unchanged"), serde_json::json!(same));
        let starts = events
            .iter()
            .filter(|e| e.node == node && e.event == "mesh_started")
            .count();
        let file_installs: Vec<&Ev> = events
            .iter()
            .filter(|e| {
                e.node == node && e.event == "snapshot_installed" && e.f("source") == "file"
            })
            .collect();
        if file_installs.len() != starts || file_installs.iter().any(|e| e.f("epoch") != "2") {
            file_installs_ok = false;
        }
        stray_rejections += events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.target == "mesh"
                    && (e.event == "snapshot_rejected" || e.event == "snapshot_rollback_refused")
            })
            .count();
    }
    r.assert_true(
        "M2.4.no_consumer_file_touches",
        files_ok && file_installs_ok && stray_rejections == 0,
    );
    touch_detail.insert(
        "file_installs_are_boot_only".into(),
        serde_json::json!(file_installs_ok),
    );
    touch_detail.insert(
        "seat_rejections".into(),
        serde_json::json!(stray_rejections),
    );
    r.record(
        "M2.4.no_touch_detail",
        serde_json::Value::Object(touch_detail),
    );

    // --- 6. phone_monotonic_guard_refused: the replayed epoch-2 request's
    // on-device refusal, verbatim — the digest ledger names the epoch. The
    // live run alerted the BARE ENUM CASE "alreadySigned(epoch: 2)" (the
    // run-surfaced presentation bug, fixed on-branch: the catch sites
    // rendered String(describing:), not the designed LocalizedError text);
    // a post-fix rerun alerts the designed prose. Both name epoch 2.
    let replay_note = notes.get("replay_refused").cloned().unwrap_or_default();
    r.assert_true(
        "M2.4.phone_monotonic_guard_refused",
        replay_note.contains("alreadySigned(epoch: 2)")
            || replay_note.contains("already signed as epoch 2"),
    );
    r.record("M2.4.replay_refusal_text", serde_json::json!(replay_note));

    // --- 7. qr_fingerprint_compared: both ceremonies' phone-read vs
    // Mac-computed fingerprints match, and the Mac side reproduces from the
    // received file with the runbook's literal recipe.
    let computed = fingerprint16(&artifacts.root_pub_path())?;
    let mut fp_ok = true;
    let mut fp_detail = serde_json::Map::new();
    for mark in ["fingerprint_epoch2", "fingerprint_epoch3"] {
        let note = notes.get(mark).cloned().unwrap_or_default();
        let phone = note_field(&note, "phone");
        let mac = note_field(&note, "mac");
        let ok = !phone.is_empty() && phone == mac && mac == computed;
        fp_ok &= ok;
        fp_detail.insert(
            mark.to_string(),
            serde_json::json!({"phone": phone, "mac": mac, "matches_received_file": ok}),
        );
    }
    fp_detail.insert(
        "recomputed_from_received_file".into(),
        serde_json::json!(computed),
    );
    r.assert_true("M2.4.qr_fingerprint_compared", fp_ok);
    r.record(
        "M2.4.fingerprint_detail",
        serde_json::Value::Object(fp_detail),
    );

    // --- 8. graduation_persisted: the post-restart agora boot names epoch 3
    // under Production, and the probe (claiming epoch 2) was served epoch 3
    // verified. Re-checked again at close, outside this aggregate.
    // strip_ansi BEFORE matching k=v text — the raw journal colors the `=`
    // inside `epoch=3` (the m13/m22 lesson; `boot_loads` strips, so must we).
    let grad_boot_line = journal.lines().any(|l| {
        let l = iroh_mesh_spike::m14::strip_ansi(l);
        l.contains("membership boot state loaded")
            && l.contains("epoch=3")
            && l.contains("Production")
            && iroh_mesh_spike::m14::parse_ts(l.split_whitespace().next().unwrap_or(""))
                .is_some_and(|ts| ts >= graduation_boot - 10.0)
    });
    let probe_ok = notes
        .get("graduation_probe")
        .is_some_and(|n| n.contains("fetch newer epoch=3 verified=true"));
    r.assert_true("M2.4.graduation_persisted", grad_boot_line && probe_ok);
    r.record(
        "M2.4.graduation_detail",
        serde_json::json!({
            "post_restart_boot_epoch3_production": grad_boot_line,
            "probe_note": notes.get("graduation_probe"),
            "boot_epochs_in_journal": boot_loads(&journal).iter().map(|(_, e)| *e).collect::<Vec<_>>(),
        }),
    );

    // --- 9. epoch3_omitted_torn_down: every survivor closes its omitted-peer
    // conn(s) with reason=revoked (the sweep on the coordinator install).
    let mut torn = true;
    let mut teardown_ts = serde_json::Map::new();
    let mut last_teardown = f64::NEG_INFINITY;
    for node in survivors() {
        let t = events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "conn_closed"
                    && e.f("peer") == omitted_id
                    && e.f("reason") == "revoked"
                    && e.ts >= publish_sent - 5.0
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp);
        match t {
            Some(ts) => {
                last_teardown = last_teardown.max(ts);
                teardown_ts.insert(
                    node.to_string(),
                    serde_json::json!(((ts - publish_sent) * 1000.0).round() / 1000.0),
                );
            }
            None => torn = false,
        }
    }
    r.assert_true("M2.4.epoch3_omitted_torn_down", torn);
    r.record(
        "M2.4.teardown_latency_detail_s",
        serde_json::Value::Object(teardown_ts),
    );

    // --- 10. epoch3_omitted_redial_refused: the 2.2 live evidence model —
    // (a) the cut reached the omitted seat, (b) >= 1 code-1 admission refusal
    // on its own log, (c) NO survivor re-registers it post-teardown, (d) it
    // holds no conn at window end, (e) a real observation span.
    let omitted_cut = events
        .iter()
        .filter(|e| {
            e.node == OMITTED
                && e.event == "presence_changed"
                && e.f("to") == "gone"
                && e.ts >= publish_sent - 5.0
        })
        .map(|e| e.ts)
        .min_by(f64::total_cmp);
    let refused_dials = omitted_cut.map_or(0, |cut| {
        events
            .iter()
            .filter(|e| {
                e.node == OMITTED
                    && e.event == "conn_closed"
                    && e.f("reason").starts_with("peer_closed(code=1")
                    && e.ts > cut
            })
            .count()
    });
    let survivor_reregistered = survivors().any(|node| {
        events.iter().any(|e| {
            e.node == node
                && e.event == "conn_registered"
                && e.f("peer") == omitted_id
                && e.ts > last_teardown
        })
    });
    let omitted_holds_conn = omitted_cut.is_some_and(|_| {
        survivors().any(|node| {
            let last_state = events
                .iter()
                .filter(|e| {
                    e.node == OMITTED
                        && e.event == "presence_changed"
                        && e.f("peer") == ids[node]
                        && e.ts <= distribution_end
                })
                .max_by(|a, b| a.ts.total_cmp(&b.ts));
            last_state.is_some_and(|e| e.f("to") != "gone")
        })
    });
    let span_ok = omitted_cut.is_some_and(|cut| distribution_end - cut >= 2.0 * POLL_SECS as f64);
    r.assert_true(
        "M2.4.epoch3_omitted_redial_refused",
        omitted_cut.is_some()
            && refused_dials >= 1
            && !survivor_reregistered
            && !omitted_holds_conn
            && span_ok,
    );
    r.record(
        "M2.4.omitted_redial_detail",
        serde_json::json!({
            "omitted_cut_observed": omitted_cut.is_some(),
            "observation_span_s": omitted_cut.map(|c| (distribution_end - c).round()),
            "admission_code1_refusals_on_omitted": refused_dials,
            "survivor_reregistered": survivor_reregistered,
            "omitted_holds_conn_at_window_end": omitted_holds_conn,
        }),
    );

    // --- 11. relay_lockstep_disconnect: agora's own sweep cuts the omitted
    // member at the relay.
    let revocation = relay_events
        .iter()
        .filter(|e| {
            e.event == "revocation_disconnect"
                && e.endpoint_id == omitted_id
                && e.ts >= publish_sent - 5.0
                && e.ts <= distribution_end
        })
        .map(|e| e.ts)
        .min_by(f64::total_cmp);
    r.assert_true("M2.4.relay_lockstep_disconnect", revocation.is_some());
    let denies_after = relay_events
        .iter()
        .filter(|e| e.event == "deny" && e.endpoint_id == omitted_id && e.ts >= publish_sent)
        .count();
    r.record(
        "M2.4.relay_lockstep_detail",
        serde_json::json!({
            "revocation_disconnect_latency_s":
                revocation.map(|t| ((t - publish_sent) * 1000.0).round() / 1000.0),
            "post_publish_denies_for_omitted": denies_after,
        }),
    );

    // Findings (recorded, non-gating): the mac chain's attribution trail —
    // m22 discharged the gating audit criterion; here the chain is evidence
    // that the epoch-3 world landed attributed on a seat's chain too.
    let db = collected.join("mac").join("state.db");
    let rows = read_audit_rows(&db)?;
    r.record(
        "M2.4.audit_chain_detail",
        serde_json::json!({
            "db": db.display().to_string(),
            "installed": rows.installed.iter().map(|p| serde_json::json!({
                "epoch": p.epoch, "members": p.members, "source": p.source,
                "authority_matches_se_root": p.authority_key_hex == root_pub_hex,
            })).collect::<Vec<_>>(),
            "rejected": rows.rejected.iter().map(|p| serde_json::json!({
                "reason": p.reason, "source": p.source,
            })).collect::<Vec<_>>(),
            "peer_removed": rows.removed.iter().map(|p| serde_json::json!({
                "peer": p.peer_endpoint_id, "epoch": p.epoch,
                "is_omitted": p.peer_endpoint_id == omitted_id,
            })).collect::<Vec<_>>(),
        }),
    );
    let omitted_final_epoch = events
        .iter()
        .rfind(|e| e.node == OMITTED && e.event == "snapshot_installed")
        .map(|e| e.f("epoch").to_string());
    r.record(
        "M2.4.omitted_final_epoch",
        serde_json::json!(omitted_final_epoch),
    );
    let notify = events
        .iter()
        .find(|e| e.node == "fsn1" && e.event == "notify_pushed" && e.f("epoch") == "3");
    r.record(
        "M2.4.agora_notify_pushed",
        serde_json::json!(notify.map(|e| e.f("peers").to_string())),
    );
    if let Some(hw) = flags.get("hardware") {
        r.record("M2.4.hardware", serde_json::json!(hw));
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args.split_first().ok_or_else(|| {
        anyhow::anyhow!("usage: m24 <prep|verify|bundle|phase|drive|aggregate> [--flags]")
    })?;
    match sub.as_str() {
        "prep" => prep(&Flags::parse(rest)?),
        "verify" => verify_cmd(&Flags::parse(rest)?),
        "bundle" => bundle(&Flags::parse(rest)?),
        "phase" => {
            let flags = Flags::parse(rest)?;
            stamp(
                &PathBuf::from(flags.require("file")?),
                flags.require("mark")?,
                flags.get("note"),
            )?;
            Ok(())
        }
        "drive" => {
            let (phase, rest) = rest.split_first().ok_or_else(|| {
                anyhow::anyhow!("usage: m24 drive <up|publish|graduate|stop> [--flags]")
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "publish" => drive_publish(&flags),
                "graduate" => drive_graduate(&flags),
                "stop" => drive_stop(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
