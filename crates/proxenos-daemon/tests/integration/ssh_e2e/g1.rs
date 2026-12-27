// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/3.2 P3-17 + gortyn/3.3 P3-32a — the G1 rig, tier-parameterized:
//! an UNMODIFIED `git clone`/`push` from inside a `DnsAllowList` sandbox,
//! over the platform-injected ssh_config stanza, through the CONNECT proxy
//! under a recipe-declared `Ssh` destination, with every userauth signature
//! served by the daemon's SSH-agent broker (ADR 0037; PRD decision 9). ONE
//! body ([`run_g1`]) serves the three tiers; a [`Tier`] supplies the recipe,
//! the launch shape, the expected backend kind and the held-connection
//! instrument. The two Linux tests live here; the AVF twin is `g1_macos.rs`.
//!
//! The rig is a REAL `proxd` driven over its IPC (the daemon tier): a real
//! OpenSSH `sshd` on the host's non-loopback address (the egress proxy
//! refuses a loopback upstream, future/0158), a real `ssh-agent` holding the
//! one throwaway key, a registered (never seeded) recipe declaring `{<that
//! address>, Ssh, ports:[p], allow_private_addresses}` + `agent_brokering`,
//! and the launch's own sandbox. Every
//! assert is causal. Self-detecting, never opt-in on Linux:
//! `tools/fleet/remote-gate` forwards no env, so an opt-in knob would keep
//! the odin gate from ever running it; it prints a `skip:` line where the
//! kernel, the OpenSSH tools or the base image are missing, and the
//! Firecracker twin skips through the launch's `unavailable` on a host
//! without KVM or the embedded micro-VM guest, and fails instead under
//! `PROXENOS_REQUIRE_FIRECRACKER_TIER` (`common::defer_firecracker_tier`,
//! set on the self-hosted guests, which embed the guest).
//!
//! Three instrument choices, recorded (the S8 plan + its adversarial pass;
//! the 3.3 plan §P3-32a):
//!
//! - The upstream is a real `ssh-agent` behind a RECORDING relay the rig
//!   owns: proxd's `SSH_AUTH_SOCK` names the relay, which copies bytes
//!   verbatim both ways and records the message kinds proxd forwards, so
//!   "the upstream never saw the refused sign" is assertable at this tier.
//! - The revocation criterion holds a raw agent-protocol connection open
//!   across the IPC `RevokeCapability`, with positive controls on both
//!   sides. On the container tier that connection is the rig's host-side
//!   raw client on the sandbox's OWN `agent.sock` path (same uid; the
//!   listener attributes by socket, never by peer credential — a documented
//!   posture). On a VM tier the socket has no host-side path (the guest
//!   relay bridges it to vsock 52007), so the connection is held from INSIDE
//!   the guest by a detached `node` holder (`g1_holder.js`) that rendezvous
//!   with the rig over the writable workspace share (`ready` / `go` /
//!   `result.json`); `exec_in` has no stdin and returns at exit, which is why
//!   the holder is a file handshake and not a driven stdin. The
//!   happens-before is pinned by the RECORDED kinds (12, 14 before `ready`;
//!   5 + EOF after `go`, on one connection), never by a timeout.
//! - The held-connection assertion is the one that pins PER-REQUEST
//!   revocation: hoisting the presence check to once-per-connection leaves
//!   the fresh in-sandbox `ssh-add -l` step green and turns only this one
//!   red. No in-image client can hold an agent connection across a pause
//!   (OpenSSH closes it after userauth), hence the raw clients.

#![cfg(unix)]

#[cfg(target_os = "linux")]
use super::baselines::{knob, stats};
use super::notice::print_last_rows;
#[cfg(target_os = "linux")]
use super::rig::G3_SIGNING_GRANT_ID;
use super::rig::{
    LiveSshd, PATIENCE, SNAPSHOT_POLL_SECS, TARGET, emit_evidence, free_port, keygen,
    signing_grant_set_bytes, snapshot_bytes_for, spawn_live_sshd_on, sshd_path, wait_grant_seq,
    wait_installed, which, write_config,
};
#[cfg(target_os = "linux")]
use crate::common::kernel_skip_reason;
use crate::common::primary_dialable_ipv4;
#[cfg(target_os = "linux")]
use crate::common::serial_guard;
use crate::common::{
    LiveDaemon, destroy_live_vms, find_cap, list_capabilities, network_connection_rows,
    no_internet_launch_recipe_proto, no_internet_vm_launch_recipe_proto, open_session,
    recipe_launch_or_skip, recipe_launch_workspace_share_or_skip, recipe_register, recipe_sh,
    revoke_capability, sandbox_destroy, sandbox_exec_when_ready, sandbox_get, state_tempdir,
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use base64::Engine as _;
use prost::Message as _;
use proxenos_audit::{AuditEntry, AuditLog, AuditQuery};
use proxenos_capabilities::{
    AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol, network_policy_to_proto,
};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::recipes as recipes_proto;
use proxenos_proto::sandbox as sbx;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
#[cfg(target_os = "linux")]
use proxenos_ssh_agent_broker::framing::FrameDecoder;
use proxenos_ssh_agent_broker::framing::{Frame, FrameDecoder as RelayFrameDecoder, encode_frame};
use proxenos_ssh_agent_broker::generators::{SshsigSpec, encode_sign_request};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{UnixListener, UnixStream};

/// The ssh-agent protocol's message types the rig speaks (RFC draft
/// `ssh-agent`): the two requests and their replies, plus FAILURE.
const SSH_AGENT_FAILURE: u8 = 5;
const SSH_AGENTC_REQUEST_IDENTITIES: u8 = 11;
const SSH_AGENT_IDENTITIES_ANSWER: u8 = 12;
const SSH_AGENTC_SIGN_REQUEST: u8 = 13;
const SSH_AGENT_SIGN_RESPONSE: u8 = 14;

/// The in-guest holder (the VM tiers' held-connection instrument), shipped
/// into the sandbox over the workspace share at step 4 — never baked into
/// an image.
const HOLDER_JS: &str = include_str!("g1_holder.js");
/// The rendezvous directory: a subdirectory of the workspace role's share,
/// so the SAME guest path serves virtio-fs (AVF) and 9p (Firecracker).
const HOLDER_GUEST_DIR: &str = "/workspace/g1-holder";
const HOLDER_HOST_SUBDIR: &str = "g1-holder";
/// Extra timed SSHSIG round trips the in-guest holder records before
/// `ready` — an OBSERVATION of the relay + vsock hop (µs per signature),
/// never a criterion (G3 stays a container-tier proposal until 3.4).
const HOLDER_G3_SAMPLES: usize = 10;

/// The sandbox tier a G1 run boots. Decides the registered recipe's kind,
/// the launch's mount shape, the backend kind the launch must answer, and
/// which held-connection instrument step 4 uses. The vocabulary is shared
/// and each platform constructs only its own tiers (Linux the container +
/// Firecracker ones, macOS the AVF one), so one variant is always unbuilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) enum Tier {
    /// youki (Linux): two host dirs; the host-side raw client on the
    /// sandbox's own `agent.sock`.
    Container,
    /// Firecracker (Linux): `NativeVm` kind, the workspace role as a 9p
    /// share and the harness role as guest tmpfs (the byzantion/9.6 launch
    /// shape); the in-guest holder.
    Firecracker,
    /// AVF (macOS): two host dirs as virtio-fs shares; the in-guest holder.
    Avf,
}

impl Tier {
    pub(super) fn expected_kind(self) -> &'static str {
        match self {
            Tier::Container => "native_linux",
            Tier::Firecracker => "native_linux_vm",
            Tier::Avf => "native_macos_vm",
        }
    }

    fn recipe(self, name: &str) -> recipes_proto::HarnessRecipeProto {
        match self {
            Tier::Firecracker => no_internet_vm_launch_recipe_proto(name),
            Tier::Container | Tier::Avf => no_internet_launch_recipe_proto(name),
        }
    }

    async fn launch(
        self,
        d: &mut LiveDaemon,
        cap: &str,
        recipe_id: &str,
        project: &Path,
        work: &Path,
        test_name: &str,
    ) -> Result<Option<proto::LaunchRecipeResponse>> {
        match self {
            Tier::Firecracker => {
                recipe_launch_workspace_share_or_skip(d, cap, recipe_id, project, test_name).await
            }
            Tier::Container | Tier::Avf => {
                recipe_launch_or_skip(d, cap, recipe_id, project, work, test_name).await
            }
        }
    }

    /// The evidence file the collection runners pick up
    /// (`PROXENOS_SPIKE_EVIDENCE_DIR`); the container name is the M3.2
    /// contract and stays.
    fn evidence_file(self) -> &'static str {
        match self {
            Tier::Container => "g1.json",
            Tier::Firecracker => "g1-firecracker.json",
            Tier::Avf => "g1-avf.json",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Tier::Container => "container",
            Tier::Firecracker => "firecracker",
            Tier::Avf => "avf",
        }
    }
}

/// The daemon's name for the launch-pre-issued presence capability.
fn presence_label(recipe_name: &str) -> String {
    format!("recipe_launch.{recipe_name}.agent_brokering")
}

/// `Some(reason)` unless the OpenSSH tools + git resolve on the HOST and
/// `ssh-keygen` can write here — the tier-independent half of the skip.
/// The base image / the embedded guest is probed by the launch itself
/// (`recipe_launch_or_skip` and its share-only twin), the `sandbox_create`
/// skip contract.
///
/// Where `PROXENOS_REQUIRE_SSH_TOOLS` is set (ci.yml's `linux` job, on both
/// runner kinds) a host that cannot stand the rig up FAILS here instead:
/// every caller (the G1, notice and probe tests here and the macOS twin)
/// skips through this one function, so none can skip past the gate.
#[track_caller]
pub(super) fn host_tools_skip_reason() -> Option<String> {
    let reason = host_tools_unavailable()?;
    assert!(
        std::env::var_os("PROXENOS_REQUIRE_SSH_TOOLS").is_none(),
        "PROXENOS_REQUIRE_SSH_TOOLS is set, but this host cannot stand up the OpenSSH rig: \
         {reason}"
    );
    Some(reason)
}

fn host_tools_unavailable() -> Option<String> {
    for tool in ["ssh", "ssh-keygen", "ssh-agent", "ssh-add", "git"] {
        if which(tool).is_none() {
            return Some(format!("{tool} not on PATH"));
        }
    }
    if sshd_path().is_none() {
        return Some(
            "sshd not found (/usr/sbin, /usr/local/sbin, /opt/homebrew/sbin, PATH)".into(),
        );
    }
    // The tools being on PATH is not the same as their working here: a host
    // whose MAC policy confines `ssh-keygen` can leave it unable to write a
    // key into the test's own tempdir ("Saving key ... failed: Permission
    // denied"; a self-hosted CI runner, CI run 34210798953, until its runner
    // context changed on 2026-10-10). That is a host limitation, not a door
    // defect, so it is probed the way the kernel features are: a developer
    // host self-skips with the reason, and CI fails through the gate above.
    match tempfile::tempdir() {
        Ok(dir) => {
            if let Err(e) = keygen(&dir.path().join("probe")) {
                return Some(format!(
                    "ssh-keygen cannot generate a key under {}: {e:#}",
                    dir.path().display()
                ));
            }
        }
        Err(e) => return Some(format!("no tempdir for the rig: {e}")),
    }
    None
}

/// The container tier's skip: rootless youki's kernel features AND the
/// host tools.
#[cfg(target_os = "linux")]
pub(super) fn g1_skip_reason() -> Option<String> {
    if let Some(reason) = kernel_skip_reason() {
        return Some(reason.to_owned());
    }
    host_tools_skip_reason()
}

/// One host-side `git` invocation with the config hygiene the agent door's
/// own real-client test uses (no system/global config, no inherited repo).
fn git_host(args: &[&str], cwd: &Path) -> Result<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("git {args:?}"))?;
    ensure!(
        output.status.success(),
        "git {args:?} failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// What the recording relay saw on the client→upstream direction. `Accepted`
/// fires once per connection opened on the relay's own socket — the only
/// evidence a caller has that a client reached the operator's agent AT ALL,
/// which is what gortyn/4.4's probe 2 asserts the absence of.
pub(super) enum RelayEvent<'a> {
    /// A connection was accepted on the relay socket.
    Accepted,
    /// One complete client→upstream frame decoded.
    Frame(&'a Frame),
}

/// The relay's observer. A boxed `Fn` rather than a generic parameter: the
/// two callers want different records (kinds only; kinds + the sign-request
/// key blob) and neither wants to infect `G1Rig` with a type parameter.
pub(super) type RelayRecorder = Arc<dyn Fn(RelayEvent<'_>) + Send + Sync>;

/// The recording relay: every connection a client opens on `listener` is
/// forwarded byte-for-byte to the real agent at `agent`, and every accept
/// plus every decoded client→upstream frame is handed to `record` (the
/// daemon's own in-process fake records the same kinds). Decoding stops
/// silently on a framing fault so the bytes still flow — the rig's positive
/// controls catch a mis-framing loudly.
pub(super) async fn run_recording_relay(
    listener: UnixListener,
    agent: PathBuf,
    record: RelayRecorder,
) {
    loop {
        let Ok((client, _)) = listener.accept().await else {
            break;
        };
        record(RelayEvent::Accepted);
        let agent = agent.clone();
        let record = record.clone();
        tokio::spawn(async move {
            let Ok(upstream) = UnixStream::connect(&agent).await else {
                return;
            };
            let (mut client_read, mut client_write) = client.into_split();
            let (mut upstream_read, mut upstream_write) = upstream.into_split();
            let to_upstream = async move {
                let mut decoder = RelayFrameDecoder::new();
                let mut decoding = true;
                let mut buf = [0u8; 4096];
                loop {
                    let n = match client_read.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    if decoding {
                        match decoder.push(&buf[..n]) {
                            Ok(()) => loop {
                                match decoder.next_frame() {
                                    Ok(Some(frame)) => record(RelayEvent::Frame(&frame)),
                                    Ok(None) => break,
                                    Err(_) => {
                                        decoding = false;
                                        break;
                                    }
                                }
                            },
                            Err(_) => decoding = false,
                        }
                    }
                    if upstream_write.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                let _ = upstream_write.shutdown().await;
            };
            let to_client = async move {
                let _ = tokio::io::copy(&mut upstream_read, &mut client_write).await;
                let _ = client_write.shutdown().await;
            };
            tokio::join!(to_upstream, to_client);
        });
    }
}

/// A raw ssh-agent-protocol client over one Unix connection — the
/// container tier's "existing agent connection", and the G3 timing probe.
#[cfg(target_os = "linux")]
pub(super) struct AgentClient {
    stream: UnixStream,
    decoder: FrameDecoder,
}

#[cfg(target_os = "linux")]
impl AgentClient {
    pub(super) async fn connect(path: &Path) -> Result<Self> {
        let stream = UnixStream::connect(path)
            .await
            .with_context(|| format!("connect {}", path.display()))?;
        Ok(Self {
            stream,
            decoder: FrameDecoder::new(),
        })
    }

    /// Write one request frame and read the one reply frame it earns.
    pub(super) async fn exchange(&mut self, request: &[u8]) -> Result<Frame> {
        tokio::time::timeout(PATIENCE, async {
            self.stream.write_all(request).await?;
            let mut buf = [0u8; 4096];
            loop {
                if let Some(frame) = self
                    .decoder
                    .next_frame()
                    .map_err(|e| anyhow!("agent reply framing: {e:?}"))?
                {
                    return Ok(frame);
                }
                let n = self.stream.read(&mut buf).await?;
                ensure!(n > 0, "the agent socket closed before a reply");
                self.decoder
                    .push(&buf[..n])
                    .map_err(|e| anyhow!("agent reply framing: {e:?}"))?;
            }
        })
        .await
        .context("agent reply timeout")?
    }

    /// The peer closed (0 bytes) — the broker's post-refusal drop.
    pub(super) async fn read_eof(&mut self) -> Result<bool> {
        let mut buf = [0u8; 64];
        let n = tokio::time::timeout(PATIENCE, self.stream.read(&mut buf))
            .await
            .context("waiting for the agent socket to close")??;
        Ok(n == 0)
    }
}

#[cfg(target_os = "linux")]
pub(super) fn identities_request() -> Vec<u8> {
    vec![0, 0, 0, 1, SSH_AGENTC_REQUEST_IDENTITIES]
}

/// A `SIGN_REQUEST` frame over an SSHSIG blob in the `git` namespace — the
/// signature Git asks for on a signed commit, served under any posture the
/// rig runs at (`off`: advisory, no grant needed).
pub(super) fn git_sshsig_sign_request(key_blob: &[u8]) -> Vec<u8> {
    let data = SshsigSpec {
        namespace: "git".into(),
        sha512: false,
        digest: vec![0x47; 32],
    }
    .encode()
    .bytes;
    encode_frame(
        SSH_AGENTC_SIGN_REQUEST,
        &encode_sign_request(key_blob, &data, 0).bytes,
    )
    .expect("a well-formed sign request frames")
}

/// One in-sandbox command's outcome, decoded.
pub(super) struct Exec {
    pub(super) exit: i32,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

impl Exec {
    fn from_report(report: sbx::ExecutionReportProto) -> Self {
        Self {
            exit: if report.has_exit_code {
                report.exit_code
            } else {
                -1
            },
            stdout: String::from_utf8_lossy(&report.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&report.stderr).into_owned(),
        }
    }
}

/// The booted rig: sshd + agent + relay + bare repo on the host, one real
/// `proxd` with the operator-side fixtures in ITS env, and the launched
/// sandbox with its plumbing written (container) or delivered (VM) by the
/// backend.
/// The daemon's grant-plane posture a G1 run boots (gortyn/3.4). `Off` is
/// the M3.2/M3.3 shape: no `[mesh]` table, so no verdict (the container
/// arm's `config.toml` carries only the T7f `[sandbox]` opt-in). `On`
/// arms the daemon as a one-seat dev-software mesh member (`[mesh]` +
/// `[grants] enforce = "on"`) with a seq-1 set covering the
/// rig key for `sshsig`/`git` only — the armed G3 leg, where every served
/// signature is a verdict the plane computed and honoured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) enum Posture {
    Off,
    On,
}

impl Posture {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
        }
    }
}

pub(super) struct G1Rig {
    pub(super) tier: Tier,
    /// The posture the daemon booted at (`Posture::label` is the audit
    /// row's `posture` field); read by the Linux-only G3 leg.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) posture: Posture,
    pub(super) daemon: LiveDaemon,
    pub(super) launch: proto::LaunchRecipeResponse,
    pub(super) sshd: LiveSshd,
    /// The address the sshd listens on and the recipe declares: this host's
    /// non-loopback IPv4, as text.
    pub(super) host: String,
    /// The sshd login user — the test process's own account (sshd runs
    /// unprivileged and authenticates only its own uid).
    pub(super) user: String,
    pub(super) bare_repo: PathBuf,
    /// The rig's recording relay in front of the real `ssh-agent` — what
    /// proxd's `SSH_AUTH_SOCK` names, and G3's direct leg (Linux only).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) upstream_socket: PathBuf,
    /// Message kinds proxd forwarded upstream, in order.
    pub(super) seen: Arc<Mutex<Vec<u8>>>,
    pub(super) key_blob: Vec<u8>,
    pub(super) key_fingerprint: Fingerprint,
    pub(super) host_key_fingerprint: Fingerprint,
    pub(super) presence_capability: String,
    pub(super) recipe_content_hash: String,
    pub(super) policy: serde_json::Value,
    /// The workspace role's host directory — `/workspace` in the guest on
    /// every tier; the VM tiers' rendezvous rides it.
    pub(super) project: TempDir,
    _dir: TempDir,
    _work: TempDir,
    _agent: tokio::process::Child,
    _relay: tokio::task::JoinHandle<()>,
}

impl G1Rig {
    /// `Ok(None)` = the launch self-skipped (no base image / no youki / no
    /// embedded micro-VM guest here); the reason is printed by the launch
    /// helper.
    pub(super) async fn boot(
        recipe_name: &str,
        tier: Tier,
        test_name: &str,
        posture: Posture,
    ) -> Result<Option<Self>> {
        let dir = TempDir::new().context("rig tempdir")?;
        let user = std::env::var("USER").context("USER is unset")?;

        // The destination: a real sshd on this host's non-loopback address
        // (future/0158: the egress proxy refuses a loopback upstream); its
        // host key is the operator-side trust the daemon will derive from.
        let Some(lan) = primary_dialable_ipv4() else {
            assert!(
                std::env::var_os("PROXENOS_REQUIRE_SSH_TOOLS").is_none(),
                "PROXENOS_REQUIRE_SSH_TOOLS is set, but this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only) \
                 for the rig's sshd"
            );
            eprintln!(
                "skip: {test_name}: this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only) for the rig's sshd"
            );
            return Ok(None);
        };
        let host = lan.to_string();
        let sshd = spawn_live_sshd_on(dir.path(), "", lan).await?;
        let host_key_blob = pub_line_blob(&sshd.host_key_pub_contents)?;
        let host_key_fingerprint = Fingerprint::of_blob(&host_key_blob);

        // The operator's agent: a real ssh-agent holding ONE throwaway key,
        // the private file deleted once loaded so nothing but the agent can
        // ever produce its signatures (the agent door's real-client test).
        let agent_key = dir.path().join("agentkey");
        keygen(&agent_key)?;
        let agent_socket = dir.path().join("agent.sock");
        let agent = tokio::process::Command::new("ssh-agent")
            .arg("-D")
            .arg("-a")
            .arg(&agent_socket)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("spawn ssh-agent")?;
        wait_for_path(&agent_socket, Duration::from_secs(5)).await?;
        let added = std::process::Command::new("ssh-add")
            .arg(&agent_key)
            .env("SSH_AUTH_SOCK", &agent_socket)
            .stdin(Stdio::null())
            .output()
            .context("ssh-add")?;
        ensure!(
            added.status.success(),
            "ssh-add: {}",
            String::from_utf8_lossy(&added.stderr)
        );
        std::fs::remove_file(&agent_key)?;
        let public = std::fs::read_to_string(dir.path().join("agentkey.pub"))?;
        let key_blob = pub_line_blob(&public)?;
        let key_fingerprint = Fingerprint::of_blob(&key_blob);

        // The sshd authorizes the agent key beside the (unused) client key
        // spawn_live_sshd generated; sshd re-reads the file per attempt.
        {
            use std::io::Write as _;
            let mut authorized = std::fs::OpenOptions::new()
                .append(true)
                .open(dir.path().join("authorized_keys"))?;
            authorized.write_all(public.as_bytes())?;
        }

        // The recording relay proxd will dial as its upstream.
        let upstream_socket = dir.path().join("upstream.sock");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let listener = UnixListener::bind(&upstream_socket)
            .with_context(|| format!("bind {}", upstream_socket.display()))?;
        let recording = seen.clone();
        let relay = tokio::spawn(run_recording_relay(
            listener,
            agent_socket.clone(),
            Arc::new(move |event| {
                if let RelayEvent::Frame(frame) = event {
                    recording.lock().unwrap().push(frame.kind());
                }
            }),
        ));

        // The bare repo behind the sshd, seeded with one commit on `main`
        // so the clone materializes content and the push adds to it.
        let bare_repo = dir.path().join("repo.git");
        git_host(
            &[
                "-c",
                "init.defaultBranch=main",
                "init",
                "-q",
                "--bare",
                &bare_repo.to_string_lossy(),
            ],
            dir.path(),
        )?;
        let seed = dir.path().join("seed");
        std::fs::create_dir(&seed)?;
        git_host(&["-c", "init.defaultBranch=main", "init", "-q"], &seed)?;
        git_host(
            &[
                "-c",
                "user.name=g1 seed",
                "-c",
                "user.email=g1@example.invalid",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "seed",
            ],
            &seed,
        )?;
        git_host(
            &["push", "-q", &bare_repo.to_string_lossy(), "HEAD:main"],
            &seed,
        )?;

        // The operator's trust store, as the daemon reads it: a HOME whose
        // ~/.ssh/known_hosts vouches for the sshd under the bracket token
        // OpenSSH uses for a non-22 port. The line is sshd's own hostkey.pub,
        // never anything ssh_plumbing computed (a fixture computed by the
        // code under test does not discriminate).
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join(".ssh"))?;
        std::fs::write(
            home.join(".ssh").join("known_hosts"),
            format!(
                "[{host}]:{} {}\n",
                sshd.port,
                sshd.host_key_pub_contents.trim()
            ),
        )?;

        // The daemon, with the two operator-side facts in its env: HOME for
        // the known_hosts derivation, SSH_AUTH_SOCK for the broker's
        // upstream. At `Off` there is no [mesh] table, so no verdict (the
        // container arm's config.toml holds only the `[sandbox]` opt-in);
        // at `On` the state dir is prepared the way the two-proxd rig
        // prepares a seat (transport key → one-member snapshot → [mesh])
        // plus `[grants] enforce = "on"`, and the seq-1 signing set lands
        // AFTER the first session latches the plane's subject user.
        ensure!(
            upstream_socket.exists(),
            "the relay socket must exist before proxd starts, or the create's \
             `unavailable` would masquerade as a base-image self-skip"
        );
        let env = [
            ("HOME", home.to_string_lossy().into_owned()),
            (
                "SSH_AUTH_SOCK",
                upstream_socket.to_string_lossy().into_owned(),
            ),
        ];
        let env_refs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        // release-readiness T7f: the container tier is opt-in, so the
        // container arm's daemon carries the key; the VM arms never do.
        let opt_in = |dir: &Path| -> Result<()> {
            if tier == Tier::Container {
                crate::common::write_container_opt_in(dir)?;
            }
            Ok(())
        };
        let (mut daemon, root) = match posture {
            Posture::Off => {
                let (state_parent, state_dir) = state_tempdir().context("state dir")?;
                opt_in(state_dir.path())?;
                (
                    LiveDaemon::spawn_prepared((state_parent, state_dir), &env_refs).await?,
                    None,
                )
            }
            Posture::On => {
                let (state_parent, state_dir) = state_tempdir().context("armed state dir")?;
                let mesh_dir = state_dir.path().join("mesh");
                std::fs::create_dir_all(&mesh_dir)?;
                let endpoint =
                    proxenos_mesh::load_or_create_transport_key(&mesh_dir.join("transport.key"))?
                        .endpoint_id();
                let root = proxenos_mesh_cert::MeshRoot::generate();
                let root_pub = mesh_dir.join("root-pub.sec1");
                let snapshot = mesh_dir.join("snapshot.bin");
                std::fs::write(&root_pub, root.root_public_sec1())?;
                std::fs::write(&snapshot, snapshot_bytes_for(&root, &[(endpoint, TARGET)]))?;
                write_config(
                    state_dir.path(),
                    &format!(
                        "[mesh]\nroot_pub_path = {root_pub:?}\nsnapshot_path = {snapshot:?}\n\
                         snapshot_poll_secs = {SNAPSHOT_POLL_SECS}\n\
                         verifier_policy = \"allow-dev-software\"\nrelay_urls = []\n\
                         lan_discovery = false\n\n[grants]\nenforce = \"on\"\n"
                    ),
                )?;
                opt_in(state_dir.path())?;
                (
                    LiveDaemon::spawn_prepared((state_parent, state_dir), &env_refs).await?,
                    Some(root),
                )
            }
        };
        let open = open_session(&mut daemon).await?;
        ensure!(open.bindings[0].role_id == "owner");
        if let Some(root) = root {
            // The first session latched the subject; the seat must own its
            // uuid (tag 98) before a set naming it can authorize anything.
            wait_installed(&mut daemon, TARGET).await?;
            let grant_set_path = daemon.state_dir.path().join("mesh/grant-set.bin");
            let delivery_started = std::time::Instant::now();
            std::fs::write(
                &grant_set_path,
                signing_grant_set_bytes(&root, &open.user_id, 1, key_fingerprint.as_str()),
            )?;
            wait_grant_seq(&mut daemon, 1, delivery_started).await?;
        }
        let caps = list_capabilities(&mut daemon, "session").await?;
        let recipe_cap = find_cap(&caps, "recipe_manage")?;

        // The recipe: the seeded brokered shape (mounts, HOME=/harness env,
        // the tier's kind) with ONLY the two declarations G1 names — an Ssh
        // destination and agent_brokering. Registered, never a seed edit
        // (harness_egress_policy_is_a_closed_setup_only_allowlist).
        let (policy, policy_proto) = ssh_policy(&host, sshd.port);
        let mut recipe = tier.recipe(recipe_name);
        recipe.network_policy = Some(policy_proto);
        recipe.agent_brokering = true;
        recipe.setup_command = None;
        let recipe_id = recipe_register(&mut daemon, &recipe_cap, recipe).await?;
        let project = TempDir::new()?;
        let work = TempDir::new()?;
        let Some(launch) = tier
            .launch(
                &mut daemon,
                &recipe_cap,
                &recipe_id,
                project.path(),
                work.path(),
                test_name,
            )
            .await?
        else {
            return Ok(None);
        };
        // A failure from here leaves the launched VM running, and its VMM
        // can outlive the daemon: destroy what is left before propagating.
        let checked: Result<(String, proto::SandboxSummary)> = async {
            ensure!(
                launch.kind == tier.expected_kind(),
                "{} tier: launched as {}",
                tier.label(),
                launch.kind
            );

            // The launch response carries no presence-capability id; the
            // daemon labels the pre-issued one by recipe name.
            let caps = list_capabilities(&mut daemon, "session").await?;
            let label = presence_label(recipe_name);
            let presence_capability = caps
                .capabilities
                .iter()
                .find(|c| c.grant_kind == "agent_brokering" && c.label == label)
                .map(|c| c.id.clone())
                .ok_or_else(|| anyhow!("no presence capability labelled {label}: {caps:?}"))?;
            let summary = sandbox_get(&mut daemon, &launch.sandbox_id).await?;
            ensure!(
                !summary.recipe_content_hash.is_empty(),
                "a launched sandbox carries its recipe hash (tag 13)"
            );
            Ok((presence_capability, summary))
        }
        .await;
        let (presence_capability, summary) = match checked {
            Ok(checked) => checked,
            Err(e) => {
                destroy_live_vms(&mut daemon).await;
                return Err(e);
            }
        };

        let policy_json = serde_json::json!({
            "allowed_destinations": policy
                .allowed_destinations
                .iter()
                .map(|d| serde_json::json!({
                    "host": format!("{:?}", d.host_pattern),
                    "ports": d.ports,
                    "protocols": d.protocols.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>(),
            "allow_http": policy.allow_http,
            "agent_brokering": true,
        });

        Ok(Some(Self {
            tier,
            posture,
            daemon,
            launch,
            sshd,
            host,
            user,
            bare_repo,
            upstream_socket,
            seen,
            key_blob,
            key_fingerprint,
            host_key_fingerprint,
            presence_capability,
            recipe_content_hash: summary.recipe_content_hash,
            policy: policy_json,
            project,
            _dir: dir,
            _work: work,
            _agent: agent,
            _relay: relay,
        }))
    }

    /// The sandbox's own agent socket, on the host side of the bind — the
    /// container tier only (a VM's socket lives on the guest tmpfs).
    #[cfg(target_os = "linux")]
    pub(super) fn sandbox_agent_socket(&self) -> PathBuf {
        self.daemon
            .state_dir
            .path()
            .join("sandbox-sockets")
            .join(&self.launch.sandbox_id)
            .join("agent.sock")
    }

    /// `/bin/sh -c <script>` inside the sandbox, as the harness would run it
    /// (its own env: HOME=/harness, SSH_AUTH_SOCK from the AgentSocket
    /// directive; nothing added).
    pub(super) async fn exec(&mut self, script: &str, wall_ms: u64) -> Result<Exec> {
        let report = sandbox_exec_when_ready(
            &mut self.daemon,
            &self.launch.sandbox_id,
            &recipe_sh(script, wall_ms),
            &self.launch.exec_capability_id,
        )
        .await?;
        Ok(Exec::from_report(report))
    }

    pub(super) fn seen_len(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    pub(super) fn ssh_url(&self) -> String {
        format!(
            "ssh://{}@{}:{}{}",
            self.user,
            self.host,
            self.sshd.port,
            self.bare_repo.display()
        )
    }
}

/// `{host, Ssh, ports:[port], allow_private_addresses}` as the Rust policy
/// and its proto — one source so the registered recipe and the evidence
/// agree. `host` is the rig's non-loopback address: private on a LAN host,
/// hence the opt-in (future/0158).
fn ssh_policy(
    host: &str,
    port: u16,
) -> (
    NetworkPolicy,
    proxenos_proto::capabilities::NetworkPolicyProto,
) {
    let policy = NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse(host).expect("an IPv4 literal parses"),
                vec![port],
                vec![Protocol::Ssh],
            )
            .expect("one Ssh destination")
            .with_private_addresses(true),
        ],
        false,
        false,
        None,
    )
    .expect("a one-destination policy");
    let proto = network_policy_to_proto(&policy);
    (policy, proto)
}

/// The key blob (base64 field two) of an OpenSSH public-key line.
pub(super) fn pub_line_blob(line: &str) -> Result<Vec<u8>> {
    let b64 = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow!("not a public-key line: {line:?}"))?;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .context("decode the key blob")
}

async fn wait_for_path(path: &Path, timeout: Duration) -> Result<()> {
    tokio::time::timeout(timeout, async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .with_context(|| format!("{} did not appear within {timeout:?}", path.display()))
}

/// `ssh -G` prints `keyword value` per line; the rig reads the five the
/// stanza sets.
fn ssh_g_value<'a>(output: &'a str, keyword: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let mut parts = line.splitn(2, ' ');
        (parts.next()? == keyword).then(|| parts.next().unwrap_or("").trim())
    })
}

/// A free loopback port the recipe never declared and the label macro
/// reads as `tcp` (not 22/80/443, not the declared one).
fn undeclared_port(declared: u16) -> Result<u16> {
    for _ in 0..64 {
        let q = free_port()?;
        if q != declared && ![22, 80, 443].contains(&q) {
            return Ok(q);
        }
    }
    bail!("could not find an undeclared free port")
}

pub(super) fn rows_of<'a>(
    entries: &'a [AuditEntry],
    kind: &str,
    sandbox_id: &str,
) -> impl Iterator<Item = &'a AuditEntry> + 'a {
    let sandbox_id = sandbox_id.to_owned();
    let kind = kind.to_owned();
    entries.iter().filter(move |e| {
        e.event_kind == kind
            && e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
    })
}

/// The held-connection instrument, opened BEFORE the revoke with its
/// positive controls done, finished AFTER it. The two arms record the same
/// four facts so the shared body asserts them once.
enum Held {
    /// The container tier: the rig's own raw client on the host side of
    /// the sandbox's `agent.sock`.
    #[cfg(target_os = "linux")]
    HostSide {
        client: AgentClient,
        /// The same bytes the positive control sent, replayed after the
        /// revoke (the in-guest holder keeps its own copy in `sign.bin`).
        sign: Vec<u8>,
        identities_kind: u8,
        sign_kind_before: u8,
    },
    /// The VM tiers: the detached in-guest `node` holder, past `ready`.
    InGuest { host_dir: PathBuf },
}

/// What the held connection saw: the kinds before the revoke, the kind
/// after, whether the broker then dropped it, plus the instrument's own
/// record (the holder's JSON on a VM tier) for the evidence file.
struct HeldOutcome {
    identities_kind: u8,
    sign_kind_before: u8,
    sign_kind_after: u8,
    eof: bool,
    instrument: serde_json::Value,
}

impl Held {
    async fn open(rig: &mut G1Rig, sign: &[u8]) -> Result<Self> {
        match rig.tier {
            #[cfg(target_os = "linux")]
            Tier::Container => {
                let socket = rig.sandbox_agent_socket();
                ensure!(socket.exists(), "{} exists", socket.display());
                let mut client = AgentClient::connect(&socket).await?;
                let ids = client.exchange(&identities_request()).await?;
                let served = client.exchange(sign).await?;
                Ok(Held::HostSide {
                    client,
                    sign: sign.to_vec(),
                    identities_kind: ids.kind(),
                    sign_kind_before: served.kind(),
                })
            }
            #[cfg(not(target_os = "linux"))]
            Tier::Container => bail!("the container tier is Linux-only"),
            Tier::Firecracker | Tier::Avf => {
                // The holder + the sign bytes cross INTO the guest over the
                // share; `ready` / `result.json` come back the same way.
                let host_dir = rig.project.path().join(HOLDER_HOST_SUBDIR);
                std::fs::create_dir_all(&host_dir)?;
                std::fs::write(host_dir.join("holder.js"), HOLDER_JS)?;
                std::fs::write(host_dir.join("sign.bin"), sign)?;
                // Detached: the exec returns once `sh` exits, which needs the
                // holder's stdio off the exec's pipes (the entrypoint waits for
                // pipe EOF); `setsid` keeps it clear of the exec's group.
                let started = rig
                    .exec(
                        &format!(
                            "cd {HOLDER_GUEST_DIR} && (setsid /usr/local/bin/node holder.js \
                             {HOLDER_GUEST_DIR} {HOLDER_G3_SAMPLES} </dev/null >holder.log 2>&1 &) \
                             && echo started"
                        ),
                        10_000,
                    )
                    .await?;
                ensure!(
                    started.exit == 0 && started.stdout.contains("started"),
                    "starting the in-guest holder: exit {}: {}{}",
                    started.exit,
                    started.stdout,
                    started.stderr
                );
                // `ready` means the positive controls are done and the
                // connection is being held; an early `result.json` means the
                // holder died first — surface its record + log, not a timeout.
                let ready = host_dir.join("ready");
                let result = host_dir.join("result.json");
                tokio::time::timeout(PATIENCE, async {
                    while !ready.exists() && !result.exists() {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await
                .with_context(|| {
                    format!(
                        "the in-guest holder published neither ready nor result.json within \
                         {PATIENCE:?}; holder.log: {}",
                        std::fs::read_to_string(host_dir.join("holder.log")).unwrap_or_default()
                    )
                })?;
                ensure!(
                    ready.exists(),
                    "the in-guest holder exited before ready: {}\nholder.log: {}",
                    std::fs::read_to_string(&result).unwrap_or_default(),
                    std::fs::read_to_string(host_dir.join("holder.log")).unwrap_or_default()
                );
                Ok(Held::InGuest { host_dir })
            }
        }
    }

    async fn finish(self) -> Result<HeldOutcome> {
        match self {
            #[cfg(target_os = "linux")]
            Held::HostSide {
                mut client,
                sign,
                identities_kind,
                sign_kind_before,
            } => {
                let refused = client.exchange(&sign).await?;
                let eof = client.read_eof().await?;
                drop(client);
                Ok(HeldOutcome {
                    identities_kind,
                    sign_kind_before,
                    sign_kind_after: refused.kind(),
                    eof,
                    instrument: serde_json::json!({
                        "kind": "host-side raw client on the sandbox's agent.sock",
                    }),
                })
            }
            Held::InGuest { host_dir } => {
                // `go` is published atomically too, so the holder never
                // reads a half-created marker.
                std::fs::write(host_dir.join(".go.tmp"), b"")?;
                std::fs::rename(host_dir.join(".go.tmp"), host_dir.join("go"))?;
                let result = host_dir.join("result.json");
                wait_for_path(&result, PATIENCE).await.map_err(|e| {
                    anyhow!(
                        "the in-guest holder published no result.json after go: {e:#}; holder.log: {}",
                        std::fs::read_to_string(host_dir.join("holder.log")).unwrap_or_default()
                    )
                })?;
                let record: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(&result)?)
                        .context("the holder's result.json")?;
                ensure!(
                    record["error"].is_null(),
                    "the in-guest holder failed: {record:#}\nholder.log: {}",
                    std::fs::read_to_string(host_dir.join("holder.log")).unwrap_or_default()
                );
                let kind = |field: &str| -> Result<u8> {
                    record[field]
                        .as_u64()
                        .and_then(|k| u8::try_from(k).ok())
                        .ok_or_else(|| anyhow!("holder record: {field} is not a kind: {record:#}"))
                };
                Ok(HeldOutcome {
                    identities_kind: kind("identities_kind")?,
                    sign_kind_before: kind("sign_kind_before")?,
                    sign_kind_after: kind("sign_kind_after")?,
                    eof: record["eof"] == serde_json::Value::Bool(true),
                    instrument: serde_json::json!({
                        "kind": "in-guest node holder over the workspace share",
                        "guest_dir": HOLDER_GUEST_DIR,
                        "g3_observation": record["g3_observation"],
                        "holder_log": std::fs::read_to_string(host_dir.join("holder.log")).unwrap_or_default(),
                    }),
                })
            }
        }
    }
}

/// G1 on one tier: clone + push through the door; an undeclared port
/// refused at the proxy; revocation on an EXISTING agent connection; the
/// broker's and the proxy's audit rows for all of it. `Ok(())` after a
/// printed skip when the launch's prerequisites are missing.
pub(super) async fn run_g1(tier: Tier, recipe_name: &str, test_name: &str) -> Result<()> {
    let Some(mut rig) = G1Rig::boot(recipe_name, tier, test_name, Posture::Off).await? else {
        return Ok(());
    };
    // A failure before the steps' own destroy leaves a Firecracker VM
    // running, and its VMM can outlive the daemon: destroy what is left
    // before propagating.
    let outcome = g1_steps(&mut rig, tier).await;
    if let Err(error) = &outcome {
        use std::io::Write as _;
        // First, as the rest can take a while: what failed. By `writeln!`, as
        // `eprintln!` panics when stderr cannot be written, and a panic here
        // would skip the destroy.
        let _ = writeln!(
            std::io::stderr(),
            "{test_name} failed, cleaning up: {error:#}"
        );
        destroy_live_vms(&mut rig.daemon).await;
        let sandbox_id = rig.launch.sandbox_id.clone();
        if let Err(e) = print_last_rows(&mut rig.daemon, &sandbox_id).await {
            eprintln!("no audit rows to show: {e:#}");
        }
    }
    outcome
}

/// [`run_g1`] once the rig is up.
async fn g1_steps(rig: &mut G1Rig, tier: Tier) -> Result<()> {
    let sandbox_id = rig.launch.sandbox_id.clone();
    let mut evidence = serde_json::Map::new();
    evidence.insert("tier".into(), tier.label().into());
    evidence.insert("launch_kind".into(), rig.launch.kind.clone().into());
    evidence.insert("sandbox_id".into(), sandbox_id.clone().into());
    evidence.insert("recipe_policy".into(), rig.policy.clone());
    evidence.insert(
        "recipe_content_hash".into(),
        rig.recipe_content_hash.clone().into(),
    );
    evidence.insert(
        "presence_capability".into(),
        rig.presence_capability.clone().into(),
    );
    evidence.insert(
        "agent_key_fingerprint".into(),
        rig.key_fingerprint.to_string().into(),
    );
    evidence.insert(
        "sshd_host_key_fingerprint".into(),
        rig.host_key_fingerprint.to_string().into(),
    );
    evidence.insert("sshd_port".into(), rig.sshd.port.into());

    // ---- 1. The plumbing, from inside: the FIRST loud assertion ---------
    // (an older image without the ssh_config.d drop-in, or a VM guest that
    // never received the SshClientFiles frame, fails here, not three steps
    // later).
    let version = rig.exec("ssh -V 2>&1", 10_000).await?;
    ensure!(version.exit == 0, "ssh -V: {}", version.stderr);
    let g = rig.exec(&format!("ssh -G {}", rig.host), 10_000).await?;
    ensure!(g.exit == 0, "ssh -G: {}", g.stderr);
    let expected = [
        (
            "proxycommand",
            "/usr/local/bin/proxenos-agent-entrypoint --egress-connect %h %p",
        ),
        ("identityagent", "/run/proxenos/agent.sock"),
        ("globalknownhostsfile", "/run/proxenos/known_hosts"),
        ("userknownhostsfile", "/dev/null"),
        ("stricthostkeychecking", "true"),
    ];
    let mut plumbing = serde_json::Map::new();
    for (keyword, want) in expected {
        let got = ssh_g_value(&g.stdout, keyword)
            .ok_or_else(|| anyhow!("ssh -G printed no {keyword}: {}", g.stdout))?;
        ensure!(got == want, "ssh -G {keyword}: got {got:?}, want {want:?}");
        plumbing.insert(keyword.into(), got.into());
    }
    evidence.insert("ssh_version".into(), version.stdout.trim().into());
    evidence.insert("ssh_g".into(), plumbing.into());

    // The identities path through the broker, as the harness sees it:
    // exactly the operator's one key. (Posture off: unfiltered.)
    let listed = rig.exec("ssh-add -l", 10_000).await?;
    ensure!(listed.exit == 0, "ssh-add -l: {}", listed.stderr);
    ensure!(
        listed.stdout.contains(rig.key_fingerprint.as_str()),
        "ssh-add -l inside must list the agent key {}: {}",
        rig.key_fingerprint,
        listed.stdout
    );
    ensure!(
        listed.stdout.lines().count() == 1,
        "exactly one identity: {}",
        listed.stdout
    );
    evidence.insert(
        "ssh_add_l_before".into(),
        serde_json::json!({ "exit": listed.exit, "stdout": listed.stdout.trim() }),
    );

    // ---- 2. Unmodified git clone → commit → push ------------------------
    let url = rig.ssh_url();
    let clone = rig
        .exec(&format!("git clone {url} /harness/repo 2>&1"), 60_000)
        .await?;
    ensure!(
        clone.exit == 0,
        "git clone {url} inside the sandbox: exit {}: {}\n--- sshd.log ---\n{}",
        clone.exit,
        clone.stdout,
        std::fs::read_to_string(&rig.sshd.log_path).unwrap_or_default()
    );
    let commit = rig
        .exec(
            "cd /harness/repo && git -c user.name='g1 rig' -c user.email=g1@example.invalid \
             commit -q --allow-empty -m 'g1 push through the brokered door' && git rev-parse HEAD",
            20_000,
        )
        .await?;
    ensure!(commit.exit == 0, "git commit: {}", commit.stderr);
    let pushed = commit.stdout.trim().to_owned();
    ensure!(pushed.len() == 40, "a commit hash: {pushed:?}");
    let push = rig
        .exec(
            "cd /harness/repo && git push -q origin HEAD:main 2>&1",
            60_000,
        )
        .await?;
    ensure!(
        push.exit == 0,
        "git push: exit {}: {}",
        push.exit,
        push.stdout
    );
    let bare_head = git_host(&["rev-parse", "refs/heads/main"], &rig.bare_repo)?;
    ensure!(
        bare_head == pushed,
        "the push landed in the bare repo: bare {bare_head} vs pushed {pushed}"
    );
    evidence.insert(
        "clone_push".into(),
        serde_json::json!({
            "url": url,
            "clone_exit": clone.exit,
            "clone_output": clone.stdout.trim(),
            "pushed_commit": pushed,
            "bare_head": bare_head,
            "push_exit": push.exit,
        }),
    );

    // ---- 3. An undeclared port is refused at the proxy ------------------
    let q = undeclared_port(rig.sshd.port)?;
    let refused = rig
        .exec(
            &format!(
                "ssh -p {q} -o BatchMode=yes -o ConnectTimeout=10 {}@{} true 2>&1",
                rig.user, rig.host
            ),
            30_000,
        )
        .await?;
    ensure!(
        refused.exit == 255,
        "ssh to the undeclared port {q} must fail with 255: exit {}: {}",
        refused.exit,
        refused.stdout
    );
    let helper_line = format!("CONNECT {}:{q} refused: HTTP/1.1 403", rig.host);
    ensure!(
        refused.stdout.contains(&helper_line),
        "ssh's stderr carries the ProxyCommand's one line ({helper_line:?}): {}",
        refused.stdout
    );
    evidence.insert(
        "refusal".into(),
        serde_json::json!({
            "port": q,
            "exit": refused.exit,
            "output": refused.stdout.trim(),
            "helper_line_present": true,
            "ssh_proxy_status_line_present": refused.stdout.contains("proxy command exited with status 255"),
        }),
    );

    // ---- 4. Revocation on an EXISTING agent connection ------------------
    let sign = git_sshsig_sign_request(&rig.key_blob);
    let held = Held::open(rig, &sign).await?;
    let seen_before = rig.seen_len();
    ensure!(
        rig.seen.lock().unwrap().last() == Some(&SSH_AGENTC_SIGN_REQUEST),
        "the upstream saw the served sign"
    );

    let revoked =
        revoke_capability(&mut rig.daemon, &rig.presence_capability, "g1 revocation").await?;
    ensure!(
        revoked.cascade_count == 1,
        "the presence capability is issued parentless: cascade {}",
        revoked.cascade_count
    );

    let outcome = held.finish().await?;
    ensure!(
        outcome.identities_kind == SSH_AGENT_IDENTITIES_ANSWER,
        "REQUEST_IDENTITIES before the revoke: kind {}",
        outcome.identities_kind
    );
    ensure!(
        outcome.sign_kind_before == SSH_AGENT_SIGN_RESPONSE,
        "the positive control: the SAME sign bytes are served before the revoke: kind {}",
        outcome.sign_kind_before
    );
    ensure!(
        outcome.sign_kind_after == SSH_AGENT_FAILURE,
        "the identical sign after the revoke answers FAILURE: kind {}",
        outcome.sign_kind_after
    );
    ensure!(outcome.eof, "the broker drops the held connection");
    ensure!(
        rig.seen_len() == seen_before,
        "the upstream never saw the refused sign: {} → {}",
        seen_before,
        rig.seen_len()
    );
    let summary = sandbox_get(&mut rig.daemon, &sandbox_id).await?;
    ensure!(
        summary.terminated_at.is_empty(),
        "revoking the presence capability tears no sandbox down: {summary:?}"
    );

    // The in-sandbox half: a FRESH connection from the real client is
    // refused too. (Non-zero alone proves nothing — `ssh-add -l` exits 1
    // on an empty list — so the audit row below is the assertion.)
    let listed_after = rig.exec("ssh-add -l 2>&1", 10_000).await?;
    ensure!(
        listed_after.exit != 0,
        "ssh-add -l after the revoke must fail: {}",
        listed_after.stdout
    );
    evidence.insert(
        "revocation".into(),
        serde_json::json!({
            "held_identities_kind": outcome.identities_kind,
            "held_sign_kind_before": outcome.sign_kind_before,
            "cascade_count": revoked.cascade_count,
            "held_sign_kind_after": outcome.sign_kind_after,
            "held_connection_eof": outcome.eof,
            "upstream_kinds_seen_before": seen_before,
            "upstream_kinds_seen_after": rig.seen_len(),
            "sandbox_still_active": true,
            "ssh_add_l_after": { "exit": listed_after.exit, "output": listed_after.stdout.trim() },
            "holder": outcome.instrument,
        }),
    );

    // ---- 5. Teardown + the audit trail -----------------------------------
    sandbox_destroy(
        &mut rig.daemon,
        &sandbox_id,
        &rig.launch.lifecycle_capability_id,
    )
    .await?;
    let (store, audit) = rig.daemon.shutdown_and_open_audit().await?;
    ensure!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;

    // The broker's rows for THIS sandbox.
    let agent_rows: Vec<audit_proto::AgentRequestPayload> =
        rows_of(&entries, "agent.request", &sandbox_id)
            .filter_map(|e| audit_proto::AgentRequestPayload::decode(&e.payload[..]).ok())
            .collect();
    let served_userauth: Vec<_> = agent_rows
        .iter()
        .filter(|r| {
            r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST)
                && r.sign_kind == "userauth"
                && r.outcome == "served"
        })
        .collect();
    ensure!(
        served_userauth.len() >= 2,
        "clone + push = at least two served userauth signatures: {agent_rows:?}"
    );
    for row in &served_userauth {
        ensure!(
            row.key_fingerprint == rig.key_fingerprint.as_str(),
            "{row:?}"
        );
        ensure!(
            row.presence_capability == rig.presence_capability,
            "{row:?}"
        );
        ensure!(
            row.destination_fingerprint == rig.host_key_fingerprint.as_str(),
            "the signature was bound to the sshd's host key: {row:?}"
        );
        ensure!(row.client_capability == "destination_bound", "{row:?}");
        ensure!(!row.bound_by.is_empty(), "{row:?}");
        ensure!(row.posture == "off", "{row:?}");
    }
    let denied: Vec<_> = agent_rows
        .iter()
        .filter(|r| r.reason == "capability_denied")
        .collect();
    let (held_index, held_row) = agent_rows
        .iter()
        .enumerate()
        .find(|(_, r)| {
            r.reason == "capability_denied" && r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST)
        })
        .ok_or_else(|| anyhow!("the held connection's refused sign row: {denied:?}"))?;
    ensure!(held_row.outcome == "refused", "{held_row:?}");
    ensure!(held_row.posture == "off", "{held_row:?}");
    ensure!(
        held_row.presence_capability == rig.presence_capability,
        "{held_row:?}"
    );
    // A fresh connection's first sign also earns FAILURE + EOF. The
    // audit must join this refusal to the holder's earlier positive controls.
    ensure!(!held_row.connection_id.is_empty(), "{held_row:?}");
    let before = &agent_rows[..held_index];
    let same_held = |r: &audit_proto::AgentRequestPayload| {
        r.connection_id == held_row.connection_id
            && r.presence_capability == rig.presence_capability
            && r.posture == "off"
            && r.outcome == "served"
    };
    let identities_index = before
        .iter()
        .position(|r| same_held(r) && r.message_type == u32::from(SSH_AGENTC_REQUEST_IDENTITIES))
        .ok_or_else(|| {
            anyhow!(
                "the held connection has no served identities before its refusal: {agent_rows:?}"
            )
        })?;
    ensure!(
        before.iter().enumerate().any(|(i, r)| {
            i > identities_index
                && same_held(r)
                && r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST)
                && r.sign_kind == "sshsig"
                && r.namespace == "git"
                && r.key_fingerprint == rig.key_fingerprint.as_str()
        }),
        "the held connection has no served git SSHSIG after its identities and before its refusal: {agent_rows:?}"
    );
    let fresh_row = denied
        .iter()
        .find(|r| {
            r.message_type == u32::from(SSH_AGENTC_REQUEST_IDENTITIES)
                && r.connection_id != held_row.connection_id
        })
        .ok_or_else(|| anyhow!("ssh-add -l's fresh-connection refusal row: {denied:?}"))?;
    ensure!(
        fresh_row.presence_capability == rig.presence_capability,
        "{fresh_row:?}"
    );
    let closed: Vec<audit_proto::AgentConnectionClosedPayload> =
        rows_of(&entries, "agent.connection_closed", &sandbox_id)
            .filter_map(|e| audit_proto::AgentConnectionClosedPayload::decode(&e.payload[..]).ok())
            .collect();
    let held_closed = closed
        .iter()
        .find(|c| c.connection_id == held_row.connection_id)
        .ok_or_else(|| anyhow!("the held connection's close row: {closed:?}"))?;
    ensure!(
        held_closed.reason == "capability_denied",
        "the held connection closed for the revoke, not teardown: {held_closed:?}"
    );
    let engine_denials: Vec<audit_proto::CapabilityDeniedPayload> = entries
        .iter()
        .filter(|e| e.event_kind == "capability.denied")
        .filter_map(|e| audit_proto::CapabilityDeniedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.capability_id == rig.presence_capability)
        .collect();
    ensure!(
        engine_denials
            .iter()
            .any(|p| p.reason == "revoked" && p.calling_sandbox == sandbox_id),
        "the engine's own verdict names the revoked presence capability for this sandbox: \
         {engine_denials:?}"
    );

    // The proxy's rows: every CONNECT to the declared port admitted AS ssh;
    // the undeclared one refused, labelled by the scheme-default macro.
    let attempted: Vec<audit_proto::NetworkConnectionAttemptedPayload> =
        rows_of(&entries, "network.connection_attempted", &sandbox_id)
            .filter_map(|e| {
                audit_proto::NetworkConnectionAttemptedPayload::decode(&e.payload[..]).ok()
            })
            .collect();
    let allowed: Vec<audit_proto::NetworkConnectionAllowedPayload> =
        rows_of(&entries, "network.connection_allowed", &sandbox_id)
            .filter_map(|e| {
                audit_proto::NetworkConnectionAllowedPayload::decode(&e.payload[..]).ok()
            })
            .collect();
    let denied_net: Vec<audit_proto::NetworkConnectionDeniedPayload> =
        rows_of(&entries, "network.connection_denied", &sandbox_id)
            .filter_map(|e| {
                audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok()
            })
            .collect();
    let declared: Vec<_> = attempted
        .iter()
        .filter(|a| a.destination_port == u32::from(rig.sshd.port))
        .collect();
    ensure!(declared.len() >= 2, "clone + push CONNECTs: {attempted:?}");
    for a in &declared {
        ensure!(a.destination_host == rig.host, "{a:?}");
        ensure!(a.protocol == "ssh", "the label is the declaration: {a:?}");
        ensure!(
            allowed.iter().any(|al| al.event_id == a.event_id),
            "admitted: {a:?}"
        );
    }
    let undeclared: Vec<_> = attempted
        .iter()
        .filter(|a| a.destination_port == u32::from(q))
        .collect();
    ensure!(undeclared.len() == 1, "one refused CONNECT: {attempted:?}");
    ensure!(
        undeclared[0].protocol == "tcp",
        "a refused non-22/80/443 port carries the macro label tcp: {:?}",
        undeclared[0]
    );
    ensure!(denied_net.len() == 1, "{denied_net:?}");
    ensure!(
        denied_net[0].denial_reason == "destination_not_in_policy",
        "{denied_net:?}"
    );
    ensure!(denied_net[0].event_id == undeclared[0].event_id);
    let mirror = network_connection_rows(store.pool(), &sandbox_id).await?;
    let mirror_allowed = mirror.iter().filter(|r| r.0 == "allowed").count();
    let mirror_denied: Vec<_> = mirror.iter().filter(|r| r.0 == "denied").collect();
    ensure!(mirror_allowed >= 2, "{mirror:?}");
    ensure!(
        mirror_denied.len() == 1
            && mirror_denied[0].1.as_deref() == Some("destination_not_in_policy"),
        "{mirror:?}"
    );

    evidence.insert(
        "audit".into(),
        serde_json::json!({
            "agent_served_userauth": served_userauth.len(),
            "agent_rows": agent_rows.iter().map(|r| serde_json::json!({
                "message_type": r.message_type,
                "outcome": r.outcome,
                "reason": r.reason,
                "sign_kind": r.sign_kind,
                "namespace": r.namespace,
                "key_fingerprint": r.key_fingerprint,
                "destination_fingerprint": r.destination_fingerprint,
                "bound_by": r.bound_by,
                "client_capability": r.client_capability,
                "posture": r.posture,
                "presence_capability": r.presence_capability,
                "connection_id": r.connection_id,
            })).collect::<Vec<_>>(),
            "held_connection_closed_reason": held_closed.reason,
            "engine_capability_denied_revoked": true,
            "network_attempted": attempted.iter().map(|a| serde_json::json!({
                "host": a.destination_host, "port": a.destination_port,
                "protocol": a.protocol, "event_id": a.event_id,
            })).collect::<Vec<_>>(),
            "network_allowed": allowed.len(),
            "network_denied": denied_net.iter().map(|d| serde_json::json!({
                "event_id": d.event_id, "reason": d.denial_reason,
            })).collect::<Vec<_>>(),
            "mirror": mirror.iter().map(|r| serde_json::json!({
                "decision": r.0, "reason": r.1, "closed": r.3,
            })).collect::<Vec<_>>(),
        }),
    );
    emit_evidence(tier.evidence_file(), &serde_json::Value::Object(evidence));
    Ok(())
}

/// G1, container tier (youki).
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn g1_container_clone_push_refusal_and_revocation() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "g1_container_clone_push_refusal_and_revocation";
    if let Some(reason) = g1_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    run_g1(Tier::Container, "g1-door", test_name).await
}

/// G1, Firecracker tier: the same body inside a micro-VM whose agent
/// socket is the guest relay over the `v.sock_52007` mux and whose stanza
/// + known_hosts arrived by the SshClientFiles frame. No kernel-feature
/// pre-gate (the tier needs KVM + the firecracker binary + the embedded
/// guest, not cgroup-v2/userns). A tier-less host (hosted: no embedded
/// guest) skips through the launch's `unavailable`; under
/// `PROXENOS_REQUIRE_FIRECRACKER_TIER` (the self-hosted guests) that fails.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn g1_firecracker_clone_push_refusal_and_revocation() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "g1_firecracker_clone_push_refusal_and_revocation";
    if let Some(reason) = host_tools_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    run_g1(Tier::Firecracker, "g1-door-fc", test_name).await
}

/// The rig's 13-count on the upstream side: every SIGN_REQUEST the real
/// agent was asked for, whichever leg asked.
#[cfg(target_os = "linux")]
fn upstream_sign_requests(seen: &Arc<Mutex<Vec<u8>>>) -> usize {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|k| **k == SSH_AGENTC_SIGN_REQUEST)
        .count()
}

/// Time `n` SSHSIG sign round trips on one connection to `socket`; every
/// reply must be a signature (kind 14) so a refusal cannot masquerade as
/// a fast sample. Microseconds, request write → reply read.
#[cfg(target_os = "linux")]
async fn timed_sign_samples(socket: &Path, key_blob: &[u8], n: usize) -> Result<Vec<f64>> {
    let mut client = AgentClient::connect(socket).await?;
    let request = git_sshsig_sign_request(key_blob);
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let started = std::time::Instant::now();
        let reply = client.exchange(&request).await?;
        let elapsed = started.elapsed();
        ensure!(
            reply.kind() == SSH_AGENT_SIGN_RESPONSE,
            "sample {i} on {}: kind {} (a refusal is not a latency sample)",
            socket.display(),
            reply.kind()
        );
        samples.push(elapsed.as_secs_f64() * 1e6);
    }
    Ok(samples)
}

/// One G3 series: boot a container-tier rig at `posture`, time N SSHSIG
/// requests through the sandbox's brokered `agent.sock` and N straight at
/// the rig's upstream relay, prove every sample reached the real agent
/// exactly once and every brokered one is a served `sshsig`/`git` row, and
/// return the series as the M3.2 `g3.json` object (`posture` inside it). At
/// `On` the series additionally carries the verdict rows: exactly one
/// `grant.posture_resolved{on}` for the boot, one `grant.allowed` per
/// brokered signature naming the rig's grant, and every served row at
/// posture `on` with that `grant_id` and `key_covered == Some(true)`.
#[cfg(target_os = "linux")]
async fn g3_series(
    posture: Posture,
    n: usize,
    test_name: &str,
) -> Result<Option<serde_json::Value>> {
    let recipe_name = format!("g3-baseline-{}", posture.label());
    let Some(mut rig) = G1Rig::boot(&recipe_name, Tier::Container, test_name, posture).await?
    else {
        return Ok(None);
    };
    ensure!(
        rig.posture == posture,
        "the rig booted at the requested posture"
    );
    let sandbox_id = rig.launch.sandbox_id.clone();
    let upstream_before = upstream_sign_requests(&rig.seen);

    let brokered = timed_sign_samples(&rig.sandbox_agent_socket(), &rig.key_blob, n).await?;
    let direct = timed_sign_samples(&rig.upstream_socket, &rig.key_blob, n).await?;
    ensure!(
        upstream_sign_requests(&rig.seen) == upstream_before + 2 * n,
        "{}: every sample of both legs reached the real agent exactly once",
        posture.label()
    );

    sandbox_destroy(
        &mut rig.daemon,
        &sandbox_id,
        &rig.launch.lifecycle_capability_id,
    )
    .await?;
    let (_store, audit) = rig.daemon.shutdown_and_open_audit().await?;
    ensure!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let served: Vec<audit_proto::AgentRequestPayload> =
        rows_of(&entries, "agent.request", &sandbox_id)
            .filter_map(|e| audit_proto::AgentRequestPayload::decode(&e.payload[..]).ok())
            .filter(|r| {
                r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST)
                    && r.outcome == "served"
                    && r.sign_kind == "sshsig"
                    && r.namespace == "git"
                    && r.key_fingerprint == rig.key_fingerprint.as_str()
            })
            .collect();
    ensure!(
        served.len() == n,
        "{}: the brokered leg's {n} signatures are {} served sshsig/git rows",
        posture.label(),
        served.len()
    );
    ensure!(
        served.iter().all(|r| r.posture == posture.label()),
        "{}: every served row names the booted posture",
        posture.label()
    );

    let mut series = serde_json::json!({
        "n": n,
        "posture": posture.label(),
        "sandbox_id": sandbox_id,
        "recipe_content_hash": rig.recipe_content_hash,
        "key_fingerprint": rig.key_fingerprint.as_str(),
        "samples_us": { "brokered": brokered, "direct": direct },
        "brokered": stats(&brokered),
        "direct": stats(&direct),
        "served_sshsig_rows": served.len(),
    });
    let p95 = |v: &serde_json::Value| v["p95"].as_f64().unwrap_or(f64::NAN);
    series["delta_p95_us"] = (p95(&series["brokered"]) - p95(&series["direct"])).into();

    if posture == Posture::On {
        // The verdict rows: the plane resolved `on` at boot, and every
        // brokered signature was allowed by the rig's one grant (the
        // `grant.allowed` row precedes its `agent.request` row — the
        // signing path awaits the append). `key_covered` is `Some(true)`
        // because a coverage check ran (at `off` the field is absent).
        let posture_rows: Vec<_> = entries
            .iter()
            .filter(|e| e.event_kind == "grant.posture_resolved")
            .filter_map(|e| audit_proto::GrantPostureResolvedPayload::decode(&e.payload[..]).ok())
            .collect();
        ensure!(
            posture_rows.len() == 1 && posture_rows[0].posture == "on",
            "one grant.posture_resolved{{on}} for the boot: {posture_rows:?}"
        );
        let allowed: Vec<_> = entries
            .iter()
            .filter(|e| e.event_kind == "grant.allowed")
            .filter_map(|e| audit_proto::GrantAllowedPayload::decode(&e.payload[..]).ok())
            .collect();
        ensure!(
            allowed.len() == n,
            "{n} brokered signatures are {} grant.allowed rows",
            allowed.len()
        );
        ensure!(
            allowed.iter().all(|g| g.grant_id == G3_SIGNING_GRANT_ID
                && g.class == "ssh-signing"
                && g.enforcement_point == "ssh_signing"
                && !g.advisory
                && !g.counted),
            "every grant.allowed names the rig grant, ssh_signing, advisory false, uncounted: {allowed:?}"
        );
        ensure!(
            served
                .iter()
                .all(|r| r.grant_id == G3_SIGNING_GRANT_ID && r.key_covered == Some(true)),
            "every served row carries the grant id and a positive coverage check"
        );
        ensure!(
            !entries.iter().any(|e| e.event_kind == "grant.denied"),
            "no grant.denied row in the armed series"
        );
        series["grant_id"] = G3_SIGNING_GRANT_ID.into();
        series["grant_seq"] = 1.into();
        series["grant_allowed_rows"] = allowed.len().into();
        series["posture_resolved_rows"] = posture_rows.len().into();
    }
    Ok(Some(series))
}

/// G3 (P3-18, a PROPOSAL): the broker's added latency per signature —
/// the same raw client timing the same SSHSIG request N times through the
/// sandbox's brokered `agent.sock` and N times straight at the rig's
/// upstream relay. Both legs cross the relay and the real `ssh-agent`, so
/// the delta is the door alone (presence check, TBS parse, verdict, the
/// audit row). Two series in ONE run on ONE host (gortyn/3.4): posture
/// `off` (no `[mesh]` table — the M3.2 comparability anchor) and posture
/// `on` (the daemon armed as a one-seat dev-software mesh member with a
/// seq-1 signing set covering the rig key), so `on − off` is the verdict's
/// own cost. Nothing is asserted about the numbers: the record carries
/// them and the `< 5 ms` bracket is ruled on at the 3.4 close (D5).
/// Container tier only: the VM tiers' in-guest holder records the vsock
/// hop as an observation instead.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn g3_brokered_sign_latency_vs_direct_upstream() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "g3_brokered_sign_latency_vs_direct_upstream";
    if let Some(reason) = g1_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    let n = knob("PROXENOS_BASELINE_SAMPLES", 30);
    let Some(mut off) = g3_series(Posture::Off, n, test_name).await? else {
        return Ok(());
    };
    let Some(on) = g3_series(Posture::On, n, test_name).await? else {
        return Ok(());
    };
    let delta = |v: &serde_json::Value| v["delta_p95_us"].as_f64().unwrap_or(f64::NAN);
    let verdict_cost_p95_us = delta(&on) - delta(&off);
    eprintln!(
        "evidence: G3 off: brokered p95 {:.0} µs / direct p95 {:.0} µs / delta {:.0} µs; \
         on: brokered p95 {:.0} µs / direct p95 {:.0} µs / delta {:.0} µs; \
         verdict cost (on − off) {verdict_cost_p95_us:.0} µs (N = {n} per leg)",
        off["brokered"]["p95"].as_f64().unwrap_or(f64::NAN),
        off["direct"]["p95"].as_f64().unwrap_or(f64::NAN),
        delta(&off),
        on["brokered"]["p95"].as_f64().unwrap_or(f64::NAN),
        on["direct"]["p95"].as_f64().unwrap_or(f64::NAN),
        delta(&on),
    );
    // The file keeps the M3.2 top-level shape for the `off` series (the
    // closed m32 tooling still reads it) and adds the `on` series beside
    // it; the m34 validator reads both.
    off["on"] = on;
    off["verdict_cost_p95_us"] = verdict_cost_p95_us.into();
    off["notes"] = serde_json::json!([
        "nearest-rank percentiles; no latency is asserted — the < 5 ms bracket is a PROPOSAL ruled on at the 3.4 close",
        "both legs dial the rig's recording relay in front of the real ssh-agent, so the relay hop cancels and the delta is the broker alone",
        "the brokered leg includes the presence-capability check, the TBS parse and verdict, and the hash-chained agent.request audit row",
        "the top-level series is posture off (no [mesh] table); `on` is the same rig armed (one-seat dev-software mesh, a seq-1 signing set covering the rig key), same run and host, so verdict_cost_p95_us = on.delta_p95_us − delta_p95_us is the verdict's cost",
    ]);
    emit_evidence("g3.json", &off);
    Ok(())
}
