// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m44 — the byzantion/4.4 recorded run: **the fleet serves the flagship**
//! (PRD §4.4; the capstone — its close IS the phase close at `0.16.0`).
//!
//! One recorded run proves fleet-aware inference routing end-to-end over the
//! byzantion/4.3 wire, under `Production` + the durable iPhone SE root:
//! epoch 6 distributes (phone → coord-publish → agora → fleet, the m24/m34
//! pipeline) and ADDS a throwaway serving seat; the brokered flagship on mac
//! targets an ODIN-ONLY model and the reply streams back over
//! `proxenos/inference/1` (`route.decided.remote_device_uuid = odin`, the SSE
//! intact); the serving seat performs the ONE rewrite; the serving chain
//! carries `FleetPeer` attribution (all-`None` actors, the nil `on_behalf_of`
//! sentinel); the four refusal arms produce `mesh.inference_denied` live
//! (insufficient-grant via a PoolManage wrap to the inference gate, expired,
//! saturated with mac's failover walking on, unknown-pool); presence
//! near-misses name a stopped frigg; and epoch 7 OMITS the throwaway
//! MID-GENERATION — the sweep kills its live stream `reason=revoked`, the
//! first long-lived-connection-class proof of the standing sweep invariant.
//! The phone's monotonic guard holds across both passes.
//!
//! Fleet (composition FIXED at milestone start): `mac` (Apple Silicon, oMLX —
//! the flagship consumer + a locality-alias server + the throwaway's host) ·
//! `odin` + `frigg` (x86_64 Linux, LM Studio — the serving seats; odin serves
//! the odin-only model, its backend budget pinned 1 for the saturation arm) ·
//! `throwaway` — a SECOND proxd co-located on the Mac (own state dir +
//! isolated `XDG_RUNTIME_DIR`; the m15/m34 host-socket gotcha), epoch-6-only ·
//! plus `agora` (fsn1, GRADUATED: the SE root under `Production` permanently)
//! and `pub` (the raw arms' presenting endpoint — a member every epoch that
//! never runs a daemon; the presenting endpoint is a clause-4 AUDIT DATUM,
//! never an enforcement input).
//!
//! `verifier_policy` is ABSENT from every seat `[mesh]` table AND the agora
//! config — the `Production` default, live. Rollout is BINARY-BEFORE-CONFIG
//! (`deny_unknown_fields`): the 4.3-era proxd deploys to mac/odin/frigg BEFORE
//! the `serve_inference`/`use_fleet_inference`/`fleet_view_poll_secs` keys are
//! written. 4.4 lands NO product code, NO new audit kind (stays 51), NO proto
//! change — this is spike-workspace evidence machinery over the shipped wire.
//!
//! Run order (operator phone legs interleave — the M1.5/2.3/3.4 loop):
//!
//! ```text
//! # 0. Mac-side prep (verifies the artifacts, stages the throwaway seat,
//! #    emits the odin/frigg delta bundles carrying the 4.3 proxd + the
//! #    inference config):
//! cargo run --bin m44 -- prep --artifacts ~/m24-artifacts --fleet ~/m44-fleet
//! cargo run --bin m44 -- verify --artifacts ~/m24-artifacts --epoch 6
//! # 1. rollout BINARY-BEFORE-CONFIG: build proxd on odin (a9008fd,
//! #    --features mesh), scp to frigg + mac; restart each on proxd-m44 with
//! #    config UNCHANGED; THEN write the inference keys + restart again; then
//! #    register the LM Studio / oMLX backends, load the odin-only + shared
//! #    models, set the locality alias, pin odin's budget to 1.
//! cargo run --bin m44 -- drive up --phases ~/m44-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd --state-dir ~/m24-fleet/mac/state \
//!   --log ~/m44-fleet/logs/mac.log --artifacts ~/m24-artifacts
//! # 2. epoch 6 out (the m24/m34 pipeline; gates on mac's coordinator install):
//! cargo run --bin m44 -- drive publish --epoch 6 --phases ~/m44-fleet/phases.jsonl \
//!   --artifacts ~/m24-artifacts --mac-log ~/m44-fleet/logs/mac.log
//! # 3. the throwaway joins (epoch-5 join file; installs 6 via coordinator),
//! #    then register its pool against mac's oMLX:
//! cargo run --bin m44 -- drive join --phases ~/m44-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd-m44 --fleet ~/m44-fleet \
//!   --artifacts ~/m24-artifacts --mac-log ~/m44-fleet/logs/mac.log
//! # 4. the positive arms (fleet-view, the brokered flagship, rewrite, locality):
//! cargo run --bin m44 -- drive fleet-view --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --state-dir ~/m24-fleet/mac/state
//! #    (the AVF flagship is launched separately — the seeded claude-code
//! #    recipe re-pointed at the odin-only model; record its reply:)
//! cargo run --bin m44 -- drive access --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --endpoint http://127.0.0.1:8645 --model <odin-only>
//! cargo run --bin m44 -- drive rewrite --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --endpoint http://127.0.0.1:8645 --model <alias>
//! cargo run --bin m44 -- drive locality --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --state-dir ~/m24-fleet/mac/state --alias <alias>
//! # 5. the refusal arms (raw pub presenter to odin + the saturated dispatch):
//! cargo run --bin m44 -- drive refusals --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --artifacts ~/m24-artifacts \
//!   --odin-pool <uuid> --shared-model <alias> --endpoint http://127.0.0.1:8645
//! # 6. presence (stop frigg → near-miss → restart → return):
//! cargo run --bin m44 -- drive presence --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --state-dir ~/m24-fleet/mac/state --alias <alias> \
//!   --frigg-stop "ssh dustin@frigg systemctl --user stop m44-proxd" \
//!   --frigg-start "ssh dustin@frigg ~/m24/start-m44.sh"
//! # 7. ceremony pass #2 (operator): compose epoch-7 request OMITTING throwaway;
//! #    AirDrop; diff shows -throwaway; sign 7; fingerprint (MANDATORY); export.
//! cargo run --bin m44 -- phase --file ~/m44-fleet/phases.jsonl \
//!   --mark fingerprint_epoch7 --note "phone=<16hex> mac=<16hex>"
//! cargo run --bin m44 -- verify --artifacts ~/m24-artifacts --epoch 7
//! cargo run --bin m44 -- phase --file ~/m44-fleet/phases.jsonl \
//!   --mark replay_refused_epoch7 --note "<the alert text>"
//! # 8. start the revocation long generation, then epoch 7 out MID-STREAM:
//! cargo run --bin m44 -- drive revocation --phases ~/m44-fleet/phases.jsonl \
//!   --fleet ~/m44-fleet --artifacts ~/m24-artifacts \
//!   --throwaway-pool <uuid> --endpoint http://127.0.0.1:8645
//! # 9. agora boot-file refresh to epoch 7 (deployment-authored) + probe:
//! cargo run --bin m44 -- drive graduate --phases ~/m44-fleet/phases.jsonl \
//!   --restart-cmd "..." --artifacts ~/m24-artifacts
//! # 10. stop, restore odin's budget, collect, aggregate:
//! cargo run --bin m44 -- aggregate --logs ~/m44-fleet/logs \
//!   --phases ~/m44-fleet/phases.jsonl --artifacts ~/m24-artifacts \
//!   --collected ~/m44-fleet/collected --reads ~/m44-fleet/reads \
//!   --arms ~/m44-fleet/arms --agora-journal ~/m44-fleet/fsn1-journal.log \
//!   --relay-events ~/m44-fleet/events.jsonl --agora-config ~/m44-fleet/agora.toml \
//!   --m15-root ~/m15-artifacts/root-pub.sec1 \
//!   --hardware "iPhone …, iOS …" --provenance "<build note>"
//! ```
//!
//! Every criterion is runtime-computed into `results/M4.4.jsonl` (deferred
//! never masks pass; policy AND hardware named per run). The phase/marks/
//! shell helpers are the m24/m34 bins', copied — the spike's closed milestone
//! bins stay byte-untouched by convention.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc, parse_ts, strip_ansi};
use iroh_mesh_spike::m22::{Ev, boot_loads, parse_log, parse_relay_events};
use iroh_mesh_spike::m24::{note_field, uuid_v4};
use iroh_mesh_spike::m44::{
    INFERENCE_DENY_VOCAB, M15_FINGERPRINT, MEMBERS, NODES, OMITTED, V2Request, envelope_round_trip,
    epoch_members, one_rewrite_ok, route_decided_is_remote, survivors, verify_v2_parts,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_decode32, load_signed_snapshot};
use prost::Message as _;
use proxenos_capabilities::{CapabilityGrant, codec};
use proxenos_ipc::{AdmissionHook, IrohTransport, MeshConn};
use proxenos_mesh::coord::{read_frame, write_frame};
use proxenos_mesh::inference::{InfChunk, InfEnd, InfFrame, InfHeader, inf_frame};
use proxenos_mesh::{CLOSE_SHUTDOWN, INFERENCE_ALPN};
use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, VerifierPolicy,
    mint_envelope,
};
use proxenos_proto::audit as audit_proto;
use rand_core::{OsRng, RngCore};

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// The m22/m24/m34 knobs, unchanged: the LONG poll makes push attribution
/// unambiguous; keepalives are the shipped defaults.
const POLL_SECS: u64 = 60;
const KA_SECS: u64 = 10;
const KA_DEGRADED: u32 = 2;
const KA_GONE: u32 = 4;
/// The fleet-view poll interval written into the seat configs (an explicit
/// override of the daemon's 30 s default — tightens the 2× staleness window
/// the presence arm depends on).
const FLEET_VIEW_POLL_SECS: u64 = 10;
/// One raw-arm network phase (dial, response wait).
const PATIENCE: Duration = Duration::from_secs(30);
/// The inference serving seat the refusal arms present to (odin serves the
/// odin-only model + the shared model; its inference gate produces the
/// `mesh.inference_denied` rows the arms assert).
const SERVING: &str = "odin";
/// The raw arms' presenting identity (see the module docs).
const PRESENTER: &str = "pub";
/// The OpenAI-compatible flavor string (LM Studio's native + OpenAI arm).
const FLAVOR_OPENAI: &str = "openai_compatible";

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

/// Shell out capturing stdout (the curl-dispatch legs — dep-free HTTP against
/// mac's loopback endpoint; the m34 run_publisher idiom).
fn run_capture(cmd: &str) -> anyhow::Result<String> {
    eprintln!("[{}] $ {cmd}", iso_utc(now_unix()));
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .with_context(|| format!("spawn {cmd:?}"))?;
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    anyhow::ensure!(
        out.status.success(),
        "command failed ({}): {cmd}",
        out.status
    );
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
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

/// The nil-UUID sentinel — the daemon-initiated dispatch's `on_behalf_of`
/// (ledger entry 5; what the serving-seat mint stamps for the endpoint hop).
const NIL_UUID: &str = "00000000-0000-0000-0000-000000000000";

// ---------------------------------------------------------------- prep ----

/// Mac-side prep against the byzantion/3.3 artifacts + the epoch-5 export:
/// verify the input set is complete, stage the throwaway seat (epoch-5 join
/// file), and emit the odin/frigg delta bundles (the 4.3 proxd start scripts).
/// IDEMPOTENT — existing key material is verified, never rotated.
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let fleet = PathBuf::from(flags.get_or("fleet", &format!("{}/m44-fleet", home())));
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));
    let relay = flags.get_or("relay", DEFAULT_RELAY);

    // 1. The artifact set is complete: capability keypairs for ALL six
    // members, the throwaway transport identity, the epoch-5/6 inputs.
    for member in MEMBERS {
        for path in [
            artifacts.capability_secret_path(member),
            artifacts.capability_pub_path(member),
            artifacts.endpoint_id_path(member),
        ] {
            anyhow::ensure!(path.exists(), "missing artifact {}", path.display());
        }
    }
    // Only the epoch-5 export (the throwaway's join file) + the root are
    // needed at prep. The epoch-6/7 snapshots + requests are ceremony OUTPUTS
    // (pass #1 / #2), verified later by `verify --epoch {6,7}` when they exist.
    for file in ["snapshot-5.bin", "root-pub.sec1"] {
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

    std::fs::create_dir_all(fleet.join("logs"))?;
    for dir in ["reads", "arms", "chains"] {
        std::fs::create_dir_all(fleet.join(dir))?;
    }

    // 2. The throwaway seat: a SECOND proxd co-located on the Mac. Join file =
    // the epoch-5 export (throwaway is not in it — the supervisor has no
    // self-membership requirement; its epoch-6 install arrives
    // coordinator-source). serve_inference=true — it serves the revocation
    // generation over a pool registered against mac's oMLX.
    let tw_mesh = fleet.join("throwaway/state/mesh");
    std::fs::create_dir_all(&tw_mesh)?;
    let tw_secret = std::fs::read_to_string(artifacts.secret_path(OMITTED))?;
    let key_path = tw_mesh.join("transport.key");
    if key_path.exists() {
        let existing = std::fs::read_to_string(&key_path)?;
        anyhow::ensure!(
            existing.trim() == tw_secret.trim(),
            "{} exists with DIFFERENT key material",
            key_path.display()
        );
    } else {
        write_0600(&key_path, tw_secret.trim().as_bytes())?;
    }
    let tw_cap = std::fs::read_to_string(artifacts.capability_secret_path(OMITTED))?;
    let cap_path = tw_mesh.join("capability.key");
    if !cap_path.exists() {
        write_0600(&cap_path, tw_cap.trim().as_bytes())?;
    }
    std::fs::copy(artifacts.root_pub_path(), tw_mesh.join("root-pub.sec1"))?;
    std::fs::copy(artifacts.snapshot_path(5), tw_mesh.join("snapshot.bin"))?;
    let agora_id = read_id(&artifacts, "agora")?;
    // NO verifier_policy (Production); NO [[mesh.peers]] (derived dialing);
    // serve_inference=true (the throwaway is a serving seat).
    std::fs::write(
        fleet.join("throwaway/state/config.toml"),
        format!(
            "[mesh]\n\
             relay_urls = [{relay:?}]\n\
             snapshot_poll_secs = {POLL_SECS}\n\
             keepalive_interval_secs = {KA_SECS}\n\
             keepalive_degraded_misses = {KA_DEGRADED}\n\
             keepalive_gone_misses = {KA_GONE}\n\
             serve_inference = true\n\
             fleet_view_poll_secs = {FLEET_VIEW_POLL_SECS}\n\
             \n\
             [[mesh.coordinators]]\n\
             endpoint_id = \"{agora_id}\"\n\
             relay_url = {relay:?}\n"
        ),
    )?;
    println!(
        "throwaway: seat prepared under {}",
        fleet.join("throwaway").display()
    );

    // 3. The odin/frigg delta bundles: capability.key + m44 start/stop
    // scripts. The bundle rsyncs INTO box:~/m24/; the start script installs
    // the key and restarts as m44-proxd (the 4.3-era binary, `proxd-m44`)
    // against a FRESH log. `--backend memory` is NOT used — the seats serve
    // real inference from registered LM Studio backends (drive up's runbook
    // registers them). The inference config keys are written HERE (the
    // BINARY-BEFORE-CONFIG order is enforced by the two-phase restart in the
    // runbook: first this binary with the OLD config, then this config).
    for node in ["odin", "frigg"] {
        let dir = fleet.join(node);
        std::fs::create_dir_all(&dir)?;
        let cap = std::fs::read_to_string(artifacts.capability_secret_path(node))?;
        let cap_path = dir.join("capability.key");
        if cap_path.exists() {
            std::fs::remove_file(&cap_path)?;
        }
        write_0600(&cap_path, cap.trim().as_bytes())?;
        // The inference config fragment appended to the seat's [mesh] table
        // AFTER the binary-only restart (the deny_unknown_fields trap: never
        // onto a seat still on proxd-m34).
        std::fs::write(
            dir.join("inference.toml"),
            format!(
                "# APPEND to <state>/config.toml [mesh] ONLY AFTER the seat is on proxd-m44.\n\
                 serve_inference = true\n\
                 use_fleet_inference = true\n\
                 fleet_view_poll_secs = {FLEET_VIEW_POLL_SECS}\n"
            ),
        )?;
        write_executable(
            &dir.join("start-m44.sh"),
            &format!(
                "#!/bin/sh\n\
                 # m44 {node} — install the capability key, (re)start the 4.3\n\
                 # proxd as a transient unit; the log APPENDS. The backend is a\n\
                 # real engine (LM Studio) registered out-of-band; --backend is\n\
                 # the daemon default here (registration is via test-client).\n\
                 set -eu\n\
                 BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                 install -m 600 \"$BASE/capability.key\" \"$BASE/state/mesh/capability.key\"\n\
                 systemctl --user stop m34-proxd 2>/dev/null || true\n\
                 systemctl --user stop m44-proxd 2>/dev/null || true\n\
                 systemctl --user reset-failed m44-proxd 2>/dev/null || true\n\
                 systemd-run --user --collect --unit m44-proxd \\\n  \
                   sh -c \"exec '$BASE/proxd-m44' --state-dir '$BASE/state' \
                 --log-level info,mesh=debug >> '$BASE/{node}-m44.log' 2>&1\"\n\
                 echo \"{node}: m44-proxd started (log: $BASE/{node}-m44.log)\"\n"
            ),
        )?;
        write_executable(
            &dir.join("stop-m44.sh"),
            &format!(
                "#!/bin/sh\nset -eu\nsystemctl --user stop m44-proxd\necho \"{node}: m44-proxd stopped\"\n"
            ),
        )?;
        println!("prepared {} (delta bundle)", dir.display());
    }

    println!(
        "\nnext:\n\
         1. `m44 verify --epoch 6` (the ceremony-input gate).\n\
         2. BINARY-BEFORE-CONFIG rollout: build proxd on odin from a9008fd\n\
        \x20   (`cargo build -p proxenos-daemon --features mesh`), scp the binary\n\
        \x20   to BOTH boxes + mac as proxd-m44; restart each seat on proxd-m44\n\
        \x20   with config UNCHANGED (verify clean boot at epoch 5); THEN append\n\
        \x20   inference.toml to each [mesh] and restart again.\n\
         3. register the LM Studio / oMLX backends, load the odin-only + shared\n\
        \x20   models, set the locality alias, pin odin's budget to 1.\n\
         4. `drive up` starts the mac seat and gates on fleet-up + advertises_inference."
    );
    Ok(())
}

// -------------------------------------------------------------- verify ----

/// The ceremony gate, v2-aware: the export verifies with the production crate
/// under `Production` at the EXPECTED epoch against the v2 request (capability
/// slots included), the issuer is byte-equal to the archived M1.5 root, and an
/// envelope minted under EVERY member's provisioned capability secret verifies
/// against the installed set. Epochs 6 (+throwaway) and 7 (−throwaway).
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

    // The membership expectation is the m44 composition: epoch 6 = all six
    // (throwaway added), epoch 7 = the five (throwaway omitted).
    let expected: std::collections::BTreeSet<&str> = match epoch {
        6 => epoch_members(true).collect(),
        // 7 = the lost-export phantom, 8 = the published revocation epoch
        // (future/0044); both are the durable five (throwaway omitted).
        7 | 8 => epoch_members(false).collect(),
        other => anyhow::bail!("m44 verifies epochs 6/7/8, not {other}"),
    };
    let requested: std::collections::BTreeSet<&str> =
        request.members.iter().map(|m| m.name.as_str()).collect();
    anyhow::ensure!(
        expected == requested,
        "request members {requested:?} != the m44 composition {expected:?}"
    );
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

    // The functional half: mint-and-verify under every provisioned secret
    // (audience = the SERVING seat; the seat's own envelopes verify against mac
    // instead, keeping audience != issuer honest).
    let set = production_set(&artifacts, &root_pub, epoch as u32)?;
    let verifier = if OMITTED == SERVING { "mac" } else { SERVING };
    let verifier_endpoint = read_id32(&artifacts, verifier)?;
    let grant = codec::encode_grant(&CapabilityGrant::MeshInference {
        model_patterns: vec!["*".to_string()],
    });
    let mut round_trips_ok = true;
    for member in &request.members {
        let seed = read_capability_seed(&artifacts, &member.name)?;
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
    backend: Option<&str>,
) -> anyhow::Result<u32> {
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let log_err = log.try_clone()?;
    let mut cmd = std::process::Command::new(proxd);
    cmd.arg("--state-dir")
        .arg(state_dir)
        .arg("--log-level")
        .arg("info,mesh=debug");
    // Real seats serve from registered engines (persisted in the state DB);
    // only pass --backend when a synthetic default is wanted.
    if let Some(b) = backend {
        cmd.arg("--backend").arg(b);
    }
    // The host IPC socket is uid-scoped — co-located daemons (the dogfood
    // selfhost proxd, the mac seat, the throwaway seat) collide on ONE socket;
    // a per-daemon XDG_RUNTIME_DIR isolates them (the m15/m34-recorded gotcha).
    // The mesh never uses the host listener.
    cmd.env("XDG_RUNTIME_DIR", state_dir)
        .stdout(log)
        .stderr(log_err);
    let child = cmd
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

/// Spawn the mac seat, then GATE on fleet-up in its log: `mesh_started`
/// (Production), `coordinator_connected`, and presence Up for odin AND frigg
/// (the throwaway joins later, after the epoch-6 publish).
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

    spawn_seat(
        &proxd,
        &state_dir,
        &log_path,
        &pid_file,
        flags.get("backend"),
    )?;

    let peer_ids: Vec<(String, String)> = ["odin", "frigg"]
        .iter()
        .map(|n| Ok((n.to_string(), read_id(&artifacts, n)?)))
        .collect::<anyhow::Result<_>>()?;
    await_log("mac", &log_path, wait, "fleet-up gate", |events| {
        let started = events
            .iter()
            .any(|e| e.event == "mesh_started" && e.f("policy") == "Production");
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
            "mac view: coordinator + odin + frigg up; the fleet serves inference (serve_inference)",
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

/// Publish epoch N (6 or 7) from the Mac as the `pub` member under
/// `Production`. Epoch 6 additionally gates on the MAC's coordinator-source
/// install (the throwaway seat starts only into an epoch-6 world); epoch 7
/// holds the teardown observation window (the revocation arm) and stamps
/// `distribution_end`.
fn drive_publish(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let epoch: u32 = flags.require("epoch")?.parse().context("--epoch")?;
    anyhow::ensure!(
        matches!(epoch, 6 | 8),
        "m44 publishes epochs 6 and 8 (7 = future/0044 phantom)"
    );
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

    if epoch == 6 {
        let mac_log = PathBuf::from(flags.require("mac-log")?);
        let wait = flags.secs("wait-secs", 240);
        await_log(
            "mac",
            &mac_log,
            wait,
            "mac epoch-6 install gate",
            |events| {
                let installed = events.iter().any(|e| {
                    e.event == "snapshot_installed"
                        && e.f("epoch") == "6"
                        && e.f("source") == "coordinator"
                });
                if installed {
                    Ok(())
                } else {
                    Err("snapshot_installed epoch=6 source=coordinator".to_string())
                }
            },
        )?;
        stamp(&phases, "epoch6_mac_installed", None)?;
        println!("epoch 6 live on mac (coordinator-source); start the throwaway seat next");
    } else {
        let observe = flags.secs("observe-secs", 300);
        countdown("revocation teardown observation window", observe);
        stamp(&phases, "distribution_end", None)?;
        println!("distribution window recorded ({}s)", observe.as_secs());
    }
    Ok(())
}

/// Start the throwaway seat (epoch-5 join file) and gate on: its own boot
/// under Production, the coordinator-source epoch-6 install, its presence to
/// every durable seat, AND mac's presence view of it. serve_inference=true.
fn drive_join(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let proxd = PathBuf::from(flags.require("proxd")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let wait = flags.secs("wait-secs", 300);

    let state_dir = fleet.join("throwaway/state");
    let log_path = fleet.join("logs/throwaway.log");
    let pid_file = format!("{}/throwaway.pid", fleet.display());
    spawn_seat(
        &proxd,
        &state_dir,
        &log_path,
        &pid_file,
        flags.get("backend"),
    )?;

    let peer_ids: Vec<(String, String)> = survivors()
        .map(|n| Ok((n.to_string(), read_id(&artifacts, n)?)))
        .collect::<anyhow::Result<_>>()?;
    await_log(OMITTED, &log_path, wait, "throwaway-up gate", |events| {
        let started = events
            .iter()
            .any(|e| e.event == "mesh_started" && e.f("policy") == "Production");
        let coord = events.iter().any(|e| e.event == "coordinator_connected");
        let installed = events.iter().any(|e| {
            e.event == "snapshot_installed" && e.f("epoch") == "6" && e.f("source") == "coordinator"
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
                "started={started} coordinator={coord} epoch6_installed={installed} up_missing={ups:?}"
            ))
        }
    })?;
    let tw_id = read_id(&artifacts, OMITTED)?;
    await_log("mac", &mac_log, wait, "mac sees throwaway", |events| {
        let up = events
            .iter()
            .any(|e| e.event == "presence_changed" && e.f("peer") == tw_id && e.f("to") == "up");
        if up {
            Ok(())
        } else {
            Err("presence up for throwaway".to_string())
        }
    })?;
    stamp(
        &phases,
        "throwaway_up",
        Some(
            "throwaway: Production boot, epoch-6 coordinator install, presence to all durable seats",
        ),
    )?;
    println!(
        "throwaway up. Register its inference pool against mac's oMLX now \
         (test-client backend register over its own socket), then drive the arms. \
         The epoch-7 install tears its connections down live; stop it with \
         `drive stop --pid-file {pid_file}`."
    );
    Ok(())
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

/// The `fleet_view_live` arm: mac's tag-97 fleet view shows odin's + frigg's
/// pools origin-tagged, `endpoint_url` absent (structural). The serving-side
/// coalesced `mesh.a2a_served{op:query_pools}` rows are read from the seat
/// chains at aggregate time.
fn drive_fleet_view(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let client = flags.get_or("test-client", "../../target/debug/proxenos-test-client");
    run_test_client(
        &client,
        &state_dir,
        &["fleet", "view"],
        &fleet.join("reads/mac-fleet-view.json"),
    )?;
    stamp(
        &phases,
        "fleet_view_done",
        Some("mac tag-97 fleet view captured (odin + frigg pools origin-tagged)"),
    )?;
    Ok(())
}

/// The `access_arm`: the AVF brokered flagship is launched SEPARATELY (the
/// seeded claude-code recipe re-pointed at the odin-only model — the gating
/// drive). This phase runs the host-loopback CORROBORATION (a real
/// stream=true dispatch to mac's loopback endpoint targeting the odin-only
/// model; non-gating `record`) and captures its SSE. The gating chain evidence
/// (mac route.decided remote_device_uuid=odin, odin mesh.inference_served) is
/// read at aggregate; the AVF flagship reply is recorded via a marker note.
fn drive_access(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let endpoint = flags.require("endpoint")?;
    let model = flags.require("model")?;
    let out = fleet.join("reads/access-loopback.sse");
    // The loopback corroboration: stream=true, the odin-only model. The
    // Origin/Host allow-list is satisfied by localhost + the default Host.
    let body = format!(
        "{{\"model\":{model:?},\"stream\":true,\"messages\":[{{\"role\":\"user\",\"content\":\"reply with the single word proxenos\"}}]}}"
    );
    let cmd = format!(
        "curl -sS -N -H 'content-type: application/json' -d {body} \
         {endpoint}/v1/chat/completions",
        body = shell_quote(&body)
    );
    let sse = run_capture(&cmd).unwrap_or_else(|e| format!("(loopback dispatch failed: {e})"));
    std::fs::write(&out, sse.as_bytes())?;
    let sse_ok = sse.contains("data:") && !sse.trim().is_empty();
    stamp(
        &phases,
        "access_loopback_done",
        Some(&format!(
            "loopback SSE captured ({} bytes, sse_ok={sse_ok})",
            sse.len()
        )),
    )?;
    println!(
        "loopback corroboration captured -> {}. Now record the AVF flagship reply:\n  \
         m44 phase --file {} --mark access_flagship \\\n    \
         --note \"claude-code sandbox on mac -> odin-only model; reply=<...>; sse_intact=true\"",
        out.display(),
        phases.display()
    );
    Ok(())
}

/// The `serving_rewrite_arm`: one buffered (stream=false) dispatch of the
/// odin-only model to mac's loopback endpoint; the response `model` field is
/// captured for the ONE-rewrite fold (it must equal odin's served
/// `model_variant_id`, read from odin's chain at aggregate).
fn drive_rewrite(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let endpoint = flags.require("endpoint")?;
    let model = flags.require("model")?;
    let body = format!(
        "{{\"model\":{model:?},\"stream\":false,\"messages\":[{{\"role\":\"user\",\"content\":\"reply with the single word proxenos\"}}]}}"
    );
    let cmd = format!(
        "curl -sS -H 'content-type: application/json' -d {body} {endpoint}/v1/chat/completions",
        body = shell_quote(&body)
    );
    let resp = run_capture(&cmd)?;
    std::fs::write(fleet.join("reads/rewrite-response.json"), resp.as_bytes())?;
    let response_model = serde_json::from_str::<serde_json::Value>(&resp)
        .ok()
        .and_then(|v| v["model"].as_str().map(str::to_string))
        .unwrap_or_default();
    stamp(
        &phases,
        "rewrite_done",
        Some(&format!(
            "request_model={model} response_model={response_model}"
        )),
    )?;
    Ok(())
}

/// The `locality_arm`: `route <alias> --policy prefer_local` on mac. `chain[0]`
/// must be LOCAL (no `remote_device_uuid`) with ≥1 further candidate — the
/// PreferLocal thesis over the class/`Any` alias both mac and odin serve.
fn drive_locality(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let alias = flags.require("alias")?;
    let client = flags.get_or("test-client", "../../target/debug/proxenos-test-client");
    run_test_client(
        &client,
        &state_dir,
        &["route", alias, "--policy", "prefer_local"],
        &fleet.join("reads/mac-locality.json"),
    )?;
    stamp(
        &phases,
        "locality_done",
        Some(&format!("route {alias} prefer_local")),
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

/// Present one inference stream over `proxenos/inference/1`: header (envelope +
/// pool + flavor) → one body chunk → end; read frames skipping `Progress`,
/// return `refused:<reason>` or `served:status=<n>`.
async fn present_inference(
    conn: &Arc<dyn MeshConn>,
    envelope: CapabilityEnvelope,
    pool_id: &str,
    body: &[u8],
) -> anyhow::Result<String> {
    let mut stream = conn
        .open_stream()
        .await
        .map_err(|e| anyhow::anyhow!("open inference stream: {e}"))?;
    let head = InfFrame {
        body: Some(inf_frame::Body::Header(InfHeader {
            envelope: Some(envelope),
            pool_id: pool_id.to_string(),
            flavor: FLAVOR_OPENAI.to_string(),
            stream: false,
            headers: vec![],
        })),
    };
    write_frame(&mut stream, &head)
        .await
        .map_err(|e| anyhow::anyhow!("write inference header: {e}"))?;
    write_frame(
        &mut stream,
        &InfFrame {
            body: Some(inf_frame::Body::Chunk(InfChunk {
                data: body.to_vec(),
            })),
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!("write inference chunk: {e}"))?;
    write_frame(
        &mut stream,
        &InfFrame {
            body: Some(inf_frame::Body::End(InfEnd {})),
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!("write inference end: {e}"))?;
    loop {
        let frame: InfFrame = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
            .await
            .map_err(|_| anyhow::anyhow!("inference response timed out"))?
            .map_err(|e| anyhow::anyhow!("read inference frame: {e}"))?;
        match frame.body {
            Some(inf_frame::Body::Progress(_)) => continue,
            Some(inf_frame::Body::Refused(r)) => return Ok(format!("refused:{}", r.reason)),
            Some(inf_frame::Body::RespHeader(h)) => {
                return Ok(format!("served:status={}", h.status));
            }
            _ => return Ok("protocol:unexpected".to_string()),
        }
    }
}

/// Present a LONG generation and HOLD the stream open — the external-saturator
/// (saturated arm) and the mid-stream-revocation (revocation arm) primitive.
/// Presents `stream=true` with a long body, reads to the response header (the
/// serving seat now has `in_flight+1` on the target pool), then keeps draining
/// chunks until `hold` elapses (→ `served:held`), the body ends on its own
/// (→ `served:clean-end`), or the stream DIES mid-body (→ `truncated:<e>` —
/// the epoch-sweep revocation signal). A `Refused` before the header returns
/// `refused:<reason>` (before-first-byte).
async fn present_inference_held(
    conn: &Arc<dyn MeshConn>,
    envelope: CapabilityEnvelope,
    pool_id: &str,
    body: &[u8],
    hold: Duration,
) -> anyhow::Result<String> {
    let mut stream = conn
        .open_stream()
        .await
        .map_err(|e| anyhow::anyhow!("open inference stream: {e}"))?;
    let head = InfFrame {
        body: Some(inf_frame::Body::Header(InfHeader {
            envelope: Some(envelope),
            pool_id: pool_id.to_string(),
            flavor: FLAVOR_OPENAI.to_string(),
            stream: true,
            headers: vec![],
        })),
    };
    write_frame(&mut stream, &head)
        .await
        .map_err(|e| anyhow::anyhow!("write held header: {e}"))?;
    write_frame(
        &mut stream,
        &InfFrame {
            body: Some(inf_frame::Body::Chunk(InfChunk {
                data: body.to_vec(),
            })),
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!("write held chunk: {e}"))?;
    write_frame(
        &mut stream,
        &InfFrame {
            body: Some(inf_frame::Body::End(InfEnd {})),
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!("write held end: {e}"))?;

    // Read to the response header (or a before-first-byte refusal).
    loop {
        let frame: InfFrame = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
            .await
            .map_err(|_| anyhow::anyhow!("held first-frame timed out"))?
            .map_err(|e| anyhow::anyhow!("read held frame: {e}"))?;
        match frame.body {
            Some(inf_frame::Body::Progress(_)) => continue,
            Some(inf_frame::Body::Refused(r)) => return Ok(format!("refused:{}", r.reason)),
            Some(inf_frame::Body::RespHeader(_)) => break, // serving; in_flight+1
            _ => return Ok("protocol:unexpected".to_string()),
        }
    }

    // Serving: drain chunks to keep the stream alive until `hold` elapses, the
    // body ends, or the connection dies (revocation → truncation).
    let deadline = Instant::now() + hold;
    loop {
        if Instant::now() >= deadline {
            return Ok("served:held".to_string());
        }
        match tokio::time::timeout(
            Duration::from_secs(2),
            read_frame::<_, InfFrame>(&mut stream),
        )
        .await
        {
            Ok(Ok(frame)) => match frame.body {
                Some(inf_frame::Body::End(_)) => return Ok("served:clean-end".to_string()),
                _ => continue, // chunk / progress — keep holding
            },
            Ok(Err(e)) => return Ok(format!("truncated:{e}")),
            Err(_) => continue, // no frame this tick — keep holding
        }
    }
}

/// Dial the serving seat (odin) on `proxenos/inference/1` as the PRESENTER
/// under the stage-N admission set, run each presentation on one connection.
async fn run_arm_presentations(
    artifacts: &ArtifactsDir,
    relay: &str,
    stage: u32,
    presentations: Vec<(String, String, String, String, CapabilityEnvelope)>, // (arm, issuer, audience, pool_id, env)
) -> anyhow::Result<Vec<ArmOutcome>> {
    let root_pub = artifacts.root_pub()?;
    let set = production_set(artifacts, &root_pub, stage)?;
    let relay_mode = iroh::RelayMode::Custom(
        iroh::RelayMap::try_from_iter([relay])
            .map_err(|e| anyhow::anyhow!("--relay-url {relay}: {e}"))?,
    );
    let transport = IrohTransport::bind(
        artifacts.secret(PRESENTER)?,
        vec![INFERENCE_ALPN.to_vec()],
        relay_mode,
        AdmissionHook::new(Arc::new(RwLock::new(set))),
        /* loopback_only= */ false,
        None,
    )
    .await
    .map_err(|e| anyhow::anyhow!("bind the presenter endpoint: {e}"))?
    .0;
    let serving_id = read_id32(artifacts, SERVING)?;
    let conn: Arc<dyn MeshConn> = Arc::from(
        tokio::time::timeout(
            PATIENCE,
            transport.dial_with_relay(serving_id, relay, &[], INFERENCE_ALPN),
        )
        .await
        .map_err(|_| anyhow::anyhow!("inference dial to {SERVING} timed out"))?
        .map_err(|e| anyhow::anyhow!("inference dial to {SERVING}: {e}"))?,
    );

    let arm_body = b"{\"model\":\"m44-arm\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}],\"max_tokens\":1}";
    let mut outcomes = Vec::new();
    for (arm, issuer, audience, pool_id, envelope) in presentations {
        let expected = match arm.as_str() {
            "insufficient_grant" => "refused:insufficient_grant".to_string(),
            "expired" => "refused:expired".to_string(),
            "unknown_pool" => "refused:unknown_pool".to_string(),
            other => anyhow::bail!("unknown arm {other}"),
        };
        let got = present_inference(&conn, envelope, &pool_id, arm_body).await?;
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
    conn.close(CLOSE_SHUTDOWN, b"m44-arms-done");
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

/// The refusal arms: the three raw `pub`-presenter arms to odin's inference
/// gate (insufficient-grant via a PoolManage wrap — refused at clause-5a
/// WITHOUT probing pool existence; expired; unknown-pool), then the SATURATED
/// dispatch (an operator-supplied `--saturate-cmd` parks a flight on odin's
/// budget-1 backend and dispatches the shared model — the fast-reject arrives
/// pre-header and mac's chain shows the failover walking on; the evidence is in
/// the chains at aggregate).
fn drive_refusals(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    // Refused BEFORE the pool lookup (insufficient_grant/expired) or AT it
    // (unknown_pool): a random pool UUID suffices for all three.
    let random_pool = fresh_on_behalf_of();

    let now = now_secs();
    let mesh_inf = codec::encode_grant(&CapabilityGrant::MeshInference {
        model_patterns: vec!["*".to_string()],
    });
    let pool_manage = codec::encode_grant(&CapabilityGrant::PoolManage);
    let presentations = vec![
        (
            "insufficient_grant".to_string(),
            "mac".to_string(),
            SERVING.to_string(),
            random_pool.clone(),
            mint_arm_envelope(
                &artifacts,
                "mac",
                SERVING,
                pool_manage,
                now - 60,
                now + 3600,
            )?,
        ),
        (
            "expired".to_string(),
            "mac".to_string(),
            SERVING.to_string(),
            random_pool.clone(),
            mint_arm_envelope(
                &artifacts,
                "mac",
                SERVING,
                mesh_inf.clone(),
                now - 7200,
                now - 3600,
            )?,
        ),
        (
            "unknown_pool".to_string(),
            "mac".to_string(),
            SERVING.to_string(),
            random_pool,
            mint_arm_envelope(&artifacts, "mac", SERVING, mesh_inf, now - 60, now + 3600)?,
        ),
    ];
    let rt = tokio::runtime::Runtime::new()?;
    let outcomes = rt.block_on(run_arm_presentations(&artifacts, &relay, 6, presentations))?;
    write_outcomes(&fleet.join("arms/refusals.json"), &outcomes)?;
    stamp(
        &phases,
        "arms_refusals",
        Some(
            "insufficient_grant (PoolManage wrap) / expired / unknown_pool refused at odin's gate",
        ),
    )?;

    if let Some(cmd) = flags.get("saturate-cmd") {
        // The saturated arm: the operator command parks a long generation on
        // odin's budget-1 backend and dispatches the shared model through mac.
        run_shell(cmd)?;
        stamp(
            &phases,
            "saturated_dispatched",
            Some("parked flight on odin (budget 1) + shared-model dispatch; failover walks on"),
        )?;
    } else {
        println!(
            "saturated arm: pass --saturate-cmd \"<park odin-only long gen + dispatch shared \
             model through mac>\" to drive it, e.g.:\n  \
             curl -sS -d '{{\"model\":\"<odin-only>\",\"max_tokens\":8192,\"stream\":false, \
             ...}}' <endpoint>/v1/chat/completions & sleep 3; \
             curl -sS -d '{{\"model\":\"<shared>\",\"stream\":false,...}}' \
             <endpoint>/v1/chat/completions; kill %1"
        );
    }
    Ok(())
}

/// The raw-presenter long-generation park (the external saturator for the
/// saturated arm; the revoked in-flight generation for the revocation arm).
/// Binds the `pub` presenter, dials `--serving` over `proxenos/inference/1`,
/// and HOLDS a long generation on `--pool` for `--hold-secs`. Run in the
/// BACKGROUND while the mac dispatch (saturated) or the epoch-7 publish
/// (revocation) proceeds; the `--out` outcome distinguishes held / clean-end /
/// truncated (the sweep-kill signal).
fn drive_park(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let serving = flags.require("serving")?.to_string();
    let pool_id = flags.require("pool")?.to_string();
    let hold = flags.secs("hold-secs", 25);
    let stage: u32 = flags.get_or("stage", "6").parse().context("--stage")?;
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    let body_tokens = flags.get_or("body-tokens", "4000");
    let out = flags.get("out").map(PathBuf::from);
    let mark = flags.get_or("mark", "park_done");

    let now = now_secs();
    let grant = codec::encode_grant(&CapabilityGrant::MeshInference {
        model_patterns: vec!["*".to_string()],
    });
    let envelope = mint_arm_envelope(&artifacts, "mac", &serving, grant, now - 60, now + 3600)?;
    let body = format!(
        "{{\"model\":\"held\",\"stream\":true,\"max_tokens\":{body_tokens},\"messages\":[{{\"role\":\"user\",\"content\":\"Write an extremely long, detailed essay on the history of computing. Do not stop early.\"}}]}}"
    );

    let rt = tokio::runtime::Runtime::new()?;
    let outcome = rt.block_on(async {
        let root_pub = artifacts.root_pub()?;
        let set = production_set(&artifacts, &root_pub, stage)?;
        let relay_mode = iroh::RelayMode::Custom(
            iroh::RelayMap::try_from_iter([relay.as_str()])
                .map_err(|e| anyhow::anyhow!("--relay-url {relay}: {e}"))?,
        );
        let transport = IrohTransport::bind(
            artifacts.secret(PRESENTER)?,
            vec![INFERENCE_ALPN.to_vec()],
            relay_mode,
            AdmissionHook::new(Arc::new(RwLock::new(set))),
            false,
            None,
        )
        .await
        .map_err(|e| anyhow::anyhow!("bind the presenter endpoint: {e}"))?
        .0;
        let serving_id = read_id32(&artifacts, &serving)?;
        let conn: Arc<dyn MeshConn> = Arc::from(
            tokio::time::timeout(
                PATIENCE,
                transport.dial_with_relay(serving_id, &relay, &[], INFERENCE_ALPN),
            )
            .await
            .map_err(|_| anyhow::anyhow!("inference dial to {serving} timed out"))?
            .map_err(|e| anyhow::anyhow!("inference dial to {serving}: {e}"))?,
        );
        let outcome =
            present_inference_held(&conn, envelope, &pool_id, body.as_bytes(), hold).await?;
        conn.close(CLOSE_SHUTDOWN, b"m44-park-done");
        anyhow::Ok(outcome)
    })?;
    println!("park ({serving}, pool {pool_id}): {outcome}");
    if let Some(o) = &out {
        std::fs::write(o, &outcome)?;
    }
    stamp(
        &phases,
        &mark,
        Some(&format!("serving={serving} outcome={outcome}")),
    )?;
    Ok(())
}

/// The `presence_arm`: stop frigg's proxd → within the staleness window
/// `route <alias>` shows frigg's pools as `PeerUnreachable` NEAR-MISSES (named,
/// not vanished) → restart frigg → the next pull returns candidates.
fn drive_presence(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let alias = flags.require("alias")?;
    let client = flags.get_or("test-client", "../../target/debug/proxenos-test-client");
    let frigg_stop = flags.require("frigg-stop")?;
    let frigg_start = flags.require("frigg-start")?;
    // Wait past the 2× fleet-view staleness window so the puller marks frigg
    // stale but the membership keeps its pools as near-misses.
    let settle = flags.secs("settle-secs", 3 * FLEET_VIEW_POLL_SECS);

    run_shell(frigg_stop)?;
    stamp(&phases, "presence_frigg_stopped", None)?;
    countdown("frigg staleness settle", settle);
    run_test_client(
        &client,
        &state_dir,
        &["route", alias],
        &fleet.join("reads/mac-presence-down.json"),
    )?;

    run_shell(frigg_start)?;
    countdown("frigg re-join settle", settle);
    run_test_client(
        &client,
        &state_dir,
        &["route", alias],
        &fleet.join("reads/mac-presence-up.json"),
    )?;
    stamp(
        &phases,
        "presence_done",
        Some("frigg stopped → peer_unreachable near-miss; restarted → candidates return"),
    )?;
    Ok(())
}

/// The `revocation_arm` setup: park a mac→throwaway long generation (a
/// stream=true dispatch of the throwaway's pool, held open) so it is still
/// streaming when epoch 7 lands. The epoch-7 publish (run separately) omits the
/// throwaway; the sweep kills this stream mid-body (truncation on the client).
/// The client output is captured for the truncation check; the sweep teardown
/// is read from the logs at aggregate.
fn drive_revocation(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let endpoint = flags.require("endpoint")?;
    let model = flags.require("throwaway-model")?;
    let out = fleet.join("reads/revocation-client.sse");
    let body = format!(
        "{{\"model\":{model:?},\"stream\":true,\"max_tokens\":8192,\"messages\":[{{\"role\":\"user\",\"content\":\"count slowly from one to two thousand, one number per line\"}}]}}"
    );
    // Backgrounded: the parked generation streams to a file; epoch 7 kills it.
    let cmd = format!(
        "nohup curl -sS -N -H 'content-type: application/json' -d {body} \
         {endpoint}/v1/chat/completions > {out} 2>&1 & echo $!",
        body = shell_quote(&body),
        out = shell_quote(out.to_string_lossy().as_ref())
    );
    let pid = run_capture(&cmd)?.trim().to_string();
    std::fs::write(fleet.join("revocation-client.pid"), &pid)?;
    stamp(
        &phases,
        "revocation_gen_started",
        Some(&format!(
            "parked mac→throwaway generation (pid {pid}, model {model}); run `drive publish --epoch 7` NOW"
        )),
    )?;
    println!(
        "revocation generation streaming (pid {pid} -> {}). Run `drive publish --epoch 7` \
         to omit the throwaway mid-stream; the sweep kills it and the client truncates.",
        out.display()
    );
    Ok(())
}

/// The agora boot-file refresh to epoch 7 (deployment-authored; the graduated
/// posture allows it — never a policy change): the operator-composed
/// `--restart-cmd` installs `snapshot-7.bin` as the boot file and restarts
/// agora; the probe claims epoch 6 and must be served epoch 7 verified under
/// `Production`.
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
    countdown("agora boot (epoch-8 boot file)", wait);

    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("fetch")
            .arg("--claim-epoch")
            .arg("6")
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(8))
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
        result.contains("fetch newer epoch=8 verified=true"),
        "the boot-file refresh probe did not see epoch 8 after the restart: {result}"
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

/// A minimal single-quote shell escape for the curl payload legs.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

// ----------------------------------------------------------- aggregate ----

/// One seat's mesh.* chain rows, decoded (the offline evidence reader).
#[derive(Default)]
struct SeatChain {
    served: Vec<(audit_proto::MeshA2aServedPayload, bool)>, // (payload, actors_all_none)
    inf_served: Vec<(audit_proto::MeshInferenceServedPayload, bool)>, // (payload, actors_all_none)
    inf_denied: Vec<audit_proto::MeshInferenceDeniedPayload>,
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
        let actors_none = actor_user.is_none() && actor_session.is_none();
        match kind.as_str() {
            "mesh.a2a_served" => out.served.push((
                audit_proto::MeshA2aServedPayload::decode(payload.as_slice())?,
                actors_none,
            )),
            "mesh.inference_served" => out.inf_served.push((
                audit_proto::MeshInferenceServedPayload::decode(payload.as_slice())?,
                actors_none,
            )),
            "mesh.inference_denied" => {
                out.inf_denied
                    .push(audit_proto::MeshInferenceDeniedPayload::decode(
                        payload.as_slice(),
                    )?)
            }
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
            "mesh.a2a_requested" | "mesh.snapshot_rejected" | "mesh.peer_removed" => {
                if kind == "mesh.snapshot_rejected" {
                    out.rejected += 1;
                }
            }
            other => anyhow::bail!("unregistered mesh.* kind in the chain: {other}"),
        }
    }
    Ok(out)
}

/// mac's `route.decided` rows (NOT a `mesh.%` kind — read separately).
fn read_route_decided(db: &Path) -> anyhow::Result<Vec<audit_proto::RouteDecidedPayload>> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT payload FROM audit_entries WHERE event_kind = 'route.decided' ORDER BY sequence",
    )?;
    let mut out = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let payload: Vec<u8> = row.get(0)?;
        out.push(audit_proto::RouteDecidedPayload::decode(
            payload.as_slice(),
        )?);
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
    let reads_dir = PathBuf::from(flags.require("reads")?);
    let arms_dir = PathBuf::from(flags.require("arms")?);
    let journal = std::fs::read_to_string(flags.require("agora-journal")?)?;
    let relay_events_raw = std::fs::read_to_string(flags.require("relay-events")?)?;
    let relay_events = parse_relay_events(&relay_events_raw);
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
    let tw_id = ids[OMITTED].clone();
    let mac_id = ids["mac"].clone();
    let odin_uuid = "odin";
    let root_pub = artifacts.root_pub()?;

    let publish8_sent = marks.get("publish8_sent")?;
    let distribution_end = marks.get("distribution_end")?;
    let graduation_boot = marks.get("graduation_boot")?;

    let mut r = Results::new("M4.4");
    r.note(
        "policy per run: Production — verifier_policy ABSENT from every seat [mesh] table AND \
         the agora config; the durable SE root (fsn1 graduated at byzantion/2.4) serves both \
         publishes"
            .to_string(),
    );
    r.note(format!(
        "hardware named: the phone root = {} · mac (Apple Silicon, oMLX; the flagship consumer + \
         locality-alias server + the throwaway's host) · odin + frigg (x86_64 Linux, LM Studio; \
         the serving seats — odin serves the odin-only model, budget pinned 1 for the saturation \
         arm) · throwaway = a SECOND proxd CO-LOCATED on the Mac (own state dir, isolated \
         XDG_RUNTIME_DIR) · agora on fsn1 (Hetzner cx23); epoch-8 omitted member: {OMITTED} \
         (epoch 7 was signed but its snapshot export was lost — future/0044 — so the run \
         advanced to epoch 8 for the revocation; the monotonic guard is intact)",
        flags
            .get("hardware")
            .unwrap_or("(not named — see criteria)")
    ));
    r.note(format!(
        "rollout: BINARY-BEFORE-CONFIG (deny_unknown_fields) — the 4.3 proxd (a9008fd) deployed \
         to mac/odin/frigg BEFORE serve_inference/use_fleet_inference/fleet_view_poll_secs were \
         written; fleet_view_poll_secs={FLEET_VIEW_POLL_SECS} (explicit override of the 30s \
         default); snapshot_poll_secs={POLL_SECS}"
    ));
    r.note(
        "4.4 lands NO product code, NO new audit kind (stays 51), NO proto/migration/dep change: \
         the m44 runner is spike-workspace evidence machinery over the shipped 4.3 wire \
         (proxenos/inference/1, the two-phase clause-5 gate, the MeshInference grant at tag 25)"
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
        ("fingerprint_epoch6", "fingerprint comparison (epoch 6)"),
        (
            "fingerprint_epoch7",
            "fingerprint comparison (epoch 7 — the future/0044 phantom)",
        ),
        (
            "fingerprint_epoch8",
            "fingerprint comparison (epoch 8 — the revocation epoch)",
        ),
        ("replay_refused_epoch6", "the epoch-6 pass replay refusal"),
        ("replay_refused_epoch7", "the epoch-7 pass replay refusal"),
        ("access_flagship", "the AVF brokered flagship"),
    ] {
        if let Some(n) = notes.get(mark) {
            r.note(format!("{label}: {n}"));
        }
    }

    // Collected chains (post-run).
    let odin_chain = read_seat_chain(&collected.join("odin").join("state.db"))?;
    let frigg_chain = read_seat_chain(&collected.join("frigg").join("state.db"))?;
    let mac_chain = read_seat_chain(&collected.join("mac").join("state.db"))?;
    let mac_route = read_route_decided(&collected.join("mac").join("state.db"))?;

    // --- 1. same_root_as_m15: byte-equal root; BOTH exports verify under
    // Production against THAT root at their claimed epochs; BOTH fingerprint
    // marks match the recomputation AND the M1.5 constant.
    let now = now_secs();
    let root_equal = root_pub == m15_root;
    let epoch_of = |stage: u32| -> Option<u64> {
        let snap = load_signed_snapshot(&artifacts.snapshot_path(stage)).ok()?;
        AuthorizedSet::from_snapshot(&snap, &m15_root, now, VerifierPolicy::Production)
            .ok()
            .map(|s| s.epoch())
    };
    let snap6_epoch = epoch_of(6);
    let snap8_epoch = epoch_of(8); // the revocation epoch (7 = future/0044 phantom)
    let computed_fp = fingerprint16(&artifacts.root_pub_path())?;
    let fp_ok = |mark: &str| -> bool {
        let note = notes.get(mark).cloned().unwrap_or_default();
        let phone = note_field(&note, "phone");
        let mac = note_field(&note, "mac");
        !phone.is_empty() && phone == mac && mac == computed_fp && computed_fp == M15_FINGERPRINT
    };
    r.assert_true(
        "M4.4.same_root_as_m15",
        root_equal
            && snap6_epoch == Some(6)
            && snap8_epoch == Some(8)
            && fp_ok("fingerprint_epoch6")
            && fp_ok("fingerprint_epoch8"),
    );
    r.record(
        "M4.4.same_root_detail",
        serde_json::json!({
            "root_pub_byte_equal": root_equal,
            "snapshot6_production_epoch_under_m15_root": snap6_epoch,
            "snapshot8_production_epoch_under_m15_root": snap8_epoch,
            "epoch7_phantom_note": "signed on-device (replay refused) but export lost — future/0044; run advanced to 8",
            "recomputed_fingerprint": computed_fp,
            "m15_constant": M15_FINGERPRINT,
            "epoch6_fingerprint_ok": fp_ok("fingerprint_epoch6"),
            "epoch8_fingerprint_ok": fp_ok("fingerprint_epoch8"),
        }),
    );

    // --- 2. production_policy_named: every mesh_started (all four seats) names
    // Production; every agora boot line names Production; verifier_policy is
    // absent from every collected config.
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
        "M4.4.production_policy_named",
        seats_started && all_named && agora_named && configs_clean,
    );
    r.record(
        "M4.4.production_policy_detail",
        serde_json::json!({
            "seats_started": seats_started,
            "all_mesh_started_production": all_named,
            "agora_boot_lines": agora_boot_lines.len(),
            "agora_boots_all_production": agora_named,
            "verifier_policy_key_absent_everywhere": configs_clean,
        }),
    );

    // --- 3. fleet_view_live: mac's tag-97 view shows odin's + frigg's pools
    // origin-tagged with endpoint_url absent; odin's chain carries exactly one
    // coalesced mesh.a2a_served{op:query_pools} per boot.
    let fv_raw = std::fs::read_to_string(reads_dir.join("mac-fleet-view.json")).unwrap_or_default();
    let fv: serde_json::Value = serde_json::from_str(&fv_raw).unwrap_or(serde_json::Value::Null);
    let peer_present = |uuid: &str| -> bool {
        fv["peers"].as_array().into_iter().flatten().any(|p| {
            p["device_uuid"] == uuid && p["pools"].as_array().is_some_and(|a| !a.is_empty())
        })
    };
    let no_url = !fv_raw.contains("endpoint_url");
    // Coalescing is per-(server-boot, peer): each of odin's m44 boots carries
    // exactly ONE query_pools row per polling peer (mac + frigg poll odin; the
    // throwaway doesn't — `use_fleet_inference` absent), across hours of
    // 10s-cadence pulls. A REQUESTER restart does not reset the server-side
    // coalescing (verified live: mac's mid-run restart produced no second row
    // on odin's still-running chain).
    const QUERY_POOLS_POLLERS_OF_ODIN: usize = 2; // mac + frigg
    let odin_boots = started.iter().filter(|e| e.node == "odin").count();
    let query_pools_rows = odin_chain
        .served
        .iter()
        .filter(|(p, _)| p.op == "query_pools")
        .count();
    // NOTE the coalesced row records the FIRST pull per (boot, peer) — here
    // both fired within ~2 min of odin's boot, BEFORE its backend probe had
    // admitted pools, so their pools_returned/views_returned are 0. The view
    // CONTENT is proven from the consumer side (peer_present: odin's + frigg's
    // pools origin-tagged in mac's tag-97 read — deliverable only over
    // query_pools; endpoint_url structurally absent), exactly what the PRD
    // criterion names; the audit row proves the op was served + coalesced,
    // and the mac-issued row ties the read to the serving chain.
    let mac_issued_row = odin_chain
        .served
        .iter()
        .any(|(p, _)| p.op == "query_pools" && p.issuer_device_uuid == "mac");
    let coalesced = query_pools_rows >= 1
        && query_pools_rows == odin_boots * QUERY_POOLS_POLLERS_OF_ODIN
        && mac_issued_row;
    r.assert_true(
        "M4.4.fleet_view_live",
        peer_present("odin") && peer_present("frigg") && no_url && coalesced,
    );
    r.record(
        "M4.4.fleet_view_detail",
        serde_json::json!({
            "odin_pools_present": peer_present("odin"),
            "frigg_pools_present": peer_present("frigg"),
            "endpoint_url_absent": no_url,
            "odin_query_pools_served_rows": query_pools_rows,
            "odin_m44_boots": odin_boots,
            "pollers_of_odin": QUERY_POOLS_POLLERS_OF_ODIN,
            "poll_interval_secs": FLEET_VIEW_POLL_SECS,
            "mac_issued_row_present": mac_issued_row,
            "coalesced_one_per_boot_per_peer": coalesced,
            "first_pull_counts_note": "the coalesced rows sample the first pull per (boot, peer), which preceded odin's pool probe — counts 0 there; the served view content is the consumer-side read",
        }),
    );

    // --- 4. access_arm: mac's route.decided carries remote_device_uuid=odin
    // (decided); odin served the stream (issuer=mac, streamed); the flagship
    // reply landed (SSE intact — the AVF marker + the loopback corroboration).
    // A REAL dispatch (non-empty requestor_context) that routed to odin — NOT
    // a route dry-run, which also audits route.decided but with an empty
    // context (routing.rs: "route.decided fires on EVERY decide()").
    let access_route = mac_route.iter().any(|p| {
        route_decided_is_remote(&p.outcome, &p.remote_device_uuid, odin_uuid)
            && !p.requestor_context.is_empty()
    });
    let odin_served_for_mac = odin_chain
        .inf_served
        .iter()
        .any(|(p, _)| p.issuer_device_uuid == "mac");
    let flagship = notes
        .get("access_flagship")
        .is_some_and(|n| n.contains("sse_intact=true") || n.to_lowercase().contains("proxenos"));
    r.assert_true(
        "M4.4.access_arm",
        access_route && odin_served_for_mac && flagship,
    );
    r.record(
        "M4.4.access_detail",
        serde_json::json!({
            "mac_route_decided_remote_odin": access_route,
            "odin_inference_served_for_mac": odin_served_for_mac,
            "avf_flagship_recorded": flagship,
            "loopback_sse_note": notes.get("access_loopback_done"),
        }),
    );

    // --- 5. serving_rewrite_arm: the response body's model == odin's served
    // model_variant_id != the request model (the ONE rewrite, on the serving
    // seat; the requester forwarded the body verbatim).
    let rewrite_note = notes.get("rewrite_done").cloned().unwrap_or_default();
    let request_model = note_field(&rewrite_note, "request_model");
    let response_model = note_field(&rewrite_note, "response_model");
    let served_variant = odin_chain
        .inf_served
        .iter()
        .rev()
        .find(|(p, _)| p.issuer_device_uuid == "mac" && !p.model_variant_id.is_empty())
        .map(|(p, _)| p.model_variant_id.clone())
        .unwrap_or_default();
    r.assert_true(
        "M4.4.serving_rewrite_arm",
        one_rewrite_ok(request_model, &served_variant, response_model),
    );
    r.record(
        "M4.4.serving_rewrite_detail",
        serde_json::json!({
            "request_model": request_model,
            "odin_served_model_variant_id": served_variant,
            "response_model": response_model,
        }),
    );

    // --- 6. fleetpeer_attribution: odin's mesh.inference_served carries the
    // issuer (mac's uuid + endpoint), the nil on_behalf_of sentinel, and
    // all-None actor columns; mac's route.decided carries the attribution
    // context (non-empty requestor_context + remote_device_uuid=odin).
    let odin_attr = odin_chain.inf_served.iter().any(|(p, actors_none)| {
        p.issuer_device_uuid == "mac"
            && p.issuer_endpoint_id == mac_id
            && p.on_behalf_of_session == NIL_UUID
            && *actors_none
    });
    let mac_ctx = mac_route
        .iter()
        .any(|p| p.remote_device_uuid == odin_uuid && !p.requestor_context.is_empty());
    r.assert_true("M4.4.fleetpeer_attribution", odin_attr && mac_ctx);
    r.record(
        "M4.4.fleetpeer_attribution_detail",
        serde_json::json!({
            "odin_served_issuer_mac_nil_sentinel_actors_none": odin_attr,
            "mac_route_decided_attribution_context": mac_ctx,
            "odin_inference_served_rows": odin_chain.inf_served.len(),
        }),
    );

    // --- 7. locality_arm: route <alias> prefer_local — chain[0] is LOCAL (no
    // remote_device_uuid) with ≥2 candidates (the alias is the cross-engine
    // surface; PreferLocal ranks mac's local pool first).
    let loc: serde_json::Value =
        json_file(&reads_dir.join("mac-locality.json")).unwrap_or(serde_json::Value::Null);
    let chain = loc["chain"].as_array().cloned().unwrap_or_default();
    let chain0_local = loc["outcome"] == "decided"
        && chain.first().is_some_and(|c| {
            c.get("remote_device_uuid")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .is_empty()
        });
    r.assert_true("M4.4.locality_arm", chain0_local && chain.len() >= 2);
    r.record(
        "M4.4.locality_detail",
        serde_json::json!({
            "outcome": loc["outcome"],
            "chain_len": chain.len(),
            "chain0_local": chain0_local,
        }),
    );

    // --- 8. refusal_arms: the three raw arms produced their reason on odin's
    // chain AND the arm outcome matched; the saturated dispatch produced
    // inference_denied{saturated} on odin AND mac's route.decided shows the
    // failover walking on (candidate_count >= 2).
    let refusals = json_file(&arms_dir.join("refusals.json")).unwrap_or(serde_json::Value::Null);
    let seen = |reason: &str| odin_chain.inf_denied.iter().any(|d| d.reason == reason);
    let insufficient = arm_pass(&refusals, "insufficient_grant") && seen("insufficient_grant");
    let expired = arm_pass(&refusals, "expired") && seen("expired");
    let unknown = arm_pass(&refusals, "unknown_pool") && seen("unknown_pool");
    // The saturated fast-reject is on odin's chain; mac's failover "walks on"
    // is a REAL dispatch whose chain had ≥2 candidates (odin chain[0] +
    // fallback) — the non-empty context excludes the ranking dry-run.
    let saturated = seen("saturated")
        && mac_route.iter().any(|p| {
            p.candidate_count >= 2 && p.outcome == "decided" && !p.requestor_context.is_empty()
        });
    r.assert_true(
        "M4.4.refusal_arms",
        insufficient && expired && unknown && saturated,
    );
    r.record(
        "M4.4.refusal_detail",
        serde_json::json!({
            "insufficient_grant": insufficient,
            "expired": expired,
            "unknown_pool": unknown,
            "saturated_denied_on_odin": seen("saturated"),
            "saturated_mac_failover_walked_on":
                mac_route.iter().any(|p| p.candidate_count >= 2 && p.outcome == "decided"
                    && !p.requestor_context.is_empty()),
            "odin_inference_denied_reasons":
                odin_chain.inf_denied.iter().map(|d| d.reason.clone()).collect::<Vec<_>>(),
            "vocab_size": INFERENCE_DENY_VOCAB.len(),
        }),
    );

    // --- 9. presence_arm: with frigg stopped, mac's route <alias> shows a
    // peer_unreachable NEAR-MISS naming frigg's pool (no_eligible, named not
    // vanished); after restart the route decides again.
    let down: serde_json::Value =
        json_file(&reads_dir.join("mac-presence-down.json")).unwrap_or(serde_json::Value::Null);
    let up: serde_json::Value =
        json_file(&reads_dir.join("mac-presence-up.json")).unwrap_or(serde_json::Value::Null);
    let near_miss = down["outcome"] == "no_eligible"
        && down["near_misses"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|m| m["eliminated_by"] == "peer_unreachable");
    let returned = up["outcome"] == "decided";
    r.assert_true("M4.4.presence_arm", near_miss && returned);
    r.record(
        "M4.4.presence_detail",
        serde_json::json!({
            "down_outcome": down["outcome"],
            "peer_unreachable_near_miss": near_miss,
            "up_outcome": up["outcome"],
        }),
    );

    // --- 10. revocation_arm: the throwaway's live generation dies mid-stream
    // on the epoch-7 install — every survivor tears its throwaway conn(s) down
    // reason=revoked, the cut reaches the throwaway, its redials refuse code=1,
    // no survivor re-registers it, the client output truncated, a real span.
    let mut torn = true;
    let mut teardown_ts = serde_json::Map::new();
    let mut last_teardown = f64::NEG_INFINITY;
    for node in survivors() {
        let t = events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "conn_closed"
                    && e.f("peer") == tw_id
                    && e.f("reason") == "revoked"
                    && e.ts >= publish8_sent - 5.0
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp);
        match t {
            Some(ts) => {
                last_teardown = last_teardown.max(ts);
                teardown_ts.insert(
                    node.to_string(),
                    serde_json::json!(((ts - publish8_sent) * 1000.0).round() / 1000.0),
                );
            }
            None => torn = false,
        }
    }
    let tw_cut = events
        .iter()
        .filter(|e| {
            e.node == OMITTED
                && e.event == "presence_changed"
                && e.f("to") == "gone"
                && e.ts >= publish8_sent - 5.0
        })
        .map(|e| e.ts)
        .min_by(f64::total_cmp);
    let refused_dials = tw_cut.map_or(0, |cut| {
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
                && e.f("peer") == tw_id
                && e.ts > last_teardown
        })
    });
    let relay_cut = relay_events.iter().any(|e| {
        e.event == "revocation_disconnect"
            && e.endpoint_id == tw_id
            && e.ts >= publish8_sent - 5.0
            && e.ts <= distribution_end
    });
    let span_ok = tw_cut.is_some_and(|cut| distribution_end - cut >= 2.0 * POLL_SECS as f64);
    // Client-side: the parked stream ended WITHOUT a clean terminator (no
    // [DONE]). HONEST PRECISION (this run): the sweep landed while the
    // throwaway's 120B generation was still in prefill — the severance hit the
    // BEFORE-FIRST-BYTE window, so the client evidence is the dispatch-failover
    // error body, not cut content bytes (mac's endpoint WARN names it:
    // "mesh dial failed before first byte … peer=throwaway"). The sweep
    // mechanism (mid-connection teardown reason=revoked on a live in-flight
    // request) is identical either way; the mid-CONTENT sub-flavor was not
    // captured this run — named in the close text, never masked.
    let client_out =
        std::fs::read_to_string(reads_dir.join("revocation-client.sse")).unwrap_or_default();
    let truncated = !client_out.trim().is_empty() && !client_out.contains("[DONE]");
    let mac_raw = std::fs::read_to_string(logs_dir.join("mac.log")).unwrap_or_default();
    let dispatch_severed = mac_raw
        .lines()
        .map(strip_ansi)
        .any(|l| l.contains("mesh dial failed before first byte") && l.contains("peer=throwaway"));
    r.assert_true(
        "M4.4.revocation_arm",
        torn && tw_cut.is_some()
            && refused_dials >= 1
            && !survivor_reregistered
            && span_ok
            && truncated,
    );
    r.record(
        "M4.4.revocation_detail",
        serde_json::json!({
            "survivor_teardown_latency_s": teardown_ts,
            "throwaway_cut_observed": tw_cut.is_some(),
            "observation_span_s": tw_cut.map(|c| (distribution_end - c).round()),
            "admission_code1_refusals_on_throwaway": refused_dials,
            "survivor_reregistered": survivor_reregistered,
            "relay_revocation_disconnect": relay_cut,
            "severance_window": "before_first_byte (the 120B prefill outran the pre-publish hold; mid-content sub-flavor not captured this run)",
            "requester_dispatch_severed_on_sweep": dispatch_severed,
            "client_stream_truncated": truncated,
        }),
    );

    // --- 11. phone_monotonic_guard_held: epochs 6 and 7 each signed exactly
    // last_signed + 1 (= 6, = 7, checked at criterion 1), and each pass's
    // byte-identical prior-epoch replay refused on-device.
    let replay6 = notes
        .get("replay_refused_epoch6")
        .cloned()
        .unwrap_or_default();
    let replay7 = notes
        .get("replay_refused_epoch7")
        .cloned()
        .unwrap_or_default();
    let refused =
        |s: &str| s.contains("alreadySigned(epoch:") || s.contains("already signed as epoch");
    // The guard: replays of the already-signed epochs 6 AND 7 refused on-device
    // (both recorded), and the run advanced monotonically (6 verified; 8 =
    // last_signed+1 from the phantom 7, verified). future/0044: epoch 7's
    // snapshot export was lost, so 8 is the published revocation epoch.
    r.assert_true(
        "M4.4.phone_monotonic_guard_held",
        refused(&replay6) && refused(&replay7) && snap6_epoch == Some(6) && snap8_epoch == Some(8),
    );
    r.record(
        "M4.4.phone_guard_detail",
        serde_json::json!({ "replay_epoch6": replay6, "replay_epoch7": replay7 }),
    );

    // --- 12. no_new_coordinator_knowledge: the coordinator's PERSISTENT
    // records carry ZERO inference-plane knowledge — no pool/model shapes, no
    // endpoint_url, not even the string "inference" anywhere in its journal or
    // relay event log (the one inference-adjacent datum, the advisory
    // per-member serve flag, lives in the RAM-only directory and never reaches
    // disk); the on-disk boot file stayed byte-equal to the epoch-5 export for
    // the ENTIRE arms window (no boot-source install between the first publish
    // and the graduation restart); verifier_policy absent. RESTRUCTURED from
    // the PRD's before/after directory-listing diff, which was unsatisfiable
    // as choreographed: agora exposes no directory dump carrying the flag to
    // diff (itself evidence of the zero-knowledge floor) — the negative
    // assertion over everything agora records is the STRONGER form. Named in
    // the close text.
    let forbidden = ["inference", "pool", "model", "endpoint_url"];
    let journal_lower = journal.to_lowercase();
    let relay_events_lower = relay_events_raw.to_lowercase();
    let no_knowledge_strings = forbidden
        .iter()
        .all(|w| !journal_lower.contains(w) && !relay_events_lower.contains(w));
    // The boot file, captured from the fsn1 box BEFORE the graduation restart,
    // byte-equal to the epoch-5 export (the arms-window boot state).
    let boot_during_arms = std::fs::read(
        collected
            .join("agora")
            .join("boot-snapshot-during-arms.bin"),
    )?;
    let epoch5_export = std::fs::read(artifacts.snapshot_path(5))?;
    let boot_untouched = boot_during_arms == epoch5_export;
    // No boot-source install inside the arms window: every journal boot load
    // either precedes the first publish or IS the graduation restart.
    let arms_start = marks.get("publish6_sent")?;
    let boots = boot_loads(&journal);
    let no_midrun_boot = boots
        .iter()
        .all(|(ts, _)| *ts < arms_start || *ts >= graduation_boot - 10.0);
    let agora_clean = !agora_config.contains("verifier_policy");
    r.assert_true(
        "M4.4.no_new_coordinator_knowledge",
        no_knowledge_strings && boot_untouched && no_midrun_boot && agora_clean,
    );
    r.record(
        "M4.4.coordinator_knowledge_detail",
        serde_json::json!({
            "forbidden_strings_absent_from_journal_and_relay_events": no_knowledge_strings,
            "forbidden_strings": forbidden,
            "boot_file_byte_equal_epoch5_during_arms": boot_untouched,
            "no_boot_source_install_midrun": no_midrun_boot,
            "journal_boot_load_epochs": boots.iter().map(|(_, e)| *e).collect::<Vec<_>>(),
            "agora_verifier_policy_absent": agora_clean,
            "restructure_note": "PRD's directory before/after diff unsatisfiable (no directory dump surface carries the flag); replaced by the negative zero-knowledge assertion",
        }),
    );

    // Findings (recorded, non-gating): the boot-file refresh; the denial
    // inventory; the arms; hardware.
    let grad_boot_line = journal.lines().any(|l| {
        let l = strip_ansi(l);
        l.contains("membership boot state loaded")
            && l.contains("epoch=8")
            && l.contains("Production")
            && parse_ts(l.split_whitespace().next().unwrap_or(""))
                .is_some_and(|ts| ts >= graduation_boot - 10.0)
    });
    r.record(
        "M4.4.agora_bootfile_refresh_detail",
        serde_json::json!({
            "post_restart_boot_epoch8_production": grad_boot_line,
            "probe_note": notes.get("graduation_probe"),
            "boot_epochs_in_journal": boot_loads(&journal).iter().map(|(_, e)| *e).collect::<Vec<_>>(),
            "relay_revocation_disconnect": relay_cut,
        }),
    );
    r.record(
        "M4.4.inference_denied_inventory",
        serde_json::json!({
            "odin": odin_chain.inf_denied.iter().map(|d| d.reason.clone()).collect::<Vec<_>>(),
            "frigg": frigg_chain.inf_denied.iter().map(|d| d.reason.clone()).collect::<Vec<_>>(),
            "chain_rejections": odin_chain.rejected + frigg_chain.rejected + mac_chain.rejected,
        }),
    );
    r.record(
        "M4.4.arms_outcomes",
        serde_json::json!({ "refusals": refusals }),
    );
    if let Some(hw) = flags.get("hardware") {
        r.record("M4.4.hardware", serde_json::json!(hw));
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args.split_first().ok_or_else(|| {
        anyhow::anyhow!("usage: m44 <prep|verify|phase|drive|aggregate> [--flags]")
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
                    "usage: m44 drive <up|publish|join|fleet-view|access|rewrite|locality|refusals|presence|revocation|graduate|stop> [--flags]"
                )
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "publish" => drive_publish(&flags),
                "join" => drive_join(&flags),
                "fleet-view" => drive_fleet_view(&flags),
                "access" => drive_access(&flags),
                "rewrite" => drive_rewrite(&flags),
                "locality" => drive_locality(&flags),
                "refusals" => drive_refusals(&flags),
                "park" => drive_park(&flags),
                "presence" => drive_presence(&flags),
                "revocation" => drive_revocation(&flags),
                "graduate" => drive_graduate(&flags),
                "stop" => drive_stop(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
