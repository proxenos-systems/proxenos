// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m65 — the byzantion/6.5 recorded run: **the operator drives the fleet
//! from the app** (PRD §6.5; the capstone — its close IS the phase close at
//! `0.18.0`).
//!
//! One recorded run proves the phase-6 fleet UI end-to-end over the shipped
//! 6.1–6.4 wire, under `Production` + the durable iPhone SE root: the Fleet
//! pane renders the REAL fleet (epoch 11, the durable five, the fsn1-only
//! ceiling, per-peer presence with paths — cross-checked against the
//! test-client tag-98 read of the same seat); a peer killed mid-view walks
//! `degraded` → `gone`/`keepalive_timeout` with an advancing last-transition
//! inside the TUNED keepalive bound, and a clean stop renders the immediate
//! `peer_closed` variant; a UDP-blocked peer renders "relay (fsn1)" beside a
//! LAN peer's "direct"; a relay-selection narrow + restore round-trips
//! through the app's editor AND ITS RESTART BUTTON with `config.toml`
//! differing ONLY in the `relay_selection` key; the same two arms repeat on
//! the Linux app (odin — the named twin); an epoch-12 ceiling ceremony is
//! composed ENTIRELY IN-APP (6.4 — the paper second region), signed on the
//! phone (fingerprint compare MANDATORY), distributed over the existing
//! channels, and rendered by the pane on the next poll (an epoch-13 revert
//! is the operator's run-time call, recorded when taken); a session WITHOUT
//! `PoolManage` gets `permission_denied` on tag 98, live; and the watched
//! seat's state dir stays byte-unchanged under a pane-watching window with
//! the tag-98 schema pinned fetcher-free (audit kinds STAY 51).
//!
//! Fleet (the m55 end state; roles operator-ratified): `mac` (Apple Silicon —
//! the watched seat, LAUNCHD-MANAGED under `systems.proxenos.daemon` in the
//! OS default state dir so the app's restart affordance is REAL) · `odin`
//! (x86_64 Linux — the twin seat, a `proxd.service` user unit in the Linux
//! default state dir, same reason) · `frigg` (x86_64 Linux — the offline
//! victim, then the UDP-blocked path vehicle) · plus `agora` (fsn1) and
//! `pub` (the presenter). The paper region reuses hel1's name + URL (the box
//! is DELETED — a ceiling statement needs no provisioned relay).
//!
//! Both restart affordances gate on `launchAgent.running &&
//! default_state_dir`, so BOTH app seats live at the OS default state dir
//! (symlinked onto the standing m24 seat state) and run service-managed —
//! prep emits the plist/unit + the install scripts. The dogfood daemon
//! (`systems.proxenos.dogfood`) and any odin offload daemon stop for the
//! window (one daemon per uid socket).
//!
//! Run order (operator GUI/phone legs interleave; every `m65` invocation is
//! from `spikes/iroh-mesh`):
//!
//! ```text
//! # 0. builds: mac `cargo build -p proxenos-daemon --features mesh` (repo root)
//! #    + `cargo build -p proxenos-test-client`; the app dev shell ready
//! #    (`cd app && bunx tauri dev -- --features desktop`); odin builds
//! #    proxd-m65 + proxenos-test-client (tools/fleet/remote-sh), scp the
//! #    frigg bundle. Then mac-side prep (verifies artifacts, stages the
//! #    epoch-11 boot files, emits plist/unit/bundles/fragments):
//! cargo run --bin m65 -- prep --artifacts ~/m24-artifacts --fleet ~/m65-fleet \
//!   --proxd <repo>/target/debug/proxd
//! # 1. staging (operator): stop the dogfood daemon; back up + symlink the
//! #    default state dirs (mac + odin); append mac/keepalive.toml to the mac
//! #    seat's [mesh]; bootstrap the plist; run odin/install-m65.sh + frigg
//! #    start-m65.sh. Then gate fleet-up:
//! cargo run --bin m65 -- drive up --phases ~/m65-fleet/phases.jsonl \
//!   --log ~/m65-fleet/logs/mac.log --artifacts ~/m24-artifacts
//! # 2. pane_live (macOS): wire capture + operator pane confirmation:
//! cargo run --bin m65 -- drive pane --tag macos --phases ... \
//!   --status-cmd "<repo>/target/debug/proxenos-test-client fleet status" \
//!   --out ~/m65-fleet/reads/pane-macos.json
//! cargo run --bin m65 -- phase --file ... --mark pane_macos_confirmed \
//!   --note "epoch=11 members=5 ceiling=fsn1 odin=up frigg=up paths=rendered"
//! # 3. zdr window (during pane-watching): drive zdr --tag pre → watch ≥2 min
//! #    → drive zdr --tag post (default cmd scopes mesh/ + config.toml).
//! # 4. offline_demo: kill leg then clean leg (frigg restarted between):
//! cargo run --bin m65 -- drive offline --mode kill --peer frigg --phases ... \
//!   --status-cmd ... --kill-cmd "ssh dustin@<frigg> '~/m24/kill-m65.sh'" \
//!   --samples-out ~/m65-fleet/reads/offline-kill.jsonl
//! #    restart frigg (start-m65.sh), await up, then:
//! cargo run --bin m65 -- drive offline --mode clean --peer frigg --phases ... \
//!   --status-cmd ... --stop-cmd "ssh dustin@<frigg> '~/m24/stop-m65.sh'" \
//!   --samples-out ~/m65-fleet/reads/offline-clean.jsonl
//! # 5. path_render: frigg block-udp (peer-box-setup.sh, dual-stack, sudo) +
//! #    restart frigg; then:
//! cargo run --bin m65 -- drive path --tag macos --phases ... --status-cmd ... \
//!   --mac-log ~/m65-fleet/logs/mac.log --artifacts ~/m24-artifacts \
//!   --out ~/m65-fleet/reads/path-macos.json
//! #    then unblock + restart frigg; restore the mac keepalive defaults
//! #    (remove the three keys) and `launchctl kickstart -k` the seat — the
//! #    selection arm needs a stable file. (The app's Restart button is
//! #    disabled without a STAGED selection change; the arm's own two
//! #    restarts below are the button clicks.)
//! # 6. selection_edit (macOS; the narrow is the explicit [] opt-out, the
//! #    6.3-recorded demo — coordinator-severed until restore, expected):
//! #    capture at each stage around the operator's app gestures:
//! cargo run --bin m65 -- drive selection --tag macos --stage baseline \
//!   --phases ... --config "<default-state-dir>/config.toml" --status-cmd ... \
//!   --fleet ~/m65-fleet
//! #    stages: baseline → (app: narrow, Save) staged → (app: RESTART BUTTON)
//! #    applied → (app: All authorized, Save) restore-staged → (app: RESTART
//! #    BUTTON) restored. Operator stamps selection_macos_restart_clicked.
//! # 7. the Linux twin on odin (dev build; WEBKIT_DISABLE_DMABUF_RENDERER=1):
//! #    drive pane --tag linux + drive selection --tag linux with
//! #    --status-cmd/"--config-cmd" over ssh; stamps mirror macOS.
//! # 8. compose_ceremony: in-app compose (relays: fsn1 + the hel1 paper row),
//! #    save DIRECTLY to ~/m24-artifacts/request-epoch12.json; then:
//! cargo run --bin m65 -- drive compose --stage request --epoch 12 --phases ... \
//!   --artifacts ~/m24-artifacts
//! #    AirDrop → phone pass (diff renders RELAY rows only; Face ID; sign 12;
//! #    fingerprint compare MANDATORY) → pull snapshot-12.bin back →
//! cargo run --bin m65 -- phase --file ... --mark fingerprint_epoch12 \
//!   --note "phone=<16hex> mac=<16hex>"
//! cargo run --bin m65 -- drive compose --stage signed --epoch 12 --phases ... \
//!   --artifacts ~/m24-artifacts
//! cargo run --bin m65 -- drive publish --epoch 12 --phases ... --artifacts ... \
//!   --relay-url https://fsn1.relay.proxenos.systems \
//!   --mac-log ~/m65-fleet/logs/mac.log
//! cargo run --bin m65 -- drive compose --stage pane --epoch 12 --phases ... \
//!   --status-cmd ... --out ~/m65-fleet/reads/compose-pane-12.json
//! #    (epoch-13 revert: the operator's call — same four steps at --epoch 13.)
//! # 9. read_gate (the live refusal): a same-session revoke-then-read probe:
//! cargo run --bin m65 -- drive readgate --phases ... \
//!   --state-dir "<default-state-dir>" --out ~/m65-fleet/reads/readgate.json
//! # 10. collect (logs/configs/state.dbs: mac + ssh odin/frigg → collected/),
//! #    teardown (stop seats, unblock, restore symlinks + dogfood), fsn1 boot
//! #    file → the final-epoch export:
//! cargo run --bin m65 -- drive graduate --phases ... --artifacts ... \
//!   --restart-cmd "ssh root@fsn1 ..." --claim-epoch 11 --expect-epoch <12|13>
//! # 11. aggregate:
//! cargo run --bin m65 -- aggregate --phases ~/m65-fleet/phases.jsonl \
//!   --reads ~/m65-fleet/reads --arms ~/m65-fleet/arms \
//!   --collected ~/m65-fleet/collected --logs ~/m65-fleet/logs \
//!   --artifacts ~/m24-artifacts --m15-root ~/m15-artifacts/root-pub.sec1 \
//!   --final-epoch <12|13> --keepalive "interval=2 degraded=2 gone=4 poll=2.5" \
//!   --macos-app "dev build (bunx tauri dev -- --features desktop), commit <sha>" \
//!   --linux-app "dev build (distrobox), WEBKIT_DISABLE_DMABUF_RENDERER=1" \
//!   --hardware "iPhone …, iOS …; mac …; odin …; frigg …"
//! ```
//!
//! Every criterion is runtime-computed into `results/M6.5.jsonl` (deferred
//! never masks pass; policy AND hardware named per run). The phase/marks/
//! shell helpers are the m24/m34/m44/m55 bins', copied — the spike's closed
//! milestone bins stay byte-untouched by convention.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc};
use iroh_mesh_spike::m24::note_field;
use iroh_mesh_spike::m55::{V3Request, parse_log, parse_v3_request, relay_homed, verify_v3_parts};
use iroh_mesh_spike::m65::{
    BASELINE_EPOCH, COMPOSE_EPOCH, FSN1, M15_FINGERPRINT, MEMBERS, PAPER, REVERT_EPOCH, SECOND,
    SERVING, VEHICLE, fold_offline, mesh_status_schema_mismatches, only_selection_differs,
    peer_observations, relays_for, split_relay_selection, status_member_uuids, status_peer,
    status_relay_names, status_selection,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{ArtifactsDir, load_signed_snapshot};
use proxenos_ipc::Connection;
use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
use proxenos_proto::ipc as proto;

/// The Fleet pane's fixed poll (byzantion/6.2 — the route-decided-feed
/// precedent). The offline arm's latency claim folds one of these in.
const PANE_POLL_SECS: f64 = 2.5;

/// The runner's own tag-98 sampling cadence during the offline windows.
const SAMPLE_SECS: u64 = 2;

// -------------------------------------------------------------- helpers ----
// (the m24/m34/m44/m55 idioms, copied — closed milestone bins stay frozen)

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

/// Shell out capturing stdout (the m34/m44 run idiom).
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

/// The quiet capture the polls use (no per-iteration echo; a blip is "still
/// waiting", never fatal).
fn capture_quiet(cmd: &str) -> anyhow::Result<String> {
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .with_context(|| format!("spawn {cmd:?}"))?;
    anyhow::ensure!(out.status.success(), "command failed ({})", out.status);
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn read_id(artifacts: &ArtifactsDir, device: &str) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(artifacts.endpoint_id_path(device))
        .with_context(|| format!("read {}", artifacts.endpoint_id_path(device).display()))?
        .trim()
        .to_lowercase())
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

fn run_publisher(cmd: &mut std::process::Command) -> anyhow::Result<String> {
    eprintln!("[{}] $ {cmd:?}", iso_utc(now_unix()));
    let out = cmd.output().context("spawn coord-publish")?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    Ok(stdout)
}

fn ts_ms_of(line: &str) -> Option<f64> {
    line.split_whitespace()
        .find_map(|t| t.strip_prefix("ts_unix_ms=")?.parse::<u64>().ok())
        .map(|ms| ms as f64 / 1000.0)
}

/// Poll a LOCAL log until `check` passes on the parsed events.
fn await_log(
    node: &str,
    log_path: &Path,
    wait: Duration,
    what: &str,
    check: impl Fn(&[iroh_mesh_spike::m55::Ev], &str) -> Result<(), String>,
) -> anyhow::Result<()> {
    let t0 = Instant::now();
    loop {
        let content = std::fs::read_to_string(log_path).unwrap_or_default();
        let events = parse_log(node, &content);
        match check(&events, &content) {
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

// ------------------------------------------------------ tag-98 sampling ----

/// One tag-98 read via the operator-composed status command (the 6.1 wire —
/// `proxenos-test-client … fleet status` locally, or the same over ssh for
/// the odin twin).
fn status_json(status_cmd: &str) -> anyhow::Result<(f64, serde_json::Value)> {
    let unix = now_unix();
    let out = capture_quiet(status_cmd)?;
    let v: serde_json::Value = serde_json::from_str(&out)
        .with_context(|| format!("status command printed non-JSON: {out:?}"))?;
    Ok((unix, v))
}

/// Sample tag-98 on a cadence, appending `{"unix":…,"status":…}` JSONL lines,
/// until `done` passes on the series or the deadline lapses (the series so
/// far is returned either way — the aggregate refolds from the file).
fn sample_until(
    status_cmd: &str,
    out_path: &Path,
    deadline: Duration,
    mut done: impl FnMut(&[(f64, serde_json::Value)]) -> bool,
) -> anyhow::Result<(Vec<(f64, serde_json::Value)>, bool)> {
    let mut samples: Vec<(f64, serde_json::Value)> = Vec::new();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out_path)
        .with_context(|| format!("open {}", out_path.display()))?;
    let t0 = Instant::now();
    loop {
        match status_json(status_cmd) {
            Ok((unix, status)) => {
                writeln!(
                    file,
                    "{}",
                    serde_json::json!({ "unix": unix, "status": status })
                )?;
                samples.push((unix, status));
                if done(&samples) {
                    return Ok((samples, true));
                }
            }
            Err(e) => eprintln!("[{}] sample failed (retrying): {e}", iso_utc(now_unix())),
        }
        if t0.elapsed() > deadline {
            return Ok((samples, false));
        }
        std::thread::sleep(Duration::from_secs(SAMPLE_SECS));
    }
}

fn load_samples(path: &Path) -> anyhow::Result<Vec<(f64, serde_json::Value)>> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let mut out = Vec::new();
    for line in content.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line)?;
        let unix = v["unix"]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("sample line without unix: {line}"))?;
        out.push((unix, v["status"].clone()));
    }
    Ok(out)
}

fn json_file(path: &Path) -> anyhow::Result<serde_json::Value> {
    serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("read {}", path.display()))?,
    )
    .with_context(|| format!("parse {}", path.display()))
}

// ---------------------------------------------------------------- prep ----

/// Mac-side prep against the post-m55 artifacts: verify the input set
/// (the durable five's keys, the epoch-11 export, the M1.5 root), stage the
/// epoch-11 boot file onto the mac seat, create the fleet evidence dirs, and
/// emit the odin/frigg bundles + the mac plist + the keepalive fragment.
/// IDEMPOTENT — existing key material is verified, never rotated.
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let fleet = PathBuf::from(flags.get_or("fleet", &format!("{}/m65-fleet", home())));
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));
    let proxd = PathBuf::from(flags.require("proxd")?);
    let mac_state =
        PathBuf::from(flags.get_or("mac-state", &format!("{}/m24-fleet/mac/state", home())));
    let default_dir = flags.get_or(
        "default-state-dir",
        &format!("{}/Library/Application Support/proxenos", home()),
    );
    let mac_log = fleet.join("logs/mac.log");

    for member in MEMBERS {
        for path in [
            artifacts.capability_secret_path(member),
            artifacts.capability_pub_path(member),
            artifacts.endpoint_id_path(member),
        ] {
            anyhow::ensure!(path.exists(), "missing artifact {}", path.display());
        }
    }
    let root_pub = artifacts.root_pub()?;
    anyhow::ensure!(
        root_pub
            == std::fs::read(&m15_root).with_context(|| format!("read {}", m15_root.display()))?,
        "root-pub.sec1 is NOT byte-equal to the archived M1.5 root — wrong world, stopping"
    );
    let set = production_set(&artifacts, &root_pub, BASELINE_EPOCH as u32)?;
    anyhow::ensure!(
        set.epoch() == BASELINE_EPOCH,
        "snapshot-11 verifies at epoch {} (expected the m55 end state {BASELINE_EPOCH})",
        set.epoch()
    );
    anyhow::ensure!(
        proxd.exists(),
        "--proxd {} not built (repo root: cargo build -p proxenos-daemon --features mesh)",
        proxd.display()
    );
    anyhow::ensure!(
        mac_state.join("mesh").is_dir(),
        "mac seat state {} has no mesh/ (expected the standing m24 seat)",
        mac_state.display()
    );
    println!(
        "artifacts complete; epoch-{BASELINE_EPOCH} export verifies under Production; \
         root byte-equals the M1.5 export (fingerprint {})",
        fingerprint16(&artifacts.root_pub_path())?
    );

    for dir in ["logs", "reads", "arms", "collected", "mac", "odin", "frigg"] {
        std::fs::create_dir_all(fleet.join(dir))?;
    }

    // The mac boot-file refresh (deployment-authored, the fsn1 idiom): boot
    // the run at epoch 11 directly — production installs never rewrite
    // snapshot.bin, so the m55-era boot file would replay the 9→11 climb as
    // noise in every restart this run performs.
    let dest = mac_state.join("mesh/snapshot.bin");
    std::fs::copy(artifacts.snapshot_path(BASELINE_EPOCH as u32), &dest)
        .with_context(|| format!("install epoch-11 boot file -> {}", dest.display()))?;
    println!(
        "mac boot file -> the epoch-{BASELINE_EPOCH} export ({})",
        dest.display()
    );

    // The launchd plist: the REAL restart-affordance shape (6.3's named leg)
    // — label systems.proxenos.daemon, the OS default state dir (symlinked
    // onto the m24 seat), KeepAlive OFF (kickstart -k does kill+start itself;
    // KeepAlive would race the >2 s state-dir lock release).
    let plist = fleet.join("mac/systems.proxenos.daemon.plist");
    std::fs::write(
        &plist,
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>systems.proxenos.daemon</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
    <string>--log-level</string>
    <string>info,mesh=debug</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><false/>
  <key>StandardOutPath</key><string>{}</string>
  <key>StandardErrorPath</key><string>{}</string>
</dict>
</plist>
"#,
            proxd.display(),
            mac_log.display(),
            mac_log.display()
        ),
    )?;

    // The offline arm's TUNED keepalive values (named in the artifact; the
    // demo promise is stated against these, not wall-clock magic). Appended
    // to the mac seat's [mesh]; REMOVED (defaults restored) before the
    // selection arm so its byte-diff window is clean.
    std::fs::write(
        fleet.join("mac/keepalive.toml"),
        "# APPEND to the mac seat's config.toml [mesh] for the offline demo\n\
         # (byzantion/6.5). REMOVE the three keys + restart BEFORE the\n\
         # selection arm. Tuned bound: gone within interval*gone_misses = 8 s\n\
         # + one 2.5 s pane poll.\n\
         keepalive_interval_secs = 2\n\
         keepalive_degraded_misses = 2\n\
         keepalive_gone_misses = 4\n",
    )?;

    // The odin twin bundle: a REAL `proxd.service` user unit (the app's Linux
    // restart affordance refuses transient units) over the Linux default
    // state dir (symlinked onto the standing ~/m24/state seat).
    let odin = fleet.join("odin");
    std::fs::write(
        odin.join("proxd.service"),
        "# ~/.config/systemd/user/proxd.service — the m65 odin twin seat.\n\
         # ExecStart is bare (no --state-dir): proxd resolves the Linux\n\
         # default (~/.local/share/proxenos), which install-m65.sh symlinks\n\
         # onto ~/m24/state — the app's restart affordance requires the\n\
         # default-dir + service-managed shape.\n\
         [Unit]\n\
         Description=Proxenos daemon (m65 twin seat)\n\n\
         [Service]\n\
         ExecStart=%h/m24/proxd-m65 --log-level info,mesh=debug\n\
         StandardOutput=append:%h/m24/odin-m65.log\n\
         StandardError=append:%h/m24/odin-m65.log\n\n\
         [Install]\n\
         WantedBy=default.target\n",
    )?;
    write_executable(
        &odin.join("install-m65.sh"),
        "#!/bin/sh\n\
         # m65 odin — install the twin seat: epoch-11 boot file, the default\n\
         # state-dir symlink, and the proxd.service user unit.\n\
         set -eu\n\
         BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
         if [ -f \"$BASE/snapshot-m65.bin\" ]; then\n  \
           install -m 600 \"$BASE/snapshot-m65.bin\" \"$BASE/state/mesh/snapshot.bin\"\n\
         fi\n\
         DEFAULT=\"${XDG_DATA_HOME:-$HOME/.local/share}/proxenos\"\n\
         if [ -e \"$DEFAULT\" ] && [ ! -L \"$DEFAULT\" ]; then\n  \
           echo \"refusing: $DEFAULT exists and is not a symlink — back it up first\"; exit 1\n\
         fi\n\
         ln -sfn \"$BASE/state\" \"$DEFAULT\"\n\
         mkdir -p \"$HOME/.config/systemd/user\"\n\
         install -m 644 \"$BASE/proxd.service\" \"$HOME/.config/systemd/user/proxd.service\"\n\
         systemctl --user daemon-reload\n\
         systemctl --user stop m44-proxd m55-proxd 2>/dev/null || true\n\
         systemctl --user enable --now proxd.service\n\
         echo \"odin: proxd.service running (log: $HOME/m24/odin-m65.log)\"\n",
    )?;
    write_executable(
        &odin.join("uninstall-m65.sh"),
        "#!/bin/sh\n\
         set -eu\n\
         systemctl --user disable --now proxd.service 2>/dev/null || true\n\
         rm -f \"$HOME/.config/systemd/user/proxd.service\"\n\
         systemctl --user daemon-reload\n\
         DEFAULT=\"${XDG_DATA_HOME:-$HOME/.local/share}/proxenos\"\n\
         if [ -L \"$DEFAULT\" ]; then rm \"$DEFAULT\"; fi\n\
         echo \"odin: twin seat uninstalled (symlink removed if it was ours)\"\n",
    )?;

    // The frigg bundle: the m55 transient shape (no app runs there) + the
    // offline arm's two exits — kill-m65.sh (SIGKILL, no close frame → the
    // keepalive walk) and stop-m65.sh (SIGTERM → the peer_closed variant).
    let frigg = fleet.join("frigg");
    write_executable(
        &frigg.join("start-m65.sh"),
        "#!/bin/sh\n\
         # m65 frigg — (re)start the 6.x proxd as a transient unit; the log\n\
         # APPENDS. Installs the staged epoch snapshot if present.\n\
         set -eu\n\
         BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
         if [ -f \"$BASE/snapshot-m65.bin\" ]; then\n  \
           install -m 600 \"$BASE/snapshot-m65.bin\" \"$BASE/state/mesh/snapshot.bin\"\n\
         fi\n\
         systemctl --user stop m44-proxd m55-proxd 2>/dev/null || true\n\
         systemctl --user stop m65-proxd 2>/dev/null || true\n\
         systemctl --user reset-failed m65-proxd 2>/dev/null || true\n\
         systemd-run --user --collect --unit m65-proxd \\\n  \
           sh -c \"exec '$BASE/proxd-m65' --state-dir '$BASE/state' \
         --log-level info,mesh=debug >> '$BASE/frigg-m65.log' 2>&1\"\n\
         echo \"frigg: m65-proxd started (log: $BASE/frigg-m65.log)\"\n",
    )?;
    write_executable(
        &frigg.join("stop-m65.sh"),
        "#!/bin/sh\nset -eu\nsystemctl --user stop m65-proxd\necho \"frigg: m65-proxd stopped (clean)\"\n",
    )?;
    write_executable(
        &frigg.join("kill-m65.sh"),
        "#!/bin/sh\n\
         # SIGKILL — no close frame reaches any peer; the observing seat\n\
         # walks degraded -> gone/keepalive_timeout (the offline demo).\n\
         set -eu\n\
         systemctl --user kill --signal=SIGKILL m65-proxd\n\
         echo \"frigg: m65-proxd killed (SIGKILL)\"\n",
    )?;
    // Both Linux boxes boot the run at epoch 11 (the same deployment-
    // authored refresh as the mac seat).
    for node in [SERVING, VEHICLE] {
        std::fs::copy(
            artifacts.snapshot_path(BASELINE_EPOCH as u32),
            fleet.join(node).join("snapshot-m65.bin"),
        )?;
    }
    println!(
        "prepared {} + {} (bundles)",
        odin.display(),
        frigg.display()
    );

    println!(
        "\nnext (operator staging):\n\
         1. stop the dogfood daemon:\n\
        \x20   launchctl bootout gui/$(id -u)/systems.proxenos.dogfood\n\
         2. mac default state dir -> the m24 seat (back up anything real):\n\
        \x20   [ -e '{default}' ] && mv '{default}' '{default}.pre-m65'\n\
        \x20   ln -sfn '{mac_state}' '{default}'\n\
         3. append {fleet}/mac/keepalive.toml to the [mesh] table of\n\
        \x20   {mac_state}/config.toml (the tuned offline-demo values).\n\
         4. load the seat plist (the REAL restart-affordance shape):\n\
        \x20   cp {fleet}/mac/systems.proxenos.daemon.plist ~/Library/LaunchAgents/\n\
        \x20   launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/systems.proxenos.daemon.plist\n\
         5. odin: scp proxd-m65 (odin-built) + {fleet}/odin/{{proxd.service,install-m65.sh,uninstall-m65.sh,snapshot-m65.bin}}\n\
        \x20   to ~/m24/, stop any odin offload daemon, run ~/m24/install-m65.sh\n\
         6. frigg: scp proxd-m65 + {fleet}/frigg/{{start,stop,kill}}-m65.sh +\n\
        \x20   snapshot-m65.bin to ~/m24/, run ~/m24/start-m65.sh\n\
         7. gate fleet-up: m65 drive up --phases {fleet}/phases.jsonl \\\n\
        \x20     --log {log} --artifacts {artifacts}",
        default = default_dir,
        mac_state = mac_state.display(),
        fleet = fleet.display(),
        log = mac_log.display(),
        artifacts = artifacts.0.display(),
    );
    Ok(())
}

// --------------------------------------------------------------- drive ----

/// Gate fleet-up in the launchd seat's log: `mesh_started` (Production) +
/// `coordinator_connected` + presence Up for odin AND frigg. The seat itself
/// is launchd-managed (the plist bootstrap is the operator's staging step) —
/// nothing spawns here.
fn drive_up(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let log_path = PathBuf::from(flags.require("log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let wait = flags.secs("wait-secs", 300);

    let peer_ids: Vec<(String, String)> = [SERVING, VEHICLE]
        .iter()
        .map(|n| Ok((n.to_string(), read_id(&artifacts, n)?)))
        .collect::<anyhow::Result<_>>()?;
    await_log(SECOND, &log_path, wait, "fleet-up gate", |events, _| {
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
        Some("launchd seat view: coordinator + odin + frigg up (epoch-11 world)"),
    )?;
    println!("fleet up (the launchd seat's view). The app legs can start.");
    Ok(())
}

/// The pane_live wire capture: poll tag-98 until it reads the m55 end state
/// WITH per-peer paths sampled (path_kind is empty until the first periodic
/// `path_report` — right after fleet-up that can lag the presence walk),
/// then write the capture for the aggregate. The operator confirms the PANE
/// renders the same values and stamps `pane_<tag>_confirmed` (note fields:
/// `epoch=… members=… ceiling=…`).
fn drive_pane(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let tag = flags.get_or("tag", "macos");
    let status_cmd = flags.require("status-cmd")?;
    let out = PathBuf::from(flags.require("out")?);
    let wait = flags.secs("wait-secs", 180);

    let mut expected: Vec<String> = MEMBERS.iter().map(|m| m.to_string()).collect();
    expected.sort();
    let t0 = Instant::now();
    let (unix, status) = loop {
        let (unix, status) = status_json(status_cmd)?;
        let epoch = status["installed_epoch"].as_u64().unwrap_or(0);
        let members = status_member_uuids(&status);
        let authorized = status_relay_names(&status, "authorized");
        // The daemon peers are the NODES minus the watched seat itself (the
        // macOS capture watches mac → odin+frigg; the Linux twin watches
        // odin → mac+frigg). agora/pub never run a daemon — membership rows
        // only.
        let self_uuid = status["device_uuid"].as_str().unwrap_or_default();
        let peers_shaped = iroh_mesh_spike::m65::NODES
            .iter()
            .filter(|n| **n != self_uuid)
            .all(|peer| {
                status_peer(&status, peer).is_some_and(|row| {
                    row["presence"].as_str() == Some("up") && !row["path_kind"].is_null()
                })
            });
        if status["enabled"].as_bool() == Some(true)
            && epoch == BASELINE_EPOCH
            && members == expected
            && authorized == vec![FSN1.0]
            && peers_shaped
        {
            break (unix, status);
        }
        anyhow::ensure!(
            t0.elapsed() < wait,
            "wire never read the m55 end state with paths: epoch={epoch} \
             members={members:?} authorized={authorized:?} peers_shaped={peers_shaped}"
        );
        eprintln!(
            "[{}] pane gate: epoch={epoch} members={} authorized={authorized:?} paths={peers_shaped}",
            iso_utc(now_unix()),
            members.len()
        );
        std::thread::sleep(Duration::from_secs(5));
    };
    let epoch = status["installed_epoch"].as_u64().unwrap_or(0);
    let members = status_member_uuids(&status);
    let authorized = status_relay_names(&status, "authorized");
    std::fs::write(
        &out,
        serde_json::to_vec_pretty(&serde_json::json!({ "unix": unix, "status": status }))?,
    )?;
    stamp(
        &phases,
        &format!("pane_{tag}_wire"),
        Some(&format!(
            "epoch={epoch} members={} authorized={authorized:?}",
            members.len()
        )),
    )?;
    println!(
        "wire capture OK -> {}\n\
         operator: confirm the PANE shows epoch {epoch}, {} members, the fsn1\n\
         ceiling, and per-peer presence with paths, then:\n\
         m65 phase --file {} --mark pane_{tag}_confirmed \\\n\
           --note \"epoch={epoch} members={} ceiling=fsn1 odin=<state> frigg=<state> paths=rendered\"",
        out.display(),
        members.len(),
        phases.display(),
        members.len(),
    );
    Ok(())
}

/// The offline demo: stamp the kill (or clean stop), then sample tag-98 on a
/// 2 s cadence until the victim folds to `gone` (bound + margin), persisting
/// every sample for the aggregate's recompute.
fn drive_offline(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let mode = flags.get_or("mode", "kill");
    let peer = flags.get_or("peer", VEHICLE);
    let status_cmd = flags.require("status-cmd")?;
    let samples_out = PathBuf::from(flags.require("samples-out")?);
    let interval: f64 = flags.get_or("interval-secs", "2").parse()?;
    let gone_misses: f64 = flags.get_or("gone-misses", "4").parse()?;
    // The stated bound: (keepalive interval × gone-misses) + one pane poll
    // for the kill leg; a clean close is immediate (one poll + slack).
    let bound = match mode.as_str() {
        "kill" => interval * gone_misses + PANE_POLL_SECS,
        "clean" => interval + PANE_POLL_SECS,
        other => anyhow::bail!("--mode {other:?} (kill|clean)"),
    };
    let margin = flags.secs("margin-secs", 60).as_secs_f64();
    let cmd = match mode.as_str() {
        "kill" => flags.require("kill-cmd")?,
        _ => flags.require("stop-cmd")?,
    };

    // Baseline: the victim must be up before the exit.
    let (_, status) = status_json(status_cmd)?;
    let row = status_peer(&status, &peer)
        .ok_or_else(|| anyhow::anyhow!("no peer row for {peer} at baseline"))?;
    anyhow::ensure!(
        row["presence"].as_str() == Some("up"),
        "{peer} is not up at baseline: {row}"
    );

    run_shell(cmd)?;
    let kill_unix = stamp(&phases, &format!("offline_{mode}_{peer}"), Some(cmd))?;

    let peer_owned = peer.clone();
    let (samples, reached) = sample_until(
        status_cmd,
        &samples_out,
        Duration::from_secs_f64(bound + margin),
        |samples| {
            fold_offline(&peer_observations(samples, &peer_owned))
                .first_gone
                .is_some()
        },
    )?;
    anyhow::ensure!(
        reached,
        "{peer} never folded to gone (see {})",
        samples_out.display()
    );
    let fold = fold_offline(&peer_observations(&samples, &peer));
    let gone_latency = fold.first_gone.unwrap_or(f64::MAX) - kill_unix;
    let detail = format!(
        "mode={mode} degraded_at={:?} gone_at={:?} reason={:?} latency_s={gone_latency:.1} \
         bound_s={bound:.1} transitions_advanced={}",
        fold.first_degraded, fold.first_gone, fold.gone_reason, fold.transitions_advanced
    );
    stamp(
        &phases,
        &format!("offline_{mode}_{peer}_gone"),
        Some(&detail),
    )?;
    println!(
        "{detail}\noperator: confirm the PANE walked the same states, then stamp\n\
         offline_{mode}_pane_confirmed --note \"<what the pane showed>\""
    );
    Ok(())
}

/// The path_render wire capture: poll until the UDP-blocked peer reads
/// relay-homed via fsn1 while the LAN peer reads direct; cross-check the
/// seat's own `path_report` telemetry in its log.
fn drive_path(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let tag = flags.get_or("tag", "macos");
    let status_cmd = flags.require("status-cmd")?;
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let out = PathBuf::from(flags.require("out")?);
    let wait = flags.secs("wait-secs", 300);

    let relay_url = FSN1.1;
    let deadline = Duration::from_secs(wait.as_secs());
    let t0 = Instant::now();
    let (unix, status) = loop {
        let (unix, status) = status_json(status_cmd)?;
        let vehicle_ok = status_peer(&status, VEHICLE).is_some_and(|p| {
            p["presence"].as_str() == Some("up")
                && relay_homed(
                    p["path_kind"].as_str().unwrap_or_default(),
                    p["relay_url"].as_str().unwrap_or_default(),
                    relay_url,
                )
        });
        let lan_ok = status_peer(&status, SERVING)
            .is_some_and(|p| p["path_kind"].as_str() == Some("direct"));
        if vehicle_ok && lan_ok {
            break (unix, status);
        }
        anyhow::ensure!(
            t0.elapsed() < deadline,
            "path shape not reached within {}s (frigg relay-homed: {vehicle_ok}, odin direct: {lan_ok})",
            wait.as_secs()
        );
        eprintln!(
            "[{}] path gate: frigg_relay={vehicle_ok} odin_direct={lan_ok}",
            iso_utc(now_unix())
        );
        std::thread::sleep(Duration::from_secs(5));
    };
    std::fs::write(
        &out,
        serde_json::to_vec_pretty(&serde_json::json!({ "unix": unix, "status": status }))?,
    )?;

    // The seat's own telemetry names the same path (the 6.2 rendering is a
    // projection of exactly this).
    let frigg_id = read_id(&artifacts, VEHICLE)?;
    let content = std::fs::read_to_string(&mac_log).unwrap_or_default();
    let report = parse_log(SECOND, &content)
        .into_iter()
        .rev()
        .find(|e| {
            e.event == "path_report"
                && e.f("peer") == frigg_id
                && relay_homed(e.f("path_kind"), e.f("relay_url"), relay_url)
        })
        .map(|e| {
            format!(
                "path_kind={} relay_url={} rtt_ms={}",
                e.f("path_kind"),
                e.f("relay_url"),
                e.f("rtt_ms")
            )
        });
    anyhow::ensure!(
        report.is_some(),
        "no relay-homed path_report for {VEHICLE} in {}",
        mac_log.display()
    );
    stamp(
        &phases,
        &format!("path_{tag}_wire"),
        Some(&format!(
            "wire relay-homed + telemetry: {}",
            report.unwrap()
        )),
    )?;
    println!(
        "path capture OK -> {}\noperator: confirm the pane shows frigg \"relay (fsn1)\" and\n\
         odin \"direct\", then stamp path_{tag}_confirmed --note \"frigg=relay (fsn1) odin=direct\"",
        out.display()
    );
    Ok(())
}

/// One selection_edit capture: the config bytes + the tag-98 relay posture at
/// a named stage (the operator's app gestures happen BETWEEN stages). All
/// assertions live in the aggregate; this prints the current posture so the
/// operator sees what the wire says before the next gesture.
fn drive_selection(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let tag = flags.get_or("tag", "macos");
    let stage = flags.require("stage")?;
    let status_cmd = flags.require("status-cmd")?;
    let fleet = PathBuf::from(flags.require("fleet")?);

    let config = match (flags.get("config"), flags.get("config-cmd")) {
        (Some(path), _) => std::fs::read_to_string(path).with_context(|| format!("read {path}"))?,
        (None, Some(cmd)) => run_capture(cmd)?,
        (None, None) => anyhow::bail!("need --config <path> or --config-cmd <shell>"),
    };
    let config_out = fleet.join(format!("arms/selection-{tag}-{stage}.toml"));
    std::fs::write(&config_out, &config)?;

    let (unix, status) = status_json(status_cmd)?;
    let read_out = fleet.join(format!("reads/selection-{tag}-{stage}.json"));
    std::fs::write(
        &read_out,
        serde_json::to_vec_pretty(&serde_json::json!({ "unix": unix, "status": status }))?,
    )?;

    let file_sel = split_relay_selection(&config).selection_lines;
    let wire_sel = status_selection(&status);
    let effective = status_relay_names(&status, "effective");
    let staged_rebind = status["relays"]["staged_rebind"].as_bool().unwrap_or(false);
    stamp(
        &phases,
        &format!("selection_{tag}_{stage}"),
        Some(&format!(
            "file={file_sel:?} wire={wire_sel:?} effective={effective:?} staged_rebind={staged_rebind}"
        )),
    )?;
    println!(
        "stage {stage}: file selection {file_sel:?} · wire selection {wire_sel:?} · \
         effective {effective:?} -> {}",
        config_out.display()
    );
    Ok(())
}

/// The compose arm's three runner stages around the operator's in-app + phone
/// gestures: `request` (the app-saved v3 request preflight), `signed` (the
/// phone export verified at the expected epoch), `pane` (the pane's next-poll
/// world reflects the new ceiling).
fn drive_compose(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let stage = flags.require("stage")?;
    let epoch: u64 = flags.require("epoch")?.parse().context("--epoch")?;
    let expected_relays = relays_for(epoch).ok_or_else(|| {
        anyhow::anyhow!("m65 composes epochs {COMPOSE_EPOCH}/{REVERT_EPOCH}, not {epoch}")
    })?;

    match stage {
        "request" => {
            let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
            let request_path = PathBuf::from(
                flags.get_or(
                    "request",
                    &artifacts
                        .0
                        .join(format!("request-epoch{epoch}.json"))
                        .to_string_lossy(),
                ),
            );
            let request: V3Request = parse_v3_request(
                &std::fs::read(&request_path)
                    .with_context(|| format!("read {}", request_path.display()))?,
            )
            .with_context(|| format!("parse {} as a v3 request", request_path.display()))?;

            // The member rows must be the baseline VERBATIM (the risk-entry
            // gate: name == device_uuid, resolved MOOT at 6.4 — asserted
            // anyway, it is the phone-diff premise).
            let expected: std::collections::BTreeSet<&str> = MEMBERS.into_iter().collect();
            let requested: std::collections::BTreeSet<&str> =
                request.members.iter().map(|m| m.name.as_str()).collect();
            anyhow::ensure!(
                expected == requested,
                "request members {requested:?} != the durable five {expected:?}"
            );
            for member in &request.members {
                let provisioned =
                    std::fs::read_to_string(artifacts.capability_pub_path(&member.name))?;
                anyhow::ensure!(
                    provisioned.trim().to_lowercase() == member.capability_pubkey.to_lowercase(),
                    "member {}: request capability_pubkey != the provisioned .capability.pub",
                    member.name
                );
            }
            anyhow::ensure!(
                request.relays.len() == expected_relays.len(),
                "request carries {} relay row(s); epoch {epoch} expects {}",
                request.relays.len(),
                expected_relays.len()
            );
            for (got, (name, url, _region)) in request.relays.iter().zip(expected_relays) {
                anyhow::ensure!(
                    got.name == *name && iroh_mesh_spike::m55::urls_equal(&got.url, url),
                    "request relay row {:?} != the m65 spec ({name}, {url})",
                    (&got.name, &got.url),
                );
            }
            let fp = fingerprint16(&artifacts.root_pub_path())?;
            stamp(
                &phases,
                &format!("compose_request_{epoch}"),
                Some(&format!(
                    "app-composed request OK: five members verbatim + {} relay row(s)",
                    request.relays.len()
                )),
            )?;
            println!(
                "request OK ({} relay rows). Seat fingerprint (runbook recipe) = {fp}\n\
                 operator: the APP-RENDERED fingerprint and the PHONE's must both equal this.\n\
                 AirDrop {} to the phone; after Face ID + export, stamp BOTH:\n\
                 m65 phase --file {} --mark fingerprint_epoch{epoch} --note \"phone=<16hex> mac={fp}\"\n\
                 m65 phase --file … --mark compose_diff_epoch{epoch} --note \"diff=relay-rows-only members=untouched\"",
                request.relays.len(),
                request_path.display(),
                phases.display(),
            );
        }
        "signed" => {
            let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
            let m15_root = PathBuf::from(flags.get_or(
                "m15-root",
                &format!("{}/m15-artifacts/root-pub.sec1", home()),
            ));
            let request_path = artifacts.0.join(format!("request-epoch{epoch}.json"));
            let request = parse_v3_request(&std::fs::read(&request_path)?)?;
            let root_pub = artifacts.root_pub()?;
            let same_root = root_pub == std::fs::read(&m15_root)?;
            let snapshot_bytes = std::fs::read(artifacts.snapshot_path(epoch as u32))
                .with_context(|| {
                    format!("read {}", artifacts.snapshot_path(epoch as u32).display())
                })?;
            let out = verify_v3_parts(&root_pub, &snapshot_bytes, &request, epoch, now_secs())?;
            for d in &out.details {
                println!("  {d}");
            }
            anyhow::ensure!(
                out.all_ok() && same_root,
                "epoch-{epoch} export verify FAILED (all_ok={}, same_root={same_root})",
                out.all_ok()
            );
            stamp(
                &phases,
                &format!("compose_verified_{epoch}"),
                Some("Production-valid, v3-relay-complete, the SAME M1.5 SE root"),
            )?;
            println!("VERIFY OK — distribute: m65 drive publish --epoch {epoch} …");
        }
        "pane" => {
            let status_cmd = flags.require("status-cmd")?;
            let out = PathBuf::from(flags.require("out")?);
            let wait = flags.secs("wait-secs", 120);
            let expected_names: Vec<&str> = expected_relays.iter().map(|(n, _, _)| *n).collect();
            let t0 = Instant::now();
            let (unix, status) = loop {
                let (unix, status) = status_json(status_cmd)?;
                let e = status["installed_epoch"].as_u64().unwrap_or(0);
                let names = status_relay_names(&status, "authorized");
                if e == epoch && names == expected_names {
                    break (unix, status);
                }
                anyhow::ensure!(
                    t0.elapsed() < wait,
                    "seat never reflected epoch {epoch} + ceiling {expected_names:?} \
                     (last: epoch={e} authorized={names:?})"
                );
                eprintln!(
                    "[{}] compose pane gate: epoch={e} authorized={names:?}",
                    iso_utc(now_unix())
                );
                std::thread::sleep(Duration::from_secs(5));
            };
            std::fs::write(
                &out,
                serde_json::to_vec_pretty(&serde_json::json!({ "unix": unix, "status": status }))?,
            )?;
            stamp(
                &phases,
                &format!("compose_pane_{epoch}"),
                Some(&format!("wire: epoch {epoch}, ceiling {expected_names:?}")),
            )?;
            println!(
                "wire reflects epoch {epoch} + {expected_names:?} -> {}\n\
                 operator: confirm the PANE shows the same on its next poll, then stamp\n\
                 compose_pane_{epoch}_confirmed --note \"epoch={epoch} ceiling={expected_names:?} diff=relay-rows-only\"",
                out.display()
            );
        }
        other => anyhow::bail!("--stage {other:?} (request|signed|pane)"),
    }
    Ok(())
}

/// Publish epoch N from the Mac as the `pub` member under `Production` to
/// fsn1's agora (the standing channel); gate on the watched seat's
/// coordinator-source install. (The m55 drive, epochs swapped.)
fn drive_publish(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let epoch: u32 = flags.require("epoch")?.parse().context("--epoch")?;
    anyhow::ensure!(
        relays_for(epoch as u64).is_some(),
        "m65 publishes epochs {COMPOSE_EPOCH}/{REVERT_EPOCH}"
    );
    let target = flags.get_or("target", "agora");
    let target_id = flags.get_or("target-id", &read_id(&artifacts, &target)?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let relay_url = flags.get_or("relay-url", FSN1.1);

    stamp(&phases, &format!("publish{epoch}_window_start"), None)?;
    let mut cmd = std::process::Command::new(&publisher);
    cmd.arg("publish")
        .arg("--snapshot")
        .arg(artifacts.snapshot_path(epoch))
        .arg("--secret")
        .arg(artifacts.secret_path(iroh_mesh_spike::m65::PRESENTER))
        .arg("--root-pub")
        .arg(artifacts.root_pub_path())
        .arg("--agora-id")
        .arg(&target_id)
        .arg("--relay-url")
        .arg(&relay_url)
        .arg("--policy")
        .arg("production");
    let stdout = run_publisher(&mut cmd)?;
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

    if let Some(mac_log) = flags.get("mac-log") {
        let mac_log = PathBuf::from(mac_log);
        let wait = flags.secs("wait-secs", 240);
        let epoch_s = epoch.to_string();
        await_log(
            SECOND,
            &mac_log,
            wait,
            "watched-seat coordinator-source install gate",
            |events, _| {
                let installed = events.iter().any(|e| {
                    e.event == "snapshot_installed"
                        && e.f("epoch") == epoch_s
                        && e.f("source") == "coordinator"
                });
                if installed {
                    Ok(())
                } else {
                    Err(format!(
                        "snapshot_installed epoch={epoch_s} source=coordinator"
                    ))
                }
            },
        )?;
        stamp(&phases, &format!("epoch{epoch}_mac_installed"), None)?;
    }
    Ok(())
}

/// The read_gate arm, live: ONE session that revokes its own `pool_manage`
/// and then reads tag 98 — the wire answer must be `permission_denied`.
/// (Owner caps re-mint per session, so revoke-then-read must share a
/// session — the test-client CLI can't express it; this probe speaks the
/// same wire.)
fn drive_readgate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let out = PathBuf::from(flags.require("out")?);

    let discovery = state_dir.join("socket-path");
    let socket = PathBuf::from(
        std::fs::read_to_string(&discovery)
            .with_context(|| format!("read discovery file {}", discovery.display()))?
            .trim(),
    );

    let rt = tokio::runtime::Runtime::new()?;
    let evidence = rt.block_on(async {
        let mut conn = Connection::connect(&socket)
            .await
            .map_err(|e| anyhow::anyhow!("connect {}: {e}", socket.display()))?;

        async fn round_trip(
            conn: &mut Connection,
            request_id: u64,
            body: proto::client_frame::Body,
        ) -> anyhow::Result<proto::server_frame::Body> {
            conn.send(&proto::ClientFrame {
                request_id,
                body: Some(body),
            })
            .await
            .map_err(|e| anyhow::anyhow!("send: {e}"))?;
            let resp: proto::ServerFrame = conn
                .recv()
                .await
                .map_err(|e| anyhow::anyhow!("recv: {e}"))?
                .ok_or_else(|| anyhow::anyhow!("daemon closed the connection"))?;
            resp.body
                .ok_or_else(|| anyhow::anyhow!("empty server frame"))
        }

        let opened = match round_trip(
            &mut conn,
            1,
            proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
                client_name: "m65-readgate".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: String::new(),
            }),
        )
        .await?
        {
            proto::server_frame::Body::OpenSession(r) => r,
            other => anyhow::bail!("unexpected OpenSession response: {other:?}"),
        };

        let caps = match round_trip(
            &mut conn,
            2,
            proto::client_frame::Body::ListCapabilities(proto::ListCapabilitiesRequest {
                scope: "session".into(),
            }),
        )
        .await?
        {
            proto::server_frame::Body::ListCapabilities(r) => r.capabilities,
            other => anyhow::bail!("unexpected ListCapabilities response: {other:?}"),
        };
        let pool_manage = caps
            .iter()
            .find(|c| c.grant_kind == "pool_manage" && !c.revoked)
            .ok_or_else(|| anyhow::anyhow!("session holds no live pool_manage capability"))?
            .id
            .clone();

        let cascade = match round_trip(
            &mut conn,
            3,
            proto::client_frame::Body::RevokeCapability(proto::RevokeCapabilityRequest {
                capability_id: pool_manage.clone(),
                reason: "m65 read_gate_arm (self-revoke for the live refusal)".into(),
            }),
        )
        .await?
        {
            proto::server_frame::Body::RevokeCapability(r) => r.cascade_count,
            other => anyhow::bail!("unexpected RevokeCapability response: {other:?}"),
        };

        let refusal = match round_trip(
            &mut conn,
            4,
            proto::client_frame::Body::QueryMeshStatus(proto::QueryMeshStatusRequest {}),
        )
        .await?
        {
            proto::server_frame::Body::Error(e) => (e.code, e.message),
            other => anyhow::bail!("tag 98 ANSWERED for a session without PoolManage: {other:?}"),
        };

        // Best-effort close (the arm's evidence is already in hand).
        let _ = round_trip(
            &mut conn,
            5,
            proto::client_frame::Body::CloseSession(proto::CloseSessionRequest {}),
        )
        .await;

        Ok(serde_json::json!({
            "session_id": opened.session_id,
            "revoked_capability": pool_manage,
            "cascade_count": cascade,
            "error_code": refusal.0,
            "error_message": refusal.1,
        }))
    })?;

    anyhow::ensure!(
        evidence["error_code"].as_str() == Some("permission_denied"),
        "expected permission_denied, got: {evidence}"
    );
    std::fs::write(&out, serde_json::to_vec_pretty(&evidence)?)?;
    stamp(
        &phases,
        "readgate",
        Some(&format!(
            "tag 98 refused: code={} (session {} minus pool_manage)",
            evidence["error_code"].as_str().unwrap_or_default(),
            evidence["session_id"].as_str().unwrap_or_default()
        )),
    )?;
    println!("read gate OK -> {}", out.display());
    Ok(())
}

/// Capture a ZDR state-dir inventory. The default command scopes the watched
/// seat's inventory to `mesh/` + `config.toml` (the m55 lesson: production
/// installs never rewrite `snapshot.bin`; the audit chain is the recorded
/// exclusion — session opens land there by design).
fn drive_zdr(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let tag = flags.require("tag")?;
    let out = PathBuf::from(flags.require("out")?);
    let cmd = match flags.get("cmd") {
        Some(c) => c.to_string(),
        None => {
            let dir = flags.require("state-dir")?;
            format!(
                "cd '{dir}' && {{ find mesh -type f -print0 | xargs -0 shasum -a 256; \
                 shasum -a 256 config.toml; }} | sort -k2"
            )
        }
    };
    let listing = run_capture(&cmd)?;
    std::fs::write(&out, &listing)?;
    stamp(
        &phases,
        &format!("zdr_{tag}"),
        Some(&format!(
            "{} entries -> {}",
            listing.lines().count(),
            out.display()
        )),
    )?;
    Ok(())
}

/// The fsn1 boot-file refresh to the final epoch (the m55 drive): operator
/// restart command, then the fetch probe must see the expected epoch.
fn drive_graduate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let restart_cmd = flags.require("restart-cmd")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", FSN1.1);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let claim = flags.get_or("claim-epoch", &BASELINE_EPOCH.to_string());
    let expect: u32 = flags
        .require("expect-epoch")?
        .parse()
        .context("--expect-epoch")?;
    let mark = flags.get_or("mark", "graduation");
    let wait = flags.secs("wait-secs", 20);

    run_shell(restart_cmd)?;
    stamp(&phases, &format!("{mark}_boot"), Some(restart_cmd))?;
    countdown("agora boot", wait);

    let stdout = run_publisher(
        std::process::Command::new(&publisher)
            .arg("fetch")
            .arg("--claim-epoch")
            .arg(&claim)
            .arg("--snapshot")
            .arg(artifacts.snapshot_path(expect))
            .arg("--secret")
            .arg(artifacts.secret_path(iroh_mesh_spike::m65::PRESENTER))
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
        result.contains(&format!("fetch newer epoch={expect} verified=true")),
        "the boot-file probe did not see epoch {expect} after the restart: {result}"
    );
    stamp(&phases, &format!("{mark}_probe"), Some(&result))?;
    println!("boot-file refresh recorded: {result}");
    Ok(())
}

// ----------------------------------------------------------- aggregate ----

/// One seat's mesh.* chain rows (the zdr window check).
fn read_mesh_rows(db: &Path) -> anyhow::Result<Vec<(String, f64)>> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT event_kind, timestamp FROM audit_entries \
         WHERE event_kind LIKE 'mesh.%' ORDER BY sequence",
    )?;
    let mut out = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let ts_str: String = row.get(1)?;
        out.push((kind, iroh_mesh_spike::m14::parse_ts(&ts_str).unwrap_or(0.0)));
    }
    Ok(out)
}

/// The selection arm's fold over one platform's staged captures: the config
/// byte-diff claim + the wire posture at each stage + the restore identity.
fn selection_fold(
    arms: &Path,
    reads: &Path,
    tag: &str,
) -> anyhow::Result<(bool, serde_json::Value)> {
    let stages = [
        "baseline",
        "staged",
        "applied",
        "restore-staged",
        "restored",
    ];
    let mut configs = Vec::new();
    let mut wires = Vec::new();
    for stage in stages {
        let cfg = arms.join(format!("selection-{tag}-{stage}.toml"));
        configs.push(
            std::fs::read_to_string(&cfg).with_context(|| format!("read {}", cfg.display()))?,
        );
        wires.push(
            json_file(&reads.join(format!("selection-{tag}-{stage}.json")))?["status"].clone(),
        );
    }
    // The byte-diff claim: every capture differs from baseline ONLY in the
    // relay_selection key; restored is byte-IDENTICAL to baseline.
    let only_key = configs
        .iter()
        .all(|c| only_selection_differs(&configs[0], c));
    let restored_identical = configs[4] == configs[0];
    // The wire walk: baseline absent-key → staged still the startup echo
    // (absent) while the FILE carries the narrow → applied = the narrow live
    // (selection present, effective = its intersection) → restored absent
    // again, effective back to the full ceiling.
    let narrow = split_relay_selection(&configs[1]).selection_lines;
    let baseline_absent = status_selection(&wires[0]).is_none()
        && split_relay_selection(&configs[0])
            .selection_lines
            .is_empty();
    let staged_shape = !narrow.is_empty() && status_selection(&wires[1]).is_none();
    let applied_sel = status_selection(&wires[2]);
    // Applied: the narrow is LIVE — selection present and the effective set
    // is exactly authorized ∩ selection (the never-widens rule, live).
    let applied_shape = applied_sel.as_ref().is_some_and(|sel| {
        let auth = status_relay_names(&wires[2], "authorized");
        let expect: Vec<String> = auth.into_iter().filter(|a| sel.contains(a)).collect();
        status_relay_names(&wires[2], "effective") == expect
    });
    let restored_shape = status_selection(&wires[4]).is_none()
        && status_relay_names(&wires[4], "effective") == status_relay_names(&wires[0], "effective");
    let pass = only_key
        && restored_identical
        && baseline_absent
        && staged_shape
        && applied_shape
        && restored_shape;
    Ok((
        pass,
        serde_json::json!({
            "config_only_relay_selection_differs": only_key,
            "restored_byte_identical_to_baseline": restored_identical,
            "narrow_file_lines": narrow,
            "baseline_absent": baseline_absent,
            "staged_file_vs_wire": staged_shape,
            "applied_wire_selection": applied_sel,
            "applied_effective": status_relay_names(&wires[2], "effective"),
            "restored_shape": restored_shape,
        }),
    ))
}

/// The pane arm's fold over one platform's wire capture + the operator's
/// pane-confirmation note.
fn pane_fold(
    reads: &Path,
    notes: &std::collections::HashMap<String, String>,
    tag: &str,
) -> anyhow::Result<(bool, serde_json::Value)> {
    let capture = json_file(&reads.join(format!("pane-{tag}.json")))?;
    let status = &capture["status"];
    let epoch = status["installed_epoch"].as_u64().unwrap_or(0);
    let members = status_member_uuids(status);
    let mut expected: Vec<String> = MEMBERS.iter().map(|m| m.to_string()).collect();
    expected.sort();
    let authorized = status_relay_names(status, "authorized");
    let self_uuid = status["device_uuid"].as_str().unwrap_or_default();
    let peers_shaped = iroh_mesh_spike::m65::NODES
        .iter()
        .filter(|n| **n != self_uuid)
        .all(|p| {
            status_peer(status, p).is_some_and(|row| {
                row["presence"].as_str().is_some_and(|s| !s.is_empty())
                    && !row["path_kind"].is_null()
            })
        });
    let note = notes
        .get(&format!("pane_{tag}_confirmed"))
        .cloned()
        .unwrap_or_default();
    let note_epoch = note_field(&note, "epoch");
    let pass = epoch == BASELINE_EPOCH
        && members == expected
        && authorized == vec![FSN1.0]
        && peers_shaped
        && note_epoch == BASELINE_EPOCH.to_string()
        && note_field(&note, "ceiling") == FSN1.0;
    Ok((
        pass,
        serde_json::json!({
            "wire_epoch": epoch,
            "wire_members": members,
            "wire_authorized": authorized,
            "peers_presence_and_paths": peers_shaped,
            "pane_note": if note.is_empty() { serde_json::Value::Null } else { serde_json::json!(note) },
        }),
    ))
}

#[allow(clippy::too_many_lines)]
fn aggregate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let reads = PathBuf::from(flags.require("reads")?);
    let arms = PathBuf::from(flags.require("arms")?);
    let collected = PathBuf::from(flags.require("collected")?);
    let logs = PathBuf::from(flags.require("logs")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let m15_root_path = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));
    let final_epoch: u64 = flags
        .require("final-epoch")?
        .parse()
        .context("--final-epoch")?;
    anyhow::ensure!(
        final_epoch == COMPOSE_EPOCH || final_epoch == REVERT_EPOCH,
        "--final-epoch must be {COMPOSE_EPOCH} (paper region kept) or {REVERT_EPOCH} (reverted)"
    );
    let keepalive = flags.get_or("keepalive", "interval=2 degraded=2 gone=4 poll=2.5");
    let interval: f64 = note_field(&keepalive, "interval").parse().unwrap_or(2.0);
    let gone_misses: f64 = note_field(&keepalive, "gone").parse().unwrap_or(4.0);
    let kill_bound = interval * gone_misses + PANE_POLL_SECS;
    let now = now_secs();

    let marks = load_marks(&phases)?;
    let notes = load_mark_notes(&phases)?;
    let root_pub = artifacts.root_pub()?;
    let m15_root = std::fs::read(&m15_root_path)?;

    let mut r = Results::new("M6.5");
    r.note(
        "policy per run: Production — verifier_policy ABSENT from every seat [mesh] table; \
         the durable SE root (fsn1 graduated at byzantion/2.4) signs the compose arm's \
         epoch(s). Fleet baseline: the m55 end state (epoch 11, the durable five, fsn1-only)."
            .to_string(),
    );
    r.note(format!(
        "tuned keepalive named (the offline arm's stated bound): {keepalive} → gone within \
         {kill_bound:.1}s of the kill (interval × gone-misses + one {PANE_POLL_SECS}s pane poll); \
         defaults (10/2/4) restored before the selection arm"
    ));
    r.note(format!(
        "the paper second region: {} ({}) — hel1's name + URL reused as a pure ceiling \
         statement, the box DELETED (m55 proved the live-dial half); final epoch this run: \
         {final_epoch} ({})",
        PAPER.0,
        PAPER.1,
        if final_epoch == REVERT_EPOCH {
            "reverted to fsn1-only"
        } else {
            "paper region kept in the ceiling"
        }
    ));
    r.note(
        "6.5 lands NO product code, NO new audit kind (stays 51 — enforced by \
         proto_audited_markers_match_registered_kinds + the daemon's kind-set test), NO \
         proto/migration/dep change: the m65 runner is spike-workspace evidence machinery \
         over the shipped 6.1–6.4 wire (tag 98, the Fleet pane, the selection editor + \
         restart affordance, the in-app composer)."
            .to_string(),
    );
    for (flag, label) in [
        ("macos-app", "macOS app build stated"),
        ("linux-app", "Linux app build stated"),
        ("provenance", "binary provenance"),
    ] {
        if let Some(v) = flags.get(flag) {
            r.note(format!("{label}: {v}"));
        }
    }
    for (mark, label) in [
        ("fingerprint_epoch12", "fingerprint comparison (epoch 12)"),
        ("fingerprint_epoch13", "fingerprint comparison (epoch 13)"),
        (
            "selection_macos_restart_clicked",
            "the macOS restart-button click",
        ),
        (
            "selection_linux_restart_clicked",
            "the Linux restart-button click",
        ),
        ("compose_diff_epoch12", "the phone diff (epoch 12)"),
        ("compose_diff_epoch13", "the phone diff (epoch 13)"),
        ("graduation_probe", "the fsn1 boot-file refresh probe"),
    ] {
        if let Some(n) = notes.get(mark) {
            r.note(format!("{label}: {n}"));
        }
    }

    // The epochs this run signed: 12 always; 13 iff the operator reverted.
    let signed_epochs: Vec<u64> = if final_epoch == REVERT_EPOCH {
        vec![COMPOSE_EPOCH, REVERT_EPOCH]
    } else {
        vec![COMPOSE_EPOCH]
    };

    // --- 1. same_root_as_m15: byte-equal root; the baseline AND every signed
    // export verify under Production against THAT root at their claimed
    // epochs; every fingerprint mark matches the recomputation AND the M1.5
    // constant.
    let root_equal = root_pub == m15_root;
    let epoch_of = |stage: u32| -> Option<u64> {
        let snap = load_signed_snapshot(&artifacts.snapshot_path(stage)).ok()?;
        AuthorizedSet::from_snapshot(&snap, &m15_root, now, VerifierPolicy::Production)
            .ok()
            .map(|s| s.epoch())
    };
    let mut checked_epochs = vec![BASELINE_EPOCH];
    checked_epochs.extend(&signed_epochs);
    let epochs_ok = checked_epochs
        .iter()
        .all(|e| epoch_of(*e as u32) == Some(*e));
    let computed_fp = fingerprint16(&artifacts.root_pub_path())?;
    let fp_ok = |mark: &str| -> bool {
        let note = notes.get(mark).cloned().unwrap_or_default();
        let phone = note_field(&note, "phone");
        let mac = note_field(&note, "mac");
        !phone.is_empty() && phone == mac && mac == computed_fp && computed_fp == M15_FINGERPRINT
    };
    let fps_ok = signed_epochs
        .iter()
        .all(|e| fp_ok(&format!("fingerprint_epoch{e}")));
    r.assert_true("M6.5.same_root_as_m15", root_equal && epochs_ok && fps_ok);
    r.record(
        "M6.5.same_root_detail",
        serde_json::json!({
            "root_pub_byte_equal": root_equal,
            "production_epochs_under_m15_root": checked_epochs.iter().map(|e| epoch_of(*e as u32)).collect::<Vec<_>>(),
            "recomputed_fingerprint": computed_fp,
            "m15_constant": M15_FINGERPRINT,
            "fingerprint_marks_ok": fps_ok,
        }),
    );

    // --- 2. production_policy_named: every seat's mesh_started names
    // Production (mac from the run log; odin/frigg from the collected logs);
    // no collected config carries verifier_policy.
    let mut seats_started = true;
    let mut all_named = true;
    for (node, log) in [
        (SECOND, logs.join("mac.log")),
        (SERVING, collected.join(SERVING).join("odin-m65.log")),
        (VEHICLE, collected.join(VEHICLE).join("frigg-m65.log")),
    ] {
        let content = std::fs::read_to_string(&log)
            .with_context(|| format!("read {} (collect the seat log)", log.display()))?;
        let started: Vec<_> = parse_log(node, &content)
            .into_iter()
            .filter(|e| e.event == "mesh_started")
            .collect();
        seats_started &= !started.is_empty();
        all_named &= started.iter().all(|e| e.f("policy") == "Production");
    }
    let mut configs_clean = true;
    for node in [SECOND, SERVING, VEHICLE] {
        let cfg = collected.join(node).join("config.toml");
        let content = std::fs::read_to_string(&cfg)
            .with_context(|| format!("read {} (collect the seat config)", cfg.display()))?;
        configs_clean &= !content.contains("verifier_policy");
    }
    r.assert_true(
        "M6.5.production_policy_named",
        seats_started && all_named && configs_clean,
    );

    // --- 3. pane_live_arm (macOS).
    let (pane_pass, pane_detail) = pane_fold(&reads, &notes, "macos")?;
    r.assert_true("M6.5.pane_live_arm", pane_pass);
    r.record("M6.5.pane_live_detail", pane_detail);

    // --- 4. offline_demo_arm: the kill leg walks degraded → gone/
    // keepalive_timeout inside the stated bound with advancing transitions;
    // the clean leg renders peer_closed; the operator confirmed the pane.
    let kill_mark = marks.get(&format!("offline_kill_{VEHICLE}"))?;
    let kill_fold = fold_offline(&peer_observations(
        &load_samples(&reads.join("offline-kill.jsonl"))?,
        VEHICLE,
    ));
    let kill_latency = kill_fold.first_gone.unwrap_or(f64::MAX) - kill_mark;
    let kill_ok = kill_fold.first_degraded.is_some()
        && kill_fold
            .first_degraded
            .zip(kill_fold.first_gone)
            .is_some_and(|(d, g)| d <= g)
        && kill_fold
            .gone_reason
            .as_deref()
            .is_some_and(|r2| r2.starts_with("keepalive_timeout"))
        && kill_latency <= kill_bound
        && kill_fold.transitions_advanced;
    let clean_fold = fold_offline(&peer_observations(
        &load_samples(&reads.join("offline-clean.jsonl"))?,
        VEHICLE,
    ));
    let clean_mark = marks.get(&format!("offline_clean_{VEHICLE}"))?;
    let clean_latency = clean_fold.first_gone.unwrap_or(f64::MAX) - clean_mark;
    let clean_ok = clean_fold
        .gone_reason
        .as_deref()
        .is_some_and(|r2| r2.starts_with("peer_closed"));
    let panes_confirmed = notes.contains_key("offline_kill_pane_confirmed")
        && notes.contains_key("offline_clean_pane_confirmed");
    r.assert_true(
        "M6.5.offline_demo_arm",
        kill_ok && clean_ok && panes_confirmed,
    );
    r.record(
        "M6.5.offline_demo_detail",
        serde_json::json!({
            "kill": {
                "degraded_at": kill_fold.first_degraded, "gone_at": kill_fold.first_gone,
                "reason": kill_fold.gone_reason, "latency_s": kill_latency,
                "stated_bound_s": kill_bound, "transitions_advanced": kill_fold.transitions_advanced,
            },
            "clean": {
                "gone_at": clean_fold.first_gone, "reason": clean_fold.gone_reason,
                "latency_s": clean_latency,
            },
            "pane_notes": [notes.get("offline_kill_pane_confirmed"), notes.get("offline_clean_pane_confirmed")],
        }),
    );

    // --- 5. path_render_arm: the wire capture shows the UDP-blocked peer
    // relay-homed via fsn1 beside the LAN peer's direct; the seat's own
    // path_report matched (gated in the drive); the pane note names both.
    let path_capture = json_file(&reads.join("path-macos.json"))?;
    let ps = &path_capture["status"];
    let frigg_relay = status_peer(ps, VEHICLE).is_some_and(|p| {
        relay_homed(
            p["path_kind"].as_str().unwrap_or_default(),
            p["relay_url"].as_str().unwrap_or_default(),
            FSN1.1,
        )
    });
    let odin_direct =
        status_peer(ps, SERVING).is_some_and(|p| p["path_kind"].as_str() == Some("direct"));
    let path_note = notes
        .get("path_macos_confirmed")
        .cloned()
        .unwrap_or_default();
    let path_note_ok = path_note.contains("relay (fsn1)") && path_note.contains("direct");
    let telemetry_ok = notes
        .get("path_macos_wire")
        .is_some_and(|n| n.contains("telemetry"));
    r.assert_true(
        "M6.5.path_render_arm",
        frigg_relay && odin_direct && path_note_ok && telemetry_ok,
    );
    r.record(
        "M6.5.path_render_detail",
        serde_json::json!({
            "frigg_relay_homed_fsn1": frigg_relay,
            "odin_direct": odin_direct,
            "pane_note": path_note,
            "path_report_telemetry": notes.get("path_macos_wire"),
        }),
    );

    // --- 6. selection_edit_arm (macOS): the byte-diff claim + the wire walk
    // + the REAL restart-button click (the 6.3 named leg).
    let (sel_pass, sel_detail) = selection_fold(&arms, &reads, "macos")?;
    let macos_clicked = notes.contains_key("selection_macos_restart_clicked");
    r.assert_true("M6.5.selection_edit_arm", sel_pass && macos_clicked);
    r.record("M6.5.selection_edit_detail", sel_detail);

    // --- 7. compose_ceremony_arm: the in-app epoch-12 ceremony (and the
    // epoch-13 revert when taken) — request preflight + signed verify were
    // gated in the drives (their marks are the evidence); here the folds are
    // recomputed off the artifacts + the pane reflected the new world.
    let mut compose_ok = true;
    let mut compose_detail = serde_json::Map::new();
    for &epoch in &signed_epochs {
        let request = parse_v3_request(&std::fs::read(
            artifacts.0.join(format!("request-epoch{epoch}.json")),
        )?)?;
        let expected_names: Vec<&str> = relays_for(epoch)
            .unwrap_or_default()
            .iter()
            .map(|(n, _, _)| *n)
            .collect();
        let members_verbatim = {
            let requested: std::collections::BTreeSet<&str> =
                request.members.iter().map(|m| m.name.as_str()).collect();
            requested == MEMBERS.into_iter().collect()
        };
        let relay_names: Vec<&str> = request.relays.iter().map(|r2| r2.name.as_str()).collect();
        let verify = verify_v3_parts(
            &root_pub,
            &std::fs::read(artifacts.snapshot_path(epoch as u32))?,
            &request,
            epoch,
            now,
        )?;
        let published = notes
            .get(&format!("publish{epoch}_installed"))
            .is_some_and(|n| n.contains(&format!("publish installed epoch={epoch}")));
        let pane_capture = json_file(&reads.join(format!("compose-pane-{epoch}.json")))?;
        let pane_epoch = pane_capture["status"]["installed_epoch"].as_u64() == Some(epoch);
        let pane_ceiling =
            status_relay_names(&pane_capture["status"], "authorized") == expected_names;
        let pane_confirmed = notes.contains_key(&format!("compose_pane_{epoch}_confirmed"));
        // The operator's phone-diff stamp uses note FIELDS (the m24 idiom):
        // `diff=relay-rows-only members=untouched`.
        let diff_relay_rows_only = notes
            .get(&format!("compose_diff_epoch{epoch}"))
            .is_some_and(|n| {
                note_field(n, "diff") == "relay-rows-only"
                    && note_field(n, "members") == "untouched"
            });
        let this_ok = members_verbatim
            && relay_names == expected_names
            && verify.all_ok()
            && published
            && pane_epoch
            && pane_ceiling
            && pane_confirmed
            && diff_relay_rows_only;
        compose_ok &= this_ok;
        compose_detail.insert(
            format!("epoch{epoch}"),
            serde_json::json!({
                "members_verbatim": members_verbatim,
                "relay_rows": relay_names,
                "export_verifies": verify.all_ok(),
                "published": published,
                "pane_reflects": pane_epoch && pane_ceiling,
                "pane_confirmed": pane_confirmed,
                "phone_diff_relay_rows_only": diff_relay_rows_only,
            }),
        );
    }
    r.assert_true("M6.5.compose_ceremony_arm", compose_ok);
    r.record(
        "M6.5.compose_ceremony_detail",
        serde_json::Value::Object(compose_detail),
    );

    // --- 8. linux_twin_arm: pane_live + selection_edit on the odin app —
    // discrete and named; a run-time deferral records the honest descope and
    // becomes the next phase's hard gate.
    if let Some(gate) = flags.get("linux-deferred") {
        r.defer("M6.5.linux_twin_arm", gate);
    } else {
        let (lp, lp_detail) = pane_fold(&reads, &notes, "linux")?;
        let (ls, ls_detail) = selection_fold(&arms, &reads, "linux")?;
        let linux_clicked = notes.contains_key("selection_linux_restart_clicked");
        let linux_stated = flags.get("linux-app").is_some();
        r.assert_true(
            "M6.5.linux_twin_arm",
            lp && ls && linux_clicked && linux_stated,
        );
        r.record(
            "M6.5.linux_twin_detail",
            serde_json::json!({ "pane": lp_detail, "selection": ls_detail }),
        );
    }

    // --- 9. read_gate_arm: the live refusal — one session, pool_manage
    // self-revoked, tag 98 answers permission_denied.
    let readgate = json_file(&reads.join("readgate.json"))?;
    r.assert_true(
        "M6.5.read_gate_arm",
        readgate["error_code"].as_str() == Some("permission_denied")
            && !readgate["revoked_capability"]
                .as_str()
                .unwrap_or_default()
                .is_empty(),
    );
    r.record("M6.5.read_gate_detail", readgate);

    // --- 10. zdr_footprint_arm: the watched seat's scoped inventory is
    // byte-identical across the pane-watching window; no mesh.* chain row
    // landed in-window; the live tag-98 schema equals the reviewed pin (no
    // fetcher-identifying field); the kind set stays 51 (citation).
    let zdr_pre_txt = std::fs::read_to_string(reads.join("zdr-pre.txt"))?;
    let zdr_post_txt = std::fs::read_to_string(reads.join("zdr-post.txt"))?;
    let dir_unchanged = !zdr_pre_txt.trim().is_empty() && zdr_pre_txt == zdr_post_txt;
    let zdr_pre = marks.get("zdr_pre")?;
    let zdr_post = marks.get("zdr_post")?;
    let mac_rows = read_mesh_rows(&collected.join(SECOND).join("state.db"))?;
    let in_window: Vec<&String> = mac_rows
        .iter()
        .filter(|(_, ts)| *ts >= zdr_pre && *ts <= zdr_post)
        .map(|(k, _)| k)
        .collect();
    let proto_src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proto/ipc.proto"),
    )?;
    let schema_mismatches = mesh_status_schema_mismatches(&proto_src);
    r.assert_true(
        "M6.5.zdr_footprint_arm",
        dir_unchanged && in_window.is_empty() && schema_mismatches.is_empty(),
    );
    r.record(
        "M6.5.zdr_footprint_detail",
        serde_json::json!({
            "inventory_entries": zdr_pre_txt.lines().count(),
            "inventory_byte_identical": dir_unchanged,
            "mesh_rows_in_window": in_window,
            "tag98_schema_mismatches": schema_mismatches,
            "kind_set_citation": "51 total — proto_audited_markers_match_registered_kinds (proxenos-audit) + the daemon mesh-pump kind-set test; this phase added ZERO",
        }),
    );

    if let Some(hw) = flags.get("hardware") {
        r.record("M6.5.hardware", serde_json::json!(hw));
    }
    r.record(
        "M6.5.final_epoch",
        serde_json::json!({
            "epoch": final_epoch,
            "ceiling": relays_for(final_epoch).unwrap_or_default().iter().map(|(n, _, _)| *n).collect::<Vec<_>>(),
            "fsn1_bootfile_probe": notes.get("graduation_probe"),
        }),
    );

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("usage: m65 <prep|phase|drive|aggregate> [--flags]"))?;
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
                anyhow::anyhow!(
                    "usage: m65 drive <up|pane|offline|path|selection|compose|publish|readgate|zdr|graduate> [--flags]"
                )
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "pane" => drive_pane(&flags),
                "offline" => drive_offline(&flags),
                "path" => drive_path(&flags),
                "selection" => drive_selection(&flags),
                "compose" => drive_compose(&flags),
                "publish" => drive_publish(&flags),
                "readgate" => drive_readgate(&flags),
                "zdr" => drive_zdr(&flags),
                "graduate" => drive_graduate(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
