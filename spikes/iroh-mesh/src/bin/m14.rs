// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m14 — the byzantion/1.4 recorded fleet run: **four Unix seats, real NAT
//! classes, the shipped production knobs, offline aggregation**.
//!
//! Fleet (the ratified 2026-07-04 composition — the PRD M1.4 deviation
//! note): `mac` (Apple Silicon, cellular = CGNAT), `odin` + `deck` (x86_64
//! Linux, ONE shared home NAT — the recorded limitation; the Steam Deck is a
//! zero-residue guest seat), `hetz` (disposable Hetzner cx23, public
//! dual-stack). No Windows seat (`future/0036` custody gates the first one).
//! One dialer per pair; the CGNAT side always dials; `direct_hints`
//! deliberately UNSET everywhere — every pair discovers its path via
//! relay-assisted negotiation (the product posture). Policy per run:
//! `AllowDevSoftware` (software roots; M1.5 is the first Production
//! evidence).
//!
//! **THE WIREGUARD HAZARD (normative):** the Mac's proxd NEVER runs while the
//! WG tunnel is up during a measured window — a tunnel-borne "direct" path
//! measures WireGuard, not iroh NAT traversal. `drive cgnat` refuses to start
//! the mac daemon while the LAN probe still connects, and confirms relay
//! reachability (cellular really works) before stamping the window.
//!
//! Run order (stage → measure → collect; boxes need NOTHING mid-window):
//!
//! ```text
//! # 0. stage (WG up, orchestrate over ssh):
//! cargo run --bin m14 -- prep --artifacts ~/m14-artifacts --out ~/m14-fleet
//! #    rsync each <out>/<node>/ to box:~/m14/, scp the Odin-built proxd in,
//! #    ssh box '~/m14/start.sh'   (hetz: root; peer-box-setup.sh already on it)
//! # 1. steady state (>= 15 min, the 3 non-mac pairs):
//! cargo run --bin m14 -- drive steady --phases ~/m14-fleet/phases.jsonl --minutes 15
//! # 2. H3b (block >= 10 min, fresh dial mid-block, recovery >= 5 min):
//! cargo run --bin m14 -- drive h3b --phases ~/m14-fleet/phases.jsonl \
//!   --block-cmd   "ssh -i ~/.ssh/proxenos-hetzner root@HETZ ./peer-box-setup.sh block-udp" \
//!   --unblock-cmd "ssh -i ~/.ssh/proxenos-hetzner root@HETZ ./peer-box-setup.sh unblock-udp" \
//!   --restart-cmd "ssh DECK ./m14/start.sh"
//! #  (relative path on purpose: an unquoted ~ expands in the LOCAL sh -c)
//! # 3. CGNAT window LAST (>= 15 min): WG OFF first (operator), then:
//! cargo run --bin m14 -- drive cgnat --phases ~/m14-fleet/phases.jsonl \
//!   --proxd ../../target/debug/proxd --state-dir ~/m14-fleet/mac/state \
//!   --log ~/m14-fleet/logs/mac.log --minutes 15 --lan-probe LAN-HOST:22
//! #  (--lan-probe: any home-LAN host:port that answers only over WG/LAN)
//! # 4. WG back ON; rsync each box's <node>.log into ~/m14-fleet/logs/; then:
//! cargo run --bin m14 -- aggregate --logs ~/m14-fleet/logs \
//!   --phases ~/m14-fleet/phases.jsonl --artifacts ~/m14-artifacts \
//!   --restarted deck --pcap-odin odin-pcap.json --pcap-mac mac-pcap.json \
//!   --fsn1-events "<archive ref>" --provenance "<build note>" --carrier "<note>"
//! ```
//!
//! Every criterion is runtime-computed into `results/M1.4.jsonl` (deferred
//! never masks pass). The aggregator's parsing contract — timestamp shape,
//! `relay_url` persisting on `direct` samples, the restart-exemption rule —
//! is pinned by `src/m14.rs` and its unit tests against live-captured lines.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use iroh_mesh_spike::m14::{
    GUARD_SECS, MIN_SAMPLES, Marks, NODES, PAIRS, PairClass, Run, SETTLE_SECS, Window,
    first_kind_after, has_transition, iso_utc, kind_ratio, migration_count, non_up_transitions,
    parse_log, restart_exempt, rtt_stats,
};
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::snapshot::ArtifactsDir;

const DEFAULT_RELAY: &str = "https://fsn1.relay.proxenos.systems";
/// Production knobs (the shipped posture — H4's numbers describe it; no kill
/// scenarios run, so the idle-timeout-vs-keepalive caveat is moot here).
const POLL_SECS: u64 = 5;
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
    fn minutes(&self, key: &str, default: u64) -> Duration {
        Duration::from_secs(
            self.get(key)
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(default)
                * 60,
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

// ---------------------------------------------------------------- prep ----

/// Generate the per-node bundles: `<out>/<node>/state/` (the proxd
/// `--state-dir` — config.toml + mesh/ artifacts) plus, for the Linux seats,
/// `start.sh`/`stop.sh` wrapping a re-runnable `systemd-run` transient unit
/// whose output APPENDS to `~/m14/<node>.log`.
fn prep(flags: &Flags) -> anyhow::Result<()> {
    let artifacts = ArtifactsDir(PathBuf::from(flags.get_or(
        "artifacts",
        &format!("{}/m14-artifacts", std::env::var("HOME")?),
    )));
    let out = PathBuf::from(flags.require("out")?);
    let relay = flags.get_or("relay", DEFAULT_RELAY);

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
        std::fs::copy(artifacts.snapshot_path(1), mesh.join("snapshot.bin"))?;

        // Production knobs, written explicitly so the recorded config
        // documents the posture. Peers = this node's dial targets from the
        // one-dialer matrix; relay_url ONLY — direct_hints deliberately
        // unset (hints would presuppose the answer the run measures).
        let mut config = format!(
            "[mesh]\n\
             verifier_policy = \"allow-dev-software\"\n\
             relay_urls = [{relay:?}]\n\
             snapshot_poll_secs = {POLL_SECS}\n\
             keepalive_interval_secs = {KA_SECS}\n\
             keepalive_degraded_misses = {KA_DEGRADED}\n\
             keepalive_gone_misses = {KA_GONE}\n"
        );
        for (dialer, target, _) in PAIRS {
            if dialer != node {
                continue;
            }
            let peer_hex = std::fs::read_to_string(artifacts.endpoint_id_path(target))
                .with_context(|| format!("read {}", artifacts.endpoint_id_path(target).display()))?
                .trim()
                .to_lowercase();
            config.push_str(&format!(
                "\n[[mesh.peers]]\nendpoint_id = \"{peer_hex}\"\nrelay_url = {relay:?}\n"
            ));
        }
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
                     # m14 {node} — (re)start proxd as a transient unit; the log APPENDS.\n\
                     set -eu\n\
                     BASE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                     {mgr} stop m14-proxd 2>/dev/null || true\n\
                     {mgr} reset-failed m14-proxd 2>/dev/null || true\n\
                     systemd-run {userflag}--collect --unit m14-proxd \\\n  \
                       sh -c \"exec '$BASE/proxd' --state-dir '$BASE/state' --backend memory \
                     --log-level info,mesh=debug >> '$BASE/{node}.log' 2>&1\"\n\
                     echo \"{node}: m14-proxd started (log: $BASE/{node}.log)\"\n"
                ),
            )?;
            write_executable(
                &dir.join("stop.sh"),
                &format!(
                    "#!/bin/sh\nset -eu\n{mgr} stop m14-proxd\necho \"{node}: m14-proxd stopped\"\n"
                ),
            )?;
        }
        println!("prepared {}", dir.display());
    }
    println!(
        "\nnext: rsync each Linux bundle to box:~/m14/, scp the Odin-built proxd \
         into each (~/m14/proxd), then ssh box '~/m14/start.sh' — mac's daemon is \
         spawned by `drive cgnat` ONLY (the WG hazard)."
    );
    Ok(())
}

// --------------------------------------------------------------- phase ----

fn stamp(phases: &Path, mark: &str, note: Option<&str>) -> anyhow::Result<f64> {
    let unix = now_unix();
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
        // Last stamp wins (a re-run of a phase supersedes its earlier marks).
        marks.0.insert(mark.to_string(), unix);
    }
    Ok(marks)
}

// --------------------------------------------------------------- drive ----

fn countdown(what: &str, d: Duration) {
    let t0 = Instant::now();
    while t0.elapsed() < d {
        let left = d.saturating_sub(t0.elapsed());
        eprintln!(
            "[{}] {what}: {:>4}s remaining",
            iso_utc(now_unix()),
            left.as_secs()
        );
        std::thread::sleep(left.min(Duration::from_secs(60)));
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

fn drive_steady(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let minutes = flags.minutes("minutes", 15);
    stamp(&phases, "steady_start", None)?;
    countdown("steady state", minutes);
    stamp(&phases, "steady_end", None)?;
    println!(
        "steady-state window recorded ({} min)",
        minutes.as_secs() / 60
    );
    Ok(())
}

fn drive_h3b(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let block_cmd = flags.require("block-cmd")?;
    let unblock_cmd = flags.require("unblock-cmd")?;
    let restart_cmd = flags.require("restart-cmd")?;
    let block = flags.minutes("block-minutes", 10);
    let restart_at = flags.minutes("restart-at-minutes", 5);
    let recovery = flags.minutes("recovery-minutes", 5);
    anyhow::ensure!(
        restart_at < block,
        "--restart-at-minutes must be inside the block"
    );

    // The forcing flip is dual-stack v4+v6 (peer-box-setup.sh block-udp — the
    // M1.1 IPv6-escape lesson); it is applied ONLY during this window.
    run_shell(block_cmd)?;
    stamp(&phases, "block_applied", Some(block_cmd))?;
    countdown("H3b block (pre-restart)", restart_at);
    run_shell(restart_cmd)?;
    stamp(&phases, "fresh_restart", Some(restart_cmd))?;
    countdown("H3b block (post-restart)", block - restart_at);
    run_shell(unblock_cmd)?;
    stamp(&phases, "unblocked", Some(unblock_cmd))?;
    countdown("H3b recovery", recovery);
    stamp(&phases, "recovery_end", None)?;
    println!(
        "H3b window recorded (block {} min + recovery {} min)",
        block.as_secs() / 60,
        recovery.as_secs() / 60
    );
    Ok(())
}

fn tcp_reachable(addr: &str, timeout: Duration) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Ok(mut addrs) = addr.to_socket_addrs() else {
        return false;
    };
    addrs.any(|a| TcpStream::connect_timeout(&a, timeout).is_ok())
}

fn drive_cgnat(flags: &Flags) -> anyhow::Result<()> {
    let phases = PathBuf::from(flags.require("phases")?);
    let proxd = PathBuf::from(flags.require("proxd")?);
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let log_path = PathBuf::from(flags.require("log")?);
    let minutes = flags.minutes("minutes", 15);
    let lan_probe = flags.require("lan-probe")?;
    let relay_probe = flags.get_or("relay-probe", "fsn1.relay.proxenos.systems:443");

    // THE WG HAZARD, made structural: if the LAN answers, the tunnel (or the
    // home network) is reachable and a "direct" path would measure WireGuard.
    if tcp_reachable(&lan_probe, Duration::from_secs(3)) {
        anyhow::bail!(
            "LAN probe {lan_probe} is REACHABLE — the WireGuard tunnel (or home LAN) \
             is up. Disable WG (operator action), then re-run; refusing to start \
             the mac daemon (a tunnel-borne 'direct' path measures WG, not iroh)."
        );
    }
    // WG-off can wobble the Mac's network: confirm cellular actually reaches
    // the relay before burning a window on a dead uplink.
    let mut relay_ok = false;
    for attempt in 1..=12 {
        if tcp_reachable(&relay_probe, Duration::from_secs(5)) {
            relay_ok = true;
            break;
        }
        eprintln!("relay probe {relay_probe} not reachable (attempt {attempt}/12); retrying…");
        std::thread::sleep(Duration::from_secs(5));
    }
    anyhow::ensure!(
        relay_ok,
        "relay {relay_probe} unreachable with WG down — cellular connectivity is \
         not working; fix the uplink before the CGNAT window"
    );

    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let log_err = log.try_clone()?;
    stamp(&phases, "cgnat_start", Some("WG down; mac daemon spawning"))?;
    // Detached-ish: the child is NOT killed if this driver dies mid-window
    // (the WG toggle can drop connectivity for whoever launched us) — the
    // window then completes on its own and the stop path below is manual
    // (`pkill -f m14-fleet/mac/state`).
    let mut child = std::process::Command::new(&proxd)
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
    eprintln!("mac proxd pid {} (log: {})", child.id(), log_path.display());

    // Wait for mesh_started in the log (the file IS the source of truth).
    let t0 = Instant::now();
    loop {
        if t0.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            anyhow::bail!(
                "mac proxd produced no mesh_started within 120 s — see {}",
                log_path.display()
            );
        }
        let content = std::fs::read_to_string(&log_path).unwrap_or_default();
        if content.contains("mesh_started") {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!("mac mesh_started observed; holding the window");
    countdown("CGNAT window", minutes);
    stamp(&phases, "cgnat_end", None)?;

    // Graceful stop (close code 0 to every peer), escalate on a hang.
    send_sigterm(child.id());
    let t0 = Instant::now();
    loop {
        match child.try_wait()? {
            Some(_) => break,
            None if t0.elapsed() > Duration::from_secs(20) => {
                child.kill().ok();
                child.wait().ok();
                break;
            }
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    println!(
        "CGNAT window recorded ({} min); re-enable WireGuard now, then collect \
         the box logs and aggregate.",
        minutes.as_secs() / 60
    );
    Ok(())
}

/// SIGTERM without a libc dependency: /bin/kill (graceful daemon shutdown —
/// the m13 stop_graceful shape).
fn send_sigterm(pid: u32) {
    let _ = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status();
}

// ----------------------------------------------------------- aggregate ----

fn pair_id(dialer: &str, target: &str) -> String {
    format!("{dialer}_{target}")
}

#[derive(serde::Deserialize)]
struct PcapScan {
    /// Total packets in the capture (non-vacuity floor).
    packets: u64,
    /// Packets to/from the fsn1 relay host (proves the capture saw the mesh).
    relay_packets: u64,
    /// Hits for n0 tokens (`relay.iroh.network`, `*.iroh.link`, n0 DNS) in
    /// the name scan — MUST be zero.
    n0_hits: u64,
    #[serde(default)]
    note: String,
}

fn load_pcap(flags: &Flags, key: &str) -> Option<(String, PcapScan)> {
    let path = flags.get(key)?;
    let content = std::fs::read_to_string(path).ok()?;
    let scan: PcapScan = serde_json::from_str(&content).ok()?;
    Some((path.to_string(), scan))
}

fn aggregate(flags: &Flags) -> anyhow::Result<()> {
    let logs_dir = PathBuf::from(flags.require("logs")?);
    let marks = load_marks(&PathBuf::from(flags.require("phases")?))?;
    let artifacts = ArtifactsDir(PathBuf::from(flags.get_or(
        "artifacts",
        &format!("{}/m14-artifacts", std::env::var("HOME")?),
    )));
    let restarted = flags.get_or("restarted", "deck");

    let mut events = Vec::new();
    let mut ids = std::collections::HashMap::new();
    for node in NODES {
        let log_path = logs_dir.join(format!("{node}.log"));
        let content = std::fs::read_to_string(&log_path)
            .with_context(|| format!("read {}", log_path.display()))?;
        events.extend(parse_log(node, &content));
        let id = std::fs::read_to_string(artifacts.endpoint_id_path(node))
            .with_context(|| format!("read {}", artifacts.endpoint_id_path(node).display()))?
            .trim()
            .to_lowercase();
        ids.insert(node.to_string(), id);
    }
    let run = Run { events, ids };

    let steady_win = Window::guarded(marks.get("steady_start")?, marks.get("steady_end")?);
    let block_applied = marks.get("block_applied")?;
    let unblocked = marks.get("unblocked")?;
    let recovery_end = marks.get("recovery_end")?;
    let cgnat_win = Window::guarded(marks.get("cgnat_start")?, marks.get("cgnat_end")?);
    // The block's relay-ratio window: settle after the flip, guard before the
    // unblock stamp.
    let block_win = Window {
        start: block_applied + SETTLE_SECS,
        end: unblocked - GUARD_SECS,
    };

    let mut r = Results::new("M1.4");
    r.note("policy per run: AllowDevSoftware (software roots; stated by every mesh_started line; M1.5 is the first Production evidence)".to_string());
    r.note(
        "H4 code posture RE-VERIFIED at implementation start (2026-07-04): \
         IrohTransport::bind hard-codes presets::Minimal (crates/proxenos-ipc/src/transport.rs:317 \
         — no DHT, no DNS publishing, no n0 discovery) and relay mode is config-derived only \
         (crates/proxenos-mesh/src/supervisor.rs MeshSupervisor::start: empty relay_urls => \
         RelayMode::Disabled, else Custom — never the n0 default)"
            .to_string(),
    );
    r.note(
        "ratio/transition series are DIALER-side path_report samples (one dialer per pair; \
         the accept side is corroboration). rtt_ms is the transport's smoothed RTT."
            .to_string(),
    );
    r.note(
        "finding: relay_url stays populated on path_kind=direct samples (iroh keeps the \
         relay path as fallback) — relay attribution therefore checks EVERY named relay_url, \
         which is stricter than relayed-samples-only"
            .to_string(),
    );
    r.note(format!(
        "h3b_connectivity_held exempts ONLY the deliberate mid-block restart of {restarted:?} \
         (reason local_shutdown / peer_closed(code=0…)); keepalive_timeout / transport_error / \
         non-zero-code Gones are never exempt"
    ));
    for (flag, label) in [
        ("provenance", "binary provenance"),
        ("carrier", "carrier/CGNAT"),
        ("fsn1-events", "fsn1 events.jsonl archive"),
    ] {
        if let Some(v) = flags.get(flag) {
            r.note(format!("{label}: {v}"));
        }
    }

    // --- policy_named: every mesh_started line (all four nodes; the
    // restarted node has two) names AllowDevSoftware.
    let started: Vec<_> = run
        .events
        .iter()
        .filter(|e| e.event == "mesh_started")
        .collect();
    let nodes_started = NODES.iter().all(|n| started.iter().any(|e| e.node == *n));
    let all_named = started.iter().all(|e| e.f("policy") == "AllowDevSoftware");
    r.assert_true("M1.4.policy_named", nodes_started && all_named);
    r.record("M1.4.mesh_started_lines", started.len() as u64);

    // --- steady_state_converged: the 6 non-mac pairs Up within 120 s of the
    // last non-mac start.
    let last_nonmac_start = NODES
        .iter()
        .filter(|n| **n != "mac")
        .filter_map(|n| run.mesh_starts(n).first().copied())
        .fold(f64::NEG_INFINITY, f64::max);
    let mut converged = true;
    let mut worst_up: f64 = 0.0;
    for (dialer, target, _) in PAIRS.iter().filter(|(d, ..)| *d != "mac") {
        match run.first_up(dialer, target, 0.0) {
            Some(up) => worst_up = worst_up.max(up - last_nonmac_start),
            None => converged = false,
        }
    }
    r.assert_true(
        "M1.4.steady_state_converged",
        converged && worst_up <= 120.0,
    );
    r.record("M1.4.steady_convergence_worst_s", format!("{worst_up:.1}"));

    // --- the three gated direct-ratio criteria + stability, steady window.
    let mut stable = true;
    for (dialer, target, class) in PAIRS {
        if dialer == "mac" {
            continue;
        }
        let samples = run.samples(dialer, target);
        let settle_end = run
            .first_up(dialer, target, 0.0)
            .map(|up| up + SETTLE_SECS)
            .unwrap_or(f64::INFINITY);
        let ratio = kind_ratio(&samples, steady_win, settle_end, "direct");
        let prefix = match class {
            PairClass::LanLan => "lan_lan_direct",
            PairClass::LanCloud => "lan_cloud_direct",
            _ => unreachable!("non-mac pairs are LAN classes"),
        };
        r.assert_true(
            &format!("M1.4.{prefix}_{}", pair_id(dialer, target)),
            ratio.evaluable && ratio.ratio >= 0.95,
        );
        r.record(
            &format!("M1.4.ratio_detail_{}", pair_id(dialer, target)),
            serde_json::json!({
                "ratio": ratio.ratio, "samples": ratio.samples,
                "min_samples": MIN_SAMPLES, "target": 0.95,
            }),
        );
        // Stability: neither side leaves Up inside the steady window.
        let mut trans = non_up_transitions(&run, dialer, target, steady_win);
        trans.extend(non_up_transitions(&run, target, dialer, steady_win));
        if !trans.is_empty() {
            stable = false;
            r.record(
                &format!("M1.4.steady_instability_{}", pair_id(dialer, target)),
                serde_json::json!(
                    trans
                        .iter()
                        .map(|(ts, to, reason)| format!("{} to={to} reason={reason}", iso_utc(*ts)))
                        .collect::<Vec<_>>()
                ),
            );
        }
    }
    r.assert_true("M1.4.steady_state_stable", stable);

    // --- H3b: the three LAN↔hetz pairs under the dual-stack UDP cut.
    let mut connectivity_held = true;
    for (dialer, target, class) in PAIRS {
        if class != PairClass::LanCloud {
            continue;
        }
        let pid = pair_id(dialer, target);
        let samples = run.samples(dialer, target);
        let raw_block = Window {
            start: block_applied,
            end: unblocked,
        };

        // (a) connectivity held: no non-exempt Gone on either side.
        let mut gones = non_up_transitions(&run, dialer, target, raw_block);
        gones.extend(non_up_transitions(&run, target, dialer, raw_block));
        let bad: Vec<_> = gones
            .iter()
            .filter(|(_, to, reason)| {
                to == "gone"
                    && !((dialer == restarted || target == restarted) && restart_exempt(reason))
            })
            .collect();
        if !bad.is_empty() {
            connectivity_held = false;
            r.record(
                &format!("M1.4.h3b_unexpected_gone_{pid}"),
                serde_json::json!(
                    bad.iter()
                        .map(|(ts, to, reason)| format!("{} to={to} reason={reason}", iso_utc(*ts)))
                        .collect::<Vec<_>>()
                ),
            );
        }

        // (b) live fallback: a direct→relay sample transition, time recorded.
        let fell_back = has_transition(&samples, "direct", "relay", block_applied, unblocked);
        r.assert_true(&format!("M1.4.h3b_fallback_observed_{pid}"), fell_back);
        if let Some(t) = first_kind_after(&samples, block_applied, "relay") {
            r.record(
                &format!("M1.4.h3b_time_to_fallback_s_{pid}"),
                format!("{:.1}", t - block_applied),
            );
        }

        // (c) relay-only post-settle during the block.
        let relay_ratio = kind_ratio(&samples, block_win, block_win.start, "relay");
        r.assert_true(
            &format!("M1.4.h3b_relay_ratio_{pid}"),
            relay_ratio.evaluable && relay_ratio.matching == relay_ratio.samples,
        );
        r.record(
            &format!("M1.4.h3b_relay_ratio_detail_{pid}"),
            serde_json::json!({ "ratio": relay_ratio.ratio, "samples": relay_ratio.samples }),
        );

        // (d) recovery: back to direct after the unblock, time recorded.
        let recovered = first_kind_after(&samples, unblocked, "direct");
        r.assert_true(
            &format!("M1.4.h3b_recovery_direct_{pid}"),
            recovered.is_some_and(|t| t <= recovery_end),
        );
        if let Some(t) = recovered {
            r.record(
                &format!("M1.4.h3b_time_to_recover_s_{pid}"),
                format!("{:.1}", t - unblocked),
            );
        }
    }
    r.assert_true("M1.4.h3b_connectivity_held", connectivity_held);

    // --- h3b_fresh_dial_relay: the restarted daemon re-establishes its hetz
    // pair relay-only mid-block.
    let restarts = run.mesh_starts(&restarted);
    let second_start = restarts
        .iter()
        .copied()
        .find(|ts| *ts >= block_applied && *ts <= unblocked);
    let fresh_ok = second_start.is_some_and(|s2| {
        let up = run.first_up(&restarted, "hetz", s2);
        let samples = run.samples(&restarted, "hetz");
        let in_block: Vec<_> = samples
            .iter()
            .filter(|(ts, ..)| *ts >= s2 && *ts <= unblocked)
            .collect();
        up.is_some_and(|u| u <= unblocked)
            && !in_block.is_empty()
            && in_block.iter().all(|(_, k, ..)| k == "relay")
    });
    r.assert_true("M1.4.h3b_fresh_dial_relay", fresh_ok);

    // --- cellular_converged: mac's 4 pairs Up within 180 s of mac's start.
    let mac_start = run.mesh_starts("mac").first().copied();
    let mut cellular_converged = mac_start.is_some();
    let mut mac_worst: f64 = 0.0;
    if let Some(m0) = mac_start {
        for (dialer, target, _) in PAIRS.iter().filter(|(d, ..)| *d == "mac") {
            match run.first_up(dialer, target, m0) {
                Some(up) => mac_worst = mac_worst.max(up - m0),
                None => cellular_converged = false,
            }
        }
    }
    r.assert_true(
        "M1.4.cellular_converged",
        cellular_converged && mac_worst <= 180.0,
    );
    r.record(
        "M1.4.cellular_convergence_worst_s",
        format!("{mac_worst:.1}"),
    );

    // --- the cellular findings (recorded, non-gating — the risk bullet's
    // letter: relay-heavy CGNAT ratios are findings, never hidden failures).
    for (dialer, target, class) in PAIRS {
        if dialer != "mac" {
            continue;
        }
        let pid = pair_id(dialer, target);
        let samples = run.samples(dialer, target);
        let up = mac_start.and_then(|m0| run.first_up(dialer, target, m0));
        let settle_end = up.map(|u| u + SETTLE_SECS).unwrap_or(f64::INFINITY);
        let ratio = kind_ratio(&samples, cgnat_win, settle_end, "direct");
        let target_note = match class {
            PairClass::CgnatCloud => "target >= 0.90 (non-gating)",
            _ => "no target (the hard pair; finding)",
        };
        let time_to_direct = up
            .and_then(|u| first_kind_after(&samples, u, "direct"))
            .zip(up)
            .map(|(t, u)| t - u);
        r.record(
            &format!("M1.4.cellular_direct_ratio_{pid}"),
            serde_json::json!({
                "ratio": ratio.ratio, "samples": ratio.samples, "note": target_note,
                "hole_punch_success": time_to_direct.is_some(),
                "time_to_direct_s": time_to_direct.map(|t| (t * 10.0).round() / 10.0),
            }),
        );
    }

    // --- relay attribution: every named relay across all four nodes is fsn1;
    // every relayed sample names one; at least one relayed sample exists.
    let reports: Vec<_> = run
        .events
        .iter()
        .filter(|e| e.event == "path_report")
        .collect();
    let named: Vec<&str> = reports
        .iter()
        .map(|e| e.f("relay_url"))
        .filter(|u| *u != "-" && !u.is_empty())
        .collect();
    let relayed = reports.iter().filter(|e| e.f("path_kind") == "relay");
    let mut relayed_count = 0usize;
    let mut relayed_unnamed = 0usize;
    for e in relayed {
        relayed_count += 1;
        if e.f("relay_url") == "-" || e.f("relay_url").is_empty() {
            relayed_unnamed += 1;
        }
    }
    let foreign: Vec<&&str> = named
        .iter()
        .filter(|u| !u.contains("fsn1.relay.proxenos.systems"))
        .collect();
    r.assert_true(
        "M1.4.relay_attribution_fsn1_only",
        foreign.is_empty() && relayed_unnamed == 0 && relayed_count > 0,
    );
    r.record(
        "M1.4.relay_attribution_detail",
        serde_json::json!({
            "path_reports": reports.len(), "relayed_samples": relayed_count,
            "named_relay_urls": named.len(), "foreign_relay_urls": foreign.len(),
        }),
    );

    // --- pcaps: both captures (odin steady-state, mac CGNAT window),
    // non-vacuous, zero n0 tokens.
    let odin_pcap = load_pcap(flags, "pcap-odin");
    let mac_pcap = load_pcap(flags, "pcap-mac");
    let pcap_ok = |p: &Option<(String, PcapScan)>| {
        p.as_ref()
            .is_some_and(|(_, s)| s.packets > 0 && s.relay_packets > 0 && s.n0_hits == 0)
    };
    r.assert_true("M1.4.no_n0_pcap", pcap_ok(&odin_pcap) && pcap_ok(&mac_pcap));
    for (label, p) in [("odin", &odin_pcap), ("mac", &mac_pcap)] {
        match p {
            Some((path, s)) => r.record(
                &format!("M1.4.pcap_{label}"),
                serde_json::json!({
                    "file": path, "packets": s.packets,
                    "relay_packets": s.relay_packets, "n0_hits": s.n0_hits, "note": s.note,
                }),
            ),
            None => r.record(&format!("M1.4.pcap_{label}"), "MISSING"),
        }
    }

    // --- RTT + migration findings, per pair over the whole run (non-gating).
    for (dialer, target, _) in PAIRS {
        let samples = run.samples(dialer, target);
        if samples.is_empty() {
            continue;
        }
        let mut stats = serde_json::Map::new();
        for kind in ["direct", "relay"] {
            if let Some((median, p95)) = rtt_stats(&samples, kind) {
                stats.insert(
                    kind.to_string(),
                    serde_json::json!({ "median_ms": median, "p95_ms": p95 }),
                );
            }
        }
        stats.insert(
            "migrations".to_string(),
            serde_json::json!(migration_count(&samples) as u64),
        );
        stats.insert(
            "samples_total".to_string(),
            serde_json::json!(samples.len() as u64),
        );
        r.record(
            &format!("M1.4.pair_stats_{}", pair_id(dialer, target)),
            serde_json::Value::Object(stats),
        );
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}

// ---------------------------------------------------------------- main ----

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sub, rest) = args
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("usage: m14 <prep|phase|drive|aggregate> [--flags]"))?;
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
            let (phase, rest) = rest
                .split_first()
                .ok_or_else(|| anyhow::anyhow!("usage: m14 drive <steady|h3b|cgnat> [--flags]"))?;
            let flags = Flags::parse(rest)?;
            match phase.as_str() {
                "steady" => drive_steady(&flags),
                "h3b" => drive_h3b(&flags),
                "cgnat" => drive_cgnat(&flags),
                other => anyhow::bail!("unknown drive phase {other:?}"),
            }
        }
        "aggregate" => aggregate(&Flags::parse(rest)?),
        other => anyhow::bail!("unknown subcommand {other:?}"),
    }
}
