// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m74 — the byzantion/7.4 recorded run: **Mjolnir joins the fleet** (PRD
//! §7.4; the capstone — its close IS the phase close at `0.19.0`).
//!
//! One recorded run proves the Windows seat BOTH directions over the shipped
//! byzantion wire, under `Production` + the durable iPhone SE root: Mjolnir
//! enters the fleet by a phone-signed member-add ceremony (exactly
//! baseline+1: epoch 13 → 14, the fsn1-only ceiling UNCHANGED); its mesh
//! identity loads through the 7.3 owner-scoped-ACL custody arm (a loosened
//! key REFUSES the boot, live) with the daemon doctor-enabled (7.2); presence
//! (tags 97/98) and a2a (tag 96, `FleetPeer` attribution, one refusal
//! control) hold in BOTH directions; an HCS-sandboxed Claude Code on Mjolnir
//! consumes a unix pool over `proxenos/inference/1` (arm a — served by odin's
//! LM Studio) and a mac AVF-sandboxed Claude Code is served by Mjolnir's LM
//! Studio (arm b — the five-clause gate + the ONE rewrite on Mjolnir); no
//! hosted pool crosses the node boundary in either direction's fleet view.
//!
//! Fleet (composition FIXED at milestone start): `mac` (Apple Silicon — the
//! orchestrating seat + the arm-(b) consumer; serves nothing) · `odin`
//! (x86_64 Linux, LM Studio — the arm-(a) serving seat) · `MJOLNIR` (the
//! native-Windows box, v1.0/phase-12 HCS substrate — the seat under proof,
//! BOTH `serve_inference` and `use_fleet_inference`; runs in the 7.2
//! DPAPI-capable interactive-token session) · `frigg` (a member, OFFLINE this
//! run — no arm needs it) · plus `agora` (fsn1) and `pub` (the presenter).
//! Model disjointness makes cross-node selection structural: only odin serves
//! the arm-(a) model, only mjolnir serves the arm-(b) model.
//!
//! Run order (operator phone legs + the Windows staging legs interleave;
//! every `m74` invocation is from `spikes/iroh-mesh`):
//!
//! ```text
//! # 0. builds: mac + odin proxd-m74 (--features mesh); Mjolnir release
//! #    proxd/helper/test-client (--features proxenos-daemon/mesh, the
//! #    prebuilt guest image env). Then mac-side prep (verifies the post-m65
//! #    artifacts + emits the mjolnir bundle):
//! cargo run --bin m74 -- prep --artifacts ~/m24-artifacts --fleet ~/m74-fleet
//! # 1. compose EARLY (generates mjolnir's transport + capability seeds in
//! #    the artifacts dir; rehearsable — never signs):
//! cargo run --bin m74 -- drive compose --stage request \
//!   --phases ~/m74-fleet/phases.jsonl --artifacts ~/m24-artifacts
//! # 2. Windows staging (win-pwsh legs): scp the two seeds + root-pub +
//! #    the epoch-13 boot file + config.toml + the m74 scripts; then the
//! #    custody rehearsal (schtasks interactive-token boot, doctor-enabled)
//! #    and the loosened-key refusal control:
//! cargo run --bin m74 -- drive custody --stage rehearsal --phases ... \
//!   --fleet ~/m74-fleet --log-cmd "tools/fleet/win-pwsh -c '...Get-Content...'"
//! #    (icacls grant Everyone on transport.key; boot; expect the refusal:)
//! cargo run --bin m74 -- drive custody --stage refusal --phases ... --fleet ... --log-cmd ...
//! # 3. THE OPERATOR GATE: AirDrop request-epoch14.json -> Face ID -> sign
//! #    14 -> export epoch-14 back into ~/m24-artifacts; stamp fingerprint +
//! #    diff + baseline marks; then:
//! cargo run --bin m74 -- drive compose --stage signed --phases ... --artifacts ...
//! # 4. distribute + refresh (fsn1 agora publish; mac gates coordinator-
//! #    source; mjolnir restarts on the epoch-14 boot file; fsn1 boot file
//! #    refreshed to 14):
//! cargo run --bin m74 -- drive publish --phases ... --artifacts ... \
//!   --mac-log ~/m74-fleet/logs/mac.log
//! cargo run --bin m74 -- drive up --phases ... --log ~/m74-fleet/logs/mac.log \
//!   --artifacts ~/m24-artifacts
//! cargo run --bin m74 -- drive graduate --phases ... --artifacts ... \
//!   --restart-cmd "ssh root@fsn1 '...'"
//! # 5. presence + a2a, both directions (+ the refusal control):
//! cargo run --bin m74 -- drive presence --tag mac --phases ... --fleet ... \
//!   --status-cmd "<test-client ... fleet status>"
//! cargo run --bin m74 -- drive presence --tag mjolnir --phases ... --fleet ... \
//!   --status-cmd "tools/fleet/win-pwsh -c '...fleet status...'"
//! cargo run --bin m74 -- drive a2a --direction to-mjolnir --phases ... --fleet ... \
//!   --read-cmd "<test-client ... peer audit --device mjolnir ...>"
//! cargo run --bin m74 -- drive a2a --direction from-mjolnir --phases ... --fleet ... \
//!   --read-cmd "tools/fleet/win-pwsh -c '...peer audit --device mac...'"
//! cargo run --bin m74 -- drive a2a --direction refusal --phases ... --fleet ... \
//!   --artifacts ~/m24-artifacts
//! # 6. the inference arms (each flagship is launched on its seat; the reply
//! #    is recorded via a mark; chains carry the gating attribution):
//! cargo run --bin m74 -- drive infer-from --phases ... --fleet ... \
//!   --flagship-cmd "tools/fleet/win-pwsh -c '...run-m74-flagship...'"
//! cargo run --bin m74 -- drive infer-to --leg loopback --phases ... --fleet ... \
//!   --endpoint http://127.0.0.1:8645 --model <mjolnir-only>
//! cargo run --bin m74 -- drive infer-to --leg rewrite --phases ... --fleet ... \
//!   --endpoint http://127.0.0.1:8645 --model <alias>
//! cargo run --bin m74 -- drive fleetview --tag mac --phases ... --fleet ... \
//!   --view-cmd "<test-client ... fleet view>"
//! cargo run --bin m74 -- drive fleetview --tag mjolnir --phases ... --fleet ... \
//!   --view-cmd "tools/fleet/win-pwsh -c '...fleet view...'"
//! # 7. collect (mac/odin/mjolnir logs + configs + state.dbs -> collected/),
//! #    then aggregate:
//! cargo run --bin m74 -- aggregate --phases ~/m74-fleet/phases.jsonl \
//!   --reads ~/m74-fleet/reads --arms ~/m74-fleet/arms \
//!   --collected ~/m74-fleet/collected --logs ~/m74-fleet/logs \
//!   --artifacts ~/m24-artifacts --m15-root ~/m15-artifacts/root-pub.sec1 \
//!   --models "arm_a=<model@ctx> arm_b=<model@ctx>" \
//!   --hardware "iPhone …; mac …; odin …; mjolnir <build/OS strings>"
//! ```
//!
//! Every criterion is runtime-computed into `results/M7.4.jsonl` (deferred
//! never masks pass; policy AND hardware AND models named per run). The
//! phase/marks/shell helpers are the m24/m34/m44/m55/m65 bins', copied — the
//! spike's closed milestone bins stay byte-untouched by convention. Windows-
//! collected text is CRLF-normalized before every parse (`m74::normalize_crlf`).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{Marks, iso_utc};
use iroh_mesh_spike::m24::{note_field, uuid_v4};
use iroh_mesh_spike::m44::{one_rewrite_ok, route_decided_is_remote};
use iroh_mesh_spike::m55::{V3Request, parse_log, parse_v3_request, verify_v3_parts};
use iroh_mesh_spike::m74::{
    BASELINE_EPOCH, FSN1, JOIN_EPOCH, JOINER, M15_FINGERPRINT, MEMBERS, NODES, PRESENTER, SECOND,
    SERVING, a2a_read_ok, custody_refusal, doctor_ok, fleet_view_peer_pools,
    mesh_started_production, normalize_crlf, relays_for, status_member_uuids, status_peer,
    status_relay_names,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_decode32, load_signed_snapshot};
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

/// One raw-arm network phase (dial, response wait) — the m34 knob.
const PATIENCE: Duration = Duration::from_secs(30);

/// The nil on_behalf_of sentinel (daemon-initiated envelope mints).
const NIL_UUID: &str = "00000000-0000-0000-0000-000000000000";

// -------------------------------------------------------------- helpers ----
// (the m24/m34/m44/m55/m65 idioms, copied — closed milestone bins stay frozen)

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

fn json_file(path: &Path) -> anyhow::Result<serde_json::Value> {
    serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("read {}", path.display()))?,
    )
    .with_context(|| format!("parse {}", path.display()))
}

/// A minimal single-quote shell escape for the curl payload legs.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn fresh_on_behalf_of() -> String {
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    uuid_v4(b)
}

/// Capture a command's stdout, CRLF-normalized (EVERY Mjolnir-crossing
/// capture goes through here — the m74 collection rule).
fn capture_normalized(cmd: &str) -> anyhow::Result<String> {
    Ok(normalize_crlf(&run_capture(cmd)?))
}

// ---------------------------------------------------------------- prep ----

/// Mac-side prep against the post-m65 artifacts: verify the input set (the
/// durable five's keys, the epoch-13 export, the M1.5 root), create the
/// fleet evidence dirs, optionally probe the live baseline at fsn1, and emit
/// the mjolnir seat bundle (config.toml + the schtasks scripts).
/// IDEMPOTENT — existing key material is verified, never rotated.
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(
        flags.get_or("artifacts", &format!("{}/m24-artifacts", home())),
    ));
    let fleet = PathBuf::from(flags.get_or("fleet", &format!("{}/m74-fleet", home())));
    let m15_root = PathBuf::from(flags.get_or(
        "m15-root",
        &format!("{}/m15-artifacts/root-pub.sec1", home()),
    ));

    // The durable five must be complete; mjolnir's artifacts are CREATED by
    // `drive compose --stage request` (read-or-generate) — verified there.
    for member in iroh_mesh_spike::m55::MEMBERS {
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
        "snapshot-13 verifies at epoch {} (expected the m65 end state {BASELINE_EPOCH})",
        set.epoch()
    );
    println!(
        "artifacts complete; epoch-{BASELINE_EPOCH} export verifies under Production; \
         root byte-equals the M1.5 export (fingerprint {})",
        fingerprint16(&artifacts.root_pub_path())?
    );

    for dir in ["logs", "reads", "arms", "mjolnir"] {
        std::fs::create_dir_all(fleet.join(dir))?;
    }
    for node in NODES {
        std::fs::create_dir_all(fleet.join("collected").join(node))?;
    }

    // The optional live-baseline probe: fsn1's agora must serve epoch 13
    // verified under Production before anything composes.
    if flags.get("relay-probe").is_some() {
        let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
        let agora_id = read_id(&artifacts, "agora")?;
        let stdout = run_publisher(
            std::process::Command::new(&publisher)
                .arg("fetch")
                .arg("--claim-epoch")
                .arg("0")
                .arg("--snapshot")
                .arg(artifacts.snapshot_path(BASELINE_EPOCH as u32))
                .arg("--secret")
                .arg(artifacts.secret_path(PRESENTER))
                .arg("--root-pub")
                .arg(artifacts.root_pub_path())
                .arg("--agora-id")
                .arg(&agora_id)
                .arg("--relay-url")
                .arg(FSN1.1)
                .arg("--policy")
                .arg("production"),
        )?;
        anyhow::ensure!(
            stdout.contains(&format!("fetch newer epoch={BASELINE_EPOCH} verified=true")),
            "fsn1 baseline probe did not see epoch {BASELINE_EPOCH}: check the relay"
        );
        println!("live baseline confirmed: fsn1 serves epoch {BASELINE_EPOCH} under Production");
    }

    // ------------------------- the mjolnir seat bundle (ASCII-only) -------
    // config.toml: the standing seat shape (explicit keepalive defaults +
    // the fsn1 coordinator) + BOTH inference roles. verifier_policy is
    // ABSENT on purpose (absent = Production, fail-closed). Staged via plain
    // scp (ASCII no BOM — never PowerShell `>`/`Out-File`).
    let agora_id = read_id(&artifacts, "agora")?;
    let mj = fleet.join("mjolnir");
    std::fs::write(
        mj.join("config.toml"),
        format!(
            "# m74 mjolnir seat config (byzantion/7.4 — the Windows seat).\n\
             # Staged to C:\\Users\\dustin\\m74\\state\\config.toml via scp (ASCII, no BOM).\n\
             # verifier_policy is ABSENT on purpose: absent = Production (fail-closed).\n\
             \n\
             [mesh]\n\
             keepalive_interval_secs = 10\n\
             keepalive_degraded_misses = 2\n\
             keepalive_gone_misses = 4\n\
             serve_inference = true\n\
             use_fleet_inference = true\n\
             \n\
             [[mesh.coordinators]]\n\
             endpoint_id = \"{agora_id}\"\n\
             relay_url = \"{relay}\"\n",
            relay = FSN1.1
        ),
    )?;

    // run-m74-seat.ps1: what the scheduled task executes IN the interactive-
    // token session (DPAPI-capable, 7.2): proxd ONLY, UNELEVATED, via
    // cmd-style redirection (raw bytes — PowerShell `>` writes UTF-16 and
    // would poison every later parse). The HCS helper runs SEPARATELY under
    // a SYSTEM task (below) — the run-surfaced find: an interactive-token
    // task carries the LIMITED token, so a helper riding inside it fails
    // HcsCreateComputeSystem (0x8037011b); the M12.5b split puts the
    // privilege on the NARROW helper alone, never proxd.
    std::fs::write(
        mj.join("run-m74-seat.ps1"),
        "# m74 seat runner - executed BY the proxenos-m74-seat scheduled task\n\
         # (interactive token; the 7.2 DPAPI session matrix). The HCS helper\n\
         # runs SEPARATELY under the proxenos-m74-helper SYSTEM task (the\n\
         # M12.5b split: proxd is NEVER elevated; the narrow helper owns the\n\
         # HCS lifecycle). ASCII-only.\n\
         $base = 'C:\\Users\\dustin\\m74'\n\
         $target = 'C:\\Users\\dustin\\workspace\\proxenos\\target\\release'\n\
         $env:PROXENOS_POOL_PROBE_INTERVAL = '5'\n\
         cmd /c \"`\"$target\\proxd.exe`\" --state-dir `\"$base\\state`\" --log-level info,mesh=debug > `\"$base\\proxd-m74.log`\" 2>&1\"\n",
    )?;

    // start-m74-helper.ps1: the M12.5b privilege split's other half — the
    // NARROW helper at the LocalSystem floor (SYSTEM ServiceAccount task;
    // operator-ratified for the m74 run), the pipe SDDL-scoped to the
    // daemon user's SID.
    std::fs::write(
        mj.join("start-m74-helper.ps1"),
        "# Register + start the m74 HCS helper task — the M12.5b privilege split:\n\
         # the NARROW helper runs at the LocalSystem floor (SYSTEM ServiceAccount\n\
         # task; operator-authorized for the m74 run, unregistered at teardown);\n\
         # the pipe stays SDDL-scoped to the daemon user's SID (--allow-sid).\n\
         # proxd itself stays in the UNELEVATED interactive-token task. ASCII-only.\n\
         $sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value\n\
         $target = 'C:\\Users\\dustin\\workspace\\proxenos\\target\\release'\n\
         $cmdline = \"/c `\"`\"$target\\proxenos-hcs-helper.exe`\" console --allow-sid $sid > C:\\Users\\dustin\\m74\\helper.log 2>&1`\"\"\n\
         $action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument $cmdline\n\
         $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount\n\
         Unregister-ScheduledTask -TaskName 'proxenos-m74-helper' -Confirm:$false -ErrorAction SilentlyContinue\n\
         Register-ScheduledTask -TaskName 'proxenos-m74-helper' -Action $action -Principal $principal | Out-Null\n\
         Start-ScheduledTask -TaskName 'proxenos-m74-helper'\n\
         Write-Output (\"m74 helper task started (SYSTEM floor, pipe scoped to \" + $sid + \")\")\n",
    )?;

    // start/stop: register + start the interactive-token task; stop kills
    // the task and any leaked proxd/helper (the panicking-run lesson).
    std::fs::write(
        mj.join("start-m74.ps1"),
        "# Register + start the m74 seat task (interactive token, session id 1).\n\
         $action = New-ScheduledTaskAction -Execute 'powershell.exe' `\n\
           -Argument '-NoProfile -ExecutionPolicy Bypass -File C:\\Users\\dustin\\m74\\run-m74-seat.ps1'\n\
         $principal = New-ScheduledTaskPrincipal -UserId 'mjolnir\\dustin' -LogonType Interactive\n\
         Unregister-ScheduledTask -TaskName 'proxenos-m74-seat' -Confirm:$false -ErrorAction SilentlyContinue\n\
         Register-ScheduledTask -TaskName 'proxenos-m74-seat' -Action $action -Principal $principal | Out-Null\n\
         Start-ScheduledTask -TaskName 'proxenos-m74-seat'\n\
         Write-Output 'm74 seat task started'\n",
    )?;
    std::fs::write(
        mj.join("stop-m74.ps1"),
        "Stop-ScheduledTask -TaskName 'proxenos-m74-seat' -ErrorAction SilentlyContinue\n\
         Stop-ScheduledTask -TaskName 'proxenos-m74-helper' -ErrorAction SilentlyContinue\n\
         Stop-Process -Name proxd -Force -ErrorAction SilentlyContinue\n\
         Stop-Process -Name proxenos-hcs-helper -Force -ErrorAction SilentlyContinue\n\
         Write-Output 'm74 seat stopped'\n",
    )?;
    // teardown-m74.ps1: the SYSTEM helper task is unregistered at the run's
    // end (the operator-authorized privileged task does not persist).
    std::fs::write(
        mj.join("teardown-m74.ps1"),
        "powershell -NoProfile -ExecutionPolicy Bypass -File C:\\Users\\dustin\\m74\\stop-m74.ps1\n\
         Unregister-ScheduledTask -TaskName 'proxenos-m74-seat' -Confirm:$false -ErrorAction SilentlyContinue\n\
         Unregister-ScheduledTask -TaskName 'proxenos-m74-helper' -Confirm:$false -ErrorAction SilentlyContinue\n\
         Write-Output 'm74 tasks unregistered'\n",
    )?;

    println!(
        "\nprepared {} (mjolnir bundle: config.toml + run/start/stop scripts)\n\
         next:\n\
         1. compose (generates mjolnir's seeds, never signs):\n\
        \x20   m74 drive compose --stage request --phases {fleet}/phases.jsonl --artifacts {artifacts}\n\
         2. Windows staging (plain scp as dustin — owner lands correct):\n\
        \x20   scp mjolnir.secret       -> C:\\Users\\dustin\\m74\\state\\mesh\\transport.key\n\
        \x20   scp mjolnir.capability.key -> C:\\Users\\dustin\\m74\\state\\mesh\\capability.key\n\
        \x20   scp root-pub.sec1        -> C:\\Users\\dustin\\m74\\state\\mesh\\root-pub.sec1\n\
        \x20   scp snapshot-{baseline}.bin -> C:\\Users\\dustin\\m74\\state\\mesh\\snapshot.bin (rehearsal)\n\
        \x20   scp {mj}/config.toml + the three .ps1 scripts -> C:\\Users\\dustin\\m74\\\n\
         3. custody rehearsal (schtasks boot, doctor-enabled) + the refusal control.",
        mj.display(),
        fleet = fleet.display(),
        artifacts = artifacts.0.display(),
        baseline = BASELINE_EPOCH,
        mj = mj.display(),
    );
    Ok(())
}

// --------------------------------------------------------------- drive ----

/// Gate fleet-up in the mac seat's log: `mesh_started` (Production) +
/// `coordinator_connected` + presence Up for odin AND mjolnir.
fn drive_up(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let log_path = PathBuf::from(flags.require("log")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let wait = flags.secs("wait-secs", 300);

    let peer_ids: Vec<(String, String)> = [SERVING, JOINER]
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
        Some("mac seat view: coordinator + odin + MJOLNIR up (epoch-14 world)"),
    )?;
    println!("fleet up (the mac seat's view) — the Windows seat is present.");
    Ok(())
}

/// One custody capture off Mjolnir: fetch the seat's own boot log (via the
/// operator-composed --log-cmd, CRLF-normalized), gate the stage's shape, and
/// persist it as arm evidence. The Windows-side actions (schtasks boot,
/// icacls loosen/restore) are staging legs BETWEEN invocations.
fn drive_custody(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let stage = flags.require("stage")?;
    let log_cmd = flags.require("log-cmd")?;

    let log = capture_normalized(log_cmd)?;
    let out = fleet.join(format!("arms/custody-{stage}.log"));
    std::fs::write(&out, &log)?;

    match stage {
        "rehearsal" => {
            let doctor = doctor_ok(&log);
            let mesh = mesh_started_production(&log);
            anyhow::ensure!(
                doctor && mesh,
                "rehearsal boot incomplete: doctor_ok={doctor} mesh_started_production={mesh} \
                 — see {}",
                out.display()
            );
            stamp(
                &phases,
                "custody_rehearsal",
                Some(
                    "doctor-enabled boot + mesh_started Production; keys passed the load-path ACL check",
                ),
            )?;
            println!(
                "rehearsal OK -> {}\nnext: loosen the key (icacls ... /grant Everyone:R), \
                 restart the seat, expect the refusal, then drive custody --stage refusal",
                out.display()
            );
        }
        "refusal" => {
            let refused = custody_refusal(&log);
            let principal_named = log.contains("S-1-1-0");
            anyhow::ensure!(
                refused && principal_named,
                "no custody refusal in the log (refused={refused} principal_named={principal_named}) \
                 — see {}",
                out.display()
            );
            let line = log
                .lines()
                .find(|l| custody_refusal(l))
                .unwrap_or_default()
                .to_string();
            stamp(&phases, "custody_refusal", Some(&line))?;
            println!(
                "refusal recorded -> {}\nnext: RESTORE the key ACL (re-scp or icacls /remove), \
                 restart the seat, re-run --stage rehearsal if the run continues from here",
                out.display()
            );
        }
        other => anyhow::bail!("--stage {other:?} (rehearsal|refusal)"),
    }
    Ok(())
}

/// The compose arm's two runner stages around the operator's phone gesture:
/// `request` (compose via the spike CLI composer — the phase-6 ledger keeps
/// member churn OFF the app — then preflight it), `signed` (the phone export
/// verified at exactly baseline+1 under the SAME M1.5 SE root).
fn drive_compose(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let stage = flags.require("stage")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let epoch = JOIN_EPOCH;
    let expected_relays = relays_for(epoch).expect("JOIN_EPOCH maps");

    match stage {
        "request" => {
            let mesh_root = flags.get_or("mesh-root", "target/debug/mesh-root");
            let request_path = artifacts.0.join(format!("request-epoch{epoch}.json"));
            // Compose (read-or-generate: the durable five's identities are
            // PRESERVED — their .secret files exist; mjolnir's transport +
            // capability seeds are generated here; an existing --out is
            // preserved byte-identical, so re-runs are safe).
            let members_args: String = MEMBERS
                .iter()
                .map(|m| format!(" --member {m}"))
                .collect::<Vec<_>>()
                .join("");
            run_shell(&format!(
                "{mesh_root} compose-request --artifacts {artifacts}{members_args} \
                 --relay '{name}={url}|{region}' --out {out}",
                artifacts = artifacts.0.display(),
                name = FSN1.0,
                url = FSN1.1,
                region = FSN1.2,
                out = request_path.display(),
            ))?;

            let request: V3Request = parse_v3_request(
                &std::fs::read(&request_path)
                    .with_context(|| format!("read {}", request_path.display()))?,
            )
            .with_context(|| format!("parse {} as a v3 request", request_path.display()))?;

            // The member rows must be the durable five + mjolnir, VERBATIM.
            let expected: std::collections::BTreeSet<&str> = MEMBERS.into_iter().collect();
            let requested: std::collections::BTreeSet<&str> =
                request.members.iter().map(|m| m.name.as_str()).collect();
            anyhow::ensure!(
                expected == requested,
                "request members {requested:?} != the six {expected:?}"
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
                "request carries {} relay row(s); the m74 ceiling is fsn1-only",
                request.relays.len(),
            );
            for (got, (name, url, _region)) in request.relays.iter().zip(expected_relays) {
                anyhow::ensure!(
                    got.name == *name && iroh_mesh_spike::m55::urls_equal(&got.url, url),
                    "request relay row {:?} != the m74 spec ({name}, {url})",
                    (&got.name, &got.url),
                );
            }
            let mjolnir_id = read_id(&artifacts, JOINER)?;
            let fp = fingerprint16(&artifacts.root_pub_path())?;
            stamp(
                &phases,
                &format!("compose_request_{epoch}"),
                Some(&format!(
                    "CLI-composed member-add OK: five + {JOINER} verbatim, fsn1-only ceiling"
                )),
            )?;
            println!(
                "request OK (member-add {JOINER}, endpoint {mjolnir_id}).\n\
                 Seat fingerprint (runbook recipe) = {fp}\n\
                 THE OPERATOR GATE — the session STOPS here (ledger 6):\n\
                 AirDrop {} to the phone; the diff must render EXACTLY one added member row\n\
                 ({JOINER}) with relay rows untouched; Face ID; sign epoch {epoch} (= baseline+1);\n\
                 export epoch-{epoch} back into {}; then stamp ALL THREE:\n\
                 m74 phase --file {} --mark fingerprint_epoch{epoch} --note \"phone=<16hex> mac={fp}\"\n\
                 m74 phase --file … --mark compose_diff_epoch{epoch} --note \"diff=+{JOINER} relays=untouched\"\n\
                 m74 phase --file … --mark phone_baseline --note \"last_signed={epoch}\"",
                request_path.display(),
                artifacts.0.display(),
                phases.display(),
            );
        }
        "signed" => {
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
                Some("Production-valid member-add, v3-relay-complete, the SAME M1.5 SE root"),
            )?;
            println!("VERIFY OK — distribute: m74 drive publish …");
        }
        other => anyhow::bail!("--stage {other:?} (request|signed)"),
    }
    Ok(())
}

/// Publish epoch 14 from the Mac as the `pub` member under `Production` to
/// fsn1's agora (the standing channel); gate on the mac seat's
/// coordinator-source install. (The m55/m65 drive, the join epoch fixed.)
fn drive_publish(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let epoch = JOIN_EPOCH as u32;
    let target_id = flags.get_or("target-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let relay_url = flags.get_or("relay-url", FSN1.1);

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
    println!(
        "epoch {epoch} published. mjolnir: stage snapshot-{epoch}.bin as its boot file \
         and restart the seat (the m55 boot-from-the-containing-snapshot lesson)."
    );
    Ok(())
}

/// The fsn1 boot-file refresh to the join epoch (the m55/m65 drive): operator
/// restart command, then the fetch probe must see epoch 14.
fn drive_graduate(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let restart_cmd = flags.require("restart-cmd")?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
    let relay = flags.get_or("relay", FSN1.1);
    let agora_id = flags.get_or("agora-id", &read_id(&artifacts, "agora")?);
    let publisher = flags.get_or("coord-publish", "target/debug/coord-publish");
    let claim = flags.get_or("claim-epoch", &BASELINE_EPOCH.to_string());
    let expect = JOIN_EPOCH as u32;
    let wait = flags.secs("wait-secs", 20);

    run_shell(restart_cmd)?;
    stamp(&phases, "graduation_boot", Some(restart_cmd))?;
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
    stamp(&phases, "graduation_probe", Some(&result))?;
    println!("boot-file refresh recorded: {result}");
    Ok(())
}

/// One presence capture (tag 98) from a named seat via the operator-composed
/// status command: gate the join-epoch world (installed_epoch, the six
/// members, the fsn1 ceiling) + the expected peers Up, persist the capture.
fn drive_presence(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let tag = flags.require("tag")?;
    let status_cmd = flags.require("status-cmd")?;
    let wait = flags.secs("wait-secs", 180);

    // The daemon peers this seat must see: the running NODES minus itself.
    let expect_peers: Vec<&str> = match tag {
        "mac" => vec![SERVING, JOINER],
        "mjolnir" => vec![SECOND, SERVING],
        other => anyhow::bail!("--tag {other:?} (mac|mjolnir)"),
    };
    let mut expected_members: Vec<String> = MEMBERS.iter().map(|m| m.to_string()).collect();
    expected_members.sort();

    let t0 = Instant::now();
    let (unix, status) = loop {
        let unix = now_unix();
        let raw = capture_normalized(status_cmd)?;
        let status: serde_json::Value = serde_json::from_str(&raw)
            .with_context(|| format!("status command printed non-JSON: {raw:?}"))?;
        let epoch = status["installed_epoch"].as_u64().unwrap_or(0);
        let members = status_member_uuids(&status);
        let authorized = status_relay_names(&status, "authorized");
        let ups_missing: Vec<&&str> = expect_peers
            .iter()
            .filter(|p| {
                status_peer(&status, p).is_none_or(|row| row["presence"].as_str() != Some("up"))
            })
            .collect();
        if status["enabled"].as_bool() == Some(true)
            && epoch == JOIN_EPOCH
            && members == expected_members
            && authorized == vec![FSN1.0]
            && ups_missing.is_empty()
        {
            break (unix, status);
        }
        anyhow::ensure!(
            t0.elapsed() < wait,
            "{tag} never read the join world: epoch={epoch} members={members:?} \
             authorized={authorized:?} up_missing={ups_missing:?}"
        );
        eprintln!(
            "[{}] presence gate ({tag}): epoch={epoch} members={} up_missing={ups_missing:?}",
            iso_utc(now_unix()),
            members.len()
        );
        std::thread::sleep(Duration::from_secs(5));
    };
    let out = fleet.join(format!("reads/presence-{tag}.json"));
    std::fs::write(
        &out,
        serde_json::to_vec_pretty(&serde_json::json!({ "unix": unix, "status": status }))?,
    )?;
    stamp(
        &phases,
        &format!("presence_{tag}"),
        Some(&format!(
            "epoch={JOIN_EPOCH} members=6 peers_up={expect_peers:?}"
        )),
    )?;
    println!("presence capture ({tag}) OK -> {}", out.display());
    Ok(())
}

/// The tag-96 a2a reads (both directions) + the ONE refusal control (the m34
/// raw-presenter shape, presented to MJOLNIR's ingress).
fn drive_a2a(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let direction = flags.require("direction")?;

    match direction {
        "to-mjolnir" | "from-mjolnir" => {
            let read_cmd = flags.require("read-cmd")?;
            let (origin, out_name) = if direction == "to-mjolnir" {
                (JOINER, "a2a-mac-reads-mjolnir.json")
            } else {
                (SECOND, "a2a-mjolnir-reads-mac.json")
            };
            let raw = capture_normalized(read_cmd)?;
            let read: serde_json::Value = serde_json::from_str(&raw)
                .with_context(|| format!("read command printed non-JSON: {raw:?}"))?;
            let (ok, entries) = a2a_read_ok(&read, origin);
            let out = fleet.join("reads").join(out_name);
            std::fs::write(&out, serde_json::to_vec_pretty(&read)?)?;
            anyhow::ensure!(
                ok,
                "tag-96 read ({direction}) not origin-tagged {origin} — see {}",
                out.display()
            );
            stamp(
                &phases,
                &format!("a2a_{}", direction.replace('-', "_")),
                Some(&format!("origin={origin} entries={entries}")),
            )?;
            println!(
                "a2a read ({direction}) OK ({entries} entries) -> {}",
                out.display()
            );
        }
        "refusal" => {
            // The m34 arm shape, ONE control: an EXPIRED envelope (issuer
            // mac, audience mjolnir) presented to mjolnir's a2a ingress by
            // the pub presenter — refused loudly, never served.
            let artifacts = ArtifactsDir(PathBuf::from(flags.require("artifacts")?));
            let relay = flags.get_or("relay", FSN1.1);
            let now = now_secs();
            let grant = codec::encode_grant(&CapabilityGrant::SystemMetadata);
            let seed = read_capability_seed(&artifacts, "mac")?;
            let envelope = mint_envelope(
                &CapabilityKey::from_seed(&seed),
                CapabilityEnvelopePayload {
                    format_version: 0, // stamped by mint
                    grant_payload: grant,
                    issuer_device_uuid: "mac".to_string(),
                    audience_device_uuid: JOINER.to_string(),
                    issued_at_unix: now - 7200,
                    expires_at_unix: now - 3600,
                    on_behalf_of_session: fresh_on_behalf_of(),
                },
            )
            .map_err(|e| anyhow::anyhow!("mint refused: {}", e.reason()))?;

            let rt = tokio::runtime::Runtime::new()?;
            let got = rt.block_on(present_expired(&artifacts, &relay, envelope))?;
            let pass = got.starts_with("refused:expired");
            let outcome = serde_json::json!([{
                "arm": "expired",
                "issuer": "mac",
                "audience": JOINER,
                "presented_to": JOINER,
                "expected": "refused:expired",
                "got": got,
                "pass": pass,
            }]);
            let out = fleet.join("arms/a2a-refusal.json");
            std::fs::write(&out, serde_json::to_vec_pretty(&outcome)?)?;
            anyhow::ensure!(
                pass,
                "the refusal control produced {got:?} — see {}",
                out.display()
            );
            stamp(
                &phases,
                "a2a_refusal",
                Some(&format!(
                    "expired envelope -> {got} (presented to {JOINER})"
                )),
            )?;
            println!("refusal control OK -> {}", out.display());
        }
        other => anyhow::bail!("--direction {other:?} (to-mjolnir|from-mjolnir|refusal)"),
    }
    Ok(())
}

/// Dial MJOLNIR on `proxenos/a2a/1` as the presenter under the join-epoch
/// admission set and present one envelope; return the wire outcome string.
async fn present_expired(
    artifacts: &ArtifactsDir,
    relay: &str,
    envelope: CapabilityEnvelope,
) -> anyhow::Result<String> {
    let root_pub = artifacts.root_pub()?;
    let set = production_set(artifacts, &root_pub, JOIN_EPOCH as u32)?;
    let relay_mode = iroh::RelayMode::Custom(
        iroh::RelayMap::try_from_iter([relay])
            .map_err(|e| anyhow::anyhow!("--relay {relay}: {e}"))?,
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
    let mjolnir_id = read_id32(artifacts, JOINER)?;
    let conn: Arc<dyn MeshConn> = Arc::from(
        tokio::time::timeout(
            PATIENCE,
            transport.dial_with_relay(mjolnir_id, relay, &[], STOA_ALPN),
        )
        .await
        .map_err(|_| anyhow::anyhow!("a2a dial to {JOINER} timed out"))?
        .map_err(|e| anyhow::anyhow!("a2a dial to {JOINER}: {e}"))?,
    );

    let mut stream = conn
        .open_stream()
        .await
        .map_err(|e| anyhow::anyhow!("open a2a stream: {e}"))?;
    let frame = StoaRequest {
        envelope: Some(envelope),
        op: Some(stoa_request::Op::QueryAudit(
            proxenos_proto::ipc::QueryAuditLogRequest {
                since_sequence: Some(0),
                limit: 10,
                event_kind_filter: "mesh.snapshot_installed".to_string(),
            },
        )),
    };
    write_frame(&mut stream, &frame)
        .await
        .map_err(|e| anyhow::anyhow!("write a2a request: {e}"))?;
    let response: StoaResponse = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
        .await
        .map_err(|_| anyhow::anyhow!("a2a response timed out"))?
        .map_err(|e| anyhow::anyhow!("read a2a response: {e}"))?;
    let got = match response.body {
        Some(stoa_response::Body::Refused(r)) => format!("refused:{}", r.reason),
        Some(stoa_response::Body::QueryAudit(r)) => format!(
            "served:origin={}:entries={}",
            r.origin_device_uuid,
            r.response.map(|resp| resp.entries.len()).unwrap_or(0)
        ),
        Some(stoa_response::Body::QueryPools(_)) => "protocol:unexpected-query-pools".to_string(),
        None => "protocol:missing-body".to_string(),
    };
    conn.close(CLOSE_SHUTDOWN, b"m74-refusal-done");
    Ok(got)
}

/// Arm (a) — the from-Windows flagship: run the operator-composed Windows leg
/// (an HCS-sandboxed Claude Code on Mjolnir, brokered, targeting the
/// odin-only model) and record its reply. The gating chain evidence (mjolnir
/// route.decided remote=odin with sandbox attribution; odin
/// mesh.inference_served FleetPeer=mjolnir) is read at aggregate.
fn drive_infer_from(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);

    match flags.get("flagship-cmd") {
        Some(cmd) => {
            let reply = capture_normalized(cmd)?;
            let out = fleet.join("reads/infer-from-flagship.txt");
            std::fs::write(&out, &reply)?;
            let trimmed = reply.trim();
            anyhow::ensure!(
                !trimmed.is_empty(),
                "the flagship printed an empty reply — see {}",
                out.display()
            );
            let excerpt: String = trimmed.chars().take(120).collect();
            stamp(
                &phases,
                "infer_from_flagship",
                Some(&format!("reply={excerpt}")),
            )?;
            println!("arm (a) flagship reply recorded -> {}", out.display());
        }
        None => {
            println!(
                "run the Windows flagship leg separately (HCS claude-code on {JOINER} -> the \
                 odin-only model), then stamp:\n  m74 phase --file {} --mark infer_from_flagship \
                 --note \"reply=<...>\"",
                phases.display()
            );
        }
    }
    Ok(())
}

/// Arm (b) — the to-Windows legs on the mac side. `--leg loopback`: a real
/// stream=true dispatch of the mjolnir-only model to mac's loopback endpoint
/// (the m44 corroboration; the GATING dispatch is the AVF flagship, recorded
/// via the `infer_to_flagship` mark). `--leg rewrite`: one buffered dispatch
/// of the ALIAS — the response `model` field feeds the ONE-rewrite fold.
fn drive_infer_to(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let leg = flags.require("leg")?;
    let endpoint = flags.require("endpoint")?;
    let model = flags.require("model")?;

    match leg {
        "loopback" => {
            let body = format!(
                "{{\"model\":{model:?},\"stream\":true,\"messages\":[{{\"role\":\"user\",\"content\":\"reply with the single word proxenos\"}}]}}"
            );
            let cmd = format!(
                "curl -sS -N -H 'content-type: application/json' -d {body} \
                 {endpoint}/v1/chat/completions",
                body = shell_quote(&body)
            );
            let sse =
                run_capture(&cmd).unwrap_or_else(|e| format!("(loopback dispatch failed: {e})"));
            let out = fleet.join("reads/infer-to-loopback.sse");
            std::fs::write(&out, sse.as_bytes())?;
            let sse_ok = sse.contains("data:") && !sse.trim().is_empty();
            stamp(
                &phases,
                "infer_to_loopback_done",
                Some(&format!(
                    "loopback SSE captured ({} bytes, sse_ok={sse_ok})",
                    sse.len()
                )),
            )?;
            println!(
                "loopback corroboration -> {}. Now record the AVF flagship reply:\n  \
                 m74 phase --file {} --mark infer_to_flagship \\\n    \
                 --note \"claude-code AVF sandbox on mac -> {JOINER}'s pool; reply=<...>\"",
                out.display(),
                phases.display()
            );
        }
        "rewrite" => {
            let body = format!(
                "{{\"model\":{model:?},\"stream\":false,\"messages\":[{{\"role\":\"user\",\"content\":\"reply with the single word proxenos\"}}]}}"
            );
            let cmd = format!(
                "curl -sS -H 'content-type: application/json' -d {body} {endpoint}/v1/chat/completions",
                body = shell_quote(&body)
            );
            let resp = run_capture(&cmd)?;
            std::fs::write(fleet.join("reads/infer-to-rewrite.json"), resp.as_bytes())?;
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
        }
        other => anyhow::bail!("--leg {other:?} (loopback|rewrite)"),
    }
    Ok(())
}

/// One tag-97 fleet-view capture from a named seat: the OTHER side's serving
/// pools present, `endpoint_url` structurally absent (hosted_never_offered —
/// the m44 check, re-asserted from BOTH directions).
fn drive_fleetview(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let fleet = PathBuf::from(flags.require("fleet")?);
    let tag = flags.require("tag")?;
    let view_cmd = flags.require("view-cmd")?;
    let expect_pools_of = match tag {
        "mac" => JOINER,
        "mjolnir" => SERVING,
        other => anyhow::bail!("--tag {other:?} (mac|mjolnir)"),
    };

    let raw = capture_normalized(view_cmd)?;
    let out = fleet.join(format!("reads/fleetview-{tag}.json"));
    std::fs::write(&out, raw.as_bytes())?;
    let view: serde_json::Value = serde_json::from_str(&raw)
        .with_context(|| format!("view command printed non-JSON: {raw:?}"))?;
    let pools = fleet_view_peer_pools(&view, expect_pools_of);
    let no_url = !raw.contains("endpoint_url");
    anyhow::ensure!(
        pools && no_url,
        "fleet view ({tag}): pools_of_{expect_pools_of}={pools} endpoint_url_absent={no_url} \
         — see {}",
        out.display()
    );
    stamp(
        &phases,
        &format!("fleetview_{tag}"),
        Some(&format!(
            "{expect_pools_of} pools origin-tagged, endpoint_url absent"
        )),
    )?;
    println!("fleet view ({tag}) OK -> {}", out.display());
    Ok(())
}

// ----------------------------------------------------------- aggregate ----

/// One seat's mesh.* chain rows, decoded (the m44 offline evidence reader).
#[derive(Default)]
struct SeatChain {
    served: Vec<(audit_proto::MeshA2aServedPayload, bool)>, // (payload, actors_all_none)
    inf_served: Vec<(audit_proto::MeshInferenceServedPayload, bool)>, // (payload, actors_all_none)
}

fn read_seat_chain(db: &Path) -> anyhow::Result<SeatChain> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open {}", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT event_kind, payload, actor_user, actor_session FROM audit_entries \
         WHERE event_kind IN ('mesh.a2a_served', 'mesh.inference_served') ORDER BY sequence",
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
            _ => unreachable!("filtered in SQL"),
        }
    }
    Ok(out)
}

/// A seat's `route.decided` rows (NOT a `mesh.%` kind — read separately).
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

/// A collected seat log's content — Windows-collected files pass through
/// `normalize_crlf` (the transport, not the daemon, is the CRLF risk).
fn collected_log(collected: &Path, node: &str) -> anyhow::Result<String> {
    let path = collected.join(node).join(format!("{node}-m74.log"));
    let content =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    Ok(normalize_crlf(&content))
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
    let now = now_secs();

    let marks = load_marks(&phases)?;
    let notes = load_mark_notes(&phases)?;
    let root_pub = artifacts.root_pub()?;
    let m15_root = std::fs::read(&m15_root_path)?;
    let mac_id = read_id(&artifacts, SECOND)?;
    let mjolnir_id = read_id(&artifacts, JOINER)?;

    let mut r = Results::new("M7.4");
    r.note(
        "policy per run: Production — verifier_policy ABSENT from every seat [mesh] table; \
         the durable M1.5 SE root signs the ONE member-add ceremony (epoch 13 -> 14, the \
         fsn1-only ceiling unchanged). Fleet baseline: the m65 end state."
            .to_string(),
    );
    r.note(format!(
        "the Windows seat: {JOINER} — proxd --features mesh, doctor-enabled (7.2), keys under \
         the 7.3 owner-scoped-ACL custody arm, run in the DPAPI-capable interactive-token \
         session; serve_inference AND use_fleet_inference both on."
    ));
    r.note(
        "7.4 lands NO product code, NO new audit kind (stays 51), NO IPC tag, NO \
         proto/migration/dep change: the m74 runner is spike-workspace evidence machinery \
         over the shipped byzantion wire + the 7.1-7.3 Windows substrate."
            .to_string(),
    );
    for (flag, label) in [
        ("models", "models named"),
        ("provenance", "binary provenance"),
    ] {
        if let Some(v) = flags.get(flag) {
            r.note(format!("{label}: {v}"));
        }
    }
    for (mark, label) in [
        ("fingerprint_epoch14", "fingerprint comparison (epoch 14)"),
        ("compose_diff_epoch14", "the phone diff (epoch 14)"),
        ("phone_baseline", "the phone replay-ledger baseline"),
        ("graduation_probe", "the fsn1 boot-file refresh probe"),
        ("infer_from_flagship", "arm (a) flagship reply"),
        ("infer_to_flagship", "arm (b) flagship reply"),
    ] {
        if let Some(n) = notes.get(mark) {
            r.note(format!("{label}: {n}"));
        }
    }

    // --- 1. same_root_as_m15: byte-equal root; the baseline AND the join
    // export verify under Production against THAT root at their claimed
    // epochs; the fingerprint mark matches the recomputation AND the M1.5
    // constant.
    let root_equal = root_pub == m15_root;
    let epoch_of = |stage: u32| -> Option<u64> {
        let snap = load_signed_snapshot(&artifacts.snapshot_path(stage)).ok()?;
        AuthorizedSet::from_snapshot(&snap, &m15_root, now, VerifierPolicy::Production)
            .ok()
            .map(|s| s.epoch())
    };
    let epochs_ok = epoch_of(BASELINE_EPOCH as u32) == Some(BASELINE_EPOCH)
        && epoch_of(JOIN_EPOCH as u32) == Some(JOIN_EPOCH);
    let computed_fp = fingerprint16(&artifacts.root_pub_path())?;
    let fp_note = notes
        .get(&format!("fingerprint_epoch{JOIN_EPOCH}"))
        .cloned()
        .unwrap_or_default();
    let fp_ok = {
        let phone = note_field(&fp_note, "phone");
        let mac = note_field(&fp_note, "mac");
        !phone.is_empty() && phone == mac && mac == computed_fp && computed_fp == M15_FINGERPRINT
    };
    r.assert_true("M7.4.same_root_as_m15", root_equal && epochs_ok && fp_ok);
    r.record(
        "M7.4.same_root_detail",
        serde_json::json!({
            "root_pub_byte_equal": root_equal,
            "production_epochs_under_m15_root": [epoch_of(BASELINE_EPOCH as u32), epoch_of(JOIN_EPOCH as u32)],
            "recomputed_fingerprint": computed_fp,
            "m15_constant": M15_FINGERPRINT,
            "fingerprint_mark_ok": fp_ok,
        }),
    );

    // --- 2. production_policy_named: every RUNNING seat's mesh_started names
    // Production; no collected config carries verifier_policy.
    let mac_log = std::fs::read_to_string(logs.join("mac.log"))
        .with_context(|| "read logs/mac.log (collect the mac seat log)")?;
    let odin_log = collected_log(&collected, SERVING)?;
    let mjolnir_log = collected_log(&collected, JOINER)?;
    let mut seats_started = true;
    let mut all_named = true;
    for (node, content) in [
        (SECOND, &mac_log),
        (SERVING, &odin_log),
        (JOINER, &mjolnir_log),
    ] {
        let started: Vec<_> = parse_log(node, content)
            .into_iter()
            .filter(|e| e.event == "mesh_started")
            .collect();
        seats_started &= !started.is_empty();
        all_named &= started.iter().all(|e| e.f("policy") == "Production");
    }
    // No seat SETS verifier_policy (absent = Production). A COMMENT naming
    // the key — the mjolnir seat config explains the deliberate absence — is
    // not the key; test for an active assignment (first non-ws char not `#`,
    // an `=` after the key), never the bare substring.
    let mut configs_clean = true;
    for node in NODES {
        let cfg = collected.join(node).join("config.toml");
        let content = std::fs::read_to_string(&cfg)
            .with_context(|| format!("read {} (collect the seat config)", cfg.display()))?;
        let assigned = content.lines().any(|l| {
            let t = l.trim_start();
            !t.starts_with('#')
                && t.strip_prefix("verifier_policy")
                    .is_some_and(|after| after.trim_start().starts_with('='))
        });
        configs_clean &= !assigned;
    }
    r.assert_true(
        "M7.4.production_policy_named",
        seats_started && all_named && configs_clean,
    );
    r.record(
        "M7.4.production_policy_detail",
        serde_json::json!({
            "all_running_seats_started": seats_started,
            "all_mesh_started_production": all_named,
            "verifier_policy_key_absent_everywhere": configs_clean,
        }),
    );

    // --- 3. ceremony_arm: exactly baseline+1 — the request is the six
    // verbatim (member-add only), the export verifies (recomputed), the
    // publish installed at fsn1, snapshot_installed epoch=14 landed on EVERY
    // running seat, the phone diff named the one added row, and the replay
    // ledger advanced (phone last_signed = 14).
    let request = parse_v3_request(&std::fs::read(
        artifacts.0.join(format!("request-epoch{JOIN_EPOCH}.json")),
    )?)?;
    let members_verbatim = {
        let requested: std::collections::BTreeSet<&str> =
            request.members.iter().map(|m| m.name.as_str()).collect();
        requested == MEMBERS.into_iter().collect()
    };
    let relay_rows_fsn1 = request.relays.len() == 1 && request.relays[0].name == FSN1.0;
    let verify = verify_v3_parts(
        &root_pub,
        &std::fs::read(artifacts.snapshot_path(JOIN_EPOCH as u32))?,
        &request,
        JOIN_EPOCH,
        now,
    )?;
    let published = notes
        .get(&format!("publish{JOIN_EPOCH}_installed"))
        .is_some_and(|n| n.contains(&format!("publish installed epoch={JOIN_EPOCH}")));
    let epoch_s = JOIN_EPOCH.to_string();
    let mut installed_on = serde_json::Map::new();
    let mut all_installed = true;
    for (node, content) in [
        (SECOND, &mac_log),
        (SERVING, &odin_log),
        (JOINER, &mjolnir_log),
    ] {
        let hit = parse_log(node, content)
            .into_iter()
            .find(|e| e.event == "snapshot_installed" && e.f("epoch") == epoch_s)
            .map(|e| e.f("source").to_string());
        all_installed &= hit.is_some();
        installed_on.insert(node.to_string(), serde_json::json!(hit));
    }
    let diff_note = notes
        .get(&format!("compose_diff_epoch{JOIN_EPOCH}"))
        .cloned()
        .unwrap_or_default();
    let diff_ok = note_field(&diff_note, "diff") == format!("+{JOINER}")
        && note_field(&diff_note, "relays") == "untouched";
    let baseline_note = notes.get("phone_baseline").cloned().unwrap_or_default();
    let ledger_ok = note_field(&baseline_note, "last_signed") == epoch_s;
    r.assert_true(
        "M7.4.ceremony_arm",
        members_verbatim
            && relay_rows_fsn1
            && verify.all_ok()
            && published
            && all_installed
            && diff_ok
            && ledger_ok,
    );
    r.record(
        "M7.4.ceremony_detail",
        serde_json::json!({
            "members_verbatim_six": members_verbatim,
            "relay_rows_fsn1_only": relay_rows_fsn1,
            "export_verifies_v3": verify.all_ok(),
            "published_at_agora": published,
            "snapshot_installed_sources": installed_on,
            "phone_diff_member_add_only": diff_ok,
            "phone_ledger_last_signed": note_field(&baseline_note, "last_signed"),
        }),
    );

    // --- 4. custody_arm: the clean rehearsal boot passed the load-path ACL
    // check doctor-enabled; the loosened-key boot REFUSED naming the
    // principal (the 7.3 enforcement, live IN the path).
    let rehearsal = normalize_crlf(&std::fs::read_to_string(
        arms.join("custody-rehearsal.log"),
    )?);
    let refusal = normalize_crlf(&std::fs::read_to_string(arms.join("custody-refusal.log"))?);
    let rehearsal_ok = doctor_ok(&rehearsal) && mesh_started_production(&rehearsal);
    let refusal_ok = custody_refusal(&refusal) && refusal.contains("S-1-1-0");
    let refusal_line = refusal
        .lines()
        .find(|l| custody_refusal(l))
        .unwrap_or_default();
    r.assert_true("M7.4.custody_arm", rehearsal_ok && refusal_ok);
    r.record(
        "M7.4.custody_detail",
        serde_json::json!({
            "rehearsal_doctor_ok_and_mesh_started": rehearsal_ok,
            "loosened_key_refused": refusal_ok,
            "refusal_line": refusal_line,
            "marks": [notes.get("custody_rehearsal"), notes.get("custody_refusal")],
        }),
    );

    // --- 5. presence_arm: tags 97/98 both directions — each capture was
    // GATED in its drive; refold the persisted reads here.
    let mut presence_ok = true;
    let mut presence_detail = serde_json::Map::new();
    for (tag, expect_peers) in [
        (SECOND, vec![SERVING, JOINER]),
        (JOINER, vec![SECOND, SERVING]),
    ] {
        let capture = json_file(&reads.join(format!("presence-{tag}.json")))?;
        let status = &capture["status"];
        let epoch = status["installed_epoch"].as_u64().unwrap_or(0);
        let members = status_member_uuids(status);
        let peers_up = expect_peers.iter().all(|p| {
            status_peer(status, p).is_some_and(|row| row["presence"].as_str() == Some("up"))
        });
        let mut expected_members: Vec<String> = MEMBERS.iter().map(|m| m.to_string()).collect();
        expected_members.sort();
        let this_ok = epoch == JOIN_EPOCH && members == expected_members && peers_up;
        presence_ok &= this_ok;
        presence_detail.insert(
            tag.to_string(),
            serde_json::json!({
                "installed_epoch": epoch,
                "members": members.len(),
                "peers_up": peers_up,
                "authorized": status_relay_names(status, "authorized"),
            }),
        );
    }
    r.assert_true("M7.4.presence_arm", presence_ok);
    r.record(
        "M7.4.presence_detail",
        serde_json::Value::Object(presence_detail),
    );

    // --- 6. a2a_arm: tag 96 both directions with FleetPeer attribution on
    // BOTH serving chains + the ONE refusal control.
    let mac_chain = read_seat_chain(&collected.join(SECOND).join("state.db"))?;
    let mjolnir_chain = read_seat_chain(&collected.join(JOINER).join("state.db"))?;
    let (read_to_ok, read_to_entries) = a2a_read_ok(
        &json_file(&reads.join("a2a-mac-reads-mjolnir.json"))?,
        JOINER,
    );
    let (read_from_ok, read_from_entries) = a2a_read_ok(
        &json_file(&reads.join("a2a-mjolnir-reads-mac.json"))?,
        SECOND,
    );
    // mac read mjolnir => MJOLNIR served (issuer mac); and vice versa.
    let mjolnir_served_mac = mjolnir_chain
        .served
        .iter()
        .any(|(p, actors_none)| p.issuer_device_uuid == SECOND && *actors_none);
    let mac_served_mjolnir = mac_chain
        .served
        .iter()
        .any(|(p, actors_none)| p.issuer_device_uuid == JOINER && *actors_none);
    let refusal_outcomes = json_file(&arms.join("a2a-refusal.json"))?;
    let refusal_pass = refusal_outcomes
        .as_array()
        .is_some_and(|a| !a.is_empty() && a.iter().all(|o| o["pass"] == true));
    r.assert_true(
        "M7.4.a2a_arm",
        read_to_ok && read_from_ok && mjolnir_served_mac && mac_served_mjolnir && refusal_pass,
    );
    r.record(
        "M7.4.a2a_detail",
        serde_json::json!({
            "mac_reads_mjolnir": {"origin_tagged": read_to_ok, "entries": read_to_entries},
            "mjolnir_reads_mac": {"origin_tagged": read_from_ok, "entries": read_from_entries},
            "mjolnir_chain_fleetpeer_mac_actors_none": mjolnir_served_mac,
            "mac_chain_fleetpeer_mjolnir_actors_none": mac_served_mjolnir,
            "refusal_control": refusal_outcomes,
        }),
    );

    // --- 7. inference_from_windows_arm: an HCS sandbox on mjolnir consumed
    // odin's pool — mjolnir's route.decided attributes the SANDBOX and the
    // cross-node selection; odin's chain carries the FleetPeer (issuer
    // mjolnir, nil sentinel, actors None); the flagship reply was recorded.
    let mjolnir_route = read_route_decided(&collected.join(JOINER).join("state.db"))?;
    let odin_chain = read_seat_chain(&collected.join(SERVING).join("state.db"))?;
    let from_route = mjolnir_route.iter().any(|p| {
        route_decided_is_remote(&p.outcome, &p.remote_device_uuid, SERVING)
            && p.requestor_context.starts_with("sandbox:")
    });
    let odin_served_mjolnir = odin_chain.inf_served.iter().any(|(p, actors_none)| {
        p.issuer_device_uuid == JOINER
            && p.issuer_endpoint_id == mjolnir_id
            && p.on_behalf_of_session == NIL_UUID
            && *actors_none
    });
    let from_flagship = notes
        .get("infer_from_flagship")
        .is_some_and(|n| n.contains("reply="));
    r.assert_true(
        "M7.4.inference_from_windows_arm",
        from_route && odin_served_mjolnir && from_flagship,
    );
    r.record(
        "M7.4.inference_from_windows_detail",
        serde_json::json!({
            "mjolnir_route_decided_remote_odin_sandbox_attributed": from_route,
            "odin_served_fleetpeer_mjolnir_nil_sentinel_actors_none": odin_served_mjolnir,
            "flagship_reply_recorded": from_flagship,
            "mjolnir_route_decided_rows": mjolnir_route.len(),
        }),
    );

    // --- 8. inference_to_windows_arm: a mac AVF sandbox was served by
    // mjolnir's pool — mac's route.decided attributes the sandbox + the
    // cross-node selection to mjolnir; mjolnir's chain carries the FleetPeer
    // (issuer mac); the ONE rewrite happened ON MJOLNIR (response model ==
    // mjolnir's served variant != the request alias); the flagship reply was
    // recorded.
    let mac_route = read_route_decided(&collected.join(SECOND).join("state.db"))?;
    let to_route = mac_route.iter().any(|p| {
        route_decided_is_remote(&p.outcome, &p.remote_device_uuid, JOINER)
            && p.requestor_context.starts_with("sandbox:")
    });
    let mjolnir_served_for_mac = mjolnir_chain.inf_served.iter().any(|(p, actors_none)| {
        p.issuer_device_uuid == SECOND
            && p.issuer_endpoint_id == mac_id
            && p.on_behalf_of_session == NIL_UUID
            && *actors_none
    });
    let rewrite_note = notes.get("rewrite_done").cloned().unwrap_or_default();
    let request_model = note_field(&rewrite_note, "request_model");
    let response_model = note_field(&rewrite_note, "response_model");
    let served_variant = mjolnir_chain
        .inf_served
        .iter()
        .rev()
        .find(|(p, _)| p.issuer_device_uuid == SECOND && !p.model_variant_id.is_empty())
        .map(|(p, _)| p.model_variant_id.clone())
        .unwrap_or_default();
    let rewrite_ok = one_rewrite_ok(request_model, &served_variant, response_model);
    let to_flagship = notes
        .get("infer_to_flagship")
        .is_some_and(|n| n.contains("reply="));
    r.assert_true(
        "M7.4.inference_to_windows_arm",
        to_route && mjolnir_served_for_mac && rewrite_ok && to_flagship,
    );
    r.record(
        "M7.4.inference_to_windows_detail",
        serde_json::json!({
            "mac_route_decided_remote_mjolnir_sandbox_attributed": to_route,
            "mjolnir_served_fleetpeer_mac_nil_sentinel_actors_none": mjolnir_served_for_mac,
            "request_model": request_model,
            "mjolnir_served_model_variant_id": served_variant,
            "response_model": response_model,
            "one_rewrite_on_mjolnir": rewrite_ok,
            "flagship_reply_recorded": to_flagship,
        }),
    );

    // --- 9. hosted_never_offered: re-asserted from BOTH directions — the
    // m44 structural check (endpoint_url never crosses the node boundary),
    // each side's view showing the OTHER side's serving pools.
    let fv_mac_raw = std::fs::read_to_string(reads.join("fleetview-mac.json"))?;
    let fv_mjolnir_raw = std::fs::read_to_string(reads.join("fleetview-mjolnir.json"))?;
    let fv_mac: serde_json::Value = serde_json::from_str(&fv_mac_raw)?;
    let fv_mjolnir: serde_json::Value = serde_json::from_str(&fv_mjolnir_raw)?;
    let mac_sees_mjolnir = fleet_view_peer_pools(&fv_mac, JOINER);
    let mjolnir_sees_odin = fleet_view_peer_pools(&fv_mjolnir, SERVING);
    let no_url = !fv_mac_raw.contains("endpoint_url") && !fv_mjolnir_raw.contains("endpoint_url");
    r.assert_true(
        "M7.4.hosted_never_offered",
        mac_sees_mjolnir && mjolnir_sees_odin && no_url,
    );
    r.record(
        "M7.4.hosted_never_offered_detail",
        serde_json::json!({
            "mac_view_has_mjolnir_pools": mac_sees_mjolnir,
            "mjolnir_view_has_odin_pools": mjolnir_sees_odin,
            "endpoint_url_absent_both_views": no_url,
        }),
    );

    // --- records: the final epoch + the hardware/model strings.
    let _ = marks; // marks feed the notes above; timestamps not windowed this run
    r.record(
        "M7.4.final_epoch",
        serde_json::json!({
            "epoch": JOIN_EPOCH,
            "ceiling": [FSN1.0],
            "members": MEMBERS,
            "fsn1_bootfile_probe": notes.get("graduation_probe"),
        }),
    );
    if let Some(hw) = flags.get("hardware") {
        r.record("M7.4.hardware", serde_json::json!(hw));
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("usage: m74 <prep|phase|drive|aggregate> [--flags]"))?;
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
                    "usage: m74 drive <up|custody|compose|publish|graduate|presence|a2a|infer-from|infer-to|fleetview> [--flags]"
                )
            })?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "up" => drive_up(&flags),
                "custody" => drive_custody(&flags),
                "compose" => drive_compose(&flags),
                "publish" => drive_publish(&flags),
                "graduate" => drive_graduate(&flags),
                "presence" => drive_presence(&flags),
                "a2a" => drive_a2a(&flags),
                "infer-from" => drive_infer_from(&flags),
                "infer-to" => drive_infer_to(&flags),
                "fleetview" => drive_fleetview(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
