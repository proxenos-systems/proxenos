// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Shared rig pieces for the join-ceremony spike's cases. Every endpoint here
//! binds loopback only with relays off, unless a case builds its own relay on
//! 127.0.0.1; nothing contacts another machine.

#![allow(dead_code)] // each test binary uses a different subset

use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use prost::Message as _;
use proxenos_mesh::{
    CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshEvent, MeshSupervisor, StaticPeer,
    VerifierPolicy, load_or_create_transport_key,
};
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, SignedSnapshot};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// The outer bound on every await that must succeed.
pub const PATIENCE: Duration = Duration::from_secs(20);

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is past 1970")
        .as_secs()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn member(endpoint: [u8; 32], device_uuid: &str, capability_pubkey: Vec<u8>) -> CertPayload {
    CertPayload {
        endpoint_id: endpoint.to_vec(),
        device_uuid: device_uuid.to_string(),
        user_id: "operator".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: now_unix() + 30 * 24 * 3600,
        format_version: 0,
        capability_pubkey,
        transport_key_kind: 0,
        not_before_unix: 0,
        key_provenance: 0,
        issuer_key_sec1: vec![],
    }
}

/// A signed snapshot naming `members` (keyless certs), encoded.
pub fn snapshot_bytes(root: &MeshRoot, epoch: u64, members: &[([u8; 32], &str)]) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(id, dev)| root.mint(member(*id, dev, vec![])).expect("mint"))
        .collect();
    root.sign_snapshot(epoch, &certs, &[])
        .expect("sign snapshot")
        .encode_to_vec()
}

pub fn set_from(bytes: &[u8], root_pub: &[u8]) -> AuthorizedSet {
    AuthorizedSet::from_snapshot(
        &SignedSnapshot::decode(bytes).expect("decode"),
        root_pub,
        now_unix(),
        VerifierPolicy::AllowDevSoftware,
    )
    .expect("verify")
}

/// Create a transport key (0600) through the loader proxd itself uses, and
/// return its id, so the id can be minted into a snapshot before the seat
/// boots.
pub fn key_id(dir: &Path) -> [u8; 32] {
    load_or_create_transport_key(&dir.join("mesh/transport.key"))
        .expect("transport key")
        .endpoint_id()
}

/// How to boot one in-process supervisor seat.
pub struct SeatSpec {
    pub serve_coordinator: bool,
    pub coordinators: Vec<CoordinatorPeer>,
    pub static_peers: Vec<StaticPeer>,
    pub poll: Duration,
    /// `None` = no snapshot file at all (the fresh machine).
    pub boot_snapshot: Option<Vec<u8>>,
}

/// One running in-process supervisor seat (`loopback_only = true`).
pub struct Seat {
    pub local_id: [u8; 32],
    pub hints: Vec<SocketAddr>,
    pub events: mpsc::UnboundedReceiver<MeshEvent>,
    pub snapshot_path: PathBuf,
    token: CancellationToken,
    run: tokio::task::JoinHandle<()>,
}

impl Seat {
    pub async fn stop(self) {
        self.token.cancel();
        let _ = self.run.await;
    }
}

pub async fn seat(dir: &Path, root_pub: &[u8], spec: SeatSpec) -> Seat {
    std::fs::create_dir_all(dir.join("mesh")).expect("seat dir");
    let root_pub_path = dir.join("root-pub.sec1");
    let snapshot_path = dir.join("snapshot.bin");
    std::fs::write(&root_pub_path, root_pub).expect("root");
    if let Some(boot) = &spec.boot_snapshot {
        std::fs::write(&snapshot_path, boot).expect("snapshot");
    }
    let (ev_tx, events) = mpsc::unbounded_channel();
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path: snapshot_path.clone(),
        transport_key_path: dir.join("mesh/transport.key"),
        capability_key_path: dir.join("mesh/capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![],
        relay_selection: None,
        relay_auth_token: None,
        managed_relay_suffixes: vec![],
        entitlement_refresh: None,
        keepalive: KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        poll_interval: spec.poll,
        static_peers: spec.static_peers,
        coordinators: spec.coordinators,
        lan_discovery: false,
        loopback_only: true,
        events: Some(ev_tx),
        a2a_handler: None,
        inference_handler: None,
        ssh_handler: None,
        agent_handler: None,
        advertise_inference: false,
        serve_coordinator: spec.serve_coordinator,
        authorized: None,
    })
    .await
    .expect("supervisor starts");
    let local_id = sup.local_id();
    let hints = sup.bound_sockets();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));
    Seat {
        local_id,
        hints,
        events,
        snapshot_path,
        token,
        run,
    }
}

/// Wait for a `SnapshotInstalled` at `epoch` from `source`, skipping others.
pub async fn await_install(seat: &mut Seat, epoch: u64, source: &str) -> bool {
    tokio::time::timeout(PATIENCE, async {
        while let Some(ev) = seat.events.recv().await {
            if let MeshEvent::SnapshotInstalled {
                epoch: e,
                source: s,
                ..
            } = ev
                && e == epoch
                && s == source
            {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

// ---- log capture -----------------------------------------------------------

static LOG: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();

#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log lock").extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Install (once per test binary) a subscriber that captures `mesh=debug`
/// and `info` for everything else, and clear what was captured so far.
pub fn capture_logs() {
    let buf = LOG.get_or_init(|| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let writer = Capture(buf.clone());
        tracing_subscriber::fmt()
            .with_env_filter("info,mesh=debug,proxenos_agora=debug")
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .init();
        buf
    });
    buf.lock().expect("log lock").clear();
}

/// Everything captured since the last [`capture_logs`].
pub fn logs() -> String {
    let buf = LOG.get().expect("capture_logs ran");
    String::from_utf8_lossy(&buf.lock().expect("log lock")).into_owned()
}

/// Print a labelled excerpt for the record (`--nocapture` shows it).
pub fn show(label: &str, lines: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "---- {label} ----\n{lines}\n---- end {label} ----");
}

// ---- a real proxd ----------------------------------------------------------

/// A `proxd` process this test started, with its own state, runtime, temp and
/// home directories and a cleared environment. It binds its mesh socket on
/// ALL interfaces (proxd hardcodes `loopback_only: false`,
/// `crates/proxenos-daemon/src/mesh.rs` :168), gated only by admission, for
/// the run's duration; every set it holds names throwaway keys only.
pub struct Proxd {
    pub child: tokio::process::Child,
    pub state: PathBuf,
    pub log: PathBuf,
    _dirs: Vec<tempfile::TempDir>,
}

pub fn proxd_path() -> std::ffi::OsString {
    std::env::var_os("JOIN_SPIKE_PROXD").expect(
        "JOIN_SPIKE_PROXD is not set: point it at a proxd built from this tree \
         (spikes/join-ceremony/README.md). This run does not skip.",
    )
}

/// Make a private directory (0700): proxd judges its state and runtime dirs.
pub fn private_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).expect("chmod");
    dir
}

/// Start proxd on `state` (already holding whatever the case placed there).
/// `extra_env` adds variables after the environment is cleared.
pub fn spawn_proxd(state: tempfile::TempDir, extra_env: &[(&str, &str)]) -> Proxd {
    let runtime = private_dir();
    let home = private_dir();
    let log = state.path().join("proxd.log");
    let log_file = std::fs::File::create(&log).expect("log file");
    let mut cmd = tokio::process::Command::new(proxd_path());
    cmd.arg("--state-dir")
        .arg(state.path())
        .arg("--log-level")
        .arg("info,mesh=debug")
        .arg("--backend")
        .arg("memory")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .env("NO_COLOR", "1")
        .env("TMPDIR", runtime.path())
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env("HOME", home.path());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(
            log_file.try_clone().expect("dup"),
        ))
        .stderr(std::process::Stdio::from(log_file))
        .kill_on_drop(true)
        .spawn()
        .expect("spawn proxd");
    Proxd {
        child,
        state: state.path().to_path_buf(),
        log,
        _dirs: vec![state, runtime, home],
    }
}

impl Proxd {
    pub fn printed(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// Wait until the log contains `needle` or the process exits.
    /// Returns Ok(true) on the needle, Ok(false) on exit.
    pub async fn wait_for(&mut self, needle: &str, within: Duration) -> anyhow::Result<bool> {
        let deadline = std::time::Instant::now() + within;
        loop {
            if self.printed().contains(needle) {
                return Ok(true);
            }
            if self.child.try_wait()?.is_some() {
                return Ok(self.printed().contains(needle));
            }
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "neither `{needle}` nor an exit within {within:?}:\n{}",
                self.printed()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Wait for the process to exit; its status.
    pub async fn wait_exit(
        &mut self,
        within: Duration,
    ) -> anyhow::Result<std::process::ExitStatus> {
        Ok(tokio::time::timeout(within, self.child.wait()).await??)
    }

    /// Stop it (SIGKILL; it is a throwaway) and reap it.
    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }

    /// The mesh UDP socket's port, read from the process table.
    pub fn udp_port(&self) -> anyhow::Result<u16> {
        let pid = self.child.id().ok_or_else(|| anyhow::anyhow!("exited"))?;
        let out = std::process::Command::new("/usr/sbin/lsof")
            .args(["-a", "-nP", "-iUDP", "-Fn", "-p", &pid.to_string()])
            .output()?;
        let listing = String::from_utf8_lossy(&out.stdout);
        listing
            .lines()
            .filter_map(|l| l.strip_prefix("n*:"))
            .find_map(|p| p.parse::<u16>().ok())
            .ok_or_else(|| anyhow::anyhow!("no wildcard UDP socket for pid {pid}:\n{listing}"))
    }
}

/// The `[mesh]` table every proxd arm here starts from: dev policy, no relay,
/// no LAN discovery. Cases append keys.
pub const MESH_BASE: &str =
    "[mesh]\nverifier_policy = \"allow-dev-software\"\nrelay_urls = []\nlan_discovery = false\n";

pub mod hosted;

pub mod stub;
