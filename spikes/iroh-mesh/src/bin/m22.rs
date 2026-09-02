// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m22 — the byzantion/2.2 recorded run: **automated membership distribution
//! through the fsn1 agora, live** (PRD §2.2; the nine falsifiable criteria).
//!
//! Fleet (composition FIXED at milestone start): `mac` (Apple Silicon, home
//! LAN), `odin` + `deck` (x86_64 Linux, same LAN), `hetz` (fresh Hetzner
//! cx23, public) — real mesh-built proxd seats over the FRESH m22 provision
//! (`mesh-root provision --device mac odin deck hetz agora pub --revoke
//! deck`): agora is an ORDINARY MEMBER (the join-packet rule), `pub` is the
//! Mac-side publisher's own identity (the hermetic full-loop test's external
//! publisher, live). `deck` is the epoch-2 omitted member.
//!
//! Attribution discipline (the m13 lesson on the new channel): consumer
//! `snapshot_path` files are deliberately left at the epoch-1 JOIN file and
//! never touched through the distribution + ZDR windows — every epoch-2
//! install must attribute `source=coordinator`. `snapshot_poll_secs` is
//! deliberately LONG (60 s) so a sub-15 s install is unambiguously
//! PUSH-delivered. NO static `[[mesh.peers]]`: presence dialing is DERIVED
//! (membership ∩ directory — the 2.1 consumer posture, live).
//!
//! The stamped FAULT-INJECT phase (operator-ratified composition): after the
//! distribution + ZDR windows close, mac's snapshot file is overwritten with
//! garbage (decode reject) and then restored (epoch-1 vs installed epoch-2 →
//! rollback reject) — the ONE honest live producer of `mesh.snapshot_rejected`
//! on a seat's chain (the healthy pipeline is structurally rejection-free:
//! agora's verify-on-ingest + the epoch-compared fetch). The file ends
//! byte-identical; the phase is stamped and named in the JSONL.
//!
//! Run order (stage → run → collect; the boxes need nothing mid-window):
//!
//! ```text
//! # 0. provision + stage (fsn1 already cut over to proxenos-agora):
//! cargo run --bin mesh-root -- provision --out ~/m22-artifacts \
//!   --device mac --device odin --device deck --device hetz \
//!   --device agora --device pub --revoke deck
//! cargo run --bin m22 -- prep --artifacts ~/m22-artifacts --out ~/m22-fleet
//! #    rsync each Linux bundle to box:~/m22/, scp the Odin-built proxd in,
//! #    ssh box '~/m22/start.sh'   (hetz: root; odin/deck: user)
//! # 1. mac seat + fleet-up gate (aborts visibly if presence never forms):
//! cargo run --bin m22 -- drive up --phases ~/m22-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd --state-dir ~/m22-fleet/mac/state \
//!   --log ~/m22-fleet/logs/mac.log --artifacts ~/m22-artifacts
//! # 2. publish epoch 2 from the Mac (the pub identity) + observe:
//! cargo run --bin m22 -- drive publish --phases ~/m22-fleet/phases.jsonl \
//!   --artifacts ~/m22-artifacts --agora-id ~/m22-artifacts/agora.endpoint-id
//! # 3. the ZDR leg (agora restarts on its STALE epoch-1 boot file):
//! cargo run --bin m22 -- drive zdr --phases ~/m22-fleet/phases.jsonl \
//!   --restart-cmd "ssh -i ~/.ssh/proxenos-hetzner root@FSN1 systemctl restart proxenos-agora" \
//!   --artifacts ~/m22-artifacts --agora-id ~/m22-artifacts/agora.endpoint-id
//! # 4. the stamped fault-inject phase (mac, local):
//! cargo run --bin m22 -- drive inject --phases ~/m22-fleet/phases.jsonl \
//!   --state-dir ~/m22-fleet/mac/state --log ~/m22-fleet/logs/mac.log \
//!   --artifacts ~/m22-artifacts
//! # 5. stop mac (`drive stop --pid-file ~/m22-fleet/mac.pid`), ssh stop.sh
//! #    on the boxes, collect logs + per-seat state dirs + the fsn1 journal
//! #    (`journalctl -u proxenos-agora -o cat`) + events.jsonl, then:
//! cargo run --bin m22 -- aggregate --logs ~/m22-fleet/logs \
//!   --phases ~/m22-fleet/phases.jsonl --artifacts ~/m22-artifacts \
//!   --collected ~/m22-fleet/collected --agora-journal ~/m22-fleet/fsn1-journal.log \
//!   --relay-events ~/m22-fleet/events.jsonl
//! ```
//!
//! Every criterion is runtime-computed into `results/M2.2.jsonl` (deferred
//! never masks pass; policy AND hardware named per run).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc};
use iroh_mesh_spike::m22::{
    Ev, NODES, OMITTED, POLL_SECS, PUSH_LATENCY_BOUND_SECS, boot_loads, parse_log,
    parse_relay_events, survivors,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::ArtifactsDir;
use prost::Message as _;
use proxenos_proto::audit as audit_proto;

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// Keepalive knobs: the shipped defaults (the m14 posture).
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

/// The marks' notes (last stamp wins), for note-gated criteria (zdr_probe).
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

// ---------------------------------------------------------------- prep ----

/// Per-node bundles: `<out>/<node>/state/` (config.toml + mesh/ join
/// artifacts) plus `start.sh`/`stop.sh` for the Linux seats (transient
/// `systemd-run` unit `m22-proxd`; output APPENDS to `~/m22/<node>.log`).
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(flags.get_or(
        "artifacts",
        &format!("{}/m22-artifacts", std::env::var("HOME")?),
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
        // The epoch-1 JOIN file — required (an empty set cannot admit agora
        // dial-side), then deliberately left stale: everything after arrives
        // coordinator-only (the attribution discipline).
        std::fs::copy(artifacts.snapshot_path(1), mesh.join("snapshot.bin"))?;

        // NO [[mesh.peers]]: dialing is DERIVED (membership ∩ directory —
        // the 2.1 consumer posture). lan_discovery left at its default (ON).
        // The LONG poll makes push attribution unambiguous (sub-15 s install
        // with a 60 s poll = the Notify path, live).
        let config = format!(
            "[mesh]\n\
             verifier_policy = \"allow-dev-software\"\n\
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
                     # m22 {node} — (re)start proxd as a transient unit; the log APPENDS.\n\
                     set -eu\n\
                     BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                     {mgr} stop m22-proxd 2>/dev/null || true\n\
                     {mgr} reset-failed m22-proxd 2>/dev/null || true\n\
                     systemd-run {userflag}--collect --unit m22-proxd \\\n  \
                       sh -c \"exec '$BASE/proxd' --state-dir '$BASE/state' --backend memory \
                     --log-level info,mesh=debug >> '$BASE/{node}.log' 2>&1\"\n\
                     echo \"{node}: m22-proxd started (log: $BASE/{node}.log)\"\n"
                ),
            )?;
            write_executable(
                &dir.join("stop.sh"),
                &format!(
                    "#!/bin/sh\nset -eu\n{mgr} stop m22-proxd\necho \"{node}: m22-proxd stopped\"\n"
                ),
            )?;
        }
        println!("prepared {}", dir.display());
    }
    println!(
        "\nnext: rsync each Linux bundle to box:~/m22/, scp the Odin-built \
         mesh proxd into each (~/m22/proxd), ssh box '~/m22/start.sh', then \
         `drive up` starts the mac seat and gates on fleet-up."
    );
    Ok(())
}

// --------------------------------------------------------------- drive ----

/// Spawn the mac seat, then GATE on fleet-up in its log: `mesh_started`,
/// `coordinator_connected`, and presence Up for every other seat (derived
/// dialing must actually form the fleet — abort visibly, never run hollow).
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

    // The fleet-up gate: the mac view. Presence lines carry the peer's
    // endpoint-id hex; `to=up` is the presence machine's Up arrival.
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
        // Parse, never substring-match: the raw log carries ANSI sequences
        // INSIDE `k=v` pairs (tracing-subscriber colors piped output — the
        // m13 lesson, re-learned live at m22 fleet-up: `to=up` never matches
        // colored bytes; the parser strips first).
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
        Some("mac view: coordinator + 3 peers up"),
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

/// Run coord-publish, echo its output, and return (stdout, publish_sent_ts).
fn run_publisher(cmd: &mut std::process::Command) -> anyhow::Result<String> {
    eprintln!("[{}] $ {cmd:?}", iso_utc(now_unix()));
    let out = cmd.output().context("spawn coord-publish")?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    Ok(stdout)
}

/// Publish epoch 2 (the omitted member's revocation) from the Mac as the
/// `pub` member, stamp the publisher's own timestamps, hold the observation
/// window.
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
            .arg(artifacts.snapshot_path(2))
            .arg("--secret")
            .arg(artifacts.secret_path("pub"))
            .arg("--root-pub")
            .arg(artifacts.root_pub_path())
            .arg("--agora-id")
            .arg(&agora_id)
            .arg("--relay-url")
            .arg(&relay),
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
        result.contains("publish installed epoch=2"),
        "epoch-2 publish did not install: {result}"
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

/// The ZDR leg: restart agora against its STALE epoch-1 boot file, wait one
/// poll bound (a member's `send-me-yours` re-feed), then probe-fetch — the
/// probe must see epoch 2 served again.
fn drive_zdr(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let restart_cmd = flags.require("restart-cmd")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", DEFAULT_RELAY);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let wait = flags.secs("wait-secs", POLL_SECS + 45);

    run_shell(restart_cmd)?;
    stamp(&phases, "agora_restarted", Some(restart_cmd))?;
    countdown("re-feed window (first member poll)", wait);

    // The probe claims epoch 1 — a reconciled agora answers Newer(epoch 2).
    // The probe identity is `pub` admitted via snapshot-2 (it survives).
    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("fetch")
            .arg("--claim-epoch")
            .arg("1")
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(2))
            .arg("--secret")
            .arg(artifacts.secret_path("pub"))
            .arg("--root-pub")
            .arg(artifacts.root_pub_path())
            .arg("--agora-id")
            .arg(&agora_id)
            .arg("--relay-url")
            .arg(&relay),
    )?;
    let result = stdout
        .lines()
        .find(|l| l.starts_with("RESULT"))
        .ok_or_else(|| anyhow::anyhow!("coord-publish printed no RESULT line"))?
        .to_string();
    anyhow::ensure!(
        result.contains("fetch newer epoch=2 verified=true"),
        "probe fetch did not see epoch 2 after the stale restart: {result}"
    );
    stamp(&phases, "zdr_probe", Some(&result))?;
    stamp(&phases, "zdr_end", None)?;
    println!("ZDR leg recorded: {result}");
    Ok(())
}

/// The stamped fault-inject phase (mac, local): garbage → decode reject;
/// restore epoch-1 → rollback reject (installed set is epoch 2). The file
/// ends byte-identical to the join file; the installed set never changes
/// (fail-closed, live).
fn drive_inject(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let log_path = PathBuf::from(flags.require("log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let wait = flags.secs("wait-secs", POLL_SECS + 30);

    let snap_path = state_dir.join("mesh/snapshot.bin");
    let original =
        std::fs::read(&snap_path).with_context(|| format!("read {}", snap_path.display()))?;
    let join = std::fs::read(artifacts.snapshot_path(1))?;
    anyhow::ensure!(
        original == join,
        "{} is NOT the epoch-1 join file before the inject — the no-touch \
         discipline was already broken; aborting (run-invalidating finding)",
        snap_path.display()
    );

    stamp(
        &phases,
        "inject_start",
        Some("mac snapshot.bin <- garbage (decode reject)"),
    )?;
    std::fs::write(&snap_path, b"m22 fault-inject: not a snapshot")?;
    countdown("inject: decode-reject tick", wait);
    let content = std::fs::read_to_string(&log_path).unwrap_or_default();
    if !content.contains("snapshot_rejected") {
        eprintln!(
            "WARNING: no snapshot_rejected in {} yet (aggregate gates)",
            log_path.display()
        );
    }

    std::fs::write(&snap_path, &original)?;
    stamp(
        &phases,
        "inject_restored",
        Some("mac snapshot.bin restored (rollback reject: epoch 1 vs installed 2)"),
    )?;
    countdown("inject: rollback-reject tick", wait);
    anyhow::ensure!(
        std::fs::read(&snap_path)? == original,
        "snapshot.bin drifted after restore"
    );
    stamp(&phases, "inject_end", None)?;
    println!("fault-inject phase recorded (file restored byte-identical)");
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
    let root_pub_hex = hex_of(&artifacts.root_pub()?);

    let publish_sent = marks.get("publish_sent")?;
    let distribution_end = marks.get("distribution_end")?;
    let agora_restarted = marks.get("agora_restarted")?;
    let inject_start = marks.get("inject_start")?;
    let inject_end = marks.get("inject_end")?;

    let mut r = Results::new("M2.2");
    r.note("policy per run: AllowDevSoftware (software roots, honestly named — the SE/Production re-run is 2.4's capstone)".to_string());
    r.note(format!(
        "hardware named: mac (Apple Silicon, home LAN) · odin + deck (x86_64 Linux, same LAN) · \
         hetz (Hetzner cx23 hel1, public) · agora on fsn1 (Hetzner cx23, proxenos-agora service); \
         omitted member: {OMITTED}"
    ));
    r.note(format!(
        "attribution posture: consumer snapshot files = the epoch-1 join file, untouched through \
         distribution+ZDR; snapshot_poll_secs={POLL_SECS} (LONG — a <{PUSH_LATENCY_BOUND_SECS:.0}s \
         install is push-delivered); derived dialing (no static [[mesh.peers]]); lan_discovery default-ON"
    ));
    r.note(
        "the stamped fault-inject phase (mac, post-ZDR) is the run's ONE deliberate fault: \
         garbage then restore on mac's snapshot file — the honest live producer of \
         mesh.snapshot_rejected (the healthy pipeline is structurally rejection-free); \
         no_consumer_file_touches is computed over the distribution+ZDR windows"
            .to_string(),
    );
    r.note(
        "cross-clock latencies (publish_sent = the Mac publisher's clock; installs = seat clocks): \
         NTP-synced boxes, ms-scale residue against a 15 s gate"
            .to_string(),
    );
    r.note(
        "finding (live vs hermetic): the omitted side did NOT see the survivors' code-2 close — \
         CONNECTION_CLOSE delivery is best-effort and the revoked side degraded via keepalive to \
         transport_error(\"timed out\") instead; its refused redials DO name the enforcing \
         component explicitly: peer_closed(code=1, reason=\"unauthorized: endpoint not in mesh \
         membership\"). Criterion 4's evidence model keys on the code-1 refusals + \
         no-survivor-registration, not on code-2 reaching the revoked side"
            .to_string(),
    );
    r.note(
        "finding: cross-LAN mDNS lookup (Mac->Odin) did not resolve in the pre-run smoke; derived \
         dialing rode the directory relay path throughout (mDNS untested-in-run, non-load-bearing)"
            .to_string(),
    );
    for (flag, label) in [
        ("provenance", "binary provenance"),
        ("fsn1-cutover", "fsn1 cutover evidence"),
    ] {
        if let Some(v) = flags.get(flag) {
            r.note(format!("{label}: {v}"));
        }
    }
    if let Some(n) = notes.get("publish_installed") {
        r.note(format!("publisher result: {n}"));
    }

    // --- 1. coordinator_source_install (per surviving seat) + 2. push latency.
    let mut latencies = serde_json::Map::new();
    let mut all_push_bounded = true;
    for node in survivors() {
        let install = events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "snapshot_installed"
                    && e.f("epoch") == "2"
                    && e.f("source") == "coordinator"
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp);
        r.assert_true(
            &format!("M2.2.coordinator_source_install_{node}"),
            install.is_some(),
        );
        match install {
            Some(ts) => {
                let latency = ts - publish_sent;
                if !(-5.0..=PUSH_LATENCY_BOUND_SECS).contains(&latency) {
                    all_push_bounded = false;
                }
                latencies.insert(
                    node.to_string(),
                    serde_json::json!((latency * 1000.0).round() / 1000.0),
                );
            }
            None => all_push_bounded = false,
        }
    }
    r.assert_true("M2.2.push_latency_within_poll_bound", all_push_bounded);
    r.record(
        "M2.2.push_latency_detail_s",
        serde_json::json!({
            "per_seat": latencies, "gate_s": PUSH_LATENCY_BOUND_SECS, "poll_s": POLL_SECS,
        }),
    );

    // --- 3. omitted_member_torn_down: every survivor closes its omitted-peer
    // conn(s) with reason=revoked (the sweep, immediate on coordinator install).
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
    r.assert_true("M2.2.omitted_member_torn_down", torn);
    r.record(
        "M2.2.teardown_latency_detail_s",
        serde_json::Value::Object(teardown_ts),
    );

    // --- 4. omitted_redial_refused. The LIVE evidence model (run-surfaced,
    // m22): the omitted side experiences the survivors' code-2 sweep as
    // keepalive death (`transport_error("timed out")`) — the CONNECTION_CLOSE
    // frame is best-effort and was not processed live (the hermetic runs see
    // code=2; a recorded finding, not a defect). Its redials then complete a
    // TRANSPORT handshake (registering transiently on ITS side) and die
    // milliseconds later with the acceptor's admission close:
    // `peer_closed(code=1, reason="unauthorized: endpoint not in mesh
    // membership")` — the enforcing component naming itself. Gate:
    //   (a) the cut reached the omitted seat (first presence-gone),
    //   (b) >= 1 explicit code-1 refusal on the omitted seat after the cut,
    //   (c) NO survivor ever registers the omitted peer post-teardown
    //       (acceptor-side admission held — the enforcing component),
    //   (d) the omitted seat HOLDS no connection: its last presence state
    //       per survivor inside the window is gone,
    //   (e) a real observation span (>= 2 redial ticks).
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
        "M2.2.omitted_redial_refused",
        omitted_cut.is_some()
            && refused_dials >= 1
            && !survivor_reregistered
            && !omitted_holds_conn
            && span_ok,
    );
    r.record(
        "M2.2.omitted_redial_detail",
        serde_json::json!({
            "omitted_cut_observed": omitted_cut.is_some(),
            "observation_span_s": omitted_cut.map(|c| (distribution_end - c).round()),
            "admission_code1_refusals_on_omitted": refused_dials,
            "survivor_reregistered": survivor_reregistered,
            "omitted_holds_conn_at_window_end": omitted_holds_conn,
        }),
    );

    // --- 5. relay_lockstep_disconnect: agora's own sweep cuts the omitted
    // member at the relay (events.jsonl revocation_disconnect).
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
    r.assert_true("M2.2.relay_lockstep_disconnect", revocation.is_some());
    let denies_after = relay_events
        .iter()
        .filter(|e| e.event == "deny" && e.endpoint_id == omitted_id && e.ts >= publish_sent)
        .count();
    r.record(
        "M2.2.relay_lockstep_detail",
        serde_json::json!({
            "revocation_disconnect_latency_s":
                revocation.map(|t| ((t - publish_sent) * 1000.0).round() / 1000.0),
            "post_publish_denies_for_omitted": denies_after,
        }),
    );

    // --- 6. stale_restart_reconciled: boot at epoch 1 → a member re-feed
    // (`snapshot_installed source=publish epoch=2` in the agora journal) →
    // the probe fetch (stamped with its RESULT note) served epoch 2.
    let stale_boot = boot_loads(&journal)
        .into_iter()
        .find(|(ts, epoch)| *ts >= agora_restarted - 10.0 && *epoch == 1);
    let refeed = events
        .iter()
        .filter(|e| {
            e.node == "fsn1"
                && e.target == "agora"
                && e.event == "snapshot_installed"
                && e.f("source") == "publish"
                && e.f("epoch") == "2"
                && e.ts >= agora_restarted - 10.0
        })
        .map(|e| e.ts)
        .min_by(f64::total_cmp);
    let probe_ok = notes
        .get("zdr_probe")
        .is_some_and(|n| n.contains("fetch newer epoch=2 verified=true"));
    r.assert_true(
        "M2.2.stale_restart_reconciled",
        stale_boot.is_some() && refeed.is_some() && probe_ok,
    );
    r.record(
        "M2.2.zdr_detail",
        serde_json::json!({
            "stale_boot_epoch1": stale_boot.is_some(),
            "refeed_latency_s": stale_boot
                .zip(refeed)
                .map(|((b, _), f)| ((f - b) * 1000.0).round() / 1000.0),
            "probe_note": notes.get("zdr_probe"),
        }),
    );

    // --- 7. audit_kinds_recorded: the three kinds on the mac seat's chain
    // with correct payloads.
    let db = collected.join("mac").join("state.db");
    let rows = read_audit_rows(&db)?;
    let installed_ok = rows.installed.iter().any(|p| {
        p.epoch == 2
            && p.source == "coordinator"
            && p.authority_key_hex == root_pub_hex
            && p.members == 5
    });
    let removed_ok = rows
        .removed
        .iter()
        .any(|p| p.peer_endpoint_id == omitted_id && p.epoch == 2);
    let rejected_decode = rows
        .rejected
        .iter()
        .any(|p| p.source == "file" && p.reason.starts_with("decode:"));
    let rejected_rollback = rows
        .rejected
        .iter()
        .any(|p| p.source == "file" && p.reason.starts_with("rollback_refused:"));
    r.assert_true(
        "M2.2.audit_kinds_recorded",
        installed_ok && removed_ok && rejected_decode && rejected_rollback,
    );
    r.record(
        "M2.2.audit_chain_detail",
        serde_json::json!({
            "db": db.display().to_string(),
            "installed": rows.installed.iter().map(|p| serde_json::json!({
                "epoch": p.epoch, "members": p.members, "source": p.source,
                "authority_matches_root": p.authority_key_hex == root_pub_hex,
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

    // --- 8. policy_named: every seat's mesh_started + agora's boot line.
    let started: Vec<&Ev> = events
        .iter()
        .filter(|e| e.event == "mesh_started")
        .collect();
    let seats_started = NODES.iter().all(|n| started.iter().any(|e| e.node == *n));
    let all_named = started.iter().all(|e| e.f("policy") == "AllowDevSoftware");
    let agora_named = journal
        .lines()
        .any(|l| l.contains("membership boot state loaded") && l.contains("AllowDevSoftware"));
    r.assert_true(
        "M2.2.policy_named",
        seats_started && all_named && agora_named,
    );

    // --- 9. no_consumer_file_touches: collected snapshot files byte-identical
    // to the join file; every file-source install is the one boot install of
    // epoch 1; no seat-side rejection outside the stamped inject phase.
    let join = std::fs::read(artifacts.snapshot_path(1))?;
    let mut files_ok = true;
    for node in NODES {
        let path = collected.join(node).join("mesh").join("snapshot.bin");
        let same = std::fs::read(&path).map(|b| b == join).unwrap_or(false);
        if !same {
            files_ok = false;
        }
        r.record(
            &format!("M2.2.snapshot_file_unchanged_{node}"),
            serde_json::json!(same),
        );
    }
    let mut file_installs_ok = true;
    let mut stray_rejections = 0usize;
    for node in NODES {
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
        if file_installs.len() != starts || file_installs.iter().any(|e| e.f("epoch") != "1") {
            file_installs_ok = false;
        }
        stray_rejections += events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.target == "mesh"
                    && (e.event == "snapshot_rejected" || e.event == "snapshot_rollback_refused")
                    && !(node == "mac" && e.ts >= inject_start - 5.0 && e.ts <= inject_end + 5.0)
            })
            .count();
    }
    r.assert_true(
        "M2.2.no_consumer_file_touches",
        files_ok && file_installs_ok && stray_rejections == 0,
    );
    r.record(
        "M2.2.no_touch_detail",
        serde_json::json!({
            "files_match_join": files_ok,
            "file_installs_are_boot_only": file_installs_ok,
            "rejections_outside_inject_phase": stray_rejections,
        }),
    );

    // Findings (recorded, non-gating).
    let omitted_final_epoch = events
        .iter()
        .rfind(|e| e.node == OMITTED && e.event == "snapshot_installed")
        .map(|e| e.f("epoch").to_string());
    r.record(
        "M2.2.omitted_final_epoch",
        serde_json::json!(omitted_final_epoch),
    );
    let notify = events
        .iter()
        .find(|e| e.node == "fsn1" && e.event == "notify_pushed" && e.f("epoch") == "2");
    r.record(
        "M2.2.agora_notify_pushed",
        serde_json::json!(notify.map(|e| e.f("peers").to_string())),
    );

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("usage: m22 <prep|phase|drive|aggregate> [--flags]"))?;
    match sub.as_str() {
        "prep" => prep(&Flags::parse(rest)?),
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
                anyhow::anyhow!("usage: m22 drive <up|publish|zdr|inject|stop> [--flags]")
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "publish" => drive_publish(&flags),
                "zdr" => drive_zdr(&flags),
                "inject" => drive_inject(&flags),
                "stop" => drive_stop(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
