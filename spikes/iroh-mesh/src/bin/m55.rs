// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m55 — the byzantion/5.5 recorded run: **the fleet discovers** (PRD §5.5;
//! the capstone — its close IS the phase close at `0.17.0`).
//!
//! One recorded run proves fleet discovery end-to-end over the shipped
//! 5.1–5.4 wire, under `Production` + the durable iPhone SE root: the fleet
//! rotates onto mesh-cert v2 MINT-FIRST (epoch +1 = the first v2 ceremony,
//! the durable five members + the fsn1 relay entry; per-box atomic flips
//! with the laggard refusing the v2 push loudly before its own flip); a
//! REAL second relay region (hel1) is authorized by phone ceremony alone —
//! zero seat config edits, zero restarts (epoch +2, distributed by the
//! proxd-EMBEDDED coordinator with fsn1's agora STOPPED) — and later
//! de-authorized (epoch +3), the sweep tearing the relay-homed connection
//! down within one poll tick on SELECTED-path attribution (close 5,
//! `relay_deauthorized`); the ceiling strips out-of-ceiling hints and drops
//! out-of-ceiling bootstrap entries loudly; the LAN-only posture (a
//! co-located throwaway software-root pair, dev-policy STATED) proves the
//! empty-relay-set mechanism + the 0→n rebind floor; the serving seat's
//! state dir stays byte-unchanged under coordinator serving (the ZDR arm,
//! audit kinds STAY 51). The phone's monotonic guard holds across all three
//! passes.
//!
//! Fleet (composition FIXED at milestone start; roles operator-ratified):
//! `mac` (Apple Silicon — the derived SECOND seat: no static entry for the
//! embedded coordinator) · `odin` (x86_64 Linux — the SERVING seat:
//! `serve_coordinator = true`, the zdr_arm subject, the strip-arm vehicle) ·
//! `frigg` (x86_64 Linux — the LAGGARD, then the relay VEHICLE: UDP-blocked
//! plus `relay_selection = ["hel1"]`, restored after epoch +3) · plus `agora`
//! (fsn1, GRADUATED: the SE root under `Production` permanently) and `pub`
//! (the publisher/presenter member that never runs a daemon). `hel1` is
//! relay-ONLY (no agora coordinator, no member cert — deliberately the
//! pure-relay shape; deleted after the run unless the operator amends).
//!
//! **MINT FIRST (the rollout inversion — the phase's sharpest edge):**
//! strict v2-only verifiers refuse the fielded v1 snapshot, so a
//! binary-first fleet boots deny-all. Order: code landed → phone updated →
//! epoch +1 ceremony → per-box ATOMIC flip (binary + snapshot + restart,
//! any order; mixed fleet keeps meshing — membership content identical
//! across the boundary). The 5.x-only `[mesh]` keys (`serve_coordinator`,
//! `relay_selection`) are written ONLY AFTER a box runs the 5.x binary
//! (`deny_unknown_fields`). Do NOT selfhost-update the dogfood daemon
//! before its flip window. Phone passes follow the standing seven-step
//! runbook — baseline = the post-m44 value (`last_signed = 8`; epochs
//! below are absolute against it: 9/10/11); the step-5 fingerprint
//! comparison is MANDATORY each pass; artifacts persist under
//! `Documents/SignedArtifacts/epoch-<N>/` (`future/0044` FIXED at 5.2 — the
//! export-first workaround is GONE); export before any replay re-import.
//!
//! Run order (operator phone/DNS/provisioning legs interleave):
//!
//! ```text
//! # 0. Mac-side prep (verifies the artifacts + the retained v1 snapshot,
//! #    emits the odin/frigg m55 delta bundles + role config fragments):
//! cargo run --bin m55 -- prep --artifacts ~/m24-artifacts --fleet ~/m55-fleet
//! # 1. phone updated: Proxenos Root rebuilt from THIS tree (the 5.2 shim
//! #    embedded), installed to Loki via Xcode. Fleet up on v1 (odin/frigg:
//! #    ssh dustin@<box> ~/m24/start-m44.sh; fsn1 agora already serving 8):
//! cargo run --bin m55 -- drive up --phases ~/m55-fleet/phases.jsonl \
//!   --proxd <proxd-m44> --state-dir ~/m24-fleet/mac/state \
//!   --log ~/m55-fleet/logs/mac-v1.log --artifacts ~/m24-artifacts
//! # 2. epoch +1 composed (the durable five + the fsn1 entry) + verified:
//! target/debug/mesh-root compose-request --artifacts ~/m24-artifacts \
//!   --member mac --member odin --member frigg --member agora --member pub \
//!   --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
//!   --out ~/m24-artifacts/request-epoch9.json
//! #    AirDrop → phone pass 1 (diff renders the relay ROW; Face ID; sign 9;
//! #    fingerprint compare MANDATORY) → pull snapshot-9.bin back →
//! cargo run --bin m55 -- phase --file ~/m55-fleet/phases.jsonl \
//!   --mark fingerprint_epoch9 --note "phone=<16hex> mac=<16hex>"
//! cargo run --bin m55 -- verify --artifacts ~/m24-artifacts --epoch 9
//! # 3. per-box ATOMIC flips, frigg HELD on v1: mac (drive stop + drive flip),
//! #    odin (scp proxd-m55 + snapshot-m55.bin + start-m55.sh; drive flip-gate),
//! #    fsn1 (scp v2 agora + boot file; restart; drive graduate --claim-epoch 8
//! #    --expect-epoch 9 --mark flip_fsn1_probe).
//! # 4. the laggard observation BEFORE frigg flips (a v2 push refused loudly):
//! cargo run --bin m55 -- drive laggard --phases ... --mac-log ... \
//!   --artifacts ... --log-cmd "ssh dustin@<frigg> cat '~/m24/frigg-m44.log'"
//! #    then flip frigg (scp + start-m55.sh; drive flip-gate --mark flip_frigg).
//! # 5. the ceiling-strip arm (odin restart with a bogus bootstrap relay_urls
//! #    entry + an out-of-ceiling static hint for mac; reverted after):
//! cargo run --bin m55 -- drive strip --phases ... --artifacts ... \
//!   --bogus-url https://bogus.relay.example --peer mac \
//!   --restart-cmd "ssh ... append strip.toml + start-m55.sh" \
//!   --log-cmd "ssh ... cat odin-m55.log" --revert-cmd "ssh ... revert + restart"
//! # 6. the embedded coordinator: append serve_coordinator = true to odin's
//! #    [mesh] (the ONE serving opt-in edit) + restart; the derived promotion:
//! cargo run --bin m55 -- drive serve --phases ... --artifacts ... \
//!   --mac-log ~/m55-fleet/logs/mac.log --mac-config ~/m24-fleet/mac/state/config.toml
//! # 7. the raw v1-feed (the RETAINED epoch-8 v1 snapshot → odin's gate):
//! cargo run --bin m55 -- drive v1feed --phases ... --artifacts ... \
//!   --arms ~/m55-fleet/arms --target odin --stage 9 --lan
//! # 8. hel1 provisioned (relay-ONLY: Hetzner cx23 hel1; the grey-cloud A
//! #    record CREATED BEFORE FIRST QUERY — the homelab negative-cache;
//! #    agora binary with the relay section only + root-pub + the epoch-9
//! #    boot file for the entry gate + events_jsonl on; ACME on 443).
//! # 9. epoch +2 (adds hel1) — compose with BOTH --relay rows; phone pass 2
//! #    (the diff renders ONE relay ADD row, member rows untouched); verify;
//! #    then the ZDR/transparency window: drive zdr --tag pre + drive snap
//! #    --tag pre10 → STOP fsn1's agora → publish 10 to ODIN over the LAN:
//! cargo run --bin m55 -- drive publish --phases ... --artifacts ... \
//!   --epoch 10 --target odin --lan --mac-log ~/m55-fleet/logs/mac.log
//! #    (mac + frigg learn 10 via the embedded coordinator: Notify or poll)
//! #    → restart fsn1's agora → drive snap --tag post10 + drive zdr --tag post.
//! # 10. the relay-homed dial: frigg block-udp (dual-stack) + relay_selection
//! #    = ["hel1"] + restart; mac gains a STATIC frigg hint relay_url=hel1 +
//! #    restart (edits allowed here — the zero-edit claim is step 9's):
//! cargo run --bin m55 -- drive relayhome --phases ... --artifacts ... \
//!   --mac-log ~/m55-fleet/logs/mac.log
//! # 11. epoch +3 (removes hel1) — compose fsn1-only; phone pass 3 (ONE relay
//! #    REMOVE row; the replay re-import refusal recorded this pass); verify;
//! #    publish 11 via fsn1's agora MID-CONNECTION; the teardown:
//! cargo run --bin m55 -- drive publish --phases ... --epoch 11 --target agora ...
//! cargo run --bin m55 -- drive deauth --phases ... --artifacts ... \
//!   --mac-log ~/m55-fleet/logs/mac.log
//! #    then restore frigg (unblock + unpin + restart) + mac (drop the hint):
//! cargo run --bin m55 -- phase --file ... --mark frigg_restored --note "..."
//! # 12. the LAN-only arm (co-located throwaway software-root pair,
//! #    AllowDevSoftware STATED — proves the empty-set mechanism):
//! cargo run --bin m55 -- drive lan-only --phases ... --fleet ~/m55-fleet \
//!   --proxd <proxd-m55>
//! # 13. fsn1 boot file → the epoch-11 export (deployment-authored) + probe;
//! #    hel1 DELETED via hcloud (default; keeping needs NO seat work):
//! cargo run --bin m55 -- drive graduate --phases ... --artifacts ... \
//!   --restart-cmd "ssh root@fsn1 ..." --claim-epoch 9 --expect-epoch 11
//! # 14. stop, collect (logs/configs/state.dbs/journals/events), aggregate:
//! cargo run --bin m55 -- aggregate --logs ~/m55-fleet/logs \
//!   --phases ~/m55-fleet/phases.jsonl --artifacts ~/m24-artifacts \
//!   --collected ~/m55-fleet/collected --arms ~/m55-fleet/arms \
//!   --agora-journal ~/m55-fleet/fsn1-journal.log \
//!   --agora-config ~/m55-fleet/collected/agora.toml \
//!   --hel1-journal ~/m55-fleet/hel1-journal.log \
//!   --hel1-events ~/m55-fleet/hel1-events.jsonl \
//!   --hel1-config ~/m55-fleet/collected/hel1-agora.toml \
//!   --m15-root ~/m15-artifacts/root-pub.sec1 \
//!   --bogus-url https://bogus.relay.example \
//!   --hardware "iPhone …, iOS …" --provenance "<build note>"
//! ```
//!
//! Every criterion is runtime-computed into `results/M5.5.jsonl` (deferred
//! never masks pass; policy AND hardware named per run; every claim naming
//! its enforcing component). The phase/marks/shell helpers are the m24/m34/
//! m44 bins', copied — the spike's closed milestone bins stay byte-untouched
//! by convention.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc, strip_ansi};
use iroh_mesh_spike::m22::parse_relay_events;
use iroh_mesh_spike::m24::note_field;
use iroh_mesh_spike::m55::{
    BASELINE_EPOCH, Ev, FSN1, HEL1, M15_FINGERPRINT, MEMBERS, NODES, PRESENTER, REBIND_FLOOR_WARN,
    ROLLOUT_EPOCHS, SECOND, SERVING, V3Request, VEHICLE, close_reason_is_deauth, parse_log,
    parse_v3_request, relay_homed, relays_for, urls_equal, verify_v3_parts,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{
    ArtifactsDir, hex_decode32, hex_encode, load_signed_snapshot, save_signed_snapshot,
};
use prost::Message as _;
use proxenos_ipc::{AdmissionHook, IrohTransport, MeshConn, MeshTransport as _};
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, FetchRequest, PublishRequest, coord_request, coord_response,
    read_frame, write_frame,
};
use proxenos_mesh::{CLOSE_SHUTDOWN, COORD_ALPN, LAN_DISCOVERY_SERVICE_NAME};
use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityKey, CertPayload, MeshRoot, RelayEntry, SignedSnapshot, VerifierPolicy,
};
use proxenos_proto::audit as audit_proto;
use rand_core::{OsRng, RngCore};

/// The m22/m24/m34/m44 knobs, unchanged: the fielded seat configs carry
/// `snapshot_poll_secs = 60` (the m44 rollout), which is ALSO the sweep-tick
/// bound the de-authorization arm asserts against.
const POLL_SECS: u64 = 60;
/// One raw-arm network phase (dial, response wait).
const PATIENCE: Duration = Duration::from_secs(30);
/// The LAN pair's poll (fast file pickup for the staged epoch-2 swap).
const LAN_POLL_SECS: u64 = 5;

struct Flags(std::collections::HashMap<String, String>);

impl Flags {
    fn parse(args: &[String]) -> anyhow::Result<Self> {
        let mut map = std::collections::HashMap::new();
        let mut it = args.iter();
        while let Some(k) = it.next() {
            let key = k
                .strip_prefix("--")
                .ok_or_else(|| anyhow::anyhow!("expected --flag, got {k:?}"))?;
            // Presence-only flags (no value).
            if matches!(key, "lan" | "request-only") {
                map.insert(key.to_string(), "true".to_string());
                continue;
            }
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
    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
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

/// The quiet capture the remote-log polls use (no per-iteration echo; an
/// ssh blip is "still waiting", never fatal).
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

fn read_id32(artifacts: &ArtifactsDir, device: &str) -> anyhow::Result<[u8; 32]> {
    hex_decode32(&read_id(artifacts, device)?)
        .ok_or_else(|| anyhow::anyhow!("{device}: endpoint-id file is not 32 hex bytes"))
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

// ---------------------------------------------------------------- prep ----

/// Mac-side prep against the post-m44 artifacts: verify the input set is
/// complete (the durable five's keys, the RETAINED epoch-8 v1 snapshot, the
/// M1.5 root), create the fleet evidence dirs, and emit the odin/frigg m55
/// delta bundles + the role config fragments. IDEMPOTENT — existing key
/// material is verified, never rotated.
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let fleet = PathBuf::from(flags.get_or("fleet", &format!("{}/m55-fleet", home())));
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));

    for member in MEMBERS {
        for path in [
            artifacts.capability_secret_path(member),
            artifacts.capability_pub_path(member),
            artifacts.endpoint_id_path(member),
        ] {
            anyhow::ensure!(path.exists(), "missing artifact {}", path.display());
        }
    }
    // The retained v1 world: the epoch-8 export (the v1-refusal arm's feed
    // AND the pre-flip fleet state) + the root. The epoch-9/10/11 snapshots
    // + requests are ceremony OUTPUTS, verified later by `verify --epoch N`.
    for file in ["snapshot-8.bin", "root-pub.sec1"] {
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
    for dir in ["reads", "arms", "chains", "collected", "lan"] {
        std::fs::create_dir_all(fleet.join(dir))?;
    }

    // The odin/frigg delta bundles: m55 start/stop scripts (the atomic flip
    // — the script installs a staged snapshot BESIDE the binary swap, so
    // binary + snapshot + restart land in ONE action) + the role fragments
    // (appended ONLY after the box runs the 5.x binary — deny_unknown_fields).
    for node in ["odin", "frigg"] {
        let dir = fleet.join(node);
        std::fs::create_dir_all(&dir)?;
        write_executable(
            &dir.join("start-m55.sh"),
            &format!(
                "#!/bin/sh\n\
                 # m55 {node} — the ATOMIC v2 flip: install the staged epoch\n\
                 # snapshot (if present), then (re)start the 5.x proxd as a\n\
                 # transient unit; the log APPENDS.\n\
                 set -eu\n\
                 BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                 if [ -f \"$BASE/snapshot-m55.bin\" ]; then\n  \
                   install -m 600 \"$BASE/snapshot-m55.bin\" \"$BASE/state/mesh/snapshot.bin\"\n\
                 fi\n\
                 systemctl --user stop m44-proxd 2>/dev/null || true\n\
                 systemctl --user stop m55-proxd 2>/dev/null || true\n\
                 systemctl --user reset-failed m55-proxd 2>/dev/null || true\n\
                 systemd-run --user --collect --unit m55-proxd \\\n  \
                   sh -c \"exec '$BASE/proxd-m55' --state-dir '$BASE/state' \
                 --log-level info,mesh=debug >> '$BASE/{node}-m55.log' 2>&1\"\n\
                 echo \"{node}: m55-proxd started (log: $BASE/{node}-m55.log)\"\n"
            ),
        )?;
        write_executable(
            &dir.join("stop-m55.sh"),
            &format!(
                "#!/bin/sh\nset -eu\nsystemctl --user stop m55-proxd\necho \"{node}: m55-proxd stopped\"\n"
            ),
        )?;
        println!("prepared {} (delta bundle)", dir.display());
    }
    // The serving opt-in (odin, AFTER its flip — the ONE config edit of the
    // transparency thesis).
    std::fs::write(
        fleet.join("odin/serve.toml"),
        "# APPEND to ~/m24/state/config.toml [mesh] ONLY AFTER odin is on proxd-m55.\n\
         serve_coordinator = true\n",
    )?;
    // The vehicle pin (frigg, step 10 — WITH the UDP block; restored after
    // epoch +3).
    std::fs::write(
        fleet.join("frigg/vehicle.toml"),
        format!(
            "# APPEND to ~/m24/state/config.toml [mesh] ONLY AFTER frigg is on proxd-m55,\n\
             # and ONLY in the relay-homing window (step 10; REVERT at restore).\n\
             relay_selection = [\"{}\"]\n",
            HEL1.0
        ),
    )?;
    // The mac static hint (the deterministic hel1-homed dial: mac dials
    // frigg via hel1 — hel1 is in mac's ceiling at epoch 10).
    let frigg_id = read_id(&artifacts, VEHICLE)?;
    std::fs::write(
        fleet.join("mac-vehicle-hint.toml"),
        format!(
            "# APPEND to ~/m24-fleet/mac/state/config.toml ONLY in the relay-homing\n\
             # window (step 10; REVERT at restore).\n\
             [[mesh.peers]]\n\
             endpoint_id = \"{frigg_id}\"\n\
             relay_url = \"{}\"\n",
            HEL1.1
        ),
    )?;
    // The odin strip-arm fragment (step 5; reverted after).
    let mac_id = read_id(&artifacts, SECOND)?;
    std::fs::write(
        fleet.join("odin/strip.toml"),
        format!(
            "# APPEND to ~/m24/state/config.toml ONLY for the ceiling-strip arm\n\
             # (step 5; REVERT after): the bogus bootstrap entry goes INTO the\n\
             # existing relay_urls array; the static hint is a new table.\n\
             # relay_urls = [\"{}\", \"https://bogus.relay.example\"]\n\
             [[mesh.peers]]\n\
             endpoint_id = \"{mac_id}\"\n\
             relay_url = \"https://bogus.relay.example\"\n",
            FSN1.1
        ),
    )?;

    println!(
        "\nnext:\n\
         1. phone updated (Proxenos Root from THIS tree, via Xcode to Loki).\n\
         2. fleet up on v1: odin/frigg `~/m24/start-m44.sh`, then `drive up`.\n\
         3. MINT FIRST: compose-request (five members + the fsn1 --relay row),\n\
        \x20   phone pass 1 (fingerprint MANDATORY), `verify --epoch 9`.\n\
         4. per-box ATOMIC flips (mac → odin → fsn1), frigg HELD for the\n\
        \x20   laggard arm; the 5.x config keys ONLY after each flip."
    );
    Ok(())
}

// -------------------------------------------------------------- verify ----

/// The ceremony gate, v3-aware: the export verifies with the production
/// crate under `Production` at the EXPECTED epoch against the v3 request
/// (capability slots AND relay rows first-class), the issuer is byte-equal
/// to the archived M1.5 root, and the composition is the m55 spec (the
/// durable five members; the per-epoch relay ceiling). `--request-only`
/// preflights the composed request BEFORE the phone pass.
fn verify_cmd(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let epoch: u64 = flags.require("epoch")?.parse().context("--epoch")?;
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));

    let expected_relays = relays_for(epoch)
        .ok_or_else(|| anyhow::anyhow!("m55 verifies epochs {ROLLOUT_EPOCHS:?}, not {epoch}"))?;

    let request_path = artifacts.0.join(format!("request-epoch{epoch}.json"));
    let request: V3Request = parse_v3_request(
        &std::fs::read(&request_path)
            .with_context(|| format!("read {}", request_path.display()))?,
    )
    .with_context(|| format!("parse {} as a v3 request", request_path.display()))?;

    // The membership expectation: the durable five, EVERY epoch (the
    // capstone's experiments are relay-set experiments).
    let expected: std::collections::BTreeSet<&str> = MEMBERS.into_iter().collect();
    let requested: std::collections::BTreeSet<&str> =
        request.members.iter().map(|m| m.name.as_str()).collect();
    anyhow::ensure!(
        expected == requested,
        "request members {requested:?} != the m55 composition {expected:?}"
    );
    for member in &request.members {
        let provisioned = std::fs::read_to_string(artifacts.capability_pub_path(&member.name))?;
        anyhow::ensure!(
            provisioned.trim().to_lowercase() == member.capability_pubkey.to_lowercase(),
            "member {}: request capability_pubkey != the provisioned .capability.pub",
            member.name
        );
    }
    // The relay-ceiling expectation, in request order.
    anyhow::ensure!(
        request.relays.len() == expected_relays.len(),
        "request carries {} relay row(s); epoch {epoch} expects {}",
        request.relays.len(),
        expected_relays.len()
    );
    for (got, (name, url, region)) in request.relays.iter().zip(expected_relays) {
        anyhow::ensure!(
            got.name == *name
                && urls_equal(&got.url, url)
                && got.region.as_deref() == Some(*region),
            "request relay row {:?} != the m55 spec ({name}, {url}, {region})",
            (&got.name, &got.url, &got.region),
        );
    }
    println!(
        "request OK: the durable five members + {} relay row(s) ({:?})",
        request.relays.len(),
        expected_relays
            .iter()
            .map(|(n, _, _)| *n)
            .collect::<Vec<_>>()
    );
    if flags.has("request-only") {
        println!("(request-only — the export gate runs after the phone pass)");
        return Ok(());
    }

    let root_pub = artifacts.root_pub()?;
    let same_root = root_pub == std::fs::read(&m15_root)?;
    let snapshot_bytes = std::fs::read(artifacts.snapshot_path(epoch as u32))
        .with_context(|| format!("read {}", artifacts.snapshot_path(epoch as u32).display()))?;
    let out = verify_v3_parts(&root_pub, &snapshot_bytes, &request, epoch, now_secs())?;

    println!("same_root_as_m15               = {same_root}");
    println!("admitted_under_production      = {}", out.admitted);
    println!("provenance_all_se              = {}", out.provenance_all_se);
    println!("cert_fields_ok                 = {}", out.cert_fields_ok);
    println!(
        "capability_slots_ok            = {}",
        out.capability_slots_ok
    );
    println!("relay_rows_ok                  = {}", out.relay_rows_ok);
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
            "VERIFY OK — epoch-{epoch} export is Production-valid, v3-relay-complete, \
             format-identical, and signed by the SAME M1.5 SE root"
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
    let mut cmd = std::process::Command::new(proxd);
    cmd.arg("--state-dir")
        .arg(state_dir)
        .arg("--log-level")
        .arg("info,mesh=debug");
    // The host IPC socket is uid-scoped — co-located daemons (the dogfood
    // selfhost proxd, the mac seat, the LAN pair) collide on ONE socket; a
    // per-daemon XDG_RUNTIME_DIR isolates them (the m15/m34-recorded gotcha).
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

/// Poll a LOCAL log until `check` passes on the parsed events (parse, never
/// substring-match — ANSI inside k=v pairs, the m13/m22 lesson).
fn await_log(
    node: &str,
    log_path: &Path,
    wait: Duration,
    what: &str,
    check: impl Fn(&[Ev], &str) -> Result<(), String>,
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

/// Poll a REMOTE log (fetched by `--log-cmd`, e.g. `ssh box cat file`) until
/// `check` passes. An ssh blip is "still waiting", never fatal.
fn await_remote(
    node: &str,
    log_cmd: &str,
    wait: Duration,
    what: &str,
    check: impl Fn(&[Ev], &str) -> Result<(), String>,
) -> anyhow::Result<String> {
    eprintln!("[{}] polling: {log_cmd}", iso_utc(now_unix()));
    let t0 = Instant::now();
    loop {
        let waiting = match capture_quiet(log_cmd) {
            Ok(content) => {
                let events = parse_log(node, &content);
                match check(&events, &content) {
                    Ok(()) => return Ok(content),
                    Err(w) => w,
                }
            }
            Err(e) => format!("(log fetch failed: {e})"),
        };
        if t0.elapsed() > wait {
            anyhow::bail!(
                "{what} not reached within {}s (still awaiting: {waiting})",
                wait.as_secs()
            );
        }
        eprintln!("[{}] {what}: awaiting {waiting}", iso_utc(now_unix()));
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Spawn the mac seat (v1 world), then GATE on fleet-up in its log:
/// `mesh_started` (Production), `coordinator_connected`, and presence Up for
/// odin AND frigg.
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
        Some("mac view: coordinator + odin + frigg up (the v1 epoch-8 world)"),
    )?;
    println!(
        "fleet up on v1 (mac view). MINT FIRST from here: compose the epoch-9 \
         request; do NOT flip any binary before the ceremony."
    );
    Ok(())
}

/// The LOCAL atomic flip (the mac seat): SIGTERM the old pid, install the
/// staged snapshot, start the new binary, gate on the v2 boot (Production +
/// the file-source install at the expected epoch).
fn drive_flip(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let proxd = PathBuf::from(flags.require("proxd")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let log_path = PathBuf::from(flags.require("log")?);
    let snapshot = PathBuf::from(flags.require("snapshot")?);
    let mark = flags.get_or("mark", "flip_mac");
    let pid_file = flags.require("pid-file")?;
    let epoch = flags.get_or("epoch", &ROLLOUT_EPOCHS[0].to_string());
    let wait = flags.secs("wait-secs", 180);

    if let Ok(pid) = std::fs::read_to_string(pid_file) {
        let pid = pid.trim().to_string();
        let _ = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(&pid)
            .status();
        eprintln!("SIGTERM sent to the old seat (pid {pid})");
        std::thread::sleep(Duration::from_secs(2));
    }
    let dest = state_dir.join("mesh/snapshot.bin");
    std::fs::copy(&snapshot, &dest)
        .with_context(|| format!("install {} -> {}", snapshot.display(), dest.display()))?;
    eprintln!("installed {} -> {}", snapshot.display(), dest.display());

    spawn_seat(&proxd, &state_dir, &log_path, pid_file)?;
    let epoch_owned = epoch.clone();
    await_log(SECOND, &log_path, wait, "v2 flip gate", move |events, _| {
        let started = events
            .iter()
            .any(|e| e.event == "mesh_started" && e.f("policy") == "Production");
        let installed = events.iter().any(|e| {
            e.event == "snapshot_installed"
                && e.f("epoch") == epoch_owned
                && e.f("source") == "file"
        });
        if started && installed {
            Ok(())
        } else {
            Err(format!(
                "started={started} epoch{epoch_owned}_file={installed}"
            ))
        }
    })?;
    stamp(&phases, &mark, Some("binary+snapshot+restart, atomic"))?;
    Ok(())
}

/// A REMOTE flip gate: await the v2 boot (Production `mesh_started` + the
/// file-source install at the expected epoch) in a log fetched by
/// `--log-cmd` (the flip itself is the box's `start-m55.sh`, run over ssh).
fn drive_flip_gate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let node = flags.require("node")?.to_string();
    let log_cmd = flags.require("log-cmd")?;
    let mark = flags.get_or("mark", &format!("flip_{node}"));
    let epoch = flags.get_or("epoch", &ROLLOUT_EPOCHS[0].to_string());
    let source = flags.get_or("source", "file");
    let wait = flags.secs("wait-secs", 240);

    await_remote(&node, log_cmd, wait, "remote v2 flip gate", |events, _| {
        let started = events
            .iter()
            .any(|e| e.event == "mesh_started" && e.f("policy") == "Production");
        let installed = events.iter().any(|e| {
            e.event == "snapshot_installed" && e.f("epoch") == epoch && e.f("source") == source
        });
        if started && installed {
            Ok(())
        } else {
            Err(format!(
                "started={started} epoch{epoch}_{source}={installed}"
            ))
        }
    })?;
    stamp(&phases, &mark, Some("binary+snapshot+restart, atomic"))?;
    Ok(())
}

/// The laggard observation (BEFORE the last seat flips): the v1 frigg's
/// poll of the flipped fsn1 brings v2 bytes → refused LOUDLY
/// (`snapshot_rejected` WARN, source=coordinator), the installed v1 set kept
/// (no epoch-9 install), and frigg STILL MESHES (the mac view keeps its
/// presence up). AS-BUILT (recorded, not the PRD's literal "naming the
/// version"): the v1 VERIFIER predates the 5.1 version-first gate, so a v2
/// snapshot fails at the SIGNATURE check (the v2 domain-label rebinds the
/// signed bytes) — `error="bad signature (chain to trusted root failed)"`.
/// The version-NAMING refusal is the v2-verifier direction — the
/// `v1_refusal_arm` (v1 bytes → odin's v2 embedded gate) and the committed
/// v1-vector fixtures in the default gate. The substantive laggard claims —
/// loud refusal, v1 set kept, still meshing — hold either way.
fn drive_laggard(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let log_cmd = flags.require("log-cmd")?;
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let wait = flags.secs("wait-secs", 240);
    let epoch = ROLLOUT_EPOCHS[0].to_string();

    let content = await_remote(
        VEHICLE,
        log_cmd,
        wait,
        "laggard refusal gate",
        |events, _| {
            let rejected = events
                .iter()
                .any(|e| e.event == "snapshot_rejected" && e.f("source") == "coordinator");
            let installed = events
                .iter()
                .any(|e| e.event == "snapshot_installed" && e.f("epoch") == epoch);
            if rejected && !installed {
                Ok(())
            } else {
                Err(format!(
                    "v2_push_refused={rejected} v1_set_kept={}",
                    !installed
                ))
            }
        },
    )?;
    let reason = parse_log(VEHICLE, &content)
        .into_iter()
        .rev()
        .find(|e| e.event == "snapshot_rejected" && e.f("source") == "coordinator")
        .map(|e| e.f("error").to_string())
        .unwrap_or_default();

    // Still meshing: the mac view's LAST presence transition for frigg is up.
    let frigg_id = read_id(&artifacts, VEHICLE)?;
    let mac_content = std::fs::read_to_string(&mac_log).unwrap_or_default();
    let last = parse_log(SECOND, &mac_content)
        .into_iter()
        .rfind(|e| e.event == "presence_changed" && e.f("peer") == frigg_id);
    let meshing = last.as_ref().is_some_and(|e| e.f("to") == "up");
    anyhow::ensure!(
        meshing,
        "the laggard is NOT meshing in the mac view (last presence: {:?})",
        last.map(|e| e.f("to").to_string())
    );
    stamp(
        &phases,
        "laggard_observed",
        Some(&format!(
            "v2 push refused by the v1 seat: error={reason}; v1 set kept; still meshing"
        )),
    )?;
    println!("laggard refusal recorded; flip frigg now (start-m55.sh + flip-gate)");
    Ok(())
}

/// The ceiling-strip arm (vehicle: the SERVING seat, one restart, config
/// reverted after): a restart with (a) an out-of-ceiling bootstrap
/// `relay_urls` entry → dropped loudly by URL post-install, and (b) a static
/// peer hint outside the ceiling → stripped at dial time with the dial
/// still completing.
fn drive_strip(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let log_cmd = flags.require("log-cmd")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let bogus = flags.require("bogus-url")?.to_string();
    let peer = flags.get_or("peer", SECOND);
    let wait = flags.secs("wait-secs", 240);

    let restart_ts = now_unix();
    if let Some(cmd) = flags.get("restart-cmd") {
        run_shell(cmd)?;
        stamp(&phases, "strip_restart", Some(cmd))?;
    }
    let peer_id = read_id(&artifacts, &peer)?;
    // Window: the strip restart. `relay_dropped` fires at BIND, ~ms BEFORE
    // `mesh_started` is logged, so anchor on the restart time (with grace),
    // NOT on the mesh_started line (the live-gate window lesson).
    await_remote(SERVING, log_cmd, wait, "ceiling-strip gate", |events, _| {
        let after = |e: &&Ev| e.ts >= restart_ts - 5.0;
        let dropped = events
            .iter()
            .filter(after)
            .any(|e| e.event == "relay_dropped" && urls_equal(e.f("url"), &bogus));
        let stripped = events.iter().filter(after).any(|e| {
            e.event == "relay_hint_stripped"
                && e.f("peer") == peer_id
                && urls_equal(e.f("url"), &bogus)
        });
        let dialed = events
            .iter()
            .filter(after)
            .any(|e| e.event == "conn_registered" && e.f("peer") == peer_id);
        if dropped && stripped && dialed {
            Ok(())
        } else {
            Err(format!(
                "relay_dropped={dropped} hint_stripped={stripped} dial_completed={dialed}"
            ))
        }
    })?;
    stamp(
        &phases,
        "strip_observed",
        Some(&format!(
            "bootstrap relay_dropped url={bogus}; static hint stripped (peer={peer}); dial completed"
        )),
    )?;
    if let Some(cmd) = flags.get("revert-cmd") {
        run_shell(cmd)?;
        stamp(&phases, "strip_reverted", Some(cmd))?;
    }
    Ok(())
}

/// The embedded-coordinator serving opt-in + the derived promotion: after
/// the operator appends `serve_coordinator = true` to the SERVING seat and
/// restarts it (optionally via `--restart-cmd`), the SECOND seat — which has
/// NO static entry for it — learns it from the directory `coord` flag and
/// connects (`coordinator_connected` naming the serving seat's id).
fn drive_serve(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let wait = flags.secs("wait-secs", 300);

    // The derived claim's precondition, checked UP FRONT: the second seat's
    // config carries no static entry for the serving seat.
    let serving_id = read_id(&artifacts, SERVING)?;
    if let Some(cfg_path) = flags.get("mac-config") {
        let cfg = std::fs::read_to_string(cfg_path)
            .with_context(|| format!("read {cfg_path} (the second seat's config)"))?;
        anyhow::ensure!(
            !cfg.contains(&serving_id),
            "the second seat's config NAMES the serving seat — the promotion would not be derived"
        );
        println!("mac config carries no static entry for {SERVING} (derived, not configured)");
    }
    if let Some(cmd) = flags.get("restart-cmd") {
        run_shell(cmd)?;
        stamp(&phases, "serve_restart", Some(cmd))?;
    }
    await_log(
        SECOND,
        &mac_log,
        wait,
        "derived promotion gate",
        |events, _| {
            let connected = events
                .iter()
                .any(|e| e.event == "coordinator_connected" && e.f("coordinator") == serving_id);
            if connected {
                Ok(())
            } else {
                Err(format!("coordinator_connected coordinator={serving_id}"))
            }
        },
    )?;
    stamp(
        &phases,
        "derived_promotion",
        Some(&format!(
            "{SECOND} connected to {SERVING}'s embedded coordinator via the directory coord flag \
             (no static entry)"
        )),
    )?;
    Ok(())
}

async fn coord_round_trip(
    conn: &Arc<dyn MeshConn>,
    req: CoordRequest,
) -> anyhow::Result<CoordResponse> {
    tokio::time::timeout(PATIENCE, async {
        let mut stream = conn
            .open_stream()
            .await
            .map_err(|e| anyhow::anyhow!("open stream: {e}"))?;
        write_frame(&mut stream, &req)
            .await
            .map_err(|e| anyhow::anyhow!("write frame: {e}"))?;
        read_frame(&mut stream)
            .await
            .map_err(|e| anyhow::anyhow!("read frame: {e}"))
    })
    .await
    .map_err(|_| anyhow::anyhow!("coord round-trip timed out ({PATIENCE:?})"))?
}

/// The raw v1-feed arm: publish the RETAINED epoch-8 **v1** snapshot bytes
/// to the SERVING seat's embedded coordinator as the `pub` member. The 5.x
/// `coord-publish` cannot even load a v1 file (its own verifier is strict
/// v2), so this leg hand-rolls the `PublishRequest` — the m34/m44
/// raw-presenter idiom. Expected: `PublishRefused` naming `format_version`;
/// a follow-up fetch confirms the installed set was KEPT.
fn drive_v1feed(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let arms = PathBuf::from(flags.require("arms")?);
    let stage: u32 = flags.get_or("stage", "9").parse().context("--stage")?;
    let v1_snapshot =
        PathBuf::from(flags.get_or("v1-snapshot", artifacts.snapshot_path(8).to_str().unwrap()));
    let target = flags.get_or("target", SERVING);
    let lan = flags.has("lan");
    let relay_url = flags.get("relay-url").map(str::to_string);
    anyhow::ensure!(
        lan || relay_url.is_some(),
        "need --lan or --relay-url to reach the target coordinator"
    );

    let v1_bytes =
        std::fs::read(&v1_snapshot).with_context(|| format!("read {}", v1_snapshot.display()))?;
    let root_pub = artifacts.root_pub()?;
    let target_id = read_id32(&artifacts, &target)?;

    let rt = tokio::runtime::Runtime::new()?;
    let (reason, fetch_epoch) = rt.block_on(async {
        let set = production_set(&artifacts, &root_pub, stage)?;
        let relay_mode = match &relay_url {
            Some(url) => iroh::RelayMode::Custom(
                iroh::RelayMap::try_from_iter([url.as_str()])
                    .map_err(|e| anyhow::anyhow!("--relay-url {url}: {e}"))?,
            ),
            None => iroh::RelayMode::Disabled,
        };
        let transport = IrohTransport::bind(
            artifacts.secret(PRESENTER)?,
            vec![COORD_ALPN.to_vec()],
            relay_mode,
            AdmissionHook::new(Arc::new(RwLock::new(set))),
            /* loopback_only= */ false,
            lan.then_some(LAN_DISCOVERY_SERVICE_NAME),
        )
        .await
        .map_err(|e| anyhow::anyhow!("bind the presenter endpoint: {e}"))?
        .0;
        let dial = async {
            match &relay_url {
                Some(url) => {
                    transport
                        .dial_with_relay(target_id, url, &[], COORD_ALPN)
                        .await
                }
                None => transport.dial(target_id, &[], COORD_ALPN).await,
            }
        };
        let conn: Arc<dyn MeshConn> = Arc::from(
            tokio::time::timeout(PATIENCE, dial)
                .await
                .map_err(|_| anyhow::anyhow!("coord dial to {target} timed out"))?
                .map_err(|e| anyhow::anyhow!("coord dial to {target}: {e}"))?,
        );

        // 1. The v1 bytes are refused at the gate.
        let resp = coord_round_trip(
            &conn,
            CoordRequest {
                body: Some(coord_request::Body::Publish(PublishRequest {
                    snapshot: v1_bytes.clone(),
                })),
            },
        )
        .await?;
        let reason = match resp.body {
            Some(coord_response::Body::PublishRefused(r)) => r.reason,
            Some(coord_response::Body::Installed(p)) => {
                anyhow::bail!(
                    "the v1 snapshot INSTALLED (epoch {}) — gate failure",
                    p.epoch
                )
            }
            other => anyhow::bail!("unexpected publish response: {other:?}"),
        };

        // 2. The installed set was kept: a deny-all-claim fetch returns the
        // CURRENT stage, verifying under Production.
        let resp = coord_round_trip(
            &conn,
            CoordRequest {
                body: Some(coord_request::Body::Fetch(FetchRequest {
                    authority_key_sec1: root_pub.clone(),
                    installed_epoch: 0,
                })),
            },
        )
        .await?;
        let fetch_epoch = match resp.body {
            Some(coord_response::Body::Newer(n)) => {
                let snap = SignedSnapshot::decode(n.snapshot.as_slice())
                    .map_err(|e| anyhow::anyhow!("fetched snapshot does not decode: {e}"))?;
                AuthorizedSet::from_snapshot(
                    &snap,
                    &root_pub,
                    now_secs(),
                    VerifierPolicy::Production,
                )
                .map_err(|e| anyhow::anyhow!("fetched snapshot rejected: {e}"))?
                .epoch()
            }
            other => anyhow::bail!("unexpected fetch response: {other:?}"),
        };
        conn.close(CLOSE_SHUTDOWN, b"m55-v1feed-done");
        anyhow::Ok((reason, fetch_epoch))
    })?;

    let names_version = reason.contains("format_version");
    let set_kept = fetch_epoch == stage as u64;
    let outcome = serde_json::json!({
        "arm": "v1_refusal",
        "presented_to": target,
        "presenter": PRESENTER,
        "fed": v1_snapshot.display().to_string(),
        "refused_reason": reason,
        "reason_names_version": names_version,
        "fetch_epoch_after": fetch_epoch,
        "set_kept": set_kept,
        "pass": names_version && set_kept,
    });
    std::fs::write(
        arms.join("v1feed.json"),
        serde_json::to_vec_pretty(&outcome)?,
    )?;
    anyhow::ensure!(
        names_version && set_kept,
        "v1-feed arm produced the WRONG outcome: {outcome}"
    );
    stamp(
        &phases,
        "v1feed",
        Some(&format!(
            "v1 epoch-8 bytes refused at {target}'s embedded gate: {reason}; set kept (epoch {fetch_epoch})"
        )),
    )?;
    Ok(())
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

/// Publish epoch N from the Mac as the `pub` member under `Production` —
/// epoch 10 to the SERVING seat's embedded coordinator over the LAN (fsn1's
/// agora STOPPED: the embedded arm), epoch 11 to fsn1's agora (the
/// de-authorization pass). Gates on the SECOND seat's coordinator-source
/// install.
fn drive_publish(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let epoch: u32 = flags.require("epoch")?.parse().context("--epoch")?;
    anyhow::ensure!(
        relays_for(epoch as u64).is_some(),
        "m55 publishes epochs {ROLLOUT_EPOCHS:?}"
    );
    let target = flags.get_or("target", "agora");
    let target_id = flags.get_or("target-id", &read_id(&artifacts, &target)?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let lan = flags.has("lan");
    let relay_url = flags.get("relay-url").map(str::to_string);
    // A direct socket-addr hint reaches the target when its only relay is
    // down (the embedded-arm window: fsn1's agora — relay AND coordinator —
    // is STOPPED, so the serving seat has no relay path; the publisher dials
    // its LAN QUIC address directly).
    let hint = flags.get("hint").map(str::to_string);
    anyhow::ensure!(
        lan || relay_url.is_some() || hint.is_some(),
        "need --lan, --relay-url, or --hint to reach the target coordinator"
    );

    stamp(&phases, &format!("publish{epoch}_window_start"), None)?;
    let mut cmd = std::process::Command::new(&publisher);
    cmd.arg("publish")
        .arg("--snapshot")
        .arg(artifacts.snapshot_path(epoch))
        .arg("--secret")
        .arg(artifacts.secret_path(PRESENTER))
        .arg("--root-pub")
        .arg(artifacts.root_pub_path())
        .arg("--agora-id")
        .arg(&target_id)
        .arg("--policy")
        .arg("production");
    if let Some(url) = &relay_url {
        cmd.arg("--relay-url").arg(url);
    }
    if let Some(h) = &hint {
        cmd.arg("--hint").arg(h);
    }
    if lan {
        cmd.arg("--lan");
    }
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
            "mac coordinator-source install gate",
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

/// Capture the transparency snapshot for one tag: mac's seat pid + config
/// mtime locally, odin/frigg via operator-composed commands that print
/// `pid=<n> mtime=<unix>` on one line.
fn drive_snap(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let tag = flags.require("tag")?;
    let out = PathBuf::from(flags.require("out")?);

    let mac_pid = std::fs::read_to_string(flags.require("mac-pid-file")?)?
        .trim()
        .to_string();
    let mac_alive = std::process::Command::new("kill")
        .arg("-0")
        .arg(&mac_pid)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let mac_mtime = std::fs::metadata(flags.require("mac-config")?)?
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_secs();

    let mut snap = serde_json::json!({
        "tag": tag,
        "unix": now_unix(),
        "mac": { "pid": mac_pid, "alive": mac_alive, "config_mtime": mac_mtime },
    });
    for (node, flag) in [(SERVING, "odin-cmd"), (VEHICLE, "frigg-cmd")] {
        if let Some(cmd) = flags.get(flag) {
            let line = run_capture(cmd)?;
            let pid = note_field(&line, "pid").to_string();
            let mtime = note_field(&line, "mtime").to_string();
            anyhow::ensure!(
                !pid.is_empty() && !mtime.is_empty(),
                "--{flag} must print `pid=<n> mtime=<unix>`, got {line:?}"
            );
            snap[node] = serde_json::json!({ "pid": pid, "config_mtime": mtime });
        }
    }
    std::fs::write(&out, serde_json::to_vec_pretty(&snap)?)?;
    stamp(&phases, &format!("snap_{tag}"), Some(&snap.to_string()))?;
    Ok(())
}

/// Capture a ZDR state-dir inventory (an operator-composed command printing
/// a sorted `sha256 path` listing that EXCLUDES the audit chain files).
fn drive_zdr(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let tag = flags.require("tag")?;
    let cmd = flags.require("cmd")?;
    let out = PathBuf::from(flags.require("out")?);
    let listing = run_capture(cmd)?;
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

/// The relay-homed dial gate: after the vehicle is UDP-blocked + pinned to
/// hel1 and the SECOND seat carries the static hel1 hint for it, the mac
/// log shows the connection RELAY-HOMED through hel1 (`path_report` with
/// the selected relay) and presence up.
fn drive_relayhome(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let hel1_url = flags.get_or("hel1-url", HEL1.1);
    let wait = flags.secs("wait-secs", 300);

    let frigg_id = read_id(&artifacts, VEHICLE)?;
    let mut detail = String::new();
    await_log(
        SECOND,
        &mac_log,
        wait,
        "relay-homed dial gate",
        |events, _| {
            let report = events.iter().rev().find(|e| {
                e.event == "path_report"
                    && e.f("peer") == frigg_id
                    && relay_homed(e.f("path_kind"), e.f("relay_url"), &hel1_url)
            });
            let up = events
                .iter()
                .rfind(|e| e.event == "presence_changed" && e.f("peer") == frigg_id)
                .is_some_and(|e| e.f("to") == "up");
            match (report, up) {
                (Some(_), true) => Ok(()),
                _ => Err(format!(
                    "hel1_path_report={} presence_up={up}",
                    report.is_some()
                )),
            }
        },
    )?;
    // Re-read for the stamped detail (the closure can't return it).
    let content = std::fs::read_to_string(&mac_log).unwrap_or_default();
    if let Some(e) = parse_log(SECOND, &content).into_iter().rev().find(|e| {
        e.event == "path_report"
            && e.f("peer") == frigg_id
            && relay_homed(e.f("path_kind"), e.f("relay_url"), &hel1_url)
    }) {
        detail = format!(
            "path_kind={} relay_url={} rtt_ms={}",
            e.f("path_kind"),
            e.f("relay_url"),
            e.f("rtt_ms")
        );
    }
    stamp(
        &phases,
        "relayhome_observed",
        Some(&format!(
            "{SECOND}->{VEHICLE} relay-homed via hel1: {detail}"
        )),
    )?;
    Ok(())
}

/// The de-authorization teardown gate: after the epoch-11 publish, the mac
/// log shows its epoch-11 install and, within one poll tick, the hel1-homed
/// vehicle connection torn down (`conn_closed reason=relay_deauthorized`)
/// plus the LIVE map removal (`relay_dropped` naming hel1).
fn drive_deauth(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let mac_log = PathBuf::from(flags.require("mac-log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let hel1_url = flags.get_or("hel1-url", HEL1.1);
    let wait = flags.secs("wait-secs", 300);
    let epoch = ROLLOUT_EPOCHS[2].to_string();

    let frigg_id = read_id(&artifacts, VEHICLE)?;
    await_log(
        SECOND,
        &mac_log,
        wait,
        "de-authorization gate",
        |events, _| {
            let install = events
                .iter()
                .find(|e| e.event == "snapshot_installed" && e.f("epoch") == epoch)
                .map(|e| e.ts);
            let Some(install) = install else {
                return Err(format!("snapshot_installed epoch={epoch}"));
            };
            let teardown = events.iter().find(|e| {
                e.event == "conn_closed"
                    && e.f("peer") == frigg_id
                    && close_reason_is_deauth(e.f("reason"))
                    && e.ts >= install - 5.0
            });
            let dropped = events
                .iter()
                .any(|e| e.event == "relay_dropped" && urls_equal(e.f("url"), &hel1_url));
            match (teardown, dropped) {
                (Some(_), true) => Ok(()),
                (t, d) => Err(format!("teardown={} hel1_dropped={d}", t.is_some())),
            }
        },
    )?;
    let content = std::fs::read_to_string(&mac_log).unwrap_or_default();
    let events = parse_log(SECOND, &content);
    let install_ts = events
        .iter()
        .find(|e| e.event == "snapshot_installed" && e.f("epoch") == epoch)
        .map(|e| e.ts)
        .unwrap_or_default();
    let teardown = events
        .iter()
        .find(|e| {
            e.event == "conn_closed"
                && e.f("peer") == frigg_id
                && close_reason_is_deauth(e.f("reason"))
                && e.ts >= install_ts - 5.0
        })
        .map(|e| (e.ts, e.f("reason").to_string()));
    let (teardown_ts, reason) = teardown.unwrap_or((install_ts, String::new()));
    let delta = teardown_ts - install_ts;
    anyhow::ensure!(
        delta <= POLL_SECS as f64 + 15.0,
        "teardown landed {delta:.1}s after the install — beyond one poll tick"
    );
    stamp(
        &phases,
        "deauth_observed",
        Some(&format!(
            "hel1-homed conn to {VEHICLE} torn down {delta:.1}s after the epoch-{epoch} install \
             (reason={reason}); hel1 left the map live (relay_dropped)"
        )),
    )?;
    println!(
        "de-authorization recorded. Restore the vehicle now (unblock UDP, drop the \
         selection pin, restart) + drop mac's static hint; then stamp frigg_restored."
    );
    Ok(())
}

/// The LAN-only arm, fully runner-driven (dev-policy STATED): provision a
/// throwaway software-root pair IN-PROCESS (the root private key never
/// persisted — the mesh-root property), run both seats co-located under an
/// EMPTY-relay v2 snapshot (`RelayMode::Disabled`; mDNS dial works; a relay
/// hint strips under the empty ceiling), then stage a relay-bearing epoch-2
/// file swap and record the 0→n stage-until-rebind floor WARN.
fn drive_lan_only(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let proxd = PathBuf::from(flags.require("proxd")?);
    let stage2_url = flags.get_or("stage2-relay-url", FSN1.1);
    let wait = flags.secs("wait-secs", 240);
    let lan = fleet.join("lan");

    // In-process provision: two devices, certs, epoch-1 (EMPTY ceiling — the
    // signed LAN-only shape) + epoch-2 (one relay row) staged up front so the
    // root key dies with this function.
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    let now = now_secs();
    let mut ids = Vec::new();
    let mut certs = Vec::new();
    for name in ["lan-a", "lan-b"] {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let secret = iroh::SecretKey::from_bytes(&seed);
        let endpoint_id = *secret.public().as_bytes();
        let mut cap_seed = [0u8; 32];
        OsRng.fill_bytes(&mut cap_seed);
        let cap_key = CapabilityKey::from_seed(&cap_seed);
        certs.push(root.mint(CertPayload {
            endpoint_id: endpoint_id.to_vec(),
            device_uuid: name.to_string(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: now + 24 * 3600,
            format_version: 0,
            capability_pubkey: cap_key.public_bytes().to_vec(),
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        })?);
        let mesh = lan.join(name).join("state/mesh");
        std::fs::create_dir_all(&mesh)?;
        let key_path = mesh.join("transport.key");
        if key_path.exists() {
            std::fs::remove_file(&key_path)?;
        }
        write_0600(&key_path, hex_encode(&seed).as_bytes())?;
        let cap_path = mesh.join("capability.key");
        if cap_path.exists() {
            std::fs::remove_file(&cap_path)?;
        }
        write_0600(&cap_path, hex_encode(&cap_seed).as_bytes())?;
        std::fs::write(mesh.join("root-pub.sec1"), &root_pub)?;
        ids.push((name, hex_encode(&endpoint_id)));
    }
    let snap1 = root.sign_snapshot(1, &certs, &[])?;
    let snap2 = root.sign_snapshot_with_relays(
        2,
        &certs,
        &[],
        &[RelayEntry {
            name: FSN1.0.to_string(),
            url: stage2_url.clone(),
            roles: 0, // force-stamped by the builder
            region: FSN1.2.to_string(),
        }],
    )?;
    for (name, _) in &ids {
        save_signed_snapshot(&snap1, &lan.join(name).join("state/mesh/snapshot.bin"))?;
    }
    save_signed_snapshot(&snap2, &lan.join("snapshot-2.bin"))?;

    // Configs: dev policy STATED; NO relay_urls (Disabled); a fast poll for
    // the staged file swap; A carries a static hint for B with an
    // OUT-OF-CEILING relay_url (the empty ceiling strips every hint).
    let (a, b) = (&ids[0], &ids[1]);
    std::fs::write(
        lan.join(a.0).join("state/config.toml"),
        format!(
            "[mesh]\n\
             verifier_policy = \"allow-dev-software\"\n\
             snapshot_poll_secs = {LAN_POLL_SECS}\n\
             \n\
             [[mesh.peers]]\n\
             endpoint_id = \"{}\"\n\
             relay_url = \"{stage2_url}\"\n",
            b.1
        ),
    )?;
    std::fs::write(
        lan.join(b.0).join("state/config.toml"),
        format!(
            "[mesh]\n\
             verifier_policy = \"allow-dev-software\"\n\
             snapshot_poll_secs = {LAN_POLL_SECS}\n"
        ),
    )?;

    // Spawn both; the pair meshes over mDNS (no relay transport exists).
    let mut pids = Vec::new();
    for (name, _) in &ids {
        let pid = spawn_seat(
            &proxd,
            &lan.join(name).join("state"),
            &lan.join(format!("{name}.log")),
            &lan.join(format!("{name}.pid")).display().to_string(),
        )?;
        pids.push(pid);
    }
    let stop_all = |pids: &[u32]| {
        for pid in pids {
            let _ = std::process::Command::new("kill")
                .arg("-TERM")
                .arg(pid.to_string())
                .status();
        }
    };

    let arm = (|| -> anyhow::Result<serde_json::Value> {
        let b_id = b.1.clone();
        await_log(
            a.0,
            &lan.join(format!("{}.log", a.0)),
            wait,
            "LAN-only gate",
            |events, _| {
                let started = events
                    .iter()
                    .any(|e| e.event == "mesh_started" && e.f("policy") == "AllowDevSoftware");
                let stripped = events
                    .iter()
                    .any(|e| e.event == "relay_hint_stripped" && e.f("peer") == b_id);
                let dialed = events
                    .iter()
                    .any(|e| e.event == "conn_registered" && e.f("peer") == b_id);
                if started && stripped && dialed {
                    Ok(())
                } else {
                    Err(format!(
                        "dev_started={started} hint_stripped={stripped} mdns_dial={dialed}"
                    ))
                }
            },
        )?;

        // The staged 0→n posture flip: swap in the relay-bearing epoch-2 —
        // the install lands live (file source) but the relay transport does
        // NOT exist (bound Disabled): the stage-until-rebind floor WARN.
        let snap2_bytes = std::fs::read(lan.join("snapshot-2.bin"))?;
        for (name, _) in &ids {
            std::fs::write(lan.join(name).join("state/mesh/snapshot.bin"), &snap2_bytes)?;
        }
        for (name, _) in &ids {
            await_log(
                name,
                &lan.join(format!("{name}.log")),
                wait,
                "epoch-2 file install gate",
                |events, content| {
                    let installed = events.iter().any(|e| {
                        e.event == "snapshot_installed"
                            && e.f("epoch") == "2"
                            && e.f("source") == "file"
                    });
                    let floor = content
                        .lines()
                        .map(strip_ansi)
                        .any(|l| l.contains(REBIND_FLOOR_WARN));
                    if installed && floor {
                        Ok(())
                    } else {
                        Err(format!("epoch2_file={installed} rebind_floor_warn={floor}"))
                    }
                },
            )?;
        }
        Ok(serde_json::json!({
            "arm": "lan_only",
            "policy": "AllowDevSoftware (dev — STATED; proves the empty-relay-set mechanism, not fleet posture)",
            "root": "throwaway software root, provisioned in-process (private key never persisted)",
            "mdns_dial_ok": true,
            "hint_stripped_under_empty_ceiling": true,
            "epoch2_file_install": true,
            "rebind_floor_warn": REBIND_FLOOR_WARN,
            "pass": true,
        }))
    })();
    stop_all(&pids);
    let outcome = arm?;
    std::fs::write(
        fleet.join("arms/lan-only.json"),
        serde_json::to_vec_pretty(&outcome)?,
    )?;
    stamp(
        &phases,
        "lan_only_done",
        Some("Disabled + mDNS dial + hint strip + the 0→n rebind floor (dev-policy stated)"),
    )?;
    Ok(())
}

/// The agora boot-file refresh (deployment-authored; the graduated posture
/// allows it — never a policy change): the operator-composed `--restart-cmd`
/// installs the target export as the boot file and restarts agora; the
/// probe claims `--claim-epoch` and must be served `--expect-epoch` verified
/// under `Production`. Reused for fsn1's v2 flip probe (claim 8, expect 9)
/// AND the final epoch-11 refresh.
fn drive_graduate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let restart_cmd = flags.require("restart-cmd")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", FSN1.1);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let claim = flags.get_or("claim-epoch", &BASELINE_EPOCH.to_string());
    let expect: u32 = flags
        .get_or("expect-epoch", &ROLLOUT_EPOCHS[2].to_string())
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
            .arg(artifacts.secret_path(PRESENTER))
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

/// One seat's mesh.* chain rows, decoded with their entry timestamps (the
/// offline evidence reader; timestamps are the RFC 3339 strings the hash
/// commits to, parsed to unix seconds for windowing).
#[derive(Default)]
struct SeatChain {
    installed: Vec<(audit_proto::MeshSnapshotInstalledPayload, f64)>,
    rejected: Vec<(audit_proto::MeshSnapshotRejectedPayload, f64)>,
    /// Every OTHER mesh.* kind seen, with timestamps — the ZDR kind-subset
    /// check reads the names.
    other: Vec<(String, f64)>,
}

fn read_seat_chain(db: &Path) -> anyhow::Result<SeatChain> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT event_kind, payload, timestamp FROM audit_entries \
         WHERE event_kind LIKE 'mesh.%' ORDER BY sequence",
    )?;
    let mut out = SeatChain::default();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let payload: Vec<u8> = row.get(1)?;
        let ts_str: String = row.get(2)?;
        let ts = iroh_mesh_spike::m14::parse_ts(&ts_str).unwrap_or(0.0);
        match kind.as_str() {
            "mesh.snapshot_installed" => out.installed.push((
                audit_proto::MeshSnapshotInstalledPayload::decode(payload.as_slice())?,
                ts,
            )),
            "mesh.snapshot_rejected" => out.rejected.push((
                audit_proto::MeshSnapshotRejectedPayload::decode(payload.as_slice())?,
                ts,
            )),
            other => out.other.push((other.to_string(), ts)),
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

/// Parse both eras of a node's logs: `<node>.log` (the v2 era, required)
/// plus `<node>-v1.log` (the pre-flip era, optional).
fn node_events(logs_dir: &Path, node: &str) -> anyhow::Result<(Vec<Ev>, Vec<Ev>)> {
    let v2_path = logs_dir.join(format!("{node}.log"));
    let v2 = parse_log(
        node,
        &std::fs::read_to_string(&v2_path)
            .with_context(|| format!("read {}", v2_path.display()))?,
    );
    let v1 = match std::fs::read_to_string(logs_dir.join(format!("{node}-v1.log"))) {
        Ok(content) => parse_log(node, &content),
        Err(_) => Vec::new(),
    };
    Ok((v2, v1))
}

/// The agora journal's boot lines (free text): `(ts, epoch, names_production)`.
fn boot_lines(journal: &str) -> Vec<(f64, u64, bool)> {
    journal
        .lines()
        .filter_map(|l| {
            let l = strip_ansi(l);
            if !l.contains("membership boot state loaded") {
                return None;
            }
            let ts = iroh_mesh_spike::m14::parse_ts(l.split_whitespace().next()?)?;
            let epoch = l
                .split_whitespace()
                .find_map(|t| t.strip_prefix("epoch=")?.parse::<u64>().ok())?;
            Some((ts, epoch, l.contains("Production")))
        })
        .collect()
}

#[allow(clippy::too_many_lines)]
fn aggregate(flags: &Flags) -> anyhow::Result<()> {
    let logs_dir = PathBuf::from(flags.require("logs")?);
    let phases_path = PathBuf::from(flags.require("phases")?);
    let marks = load_marks(&phases_path)?;
    let notes = load_mark_notes(&phases_path)?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let collected = PathBuf::from(flags.require("collected")?);
    let arms_dir = PathBuf::from(flags.require("arms")?);
    let agora_journal = std::fs::read_to_string(flags.require("agora-journal")?)?;
    let agora_config = std::fs::read_to_string(flags.require("agora-config")?)?;
    let hel1_journal = std::fs::read_to_string(flags.require("hel1-journal")?)?;
    let hel1_config = std::fs::read_to_string(flags.require("hel1-config")?)?;
    let hel1_events = parse_relay_events(&std::fs::read_to_string(flags.require("hel1-events")?)?);
    let m15_root = std::fs::read(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ))?;
    let bogus_url = flags.get_or("bogus-url", "https://bogus.relay.example");

    let mut v2 = std::collections::HashMap::new();
    let mut v1 = std::collections::HashMap::new();
    let mut ids = std::collections::HashMap::new();
    for node in NODES {
        let (n2, n1) = node_events(&logs_dir, node)?;
        v2.insert(node.to_string(), n2);
        v1.insert(node.to_string(), n1);
        ids.insert(node.to_string(), read_id(&artifacts, node)?);
    }
    let frigg_id = ids[VEHICLE].clone();
    let mac_id = ids[SECOND].clone();
    let serving_id = ids[SERVING].clone();
    let root_pub = artifacts.root_pub()?;
    let now = now_secs();
    let [e1, e2, e3] = ROLLOUT_EPOCHS;

    // Marks (the run's time spine).
    let flip_mac = marks.get("flip_mac")?;
    let flip_frigg = marks.get("flip_frigg")?;
    let fsn1_flip_probe = marks.get("flip_fsn1_probe")?;
    let agora_stopped = marks.get("agora_stopped")?;
    let agora_started = marks.get("agora_started")?;
    let publish10_sent = marks.get(&format!("publish{e2}_sent"))?;
    let zdr_pre = marks.get("zdr_pre")?;
    let zdr_post = marks.get("zdr_post")?;

    let mut r = Results::new("M5.5");
    r.note(
        "policy per run: Production — verifier_policy ABSENT from every seat [mesh] table AND \
         both agora configs (fsn1 + the relay-only hel1); the durable SE root (fsn1 graduated \
         at byzantion/2.4) signs all three capstone epochs. The LAN-only arm alone runs \
         AllowDevSoftware, STATED (it proves the empty-relay-set mechanism, not fleet posture)."
            .to_string(),
    );
    r.note(format!(
        "hardware named: the phone root = {} · mac (Apple Silicon — the derived second seat) · \
         odin + frigg (x86_64 Linux — the serving seat / the laggard-then-vehicle) · agora on \
         fsn1 (Hetzner cx23, the standing region) · hel1 (Hetzner cx23, relay-ONLY: no agora \
         coordinator, no member cert — provisioned for this run and deleted after unless the \
         operator amends)",
        flags
            .get("hardware")
            .unwrap_or("(not named — see criteria)")
    ));
    r.note(format!(
        "rollout: MINT-FIRST (ADR 0019 — strict v2-only verifiers refuse the fielded v1 \
         snapshot, so the ceremony precedes every binary flip; the atomic flip = binary + \
         snapshot + restart); the 5.x-only [mesh] keys (serve_coordinator, relay_selection) \
         written ONLY post-flip (deny_unknown_fields); snapshot_poll_secs={POLL_SECS} (the \
         sweep-tick bound the de-authorization arm asserts)"
    ));
    r.note(
        "5.5 lands NO product code, NO new audit kind (stays 51 — enforced by \
         proto_audited_markers_match_registered_kinds + the daemon's kind-set test), NO \
         proto/migration/dep change: the m55 runner is spike-workspace evidence machinery over \
         the shipped 5.1–5.4 wire (mesh-cert v2 + the domain labels, ceremony v3, the \
         seat-side ceiling, the embedded coordinator under the ZDR guard)"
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
        ("fingerprint_epoch9", "fingerprint comparison (epoch 9)"),
        ("fingerprint_epoch10", "fingerprint comparison (epoch 10)"),
        ("fingerprint_epoch11", "fingerprint comparison (epoch 11)"),
        ("replay_refused_epoch9", "the epoch-9 pass replay refusal"),
        ("replay_refused_epoch10", "the epoch-10 pass replay refusal"),
        ("replay_refused_epoch11", "the epoch-11 pass replay refusal"),
        ("hel1_provisioned", "hel1 provisioning"),
        ("hel1_deleted", "hel1 teardown"),
        ("frigg_vehicle", "the vehicle window (block + pin)"),
        ("frigg_restored", "the vehicle restore"),
    ] {
        if let Some(n) = notes.get(mark) {
            r.note(format!("{label}: {n}"));
        }
    }

    // Collected chains (post-run).
    let odin_chain = read_seat_chain(&collected.join(SERVING).join("state.db"))?;
    let frigg_chain = read_seat_chain(&collected.join(VEHICLE).join("state.db"))?;
    let mac_chain = read_seat_chain(&collected.join(SECOND).join("state.db"))?;

    // --- 1. same_root_as_m15: byte-equal root; ALL THREE exports verify
    // under Production against THAT root at their claimed epochs; every
    // fingerprint mark matches the recomputation AND the M1.5 constant.
    let root_equal = root_pub == m15_root;
    let epoch_of = |stage: u32| -> Option<u64> {
        let snap = load_signed_snapshot(&artifacts.snapshot_path(stage)).ok()?;
        AuthorizedSet::from_snapshot(&snap, &m15_root, now, VerifierPolicy::Production)
            .ok()
            .map(|s| s.epoch())
    };
    let epochs_ok = ROLLOUT_EPOCHS
        .iter()
        .all(|e| epoch_of(*e as u32) == Some(*e));
    let computed_fp = fingerprint16(&artifacts.root_pub_path())?;
    let fp_ok = |mark: &str| -> bool {
        let note = notes.get(mark).cloned().unwrap_or_default();
        let phone = note_field(&note, "phone");
        let mac = note_field(&note, "mac");
        !phone.is_empty() && phone == mac && mac == computed_fp && computed_fp == M15_FINGERPRINT
    };
    let fps_ok = ROLLOUT_EPOCHS
        .iter()
        .all(|e| fp_ok(&format!("fingerprint_epoch{e}")));
    r.assert_true("M5.5.same_root_as_m15", root_equal && epochs_ok && fps_ok);
    r.record(
        "M5.5.same_root_detail",
        serde_json::json!({
            "root_pub_byte_equal": root_equal,
            "production_epochs_under_m15_root": ROLLOUT_EPOCHS.iter().map(|e| epoch_of(*e as u32)).collect::<Vec<_>>(),
            "recomputed_fingerprint": computed_fp,
            "m15_constant": M15_FINGERPRINT,
            "all_three_fingerprint_marks_ok": fps_ok,
        }),
    );

    // --- 2. production_policy_named: every mesh_started (both eras, all
    // three seats) names Production; every fsn1 AND hel1 boot line names
    // Production; verifier_policy absent from every collected config.
    let mut seats_started = true;
    let mut all_named = true;
    for node in NODES {
        let started: Vec<&Ev> = v2[node]
            .iter()
            .chain(v1[node].iter())
            .filter(|e| e.event == "mesh_started")
            .collect();
        seats_started &= !started.is_empty();
        all_named &= started.iter().all(|e| e.f("policy") == "Production");
    }
    let fsn1_boots = boot_lines(&agora_journal);
    let hel1_boots = boot_lines(&hel1_journal);
    let agora_named = !fsn1_boots.is_empty() && fsn1_boots.iter().all(|(_, _, p)| *p);
    let hel1_named = !hel1_boots.is_empty() && hel1_boots.iter().all(|(_, _, p)| *p);
    let mut configs_clean =
        !agora_config.contains("verifier_policy") && !hel1_config.contains("verifier_policy");
    for node in NODES {
        let cfg = collected.join(node).join("config.toml");
        let content = std::fs::read_to_string(&cfg)
            .with_context(|| format!("read {} (collect the seat config)", cfg.display()))?;
        configs_clean &= !content.contains("verifier_policy");
    }
    r.assert_true(
        "M5.5.production_policy_named",
        seats_started && all_named && agora_named && hel1_named && configs_clean,
    );
    r.record(
        "M5.5.production_policy_detail",
        serde_json::json!({
            "seats_started_both_eras": seats_started,
            "all_mesh_started_production": all_named,
            "fsn1_boot_lines": fsn1_boots.len(),
            "fsn1_all_production": agora_named,
            "hel1_boot_lines": hel1_boots.len(),
            "hel1_all_production": hel1_named,
            "verifier_policy_key_absent_everywhere": configs_clean,
        }),
    );

    // --- 3. v2_rollout: every seat's chain shows the epoch-9 FILE install
    // (the atomic flip); fsn1's journal boots epoch 9 at its flip; the
    // mixed-fleet window held (the flipped mac saw the v1 frigg up BEFORE
    // frigg's flip — membership content identical across the boundary).
    let mut flips_ok = true;
    for node in NODES {
        flips_ok &= v2[node].iter().any(|e| {
            e.event == "snapshot_installed"
                && e.f("epoch") == e1.to_string()
                && e.f("source") == "file"
        });
    }
    let fsn1_boot9 = fsn1_boots
        .iter()
        .any(|(ts, epoch, _)| *epoch == e1 && *ts <= fsn1_flip_probe + 60.0);
    let mixed_window_up = v2[SECOND].iter().any(|e| {
        e.event == "presence_changed"
            && e.f("peer") == frigg_id
            && e.f("to") == "up"
            && e.ts >= flip_mac
            && e.ts <= flip_frigg
    });
    let chain_installs_9 = [&mac_chain, &odin_chain, &frigg_chain].iter().all(|c| {
        c.installed
            .iter()
            .any(|(p, _)| p.epoch == e1 && p.source == "file")
    });
    r.assert_true(
        "M5.5.v2_rollout",
        flips_ok && fsn1_boot9 && mixed_window_up && chain_installs_9,
    );
    r.record(
        "M5.5.v2_rollout_detail",
        serde_json::json!({
            "epoch9_file_install_all_seats_log": flips_ok,
            "epoch9_file_install_all_seats_chain": chain_installs_9,
            "fsn1_booted_epoch9_at_flip": fsn1_boot9,
            "mixed_window_v1_frigg_up_on_v2_mac": mixed_window_up,
        }),
    );

    // --- 4. laggard_refusal_arm: before its flip, the v1 frigg refused the
    // v2 coordinator bytes LOUDLY (snapshot_rejected WARN, source=coordinator),
    // kept its v1 set, and still meshed; the refusal is on its durable chain.
    // AS-BUILT (recorded): the v1 verifier predates the 5.1 version-first gate,
    // so the v2 snapshot fails the SIGNATURE check (the domain-label rebinds
    // the signed bytes), reason "bad signature (chain to trusted root failed)"
    // — NOT the version-naming string. The version-NAMING refusal is the
    // v2-verifier direction (criterion 5's v1_refusal_arm + the committed
    // v1-vector fixtures). The substantive claims hold either way.
    let laggard_refusals: Vec<&Ev> = v1[VEHICLE]
        .iter()
        .filter(|e| {
            e.event == "snapshot_rejected"
                && e.f("source") == "coordinator"
                && e.ts >= fsn1_flip_probe - 120.0
                && e.ts <= flip_frigg
        })
        .collect();
    let laggard_rejected = !laggard_refusals.is_empty();
    let laggard_kept_v1 = !v1[VEHICLE]
        .iter()
        .any(|e| e.event == "snapshot_installed" && e.f("epoch") == e1.to_string());
    let laggard_chain_row = frigg_chain
        .rejected
        .iter()
        .any(|(p, _)| p.source == "coordinator");
    r.assert_true(
        "M5.5.laggard_refusal_arm",
        laggard_rejected && laggard_kept_v1 && mixed_window_up && laggard_chain_row,
    );
    r.record(
        "M5.5.laggard_detail",
        serde_json::json!({
            "v2_push_refused_loudly": laggard_rejected,
            "refusal_count_before_flip": laggard_refusals.len(),
            "refusal_reasons": laggard_refusals.iter().map(|e| e.f("error").to_string()).collect::<Vec<_>>(),
            "v1_set_kept_until_flip": laggard_kept_v1,
            "still_meshed_in_mac_view": mixed_window_up,
            "refusal_on_durable_chain": laggard_chain_row,
            "asbuilt_note": "the v1 verifier PREDATES the 5.1 version-first gate, so the v2 snapshot fails at the SIGNATURE check (the v2 domain-label rebinds the signed bytes → 'bad signature (chain to trusted root failed)'), not a version-named refusal. Version-NAMING is the v2-verifier direction: the v1_refusal_arm (v1 bytes → the v2 embedded gate → 'unsupported snapshot format_version') + the committed v1-vector fixtures in the default gate. Loud refusal + set kept + still meshing hold regardless.",
        }),
    );

    // --- 5. v1_refusal_arm: the raw v1-feed to the embedded gate refused
    // naming format_version with the set kept; the refusal rode the chain
    // as source=publish. The natural mixed-window shape (flipped v2 seats
    // refusing the v1 agora's bytes) is recorded as corroboration.
    let v1feed = json_file(&arms_dir.join("v1feed.json")).unwrap_or(serde_json::Value::Null);
    let v1feed_pass = v1feed["pass"] == true;
    let publish_reject_on_chain = odin_chain
        .rejected
        .iter()
        .any(|(p, _)| p.source == "publish" && p.reason.contains("format_version"));
    let natural_rejections: usize = [SECOND, SERVING]
        .iter()
        .map(|n| {
            v2[*n]
                .iter()
                .filter(|e| {
                    e.event == "snapshot_rejected"
                        && e.f("source") == "coordinator"
                        && e.f("error").contains("format_version")
                        && e.ts <= fsn1_flip_probe
                })
                .count()
        })
        .sum();
    r.assert_true(
        "M5.5.v1_refusal_arm",
        v1feed_pass && publish_reject_on_chain,
    );
    r.record(
        "M5.5.v1_refusal_detail",
        serde_json::json!({
            "raw_feed_outcome": v1feed,
            "publish_source_rejection_on_serving_chain": publish_reject_on_chain,
            "natural_mixed_window_rejections_on_v2_seats": natural_rejections,
        }),
    );

    // --- 6. transparency_arm: the epoch-10 (hel1-add) install landed with
    // ZERO config edits and ZERO restarts fleet-wide (pids + config mtimes
    // byte-stable across the window), each seat installing from its own
    // source (odin publish · mac/frigg coordinator), with NO relay_dropped
    // noise. Set-GROWTH is log-silent as-built (TapEvent::RelayReconciled is
    // test-only), so "gains hel1 live" is proven BEHAVIORALLY by the
    // relay-homed dial (criterion 8's window) + hel1's own access records.
    let snap_pre = json_file(&collected.join("snap-pre10.json")).unwrap_or(serde_json::Value::Null);
    let snap_post =
        json_file(&collected.join("snap-post10.json")).unwrap_or(serde_json::Value::Null);
    let mut stable = snap_pre != serde_json::Value::Null && snap_post != serde_json::Value::Null;
    for node in NODES {
        stable &= snap_pre[node]["pid"] == snap_post[node]["pid"]
            && snap_pre[node]["config_mtime"] == snap_post[node]["config_mtime"]
            && snap_pre[node]["pid"] != serde_json::Value::Null;
    }
    let install_10 = |chain: &SeatChain, source: &str| {
        chain
            .installed
            .iter()
            .any(|(p, _)| p.epoch == e2 && p.source == source)
    };
    let sources_ok = install_10(&odin_chain, "publish")
        && install_10(&mac_chain, "coordinator")
        && install_10(&frigg_chain, "coordinator");
    let mut no_drop_noise = true;
    for node in NODES {
        no_drop_noise &= !v2[node].iter().any(|e| {
            e.event == "relay_dropped" && e.ts >= publish10_sent - 5.0 && e.ts <= zdr_post
        });
    }
    r.assert_true(
        "M5.5.transparency_arm",
        stable && sources_ok && no_drop_noise,
    );
    r.record(
        "M5.5.transparency_detail",
        serde_json::json!({
            "pids_and_config_mtimes_stable": stable,
            "install_sources": { "odin": "publish", "mac": "coordinator", "frigg": "coordinator", "ok": sources_ok },
            "no_relay_dropped_in_window": no_drop_noise,
            "recast_note": "the PRD's `insert_relay observed` is log-silent as-built (TapEvent::RelayReconciled is cfg(test)-only; growth emits no production line) — the live gain is proven behaviorally: the hel1-homed dial (deauthorization_detail) + hel1's relay access records (hel1_lifecycle)",
            "snap_pre": snap_pre,
            "snap_post": snap_post,
        }),
    );

    // --- 7. ceiling_strip_arm: the strip restart produced BOTH shapes on
    // the serving seat — the out-of-ceiling bootstrap entry dropped loudly
    // by URL, the out-of-ceiling static hint stripped at dial time with the
    // dial completing anyway.
    let strip_restart = marks.get("strip_restart").unwrap_or(0.0);
    let odin_after = |e: &&Ev| e.ts >= strip_restart - 5.0;
    let dropped = v2[SERVING]
        .iter()
        .filter(odin_after)
        .any(|e| e.event == "relay_dropped" && urls_equal(e.f("url"), &bogus_url));
    let stripped = v2[SERVING].iter().filter(odin_after).any(|e| {
        e.event == "relay_hint_stripped"
            && e.f("peer") == mac_id
            && urls_equal(e.f("url"), &bogus_url)
    });
    let strip_dialed = v2[SERVING]
        .iter()
        .filter(odin_after)
        .any(|e| e.event == "conn_registered" && e.f("peer") == mac_id);
    r.assert_true(
        "M5.5.ceiling_strip_arm",
        dropped && stripped && strip_dialed,
    );
    r.record(
        "M5.5.ceiling_strip_detail",
        serde_json::json!({
            "bootstrap_relay_dropped_by_url": dropped,
            "static_hint_stripped_at_dial": stripped,
            "dial_completed_on_allowed_path": strip_dialed,
            "bogus_url": bogus_url,
        }),
    );

    // --- 8. deauthorization_arm: the epoch-11 install tore the hel1-homed
    // vehicle connection down within ONE POLL TICK on SELECTED-path
    // attribution (the 5.3 as-shipped sweep clause — close 5,
    // reason=relay_deauthorized); the map removal landed LIVE
    // (relay_dropped naming hel1 on the surviving seats); the vehicle saw
    // the wire close (code 5); re-establishment proceeded WITHOUT hel1
    // after the restore.
    let hel1_url = HEL1.1;
    let mac_install_11 = v2[SECOND]
        .iter()
        .find(|e| e.event == "snapshot_installed" && e.f("epoch") == e3.to_string())
        .map(|e| e.ts);
    let mac_teardown = v2[SECOND].iter().find(|e| {
        e.event == "conn_closed"
            && e.f("peer") == frigg_id
            && close_reason_is_deauth(e.f("reason"))
            && mac_install_11.is_some_and(|t| e.ts >= t - 5.0)
    });
    let teardown_within_tick = match (mac_install_11, mac_teardown) {
        (Some(t), Some(e)) => e.ts - t <= POLL_SECS as f64 + 15.0,
        _ => false,
    };
    // The relay-homed pre-state (the dial the teardown severed).
    let homed_before = v2[SECOND].iter().any(|e| {
        e.event == "path_report"
            && e.f("peer") == frigg_id
            && relay_homed(e.f("path_kind"), e.f("relay_url"), hel1_url)
            && mac_install_11.is_some_and(|t| e.ts <= t)
    });
    // The LIVE map removal on both surviving seats.
    let dropped_live = [SECOND, SERVING].iter().all(|n| {
        v2[*n]
            .iter()
            .any(|e| e.event == "relay_dropped" && urls_equal(e.f("url"), hel1_url))
    });
    // The vehicle's wire-close receipt (code 5, hyphen reason bytes) — it
    // never learns epoch 11 while pinned (coordinator-orphaned by its own
    // ceiling; honest detail), so its evidence is the peer close.
    let vehicle_wire_close = v2[VEHICLE]
        .iter()
        .any(|e| e.event == "conn_closed" && close_reason_is_deauth(e.f("reason")));
    // The ceiling stripped the static hel1 hint at epoch-11
    // (`relay_hint_stripped`, once per peer+epoch) — the composed-hint half
    // of the arm.
    let hint_stripped_at_11 = v2[SECOND].iter().any(|e| {
        e.event == "relay_hint_stripped"
            && e.f("peer") == frigg_id
            && urls_equal(e.f("url"), hel1_url)
            && mac_install_11.is_some_and(|t| e.ts >= t - 2.0)
    });
    // Re-establishment WITHOUT hel1 is asserted AFTER the vehicle is fully
    // restored — anchored on mac's LAST `mesh_started` (its config-restore
    // boot, after which mac carries no hel1 hint at all). AS-BUILT (recorded,
    // the PRD's anticipated fallback shape): between the teardown and the
    // restore the connection FLAPS on hel1 — the sweep de-authorizes it and
    // strips the composed hint, but iroh's CACHED relay path to the vehicle
    // outlives the map removal, and the vehicle is artificially stuck on hel1
    // (pinned `relay_selection=[hel1]` + UDP-blocked + coordinator-isolated,
    // so it never learns epoch 11 to move off), so iroh re-forms the hel1
    // path. This is exactly the "iroh 1.0 path attribution may prove
    // unreliable under multipath — the map-removal fallback floor" the PRD
    // recorded in advance. The de-authorization's PURPOSE is proven (the
    // teardown, the live map drop, the wire close 5, the hint strip); once
    // the vehicle is restored it re-homes to fsn1, never hel1 again.
    let mac_restore_boot = v2[SECOND]
        .iter()
        .filter(|e| e.event == "mesh_started")
        .map(|e| e.ts)
        .fold(f64::NEG_INFINITY, f64::max);
    let post = mac_restore_boot;
    let reestablished = v2[SECOND].iter().any(|e| {
        e.event == "presence_changed" && e.f("peer") == frigg_id && e.f("to") == "up" && e.ts > post
    });
    let no_hel1_after_restore = !v2[SECOND].iter().any(|e| {
        e.event == "path_report"
            && e.f("peer") == frigg_id
            && relay_homed(e.f("path_kind"), e.f("relay_url"), hel1_url)
            && e.ts > post
    });
    let fsn1_after = v2[SECOND].iter().any(|e| {
        e.event == "path_report"
            && e.f("peer") == frigg_id
            && relay_homed(e.f("path_kind"), e.f("relay_url"), FSN1.1)
            && e.ts > post
    });
    let vehicle_installed_11 = v2[VEHICLE]
        .iter()
        .any(|e| e.event == "snapshot_installed" && e.f("epoch") == e3.to_string());
    // The flap count between teardown and restore (the recorded fallback
    // shape, not masked): how many times the sweep re-severed a re-formed
    // hel1 path before the vehicle was restored.
    let deauth_teardowns = v2[SECOND]
        .iter()
        .filter(|e| {
            e.event == "conn_closed"
                && e.f("peer") == frigg_id
                && close_reason_is_deauth(e.f("reason"))
        })
        .count();
    r.assert_true(
        "M5.5.deauthorization_arm",
        teardown_within_tick
            && homed_before
            && dropped_live
            && hint_stripped_at_11
            && vehicle_wire_close
            && reestablished
            && no_hel1_after_restore
            && fsn1_after
            && vehicle_installed_11,
    );
    r.record(
        "M5.5.deauthorization_detail",
        serde_json::json!({
            "teardown_latency_s": match (mac_install_11, mac_teardown) {
                (Some(t), Some(e)) => serde_json::json!(((e.ts - t) * 1000.0).round() / 1000.0),
                _ => serde_json::Value::Null,
            },
            "teardown_reason": mac_teardown.map(|e| e.f("reason").to_string()),
            "relay_homed_before_removal": homed_before,
            "hel1_relay_dropped_live_on_survivors": dropped_live,
            "hel1_hint_stripped_at_epoch11": hint_stripped_at_11,
            "vehicle_wire_close_code5": vehicle_wire_close,
            "deauth_teardowns_observed": deauth_teardowns,
            "asbuilt_fallback_note": "the sweep de-authorized the hel1-homed connection within one tick (relay_deauthorized, close 5, live map drop, static-hint strip). It then FLAPPED on hel1 until the vehicle was restored: iroh 1.0.1's cached relay path to the vehicle outlives remove_relay, and the vehicle is artificially stuck on hel1 (relay_selection=[hel1] + UDP-blocked + coordinator-isolated, so it never learns epoch 11 to move off) — exactly the 'path attribution may prove unreliable under multipath; map-removal fallback' the PRD recorded in advance. The de-authorization's purpose (sever the authorized-relay path on epoch advance) is proven; a real de-authorized peer also advances epoch and moves off, so it does not re-home.",
            "reestablished_via_fsn1_not_hel1_post_restore": reestablished && no_hel1_after_restore && fsn1_after,
            "vehicle_installed_epoch11_post_restore": vehicle_installed_11,
        }),
    );

    // --- 9. embedded_coord_arm: the derived promotion (the second seat
    // connected with NO static entry), the publish-source install on the
    // serving seat's chain, the propagation to the second seat INSIDE the
    // agora-stopped window, the serving seat's tracing-only serving
    // telemetry, and fsn1 reconciled after.
    let derived_connected = v2[SECOND]
        .iter()
        .any(|e| e.event == "coordinator_connected" && e.f("coordinator") == serving_id);
    let mac_cfg = std::fs::read_to_string(collected.join(SECOND).join("config.toml"))?;
    let no_static_entry = !mac_cfg.contains(&serving_id);
    let odin_publish_install = odin_chain
        .installed
        .iter()
        .any(|(p, _)| p.epoch == e2 && p.source == "publish");
    let mac_install_in_window = v2[SECOND].iter().any(|e| {
        e.event == "snapshot_installed"
            && e.f("epoch") == e2.to_string()
            && e.f("source") == "coordinator"
            && e.ts >= agora_stopped
            && e.ts <= agora_started
    });
    let odin_served = v2[SERVING]
        .iter()
        .any(|e| e.target == "agora" && e.event == "coord_conn_opened");
    let odin_notified = v2[SERVING].iter().any(|e| {
        e.target == "agora" && e.event == "notify_pushed" && e.f("epoch") == e2.to_string()
    });
    let grad_probe = notes
        .get("graduation_probe")
        .is_some_and(|n| n.contains(&format!("fetch newer epoch={e3} verified=true")));
    r.assert_true(
        "M5.5.embedded_coord_arm",
        derived_connected
            && no_static_entry
            && odin_publish_install
            && mac_install_in_window
            && odin_served
            && odin_notified
            && grad_probe,
    );
    r.record(
        "M5.5.embedded_coord_detail",
        serde_json::json!({
            "derived_promotion_no_static_entry": derived_connected && no_static_entry,
            "serving_chain_publish_source_install": odin_publish_install,
            "second_seat_install_inside_agora_stopped_window": mac_install_in_window,
            "serving_telemetry_tracing_only": { "coord_conn_opened": odin_served, "notify_pushed_epoch10": odin_notified },
            "fsn1_reconciled_probe": notes.get("graduation_probe"),
        }),
    );

    // --- 10. zdr_arm: the serving seat's state dir byte-unchanged across
    // the serving window (the collected inventories, audit chain files
    // excluded by the capture command); its chain gained ONLY the expected
    // own-install row in the window; every mesh.* kind on the chain is one
    // of the registered eight (the kind SET stays 51 — enforced in-tree by
    // proto_audited_markers_match_registered_kinds and the daemon's
    // kind-set-unchanged test); served fetches surface in tracing only.
    let zdr_pre_txt = std::fs::read_to_string(collected.join("zdr-pre.txt"))?;
    let zdr_post_txt = std::fs::read_to_string(collected.join("zdr-post.txt"))?;
    let dir_unchanged = !zdr_pre_txt.trim().is_empty() && zdr_pre_txt == zdr_post_txt;
    let in_window = |ts: f64| ts >= zdr_pre && ts <= zdr_post;
    let window_installs: Vec<&(audit_proto::MeshSnapshotInstalledPayload, f64)> = odin_chain
        .installed
        .iter()
        .filter(|(_, ts)| in_window(*ts))
        .collect();
    let only_expected_install = window_installs.len() == 1
        && window_installs[0].0.epoch == e2
        && window_installs[0].0.source == "publish";
    let no_window_rejections = !odin_chain.rejected.iter().any(|(_, ts)| in_window(*ts));
    let no_other_mesh_rows = !odin_chain.other.iter().any(|(_, ts)| in_window(*ts));
    const REGISTERED_MESH_KINDS: [&str; 8] = [
        "mesh.snapshot_installed",
        "mesh.snapshot_rejected",
        "mesh.peer_removed",
        "mesh.a2a_requested",
        "mesh.a2a_served",
        "mesh.envelope_denied",
        "mesh.inference_served",
        "mesh.inference_denied",
    ];
    let kinds_known = odin_chain
        .other
        .iter()
        .all(|(k, _)| REGISTERED_MESH_KINDS.contains(&k.as_str()));
    r.assert_true(
        "M5.5.zdr_arm",
        dir_unchanged
            && only_expected_install
            && no_window_rejections
            && no_other_mesh_rows
            && kinds_known
            && odin_served,
    );
    r.record(
        "M5.5.zdr_detail",
        serde_json::json!({
            "state_dir_inventory_byte_unchanged": dir_unchanged,
            "inventory_entries": zdr_pre_txt.lines().count(),
            "window_chain_delta": "exactly the epoch-10 source=publish own-install",
            "only_expected_install": only_expected_install,
            "no_serving_traffic_rows": no_window_rejections && no_other_mesh_rows,
            "all_chain_kinds_registered": kinds_known,
            "kind_set_citation": "51 total — proto_audited_markers_match_registered_kinds (proxenos-audit) + the daemon mesh-pump kind-set test",
            "served_fetches_tracing_only": odin_served,
        }),
    );

    // --- 11. lan_only_arm (dev-policy, STATED): the co-located throwaway
    // software-root pair under an EMPTY-relay v2 snapshot — Disabled bind,
    // mDNS dial, hint strip under the empty ceiling, and the 0→n
    // stage-until-rebind floor on the staged epoch-2 swap.
    let lan = json_file(&arms_dir.join("lan-only.json")).unwrap_or(serde_json::Value::Null);
    r.assert_true("M5.5.lan_only_arm", lan["pass"] == true);
    r.record("M5.5.lan_only_detail", lan.clone());

    // --- 12. phone_monotonic_guard_held: the three passes signed exactly
    // baseline+1 each (9/10/11 — verified under Production at criterion 1)
    // and the replay re-import refused on-device (recorded at least once,
    // the pass-3 runbook step).
    let refused = |s: &str| s.contains("alreadySigned(epoch:") || s.contains("already signed");
    let any_replay = ROLLOUT_EPOCHS.iter().any(|e| {
        notes
            .get(&format!("replay_refused_epoch{e}"))
            .is_some_and(|n| refused(n))
    });
    r.assert_true("M5.5.phone_monotonic_guard_held", epochs_ok && any_replay);
    r.record(
        "M5.5.phone_guard_detail",
        serde_json::json!({
            "baseline": BASELINE_EPOCH,
            "signed_sequence": ROLLOUT_EPOCHS,
            "replay_refusals": ROLLOUT_EPOCHS.iter()
                .map(|e| notes.get(&format!("replay_refused_epoch{e}")).cloned())
                .collect::<Vec<_>>(),
        }),
    );

    // Findings (recorded, non-gating): the fsn1 boot-file refresh; hel1's
    // lifecycle + its access records during the relay-homed window; the arm
    // outcomes; the rejection inventory; hardware.
    let grad_boot = marks.get("graduation_boot").unwrap_or(f64::MAX);
    let fsn1_boot11 = fsn1_boots
        .iter()
        .any(|(ts, epoch, p)| *epoch == e3 && *p && *ts >= grad_boot - 10.0);
    r.record(
        "M5.5.agora_bootfile_refresh_detail",
        serde_json::json!({
            "post_restart_boot_epoch11_production": fsn1_boot11,
            "probe_note": notes.get("graduation_probe"),
            "fsn1_boot_epochs_in_journal": fsn1_boots.iter().map(|(_, e, _)| *e).collect::<Vec<_>>(),
        }),
    );
    let vehicle_window_start = marks.get("frigg_vehicle").unwrap_or(publish10_sent);
    let hel1_member_access: Vec<String> = hel1_events
        .iter()
        .filter(|e| e.ts >= vehicle_window_start - 60.0)
        .filter(|e| e.endpoint_id == frigg_id || e.endpoint_id == mac_id)
        .map(|e| {
            format!(
                "{}:{}",
                e.event,
                &e.endpoint_id[..8.min(e.endpoint_id.len())]
            )
        })
        .collect();
    r.record(
        "M5.5.hel1_lifecycle",
        serde_json::json!({
            "provisioned": notes.get("hel1_provisioned"),
            "authorized_epoch": e2,
            "deauthorized_epoch": e3,
            "deleted": notes.get("hel1_deleted"),
            "relay_access_events_from_fleet_members": hel1_member_access,
            "shape": "relay-ONLY (no agora coordinator, no member cert — the pure-relay region; 0043 §3 untripped)",
        }),
    );
    r.record(
        "M5.5.arms_outcomes",
        serde_json::json!({ "v1feed": v1feed, "lan_only_pass": lan["pass"] }),
    );
    r.record(
        "M5.5.rejected_inventory",
        serde_json::json!({
            "mac": mac_chain.rejected.iter().map(|(p, _)| format!("{}:{}", p.source, p.reason)).collect::<Vec<_>>(),
            "odin": odin_chain.rejected.iter().map(|(p, _)| format!("{}:{}", p.source, p.reason)).collect::<Vec<_>>(),
            "frigg": frigg_chain.rejected.iter().map(|(p, _)| format!("{}:{}", p.source, p.reason)).collect::<Vec<_>>(),
        }),
    );
    if let Some(hw) = flags.get("hardware") {
        r.record("M5.5.hardware", serde_json::json!(hw));
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args.split_first().ok_or_else(|| {
        anyhow::anyhow!("usage: m55 <prep|verify|phase|drive|aggregate> [--flags]")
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
                    "usage: m55 drive <up|flip|flip-gate|laggard|strip|serve|v1feed|publish|snap|zdr|relayhome|deauth|lan-only|graduate|stop> [--flags]"
                )
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "flip" => drive_flip(&flags),
                "flip-gate" => drive_flip_gate(&flags),
                "laggard" => drive_laggard(&flags),
                "strip" => drive_strip(&flags),
                "serve" => drive_serve(&flags),
                "v1feed" => drive_v1feed(&flags),
                "publish" => drive_publish(&flags),
                "snap" => drive_snap(&flags),
                "zdr" => drive_zdr(&flags),
                "relayhome" => drive_relayhome(&flags),
                "deauth" => drive_deauth(&flags),
                "lan-only" => drive_lan_only(&flags),
                "graduate" => drive_graduate(&flags),
                "stop" => drive_stop(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
