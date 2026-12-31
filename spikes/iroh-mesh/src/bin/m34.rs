// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m34 — the byzantion/3.4 recorded run: **the recorded cross-node call**
//! (PRD §3.4; the capstone — its close IS the phase close).
//!
//! One recorded run proves the seat boundary is ENFORCED at the mesh
//! ingress: epoch 4 distributes (phone → coord-publish → agora → fleet, the
//! m24 pipeline), mac reads odin's AND frigg's audit chains over
//! `proxenos/a2a/1` (tag 96, `Requestor::FleetPeer` attribution on the
//! serving chains, origin never hashed on the reading chain), the refusal
//! arms produce `mesh.envelope_denied` live (audience-mismatch, expired,
//! insufficient-grant — the same-grant criterion's probe — and
//! revoked-issuer via the epoch-5 omission of the `stray` throwaway), and
//! the phone's monotonic guard holds (the byte-identical epoch-4 request
//! replay refused; epoch 5 signs exactly `last_signed + 1`).
//!
//! Fleet (composition FIXED at milestone start): `mac` (Apple Silicon, home
//! LAN) · `odin` + `frigg` (x86_64 Linux, same LAN) · `stray` — the
//! throwaway, a SECOND proxd co-located on the Mac (own state dir +
//! isolated `XDG_RUNTIME_DIR`; the m15-recorded host-socket gotcha) — plus
//! `agora` (fsn1, GRADUATED: the SE root under `Production` permanently)
//! and the publisher `pub` (its own seat identity; ALSO the raw arms'
//! presenting endpoint — a member every epoch that never runs a daemon, the
//! hermetic suite's "live member C" shape). The presenting endpoint is a
//! clause-4 AUDIT DATUM, never an enforcement input: enforcement resolves
//! the envelope's audience against the VERIFIER's own cert.
//!
//! `verifier_policy` is ABSENT from every seat `[mesh]` table AND the agora
//! config — the `Production` default, live. The attribution discipline is
//! m24's: durable-seat snapshot files stay at the epoch-2 JOIN file (stray's
//! at its epoch-3 join file), so every epoch-4/5 install must attribute
//! `source=coordinator`; the LONG poll (60 s) makes a sub-15 s install
//! unambiguously push-delivered. ANY seat-side rejection is
//! run-invalidating. The keyless-issuer arm is HERMETIC-ONLY (named
//! descope: v2's required-per-member makes a keyless cert unrepresentable
//! on the live path; the negative proof is the 3.2 matrix).
//!
//! Run order (operator phone legs interleave — the M1.5/2.3 loop):
//!
//! ```text
//! # 0. Mac-side prep (verifies the 3.3 artifacts, installs mac's capability
//! #    key, builds the stray seat, emits the odin/frigg delta bundles):
//! cargo run --bin m34 -- prep --artifacts ~/m24-artifacts --fleet ~/m34-fleet
//! cargo run --bin m34 -- verify --artifacts ~/m24-artifacts --epoch 4
//! # 1. deploy: build proxd on odin (merged main, --features mesh), scp to
//! #    frigg; rsync each delta bundle into box:~/m24/; ssh box
//! #    '~/m24/start-m34.sh'  (installs capability.key, restarts as
//! #    m34-proxd, fresh <node>-m34.log); then the mac seat:
//! cargo run --bin m34 -- drive up --phases ~/m34-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd --state-dir ~/m24-fleet/mac/state \
//!   --log ~/m34-fleet/logs/mac.log --artifacts ~/m24-artifacts
//! # 2. epoch 4 out (the m24 pipeline; gates on mac's coordinator install):
//! cargo run --bin m34 -- drive publish --epoch 4 --phases ~/m34-fleet/phases.jsonl \
//!   --artifacts ~/m24-artifacts --mac-log ~/m34-fleet/logs/mac.log
//! # 3. the throwaway joins (epoch-3 join file; installs 4 via coordinator):
//! cargo run --bin m34 -- drive stray --phases ~/m34-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd --fleet ~/m34-fleet \
//!   --artifacts ~/m24-artifacts --mac-log ~/m34-fleet/logs/mac.log
//! # 4. the positive arm (tag 96) + the chain captures around it:
//! cargo run --bin m34 -- drive reads --phases ~/m34-fleet/phases.jsonl \
//!   --fleet ~/m34-fleet --state-dir ~/m24-fleet/mac/state
//! # 5. the raw refusal arms (pre-epoch-5: mismatch/expired/insufficient +
//! #    the stray-issuer POSITIVE — the revoked arm's "verified BEFORE"):
//! cargo run --bin m34 -- drive arms --phases ~/m34-fleet/phases.jsonl \
//!   --fleet ~/m34-fleet --artifacts ~/m24-artifacts
//! # 6. ceremony (operator): compose epoch-5 request OMITTING stray into a
//! #    NEW file; AirDrop; the diff shows -stray; sign epoch 5; export back:
//! (cd spikes/iroh-mesh && cargo run --bin mesh-root -- compose-request \
//!   --artifacts ~/m24-artifacts --member mac --member odin --member frigg \
//!   --member agora --member pub --out ~/m24-artifacts/request-epoch5.json)
//! #    fingerprint comparison (runbook step 5, MANDATORY), recorded:
//! cargo run --bin m34 -- phase --file ~/m34-fleet/phases.jsonl \
//!   --mark fingerprint_epoch5 --note "phone=<16hex> mac=<16hex>"
//! cargo run --bin m34 -- verify --artifacts ~/m24-artifacts --epoch 5
//! #    the monotonic guard, live: re-import request-epoch4.json (byte-
//! #    identical), tap Approve & sign, record the refusal alert VERBATIM:
//! cargo run --bin m34 -- phase --file ~/m34-fleet/phases.jsonl \
//!   --mark replay_refused --note "<the alert text>"
//! # 7. epoch 5 out; the observation window records the stray teardown:
//! cargo run --bin m34 -- drive publish --epoch 5 --phases ~/m34-fleet/phases.jsonl \
//!   --artifacts ~/m24-artifacts
//! # 8. the revoked-issuer arm, post-install (the SAME issuer refused):
//! cargo run --bin m34 -- drive revoked --phases ~/m34-fleet/phases.jsonl \
//!   --fleet ~/m34-fleet --artifacts ~/m24-artifacts
//! # 9. agora boot-file refresh to epoch 5 (deployment-authored) + probe:
//! cargo run --bin m34 -- drive graduate --phases ~/m34-fleet/phases.jsonl \
//!   --restart-cmd "..." --artifacts ~/m24-artifacts
//! # 10. stop (mac + stray), ssh stop-m34.sh on the boxes, collect: logs as
//! #    ~/m34-fleet/logs/<node>.log; per-seat state.db + config.toml +
//! #    mesh/snapshot.bin under ~/m34-fleet/collected/<node>/; the fsn1
//! #    journal + events.jsonl + agora.toml; then:
//! cargo run --bin m34 -- aggregate --logs ~/m34-fleet/logs \
//!   --phases ~/m34-fleet/phases.jsonl --artifacts ~/m24-artifacts \
//!   --collected ~/m34-fleet/collected --chains ~/m34-fleet/chains \
//!   --reads ~/m34-fleet/reads --arms ~/m34-fleet/arms \
//!   --agora-journal ~/m34-fleet/fsn1-journal.log \
//!   --relay-events ~/m34-fleet/events.jsonl --agora-config ~/m34-fleet/agora.toml \
//!   --m15-root ~/m15-artifacts/root-pub.sec1 \
//!   --hardware "iPhone …, iOS …" --provenance "<build note>"
//! ```
//!
//! Every criterion is runtime-computed into `results/M3.4.jsonl` (deferred
//! never masks pass; policy AND hardware named per run). The phase/marks/
//! shell helpers are the m24 bin's, copied — the spike's closed milestone
//! bins stay byte-untouched by convention.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc, parse_ts, strip_ansi};
use iroh_mesh_spike::m22::{Ev, boot_loads, parse_log, parse_relay_events};
use iroh_mesh_spike::m24::{note_field, uuid_v4};
use iroh_mesh_spike::m34::{
    M15_FINGERPRINT, MEMBERS, NODES, OMITTED, V2Request, envelope_round_trip, epoch5_members,
    survivors, verify_v2_parts,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_decode32, hex_encode, load_signed_snapshot};
use prost::Message as _;
use proxenos_capabilities::{CapabilityGrant, codec};
use proxenos_ipc::{AdmissionHook, IrohTransport, MeshConn};
use proxenos_mesh::stoa::{StoaRequest, StoaResponse, stoa_request, stoa_response};
use proxenos_mesh::coord::{read_frame, write_frame};
use proxenos_mesh::{STOA_ALPN, CLOSE_SHUTDOWN};
use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, VerifierPolicy,
    mint_envelope,
};
use proxenos_proto::audit as audit_proto;
use rand_core::{OsRng, RngCore};

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// The m22/m24 knobs, unchanged: the LONG poll makes push attribution
/// unambiguous; keepalives are the shipped defaults.
const POLL_SECS: u64 = 60;
const PUSH_LATENCY_BOUND_SECS: f64 = 15.0;
const KA_SECS: u64 = 10;
const KA_DEGRADED: u32 = 2;
const KA_GONE: u32 = 4;
/// One raw-arm network phase (dial, response wait).
const PATIENCE: Duration = Duration::from_secs(30);
/// The raw arms' serving seat and the audience-mismatch decoy.
const SERVING: &str = "frigg";
const DECOY: &str = "odin";
/// The raw arms' presenting identity (see the module docs).
const PRESENTER: &str = "pub";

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

fn now_secs() -> u64 {
    now_unix() as u64
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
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

fn read_id32(artifacts: &ArtifactsDir, device: &str) -> anyhow::Result<[u8; 32]> {
    hex_decode32(&read_id(artifacts, device)?)
        .ok_or_else(|| anyhow::anyhow!("{device}: endpoint-id file is not 32 hex bytes"))
}

fn read_capability_seed(artifacts: &ArtifactsDir, device: &str) -> anyhow::Result<[u8; 32]> {
    let path = artifacts.capability_secret_path(device);
    let hex = std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    hex_decode32(hex.trim())
        .ok_or_else(|| anyhow::anyhow!("{}: not 32 hex-encoded bytes", path.display()))
}

/// The runbook's own fingerprint recipe over a file, LITERALLY
/// (`shasum -a 256 <file> | cut -c1-16`).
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

fn production_set(
    artifacts: &ArtifactsDir,
    root_pub: &[u8],
    stage: u32,
) -> anyhow::Result<AuthorizedSet> {
    let snap = load_signed_snapshot(&artifacts.snapshot_path(stage))?;
    AuthorizedSet::from_snapshot(&snap, root_pub, now_secs(), VerifierPolicy::Production)
        .map_err(|e| anyhow::anyhow!("snapshot-{stage} rejected under Production: {e}"))
}

fn fresh_on_behalf_of() -> String {
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    uuid_v4(b)
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.split('-').map(str::len).collect::<Vec<_>>() == [8, 4, 4, 4, 12]
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

// ---------------------------------------------------------------- prep ----

/// Mac-side prep against the byzantion/3.3 artifacts: verify the input set is
/// complete, install mac's capability key, build the stray seat (epoch-3
/// join file), and emit the odin/frigg delta bundles. IDEMPOTENT — existing
/// key material is verified, never rotated or overwritten.
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let fleet = PathBuf::from(flags.get_or("fleet", &format!("{}/m34-fleet", home())));
    let mac_state =
        PathBuf::from(flags.get_or("mac-state", &format!("{}/m24-fleet/mac/state", home())));
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));
    let relay = flags.get_or("relay", DEFAULT_RELAY);

    // 1. The 3.3 artifact set is complete: capability keypairs for ALL six
    // members, the stray transport identity, both ceremony inputs.
    for member in MEMBERS {
        for path in [
            artifacts.capability_secret_path(member),
            artifacts.capability_pub_path(member),
            artifacts.endpoint_id_path(member),
        ] {
            anyhow::ensure!(path.exists(), "missing artifact {}", path.display());
        }
    }
    for file in [
        "stray.secret",
        "snapshot-3.bin",
        "snapshot-4.bin",
        "request-epoch4.json",
        "root-pub.sec1",
    ] {
        anyhow::ensure!(
            artifacts.0.join(file).exists(),
            "missing artifact {}",
            artifacts.0.join(file).display()
        );
    }
    let root_equal = artifacts.root_pub()?
        == std::fs::read(&m15_root).with_context(|| format!("read {}", m15_root.display()))?;
    anyhow::ensure!(
        root_equal,
        "root-pub.sec1 is NOT byte-equal to the archived M1.5 root — wrong world, stopping"
    );
    println!(
        "artifacts complete; root byte-equals the M1.5 export (fingerprint {})",
        fingerprint16(&artifacts.root_pub_path())?
    );

    // 2. mac's capability key: <state_dir>/mesh/capability.key (0600). An
    // existing different key is a hard error — never silently replaced.
    let mac_mesh = mac_state.join("mesh");
    anyhow::ensure!(
        mac_mesh.join("transport.key").exists(),
        "{} is not the standing mac seat (no transport.key)",
        mac_state.display()
    );
    let mac_config = std::fs::read_to_string(mac_state.join("config.toml"))
        .with_context(|| format!("read {}", mac_state.join("config.toml").display()))?;
    anyhow::ensure!(
        mac_config.contains("[mesh]") && !mac_config.contains("verifier_policy"),
        "mac seat config must carry a [mesh] table with NO verifier_policy key"
    );
    let mac_key = std::fs::read_to_string(artifacts.capability_secret_path("mac"))?;
    let dest = mac_mesh.join("capability.key");
    if dest.exists() {
        let existing = std::fs::read_to_string(&dest)?;
        anyhow::ensure!(
            existing.trim() == mac_key.trim(),
            "{} exists with DIFFERENT key material — resolve by hand",
            dest.display()
        );
        println!("mac: capability.key already installed (verified identical)");
    } else {
        write_0600(&dest, mac_key.trim().as_bytes())?;
        println!("mac: capability.key installed -> {}", dest.display());
    }

    // 3. The stray seat: a SECOND proxd co-located on the Mac. Join file =
    // the epoch-3 export (stray is not in it — the supervisor has no
    // self-membership requirement; its epoch-4 install arrives
    // coordinator-source like every other seat's).
    let stray_mesh = fleet.join("stray/state/mesh");
    std::fs::create_dir_all(&stray_mesh)?;
    std::fs::create_dir_all(fleet.join("logs"))?;
    for dir in ["chains", "reads", "arms"] {
        std::fs::create_dir_all(fleet.join(dir))?;
    }
    let stray_secret = std::fs::read_to_string(artifacts.secret_path(OMITTED))?;
    let key_path = stray_mesh.join("transport.key");
    if key_path.exists() {
        let existing = std::fs::read_to_string(&key_path)?;
        anyhow::ensure!(
            existing.trim() == stray_secret.trim(),
            "{} exists with DIFFERENT key material",
            key_path.display()
        );
    } else {
        write_0600(&key_path, stray_secret.trim().as_bytes())?;
    }
    let stray_cap = std::fs::read_to_string(artifacts.capability_secret_path(OMITTED))?;
    let cap_path = stray_mesh.join("capability.key");
    if !cap_path.exists() {
        write_0600(&cap_path, stray_cap.trim().as_bytes())?;
    }
    std::fs::copy(artifacts.root_pub_path(), stray_mesh.join("root-pub.sec1"))?;
    std::fs::copy(artifacts.snapshot_path(3), stray_mesh.join("snapshot.bin"))?;
    let agora_id = read_id(&artifacts, "agora")?;
    // NO verifier_policy line (Production); NO [[mesh.peers]] (derived
    // dialing) — the m24 seat-config shape.
    std::fs::write(
        fleet.join("stray/state/config.toml"),
        format!(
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
        ),
    )?;
    println!(
        "stray: seat prepared under {}",
        fleet.join("stray").display()
    );

    // 4. The odin/frigg delta bundles: capability.key + m34 start/stop
    // scripts. The bundle rsyncs INTO the standing box:~/m24/ layout; the
    // start script installs the key and restarts as m34-proxd against a
    // FRESH log (the m24-era binary predates the a2a surface — the script
    // execs `proxd-m34`, the newly built+copied binary).
    for node in ["odin", "frigg"] {
        let dir = fleet.join(node);
        std::fs::create_dir_all(&dir)?;
        let cap = std::fs::read_to_string(artifacts.capability_secret_path(node))?;
        let cap_path = dir.join("capability.key");
        if cap_path.exists() {
            std::fs::remove_file(&cap_path)?;
        }
        write_0600(&cap_path, cap.trim().as_bytes())?;
        write_executable(
            &dir.join("start-m34.sh"),
            &format!(
                "#!/bin/sh\n\
                 # m34 {node} — install the capability key, (re)start the\n\
                 # a2a-capable proxd as a transient unit; the log APPENDS.\n\
                 set -eu\n\
                 BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                 install -m 600 \"$BASE/capability.key\" \"$BASE/state/mesh/capability.key\"\n\
                 systemctl --user stop m24-proxd 2>/dev/null || true\n\
                 systemctl --user stop m34-proxd 2>/dev/null || true\n\
                 systemctl --user reset-failed m34-proxd 2>/dev/null || true\n\
                 systemd-run --user --collect --unit m34-proxd \\\n  \
                   sh -c \"exec '$BASE/proxd-m34' --state-dir '$BASE/state' --backend memory \
                 --log-level info,mesh=debug >> '$BASE/{node}-m34.log' 2>&1\"\n\
                 echo \"{node}: m34-proxd started (log: $BASE/{node}-m34.log)\"\n"
            ),
        )?;
        write_executable(
            &dir.join("stop-m34.sh"),
            &format!(
                "#!/bin/sh\nset -eu\nsystemctl --user stop m34-proxd\necho \"{node}: m34-proxd stopped\"\n"
            ),
        )?;
        println!("prepared {} (delta bundle)", dir.display());
    }

    println!(
        "\nnext:\n\
         1. `m34 verify --epoch 4` (the ceremony-input gate).\n\
         2. build proxd on odin from merged main (`cargo build -p proxenos-daemon\n\
        \x20   --features mesh`), scp the binary to BOTH boxes as ~/m24/proxd-m34;\n\
        \x20   rsync each delta bundle into box:~/m24/ (capability.key,\n\
        \x20   start-m34.sh, stop-m34.sh); ssh box '~/m24/start-m34.sh'.\n\
         3. `drive up` starts the mac seat and gates on fleet-up (odin+frigg)."
    );
    Ok(())
}

// -------------------------------------------------------------- verify ----

/// The ceremony gate, v2-aware: the export verifies with the production
/// crate under `Production` at the EXPECTED epoch against the v2 request
/// (capability slots included), the issuer is byte-equal to the archived
/// M1.5 root, and an envelope minted under EVERY member's provisioned
/// capability secret verifies against the installed set (the functional
/// half — the 3.3 tool-verify, re-run as this run's input gate).
fn verify_cmd(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let epoch: u64 = flags.require("epoch")?.parse().context("--epoch")?;
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));

    let root_pub = artifacts.root_pub()?;
    let same_root = root_pub == std::fs::read(&m15_root)?;

    let request_path = artifacts.0.join(format!("request-epoch{epoch}.json"));
    let request: V2Request = serde_json::from_slice(
        &std::fs::read(&request_path)
            .with_context(|| format!("read {}", request_path.display()))?,
    )
    .with_context(|| format!("parse {} as a v2 request", request_path.display()))?;

    // The membership expectation is the m34 composition, not just the file:
    // epoch 4 = all six, epoch 5 = the five (stray omitted).
    let expected: std::collections::BTreeSet<&str> = match epoch {
        4 => MEMBERS.iter().copied().collect(),
        5 => epoch5_members().collect(),
        other => anyhow::bail!("m34 verifies epochs 4 and 5, not {other}"),
    };
    let requested: std::collections::BTreeSet<&str> =
        request.members.iter().map(|m| m.name.as_str()).collect();
    anyhow::ensure!(
        expected == requested,
        "request members {requested:?} != the m34 composition {expected:?}"
    );
    // The request's capability keys are the PROVISIONED ones.
    for member in &request.members {
        let provisioned = std::fs::read_to_string(artifacts.capability_pub_path(&member.name))?;
        anyhow::ensure!(
            provisioned.trim().to_lowercase() == member.capability_pubkey.to_lowercase(),
            "member {}: request capability_pubkey != the provisioned .capability.pub",
            member.name
        );
    }

    let snapshot_bytes = std::fs::read(artifacts.snapshot_path(epoch as u32))
        .with_context(|| format!("read {}", artifacts.snapshot_path(epoch as u32).display()))?;
    let out = verify_v2_parts(&root_pub, &snapshot_bytes, &request, epoch, now_secs())?;

    // The functional half: mint-and-verify under every provisioned secret.
    let set = production_set(&artifacts, &root_pub, epoch as u32)?;
    let verifier = if OMITTED == SERVING { "mac" } else { SERVING };
    let verifier_endpoint = read_id32(&artifacts, verifier)?;
    let grant = codec::encode_grant(&CapabilityGrant::SystemMetadata);
    let mut round_trips_ok = true;
    for member in &request.members {
        let seed = read_capability_seed(&artifacts, &member.name)?;
        // A member's envelope for the verifier seat; the verifier's own
        // envelopes verify against mac instead (audience != issuer keeps
        // the arm honest).
        let (audience, endpoint) = if member.name == verifier {
            ("mac", read_id32(&artifacts, "mac")?)
        } else {
            (verifier, verifier_endpoint)
        };
        let rt = envelope_round_trip(
            &set,
            &member.name,
            &seed,
            audience,
            &endpoint,
            grant.clone(),
            now_secs(),
        );
        let ok = rt.is_ok();
        round_trips_ok &= ok;
        println!(
            "member {}: envelope_round_trip={}",
            member.name,
            rt.map(|()| "ok".to_string()).unwrap_or_else(|e| e)
        );
    }

    println!("same_root_as_m15               = {same_root}");
    println!("admitted_under_production      = {}", out.admitted);
    println!("provenance_all_se              = {}", out.provenance_all_se);
    println!("cert_fields_ok                 = {}", out.cert_fields_ok);
    println!(
        "capability_slots_ok            = {}",
        out.capability_slots_ok
    );
    println!("payload_format_identity        = {}", out.payload_identity);
    println!(
        "snapshot_payload_identity      = {}",
        out.snapshot_payload_identity
    );
    println!("envelope_round_trips_ok        = {round_trips_ok}");
    for d in &out.details {
        println!("  {d}");
    }
    println!(
        "mac fingerprint (runbook recipe) = {}",
        fingerprint16(&artifacts.root_pub_path())?
    );
    if out.all_ok() && same_root && round_trips_ok {
        println!(
            "VERIFY OK — epoch-{epoch} export is Production-valid, v2-slot-complete, \
             format-identical, functionally live, and signed by the SAME M1.5 SE root"
        );
        Ok(())
    } else {
        anyhow::bail!("verify FAILED (see flags above)");
    }
}

// --------------------------------------------------------------- drive ----

fn spawn_seat(
    proxd: &Path,
    state_dir: &Path,
    log_path: &Path,
    pid_file: &str,
) -> anyhow::Result<u32> {
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let log_err = log.try_clone()?;
    let child = std::process::Command::new(proxd)
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--backend")
        .arg("memory")
        .arg("--log-level")
        .arg("info,mesh=debug")
        // The host IPC socket is uid-scoped — co-located daemons (the
        // dogfood selfhost proxd, the mac seat, the stray seat) collide on
        // ONE socket; a per-daemon XDG_RUNTIME_DIR isolates them (the
        // m15-recorded gotcha). The mesh never uses the host listener.
        .env("XDG_RUNTIME_DIR", state_dir)
        .stdout(log)
        .stderr(log_err)
        .spawn()
        .with_context(|| format!("spawn {}", proxd.display()))?;
    std::fs::write(pid_file, child.id().to_string())?;
    eprintln!(
        "proxd pid {} (state: {}; log: {}; pid file: {pid_file})",
        child.id(),
        state_dir.display(),
        log_path.display()
    );
    Ok(child.id())
}

/// Poll `log_path` until `check` passes on the parsed events (parse, never
/// substring-match — ANSI inside k=v pairs, the m13/m22 lesson).
fn await_log(
    node: &str,
    log_path: &Path,
    wait: Duration,
    what: &str,
    check: impl Fn(&[Ev]) -> Result<(), String>,
) -> anyhow::Result<()> {
    let t0 = Instant::now();
    loop {
        let content = std::fs::read_to_string(log_path).unwrap_or_default();
        let events = parse_log(node, &content);
        match check(&events) {
            Ok(()) => return Ok(()),
            Err(waiting) => {
                if t0.elapsed() > wait {
                    anyhow::bail!(
                        "{what} not reached within {}s (still awaiting: {waiting}) — see {}",
                        wait.as_secs(),
                        log_path.display()
                    );
                }
                eprintln!("[{}] {what}: awaiting {waiting}", iso_utc(now_unix()));
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }
}

/// Spawn the mac seat, then GATE on fleet-up in its log: `mesh_started`,
/// `coordinator_connected`, and presence Up for odin AND frigg (stray joins
/// later, after the epoch-4 publish).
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

    spawn_seat(&proxd, &state_dir, &log_path, &pid_file)?;

    let peer_ids: Vec<(String, String)> = ["odin", "frigg"]
        .iter()
        .map(|n| Ok((n.to_string(), read_id(&artifacts, n)?)))
        .collect::<anyhow::Result<_>>()?;
    await_log("mac", &log_path, wait, "fleet-up gate", |events| {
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
            Ok(())
        } else {
            Err(format!(
                "started={started} coordinator={coord} up_missing={ups:?}"
            ))
        }
    })?;
    stamp(
        &phases,
        "fleet_up",
        Some(
            "mac view: coordinator + odin + frigg up (the durable seats; stray joins post-publish)",
        ),
    )?;
    println!(
        "fleet up (mac view). The mac daemon KEEPS RUNNING across the drive \
         phases — stop it at collect time with `drive stop --pid-file {pid_file}`."
    );
    Ok(())
}

fn ts_ms_of(line: &str) -> Option<f64> {
    line.split_whitespace()
        .find_map(|t| t.strip_prefix("ts_unix_ms=")?.parse::<u64>().ok())
        .map(|ms| ms as f64 / 1000.0)
}

fn run_publisher(cmd: &mut std::process::Command) -> anyhow::Result<String> {
    eprintln!("[{}] $ {cmd:?}", iso_utc(now_unix()));
    let out = cmd.output().context("spawn coord-publish")?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    Ok(stdout)
}

/// Publish epoch N (4 or 5) from the Mac as the `pub` member under
/// `Production`, stamp the publisher's own timestamps. Epoch 4 additionally
/// gates on the MAC's coordinator-source install (the stray seat starts
/// only into an epoch-4 world); epoch 5 holds the teardown observation
/// window and stamps `distribution_end`.
fn drive_publish(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let epoch: u32 = flags.require("epoch")?.parse().context("--epoch")?;
    anyhow::ensure!(matches!(epoch, 4 | 5), "m34 publishes epochs 4 and 5");
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");

    stamp(&phases, &format!("publish{epoch}_window_start"), None)?;
    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("publish")
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(epoch))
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
        result.contains(&format!("publish installed epoch={epoch}")),
        "epoch-{epoch} publish did not install: {result}"
    );
    stamp_at(&phases, &format!("publish{epoch}_sent"), sent, None)?;
    stamp_at(
        &phases,
        &format!("publish{epoch}_installed"),
        ts_ms_of(&result).unwrap_or_else(now_unix),
        Some(&result),
    )?;

    if epoch == 4 {
        let mac_log = PathBuf::from(flags.require("mac-log")?);
        let wait = flags.secs("wait-secs", 240);
        await_log(
            "mac",
            &mac_log,
            wait,
            "mac epoch-4 install gate",
            |events| {
                let installed = events.iter().any(|e| {
                    e.event == "snapshot_installed"
                        && e.f("epoch") == "4"
                        && e.f("source") == "coordinator"
                });
                if installed {
                    Ok(())
                } else {
                    Err("snapshot_installed epoch=4 source=coordinator".to_string())
                }
            },
        )?;
        stamp(&phases, "epoch4_mac_installed", None)?;
        println!("epoch 4 live on mac (coordinator-source); start the stray seat next");
    } else {
        let observe = flags.secs("observe-secs", 300);
        countdown("teardown observation window", observe);
        stamp(&phases, "distribution_end", None)?;
        println!("distribution window recorded ({}s)", observe.as_secs());
    }
    Ok(())
}

/// Start the stray seat (the throwaway; epoch-3 join file) and gate on: its
/// own boot under Production, the coordinator-source epoch-4 install, its
/// presence to every durable seat, AND mac's presence view of it.
fn drive_stray(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let proxd = PathBuf::from(flags.require("proxd")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let wait = flags.secs("wait-secs", 300);

    let state_dir = fleet.join("stray/state");
    let log_path = fleet.join("logs/stray.log");
    let pid_file = format!("{}/stray.pid", fleet.display());
    spawn_seat(&proxd, &state_dir, &log_path, &pid_file)?;

    let peer_ids: Vec<(String, String)> = survivors()
        .map(|n| Ok((n.to_string(), read_id(&artifacts, n)?)))
        .collect::<anyhow::Result<_>>()?;
    await_log(OMITTED, &log_path, wait, "stray-up gate", |events| {
        let started = events
            .iter()
            .any(|e| e.event == "mesh_started" && e.f("policy") == "Production");
        let coord = events.iter().any(|e| e.event == "coordinator_connected");
        let installed = events.iter().any(|e| {
            e.event == "snapshot_installed" && e.f("epoch") == "4" && e.f("source") == "coordinator"
        });
        let ups: Vec<&str> = peer_ids
            .iter()
            .filter(|(_, id)| {
                !events.iter().any(|e| {
                    e.event == "presence_changed" && e.f("peer") == id && e.f("to") == "up"
                })
            })
            .map(|(n, _)| n.as_str())
            .collect();
        if started && coord && installed && ups.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "started={started} coordinator={coord} epoch4_installed={installed} up_missing={ups:?}"
            ))
        }
    })?;
    let stray_id = read_id(&artifacts, OMITTED)?;
    await_log("mac", &mac_log, wait, "mac sees stray", |events| {
        let up = events
            .iter()
            .any(|e| e.event == "presence_changed" && e.f("peer") == stray_id && e.f("to") == "up");
        if up {
            Ok(())
        } else {
            Err("presence up for stray".to_string())
        }
    })?;
    stamp(
        &phases,
        "stray_up",
        Some("stray: Production boot, epoch-4 coordinator install, presence to all durable seats"),
    )?;
    println!(
        "stray up. Stop it at collect time with `drive stop --pid-file {pid_file}` \
         (the epoch-5 install tears its CONNECTIONS down live before that)."
    );
    Ok(())
}

/// Capture a seat chain's (sequence, entry_hash, kind, id) list — the
/// aggregation-origin evidence. Read-only; safe against the live daemon.
fn capture_chain(db: &Path, out: &Path) -> anyhow::Result<usize> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT sequence, entry_hash, event_kind, id FROM audit_entries ORDER BY sequence",
    )?;
    let mut rows = stmt.query([])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        let seq = u64::try_from(row.get::<_, i64>(0)?)?;
        let hash: Vec<u8> = row.get(1)?;
        let kind: String = row.get(2)?;
        let id: String = row.get(3)?;
        entries.push(serde_json::json!({
            "seq": seq, "hash": hex_encode(&hash), "kind": kind, "id": id,
        }));
    }
    std::fs::write(out, serde_json::to_vec_pretty(&entries)?)?;
    println!(
        "chain capture: {} entries -> {}",
        entries.len(),
        out.display()
    );
    Ok(entries.len())
}

fn run_test_client(bin: &str, state_dir: &Path, args: &[&str], out: &Path) -> anyhow::Result<()> {
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("--state-dir").arg(state_dir).args(args);
    eprintln!("[{}] $ {cmd:?}", iso_utc(now_unix()));
    let output = cmd.output().with_context(|| format!("spawn {bin}"))?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    anyhow::ensure!(
        output.status.success(),
        "test-client {:?} failed ({}): {}",
        args,
        output.status,
        String::from_utf8_lossy(&output.stdout)
    );
    std::fs::write(out, &output.stdout)?;
    println!("-> {}", out.display());
    Ok(())
}

/// The positive arm: the tag-96 cross-node reads (mac → odin, mac → frigg)
/// plus the LOCAL tag-13 read (the same-grant criterion's local leg), with
/// the mac chain captured immediately before and after — the
/// `aggregation_origin_never_hashed` evidence.
fn drive_reads(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let client = flags.get_or("test-client", "../../target/debug/proxenos-test-client");

    let db = state_dir.join("state.db");
    capture_chain(&db, &fleet.join("chains/mac-before.json"))?;

    for peer in ["odin", "frigg"] {
        run_test_client(
            &client,
            &state_dir,
            &[
                "peer",
                "audit",
                "--device",
                peer,
                "--limit",
                "100",
                "--kind",
                "mesh.snapshot_installed",
            ],
            &fleet.join(format!("reads/{peer}.json")),
        )?;
    }
    // The local leg: the SAME wire shapes under the SAME SystemMetadata
    // local gate the peer arm's envelope wraps.
    run_test_client(
        &client,
        &state_dir,
        &["query-audit", "--limit", "50"],
        &fleet.join("reads/local.json"),
    )?;

    capture_chain(&db, &fleet.join("chains/mac-after.json"))?;
    stamp(
        &phases,
        "reads_done",
        Some("tag-96 reads: odin + frigg origin-tagged; local tag-13 read; chains captured"),
    )?;
    Ok(())
}

// ------------------------------------------------------- the raw arms ----

#[derive(serde::Serialize)]
struct ArmOutcome {
    arm: String,
    issuer: String,
    audience: String,
    presented_to: String,
    expected: String,
    got: String,
    pass: bool,
}

fn mint_arm_envelope(
    artifacts: &ArtifactsDir,
    issuer: &str,
    audience: &str,
    grant: Vec<u8>,
    issued: u64,
    expires: u64,
) -> anyhow::Result<CapabilityEnvelope> {
    let seed = read_capability_seed(artifacts, issuer)?;
    mint_envelope(
        &CapabilityKey::from_seed(&seed),
        CapabilityEnvelopePayload {
            format_version: 0, // stamped by mint
            grant_payload: grant,
            issuer_device_uuid: issuer.to_string(),
            audience_device_uuid: audience.to_string(),
            issued_at_unix: issued,
            expires_at_unix: expires,
            on_behalf_of_session: fresh_on_behalf_of(),
        },
    )
    .map_err(|e| anyhow::anyhow!("mint refused: {}", e.reason()))
}

fn query_op() -> stoa_request::Op {
    stoa_request::Op::QueryAudit(proxenos_proto::ipc::QueryAuditLogRequest {
        since_sequence: Some(0),
        limit: 10,
        event_kind_filter: "mesh.snapshot_installed".to_string(),
    })
}

async fn present(conn: &Arc<dyn MeshConn>, envelope: CapabilityEnvelope) -> anyhow::Result<String> {
    let mut stream = conn
        .open_stream()
        .await
        .map_err(|e| anyhow::anyhow!("open a2a stream: {e}"))?;
    let frame = StoaRequest {
        envelope: Some(envelope),
        op: Some(query_op()),
    };
    write_frame(&mut stream, &frame)
        .await
        .map_err(|e| anyhow::anyhow!("write a2a request: {e}"))?;
    let response: StoaResponse = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
        .await
        .map_err(|_| anyhow::anyhow!("a2a response timed out"))?
        .map_err(|e| anyhow::anyhow!("read a2a response: {e}"))?;
    Ok(match response.body {
        Some(stoa_response::Body::Refused(r)) => format!("refused:{}", r.reason),
        Some(stoa_response::Body::QueryAudit(r)) => format!(
            "served:origin={}:entries={}",
            r.origin_device_uuid,
            r.response.map(|resp| resp.entries.len()).unwrap_or(0)
        ),
        // byzantion/4.2 grew the a2a response oneof with query_pools; this
        // closed m34 arm only presents query_audit, so a query_pools reply is
        // a protocol surprise. Kept exhaustive so the spike workspace builds.
        Some(stoa_response::Body::QueryPools(_)) => "protocol:unexpected-query-pools".to_string(),
        None => "protocol:missing-body".to_string(),
    })
}

/// Dial the serving seat on `proxenos/a2a/1` as the PRESENTER (a member
/// every epoch that never runs a daemon) under the stage-N admission set,
/// run the given presentations as sequential streams on one connection.
async fn run_arm_presentations(
    artifacts: &ArtifactsDir,
    relay: &str,
    stage: u32,
    presentations: Vec<(String, String, String, CapabilityEnvelope)>, // (arm, issuer, audience, env)
) -> anyhow::Result<Vec<ArmOutcome>> {
    let root_pub = artifacts.root_pub()?;
    let set = production_set(artifacts, &root_pub, stage)?;
    let relay_mode = iroh::RelayMode::Custom(
        iroh::RelayMap::try_from_iter([relay])
            .map_err(|e| anyhow::anyhow!("--relay-url {relay}: {e}"))?,
    );
    let transport = IrohTransport::bind(
        artifacts.secret(PRESENTER)?,
        vec![STOA_ALPN.to_vec()],
        relay_mode,
        AdmissionHook::new(Arc::new(RwLock::new(set))),
        /* loopback_only= */ false,
        None,
    )
    .await
    .map_err(|e| anyhow::anyhow!("bind the presenter endpoint: {e}"))?
    .0;
    let serving_id = read_id32(artifacts, SERVING)?;
    let conn: Arc<dyn MeshConn> = tokio::time::timeout(
            PATIENCE,
            transport.dial_with_relay(serving_id, relay, &[], STOA_ALPN),
        )
        .await
        .map_err(|_| anyhow::anyhow!("a2a dial to {SERVING} timed out"))?
        .map_err(|e| anyhow::anyhow!("a2a dial to {SERVING}: {e}"))?.into_conn_for_test();

    let mut outcomes = Vec::new();
    for (arm, issuer, audience, envelope) in presentations {
        let expected = match arm.as_str() {
            "audience_mismatch" => "refused:audience_mismatch".to_string(),
            "expired" => "refused:expired".to_string(),
            "insufficient_grant" => "refused:insufficient_grant".to_string(),
            "revoked_issuer_pre" => format!("served:origin={SERVING}"),
            "revoked_issuer_post" => "refused:unknown_issuer".to_string(),
            other => anyhow::bail!("unknown arm {other}"),
        };
        let got = present(&conn, envelope).await?;
        let pass = got.starts_with(&expected);
        println!("arm {arm}: expected {expected}* got {got} pass={pass}");
        outcomes.push(ArmOutcome {
            arm,
            issuer,
            audience,
            presented_to: SERVING.to_string(),
            expected,
            got,
            pass,
        });
    }
    conn.close(CLOSE_SHUTDOWN, b"m34-arms-done");
    Ok(outcomes)
}

fn write_outcomes(path: &Path, outcomes: &[ArmOutcome]) -> anyhow::Result<()> {
    std::fs::write(path, serde_json::to_vec_pretty(outcomes)?)?;
    anyhow::ensure!(
        outcomes.iter().all(|o| o.pass),
        "an arm produced the WRONG outcome — see {}",
        path.display()
    );
    Ok(())
}

/// The pre-epoch-5 raw arms: audience-mismatch (minted for odin, presented
/// to frigg), expired (a past window), insufficient-grant (TaskManage — the
/// same-grant criterion's probe), and the stray-issuer POSITIVE (the
/// revoked-issuer arm's "verified BEFORE epoch 5" half).
fn drive_arms(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", DEFAULT_RELAY);

    let now = now_secs();
    let grant = codec::encode_grant(&CapabilityGrant::SystemMetadata);
    let weaker = codec::encode_grant(&CapabilityGrant::TaskManage);
    let presentations = vec![
        (
            "audience_mismatch".to_string(),
            "mac".to_string(),
            DECOY.to_string(),
            mint_arm_envelope(
                &artifacts,
                "mac",
                DECOY,
                grant.clone(),
                now - 60,
                now + 3600,
            )?,
        ),
        (
            "expired".to_string(),
            "mac".to_string(),
            SERVING.to_string(),
            mint_arm_envelope(
                &artifacts,
                "mac",
                SERVING,
                grant.clone(),
                now - 7200,
                now - 3600,
            )?,
        ),
        (
            "insufficient_grant".to_string(),
            "mac".to_string(),
            SERVING.to_string(),
            mint_arm_envelope(&artifacts, "mac", SERVING, weaker, now - 60, now + 3600)?,
        ),
        (
            "revoked_issuer_pre".to_string(),
            OMITTED.to_string(),
            SERVING.to_string(),
            mint_arm_envelope(&artifacts, OMITTED, SERVING, grant, now - 60, now + 3600)?,
        ),
    ];
    let rt = tokio::runtime::Runtime::new()?;
    let outcomes = rt.block_on(run_arm_presentations(&artifacts, &relay, 4, presentations))?;
    write_outcomes(&fleet.join("arms/pre-epoch5.json"), &outcomes)?;
    stamp(
        &phases,
        "arms_pre_epoch5",
        Some("mismatch/expired/insufficient refused; stray-issuer envelope SERVED (epoch-4 world)"),
    )?;
    Ok(())
}

/// The post-epoch-5 half of the revoked-issuer arm: a FRESH stray-issued
/// envelope (same issuer, valid window) now refuses `unknown_issuer` on the
/// same serving seat — clause (v) riding the epoch-5 install.
fn drive_revoked(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", DEFAULT_RELAY);

    let now = now_secs();
    let grant = codec::encode_grant(&CapabilityGrant::SystemMetadata);
    let presentations = vec![(
        "revoked_issuer_post".to_string(),
        OMITTED.to_string(),
        SERVING.to_string(),
        mint_arm_envelope(&artifacts, OMITTED, SERVING, grant, now - 60, now + 3600)?,
    )];
    let rt = tokio::runtime::Runtime::new()?;
    let outcomes = rt.block_on(run_arm_presentations(&artifacts, &relay, 5, presentations))?;
    write_outcomes(&fleet.join("arms/post-epoch5.json"), &outcomes)?;
    stamp(
        &phases,
        "arms_post_epoch5",
        Some("the SAME stray issuer refused unknown_issuer under the epoch-5 set"),
    )?;
    Ok(())
}

/// The agora boot-file refresh (deployment-authored; the graduated posture
/// allows it — never a policy change): the operator-composed `--restart-cmd`
/// installs `snapshot-5.bin` as the boot file and restarts agora; the probe
/// claims epoch 4 and must be served epoch 5 verified under `Production`.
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
    countdown("agora boot (epoch-5 boot file)", wait);

    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("fetch")
            .arg("--claim-epoch")
            .arg("4")
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(5))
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
        result.contains("fetch newer epoch=5 verified=true"),
        "the boot-file refresh probe did not see epoch 5 after the restart: {result}"
    );
    stamp(&phases, "graduation_probe", Some(&result))?;
    println!("boot-file refresh recorded: {result}");
    Ok(())
}

fn drive_stop(flags: &Flags) -> anyhow::Result<()> {
    let pid_file = flags.require("pid-file")?;
    let pid = std::fs::read_to_string(pid_file)?.trim().to_string();
    let _ = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(&pid)
        .status();
    println!("SIGTERM sent (pid {pid})");
    Ok(())
}

// ----------------------------------------------------------- aggregate ----

/// One seat's mesh.* chain rows, decoded (the offline evidence reader).
#[derive(Default)]
struct SeatChain {
    served: Vec<(audit_proto::MeshA2aServedPayload, bool)>, // (payload, actors_all_none)
    requested: Vec<(audit_proto::MeshA2aRequestedPayload, bool)>, // (payload, actors_real)
    denied: Vec<audit_proto::MeshEnvelopeDeniedPayload>,
    installed: Vec<audit_proto::MeshSnapshotInstalledPayload>,
    rejected: usize,
}

fn read_seat_chain(db: &Path) -> anyhow::Result<SeatChain> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT event_kind, payload, actor_user, actor_session FROM audit_entries \
         WHERE event_kind LIKE 'mesh.%' ORDER BY sequence",
    )?;
    let mut out = SeatChain::default();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let payload: Vec<u8> = row.get(1)?;
        let actor_user: Option<String> = row.get(2)?;
        let actor_session: Option<String> = row.get(3)?;
        match kind.as_str() {
            "mesh.a2a_served" => out.served.push((
                audit_proto::MeshA2aServedPayload::decode(payload.as_slice())?,
                actor_user.is_none() && actor_session.is_none(),
            )),
            "mesh.a2a_requested" => out.requested.push((
                audit_proto::MeshA2aRequestedPayload::decode(payload.as_slice())?,
                actor_user.is_some() && actor_session.is_some(),
            )),
            "mesh.envelope_denied" => {
                out.denied
                    .push(audit_proto::MeshEnvelopeDeniedPayload::decode(
                        payload.as_slice(),
                    )?)
            }
            "mesh.snapshot_installed" => {
                out.installed
                    .push(audit_proto::MeshSnapshotInstalledPayload::decode(
                        payload.as_slice(),
                    )?)
            }
            "mesh.snapshot_rejected" => out.rejected += 1,
            "mesh.peer_removed" => {}
            other => anyhow::bail!("unregistered mesh.* kind in the chain: {other}"),
        }
    }
    Ok(out)
}

fn json_file(path: &Path) -> anyhow::Result<serde_json::Value> {
    serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("read {}", path.display()))?,
    )
    .with_context(|| format!("parse {}", path.display()))
}

/// An arm outcome file's pass flag for the named arm.
fn arm_pass(outcomes: &serde_json::Value, arm: &str) -> bool {
    outcomes
        .as_array()
        .into_iter()
        .flatten()
        .any(|o| o["arm"] == arm && o["pass"] == true)
}

#[allow(clippy::too_many_lines)]
fn aggregate(flags: &Flags) -> anyhow::Result<()> {
    let logs_dir = PathBuf::from(flags.require("logs")?);
    let phases_path = PathBuf::from(flags.require("phases")?);
    let marks = load_marks(&phases_path)?;
    let notes = load_mark_notes(&phases_path)?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let collected = PathBuf::from(flags.require("collected")?);
    let chains_dir = PathBuf::from(flags.require("chains")?);
    let reads_dir = PathBuf::from(flags.require("reads")?);
    let arms_dir = PathBuf::from(flags.require("arms")?);
    let journal = std::fs::read_to_string(flags.require("agora-journal")?)?;
    let relay_events =
        parse_relay_events(&std::fs::read_to_string(flags.require("relay-events")?)?);
    let agora_config = std::fs::read_to_string(flags.require("agora-config")?)?;
    let m15_root = std::fs::read(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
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
    ids.insert(PRESENTER.to_string(), read_id(&artifacts, PRESENTER)?);
    events.extend(parse_log("fsn1", &journal));
    let stray_id = ids[OMITTED].clone();
    let root_pub = artifacts.root_pub()?;

    let publish4_sent = marks.get("publish4_sent")?;
    let publish5_sent = marks.get("publish5_sent")?;
    let distribution_end = marks.get("distribution_end")?;
    let graduation_boot = marks.get("graduation_boot")?;

    let mut r = Results::new("M3.4");
    r.note(
        "policy per run: Production — verifier_policy ABSENT from every seat [mesh] table AND \
         the agora config; the durable SE root (fsn1 graduated at byzantion/2.4) serves both \
         publishes"
            .to_string(),
    );
    r.note(format!(
        "hardware named: the phone root = {} · mac (Apple Silicon, home LAN) · odin + frigg \
         (x86_64 Linux, same LAN) · stray = a SECOND proxd CO-LOCATED on the Mac (own state \
         dir, isolated XDG_RUNTIME_DIR — seats are daemon-scoped, not host-scoped) · agora on \
         fsn1 (Hetzner cx23); epoch-5 omitted member: {OMITTED}",
        flags
            .get("hardware")
            .unwrap_or("(not named — see criteria)")
    ));
    r.note(format!(
        "attribution posture: durable-seat snapshot files = the epoch-2 join file, stray's = \
         the epoch-3 join file, all untouched end-to-end; snapshot_poll_secs={POLL_SECS} (LONG \
         — a <{PUSH_LATENCY_BOUND_SECS:.0}s install is push-delivered); derived dialing; ANY \
         seat-side rejection is run-invalidating"
    ));
    r.note(format!(
        "raw-arm posture: presenting endpoint = {PRESENTER} (a member every epoch, never a \
         daemon — the hermetic suite's live-member-presenter shape); the presenting endpoint \
         is a clause-4 audit datum, never an enforcement input; envelopes wrap the PRODUCTION \
         grant encoding (proxenos-capabilities codec)"
    ));
    r.note(
        "keyless-issuer arm: HERMETIC-ONLY by design (named descope) — ceremony request v2 \
         requires a capability key per member, so a keyless cert is unrepresentable on the \
         live path; the negative proof is the byzantion/3.2 mesh-lane matrix \
         (issuer_has_no_capability_key)"
            .to_string(),
    );
    r.note(
        "epoch numbering: the phone baseline was 3 (set at byzantion/2.4); epoch 4 signed at \
         byzantion/3.3 on the normal diff path (keys added, zero membership change — \
         fingerprint compared at its ceremony); epoch 5 signed THIS run (-stray shown)"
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
        ("ceremony5_signed", "the epoch-5 ceremony"),
        ("fingerprint_epoch5", "fingerprint comparison (epoch 5)"),
        ("replay_refused", "the epoch-4 replay refusal"),
    ] {
        if let Some(n) = notes.get(mark) {
            r.note(format!("{label}: {n}"));
        }
    }

    // --- 1. same_root_as_m15: byte-equal root; BOTH ceremony exports verify
    // under Production against THAT root at their claimed epochs; the
    // epoch-5 fingerprint mark matches the recomputation AND the M1.5
    // constant.
    let now = now_secs();
    let root_equal = root_pub == m15_root;
    let epoch_of = |stage: u32| -> Option<u64> {
        let snap = load_signed_snapshot(&artifacts.snapshot_path(stage)).ok()?;
        AuthorizedSet::from_snapshot(&snap, &m15_root, now, VerifierPolicy::Production)
            .ok()
            .map(|s| s.epoch())
    };
    let snap4_epoch = epoch_of(4);
    let snap5_epoch = epoch_of(5);
    let computed_fp = fingerprint16(&artifacts.root_pub_path())?;
    let fp_note = notes.get("fingerprint_epoch5").cloned().unwrap_or_default();
    let fp_phone = note_field(&fp_note, "phone");
    let fp_mac = note_field(&fp_note, "mac");
    let fp_ok = !fp_phone.is_empty()
        && fp_phone == fp_mac
        && fp_mac == computed_fp
        && computed_fp == M15_FINGERPRINT;
    r.assert_true(
        "M3.4.same_root_as_m15",
        root_equal && snap4_epoch == Some(4) && snap5_epoch == Some(5) && fp_ok,
    );
    r.record(
        "M3.4.same_root_detail",
        serde_json::json!({
            "root_pub_byte_equal": root_equal,
            "snapshot4_production_epoch_under_m15_root": snap4_epoch,
            "snapshot5_production_epoch_under_m15_root": snap5_epoch,
            "fingerprint": {"phone": fp_phone, "mac": fp_mac, "recomputed": computed_fp,
                             "m15_constant": M15_FINGERPRINT},
        }),
    );

    // --- 2. epoch4_distributed: every seat (the throwaway included)
    // installs epoch 4 source=coordinator; zero consumer file touches
    // (durable seats hold the epoch-2 join bytes, stray the epoch-3 join
    // bytes); file-source installs are boot-only at the join epoch; zero
    // seat-side rejections anywhere.
    let join2 = std::fs::read(artifacts.snapshot_path(2))?;
    let join3 = std::fs::read(artifacts.snapshot_path(3))?;
    let mut distributed = true;
    let mut latencies = serde_json::Map::new();
    let mut detail = serde_json::Map::new();
    let mut rejections = 0usize;
    for node in NODES {
        let install = events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "snapshot_installed"
                    && e.f("epoch") == "4"
                    && e.f("source") == "coordinator"
                    && e.ts >= publish4_sent - 5.0
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp);
        distributed &= install.is_some();
        if let Some(ts) = install {
            latencies.insert(
                node.to_string(),
                serde_json::json!(((ts - publish4_sent) * 1000.0).round() / 1000.0),
            );
        }
        let (join, join_epoch) = if node == OMITTED {
            (&join3, "3")
        } else {
            (&join2, "2")
        };
        let file_path = collected.join(node).join("mesh").join("snapshot.bin");
        let untouched = std::fs::read(&file_path)
            .map(|b| &b == join)
            .unwrap_or(false);
        distributed &= untouched;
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
        let boot_only = file_installs.len() == starts
            && file_installs.iter().all(|e| e.f("epoch") == join_epoch);
        distributed &= boot_only;
        rejections += events
            .iter()
            .filter(|e| {
                e.node == node
                    && (e.event == "snapshot_rejected" || e.event == "snapshot_rollback_refused")
            })
            .count();
        detail.insert(
            node.to_string(),
            serde_json::json!({
                "coordinator_install_epoch4": install.is_some(),
                "join_file_unchanged": untouched,
                "file_installs_boot_only_at_join_epoch": boot_only,
            }),
        );
    }
    distributed &= rejections == 0;
    r.assert_true("M3.4.epoch4_distributed", distributed);
    detail.insert("seat_rejections".into(), serde_json::json!(rejections));
    detail.insert(
        "push_latency_s".into(),
        serde_json::json!({"per_seat": latencies, "push_bound_s": PUSH_LATENCY_BOUND_SECS,
                            "poll_s": POLL_SECS}),
    );
    r.record("M3.4.epoch4_detail", serde_json::Value::Object(detail));

    // --- 3. production_policy_named: every mesh_started (all four seats)
    // names Production; every agora boot line names Production; the
    // verifier_policy KEY is absent from every collected config.
    let started: Vec<&Ev> = events
        .iter()
        .filter(|e| e.event == "mesh_started")
        .collect();
    let seats_started = NODES.iter().all(|n| started.iter().any(|e| e.node == *n));
    let all_named = started.iter().all(|e| e.f("policy") == "Production");
    let agora_boot_lines: Vec<String> = journal
        .lines()
        .map(strip_ansi)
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
        "M3.4.production_policy_named",
        seats_started && all_named && agora_named && configs_clean,
    );
    r.record(
        "M3.4.production_policy_detail",
        serde_json::json!({
            "seats_started": seats_started,
            "all_mesh_started_production": all_named,
            "agora_boot_lines": agora_boot_lines.len(),
            "agora_boots_all_production": agora_named,
            "verifier_policy_key_absent_everywhere": configs_clean,
        }),
    );

    // --- 4. cross_node_audit_read: both tag-96 reads succeeded and are
    // origin-tagged top-level AND per entry.
    let mut reads_ok = true;
    let mut foreign_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut read_detail = serde_json::Map::new();
    for peer in ["odin", "frigg"] {
        let v = json_file(&reads_dir.join(format!("{peer}.json")))?;
        let origin_ok = v["origin_device_uuid"] == *peer;
        let entries = v["entries"].as_array().cloned().unwrap_or_default();
        let tagged =
            !entries.is_empty() && entries.iter().all(|e| e["origin_device_uuid"] == *peer);
        for e in &entries {
            if let Some(id) = e["id"].as_str() {
                foreign_ids.insert(id.to_string());
            }
        }
        reads_ok &= origin_ok && tagged;
        read_detail.insert(
            peer.to_string(),
            serde_json::json!({"origin_tagged": origin_ok, "entries": entries.len(),
                                "every_entry_tagged": tagged}),
        );
    }
    r.assert_true("M3.4.cross_node_audit_read", reads_ok);
    r.record(
        "M3.4.cross_node_read_detail",
        serde_json::Value::Object(read_detail),
    );

    // The serving/issuing chains (collected post-run).
    let odin_chain = read_seat_chain(&collected.join("odin").join("state.db"))?;
    let frigg_chain = read_seat_chain(&collected.join("frigg").join("state.db"))?;
    let mac_chain = read_seat_chain(&collected.join("mac").join("state.db"))?;
    let pre_arms = json_file(&arms_dir.join("pre-epoch5.json"))?;
    let post_arms = json_file(&arms_dir.join("post-epoch5.json"))?;

    // --- 5. same_grant_as_local_gate: the local tag-13 read succeeded (the
    // SystemMetadata local gate), the SystemMetadata-wrapped envelopes
    // SERVED (criterion 4 + the serving rows below), and the
    // TaskManage-wrapped probe refused insufficient_grant on the serving
    // seat's chain — the gate demands exactly the grant the local arm names.
    let local_read = json_file(&reads_dir.join("local.json"))?;
    let local_ok = local_read.as_array().is_some_and(|a| !a.is_empty());
    let probe_refused = arm_pass(&pre_arms, "insufficient_grant")
        && frigg_chain
            .denied
            .iter()
            .any(|d| d.reason == "insufficient_grant" && d.issuer_device_uuid == "mac");
    r.assert_true(
        "M3.4.same_grant_as_local_gate",
        local_ok && reads_ok && probe_refused,
    );
    r.record(
        "M3.4.same_grant_detail",
        serde_json::json!({
            "local_tag13_read_entries": local_read.as_array().map(Vec::len),
            "systemmetadata_wrapped_served": reads_ok,
            "taskmanage_probe_refused_insufficient_grant": probe_refused,
        }),
    );

    // --- 6. fleetpeer_attribution_on_chain: the serving chains carry
    // mesh.a2a_served with the issuer's device UUID + endpoint + a real
    // on_behalf_of session and all-None actor columns; mac's chain carries
    // mesh.a2a_requested with REAL actors for both audiences.
    let mac_id = ids["mac"].clone();
    let serving_ok = |chain: &SeatChain| {
        chain.served.iter().any(|(p, actors_none)| {
            p.issuer_device_uuid == "mac"
                && p.issuer_endpoint_id == mac_id
                && is_uuid(&p.on_behalf_of_session)
                && p.op == "query_audit"
                && p.entries_returned > 0
                && *actors_none
        })
    };
    let requested_ok = ["odin", "frigg"].iter().all(|peer| {
        mac_chain
            .requested
            .iter()
            .any(|(p, real)| p.audience_device_uuid == *peer && p.op == "query_audit" && *real)
    });
    r.assert_true(
        "M3.4.fleetpeer_attribution_on_chain",
        serving_ok(&odin_chain) && serving_ok(&frigg_chain) && requested_ok,
    );
    r.record(
        "M3.4.attribution_detail",
        serde_json::json!({
            "odin_served_rows": odin_chain.served.len(),
            "frigg_served_rows": frigg_chain.served.len(),
            "mac_requested_rows": mac_chain.requested.len(),
            "mac_requested_real_actors_both_audiences": requested_ok,
        }),
    );

    // --- 7. aggregation_origin_never_hashed: the before-capture is a
    // byte-identical PREFIX of the after-capture (append-only, existing
    // hashes untouched), and NOTHING foreign was appended — no
    // mesh.a2a_served kind, no entry id from the peers' returned sets.
    let before = json_file(&chains_dir.join("mac-before.json"))?;
    let after = json_file(&chains_dir.join("mac-after.json"))?;
    let before = before.as_array().cloned().unwrap_or_default();
    let after = after.as_array().cloned().unwrap_or_default();
    let prefix_ok = before.len() <= after.len() && after[..before.len()] == before[..];
    let appended = &after[before.len()..];
    let appended_clean = appended.iter().all(|e| {
        e["kind"] != "mesh.a2a_served"
            && e["id"].as_str().is_none_or(|id| !foreign_ids.contains(id))
    });
    r.assert_true(
        "M3.4.aggregation_origin_never_hashed",
        prefix_ok && appended_clean && !before.is_empty(),
    );
    r.record(
        "M3.4.aggregation_detail",
        serde_json::json!({
            "chain_len_before": before.len(),
            "chain_len_after": after.len(),
            "before_is_byte_identical_prefix": prefix_ok,
            "appended_kinds": appended.iter().map(|e| e["kind"].clone()).collect::<Vec<_>>(),
            "foreign_entry_ids_returned": foreign_ids.len(),
            "no_foreign_append": appended_clean,
        }),
    );

    // --- 8/9. audience_mismatch_refused / expired_refused: the raw arm's
    // outcome AND the serving seat's mesh.envelope_denied with the named
    // reason + the presenter's endpoint as the observed presenting id.
    let pub_id = ids[PRESENTER].clone();
    for (criterion, arm, reason) in [
        (
            "M3.4.audience_mismatch_refused",
            "audience_mismatch",
            "audience_mismatch",
        ),
        ("M3.4.expired_refused", "expired", "expired"),
    ] {
        let denied_on_chain = frigg_chain.denied.iter().any(|d| {
            d.reason == reason
                && d.presenting_endpoint_id == pub_id
                && d.issuer_device_uuid == "mac"
        });
        r.assert_true(criterion, arm_pass(&pre_arms, arm) && denied_on_chain);
    }

    // --- 10. revoked_issuer_refused: the stray-issued envelope SERVED
    // before epoch 5 (outcome + the serving chain's a2a_served row), the
    // SAME issuer refused unknown_issuer after the install (outcome + the
    // denial row), AND the sweep half — every survivor tears its stray
    // conn(s) down reason=revoked, the cut reaches stray, its redials
    // refuse code=1, no survivor re-registers it, real observation span.
    let pre_served = arm_pass(&pre_arms, "revoked_issuer_pre")
        && frigg_chain
            .served
            .iter()
            .any(|(p, _)| p.issuer_device_uuid == OMITTED);
    let post_refused = arm_pass(&post_arms, "revoked_issuer_post")
        && frigg_chain
            .denied
            .iter()
            .any(|d| d.reason == "unknown_issuer" && d.issuer_device_uuid == OMITTED);
    let mut torn = true;
    let mut teardown_ts = serde_json::Map::new();
    let mut last_teardown = f64::NEG_INFINITY;
    for node in survivors() {
        let t = events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "conn_closed"
                    && e.f("peer") == stray_id
                    && e.f("reason") == "revoked"
                    && e.ts >= publish5_sent - 5.0
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp);
        match t {
            Some(ts) => {
                last_teardown = last_teardown.max(ts);
                teardown_ts.insert(
                    node.to_string(),
                    serde_json::json!(((ts - publish5_sent) * 1000.0).round() / 1000.0),
                );
            }
            None => torn = false,
        }
    }
    let stray_cut = events
        .iter()
        .filter(|e| {
            e.node == OMITTED
                && e.event == "presence_changed"
                && e.f("to") == "gone"
                && e.ts >= publish5_sent - 5.0
        })
        .map(|e| e.ts)
        .min_by(f64::total_cmp);
    let refused_dials = stray_cut.map_or(0, |cut| {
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
                && e.f("peer") == stray_id
                && e.ts > last_teardown
        })
    });
    let relay_cut = relay_events.iter().any(|e| {
        e.event == "revocation_disconnect"
            && e.endpoint_id == stray_id
            && e.ts >= publish5_sent - 5.0
            && e.ts <= distribution_end
    });
    let span_ok = stray_cut.is_some_and(|cut| distribution_end - cut >= 2.0 * POLL_SECS as f64);
    r.assert_true(
        "M3.4.revoked_issuer_refused",
        pre_served
            && post_refused
            && torn
            && stray_cut.is_some()
            && refused_dials >= 1
            && !survivor_reregistered
            && relay_cut
            && span_ok,
    );
    r.record(
        "M3.4.revoked_issuer_detail",
        serde_json::json!({
            "pre_epoch5_served_on_chain": pre_served,
            "post_epoch5_unknown_issuer_on_chain": post_refused,
            "survivor_teardown_latency_s": teardown_ts,
            "stray_cut_observed": stray_cut.is_some(),
            "observation_span_s": stray_cut.map(|c| (distribution_end - c).round()),
            "admission_code1_refusals_on_stray": refused_dials,
            "survivor_reregistered": survivor_reregistered,
            "relay_revocation_disconnect": relay_cut,
        }),
    );

    // --- 11. phone_monotonic_guard_held: the byte-identical epoch-4
    // request's re-import refused on-device naming epoch 4, and the epoch-5
    // export signs EXACTLY last_signed + 1 (= 5, checked at criterion 1).
    let replay_note = notes.get("replay_refused").cloned().unwrap_or_default();
    r.assert_true(
        "M3.4.phone_monotonic_guard_held",
        (replay_note.contains("alreadySigned(epoch: 4)")
            || replay_note.contains("already signed as epoch 4"))
            && snap5_epoch == Some(5),
    );
    r.record("M3.4.replay_refusal_text", serde_json::json!(replay_note));

    // Findings (recorded, non-gating): the boot-file refresh held; the
    // stray world's final state; the agora pushes; the denial inventory.
    let grad_boot_line = journal.lines().any(|l| {
        let l = strip_ansi(l);
        l.contains("membership boot state loaded")
            && l.contains("epoch=5")
            && l.contains("Production")
            && parse_ts(l.split_whitespace().next().unwrap_or(""))
                .is_some_and(|ts| ts >= graduation_boot - 10.0)
    });
    let probe_ok = notes
        .get("graduation_probe")
        .is_some_and(|n| n.contains("fetch newer epoch=5 verified=true"));
    r.record(
        "M3.4.agora_bootfile_refresh_detail",
        serde_json::json!({
            "post_restart_boot_epoch5_production": grad_boot_line,
            "probe_served_epoch5_verified": probe_ok,
            "probe_note": notes.get("graduation_probe"),
            "boot_epochs_in_journal": boot_loads(&journal).iter().map(|(_, e)| *e).collect::<Vec<_>>(),
        }),
    );
    let stray_final_epoch = events
        .iter()
        .rfind(|e| e.node == OMITTED && e.event == "snapshot_installed")
        .map(|e| e.f("epoch").to_string());
    r.record(
        "M3.4.stray_final_epoch",
        serde_json::json!(stray_final_epoch),
    );
    for epoch in ["4", "5"] {
        let notify = events
            .iter()
            .find(|e| e.node == "fsn1" && e.event == "notify_pushed" && e.f("epoch") == epoch);
        r.record(
            &format!("M3.4.agora_notify_pushed_epoch{epoch}"),
            serde_json::json!(notify.map(|e| e.f("peers").to_string())),
        );
    }
    r.record(
        "M3.4.envelope_denied_inventory",
        serde_json::json!({
            "frigg": frigg_chain.denied.iter().map(|d| d.reason.clone()).collect::<Vec<_>>(),
            "odin": odin_chain.denied.iter().map(|d| d.reason.clone()).collect::<Vec<_>>(),
            "chain_rejections": odin_chain.rejected + frigg_chain.rejected + mac_chain.rejected,
        }),
    );
    r.record(
        "M3.4.arms_outcomes",
        serde_json::json!({"pre": pre_arms, "post": post_arms}),
    );
    if let Some(hw) = flags.get("hardware") {
        r.record("M3.4.hardware", serde_json::json!(hw));
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args.split_first().ok_or_else(|| {
        anyhow::anyhow!("usage: m34 <prep|verify|phase|drive|aggregate> [--flags]")
    })?;
    match sub.as_str() {
        "prep" => prep(&Flags::parse(rest)?),
        "verify" => verify_cmd(&Flags::parse(rest)?),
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
                anyhow::anyhow!(
                    "usage: m34 drive <up|publish|stray|reads|arms|revoked|graduate|stop> [--flags]"
                )
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "publish" => drive_publish(&flags),
                "stray" => drive_stray(&flags),
                "reads" => drive_reads(&flags),
                "arms" => drive_arms(&flags),
                "revoked" => drive_revoked(&flags),
                "graduate" => drive_graduate(&flags),
                "stop" => drive_stop(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
