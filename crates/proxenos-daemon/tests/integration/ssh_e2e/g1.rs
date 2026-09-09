// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/3.2 P3-17 — the G1 rig, container tier: an UNMODIFIED `git
//! clone`/`push` from inside a `DnsAllowList` youki sandbox, over the
//! platform-injected ssh_config stanza, through the CONNECT proxy under a
//! recipe-declared `Ssh` destination, with every userauth signature served
//! by the daemon's SSH-agent broker (ADR 0037; PRD decision 9).
//!
//! The rig is a REAL `proxd` driven over its IPC (the daemon tier): a real
//! OpenSSH `sshd` on loopback, a real `ssh-agent` holding the one throwaway
//! key, a registered (never seeded) recipe declaring `{localhost, Ssh,
//! ports:[p]}` + `agent_brokering`, and the launch's own sandbox. Every
//! assert is causal. Self-detecting, never opt-in: `tools/fleet/remote-gate`
//! forwards no env, so an opt-in knob would keep the odin gate from ever
//! running it; it prints a `skip:` line where the kernel, the OpenSSH tools
//! or the base image are missing.
//!
//! Two instrument choices, recorded (the S8 plan + its adversarial pass):
//!
//! - The upstream is a real `ssh-agent` behind a RECORDING relay the rig
//!   owns: proxd's `SSH_AUTH_SOCK` names the relay, which copies bytes
//!   verbatim both ways and records the message kinds proxd forwards, so
//!   "the upstream never saw the refused sign" is assertable at this tier.
//! - The revocation criterion holds a raw agent-protocol connection open on
//!   the sandbox's OWN `agent.sock` path (same uid; the listener attributes
//!   by socket, never by peer credential — a documented posture) across
//!   the IPC `RevokeCapability`, with positive controls on both sides. No
//!   in-image client can hold an agent connection across a pause (OpenSSH
//!   closes it after userauth; the image has no python/socat/nc). The
//!   held-connection assertion is the one that pins PER-REQUEST revocation:
//!   hoisting the presence check to once-per-connection leaves the fresh
//!   in-sandbox `ssh-add -l` step green and turns only this one red.

#![cfg(target_os = "linux")]

use super::baselines::{knob, stats};
use super::rig::{
    LiveSshd, PATIENCE, emit_evidence, free_port, keygen, spawn_live_sshd, sshd_path, which,
};
use crate::common::{
    LiveDaemon, find_cap, kernel_skip_reason, list_capabilities, network_connection_rows,
    no_internet_launch_recipe_proto, open_session, recipe_launch_or_skip, recipe_register,
    recipe_sh, revoke_capability, sandbox_destroy, sandbox_exec_when_ready, sandbox_get,
    serial_guard,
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
use proxenos_proto::sandbox as sbx;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::{Frame, FrameDecoder, encode_frame};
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

/// The daemon's name for the launch-pre-issued presence capability.
fn presence_label(recipe_name: &str) -> String {
    format!("recipe_launch.{recipe_name}.agent_brokering")
}

/// `Some(reason)` unless the kernel can run rootless youki AND the OpenSSH
/// tools + git resolve. The base image is probed by the launch itself
/// (`recipe_launch_or_skip`), the `sandbox_create` skip contract.
pub(super) fn g1_skip_reason() -> Option<String> {
    if let Some(reason) = kernel_skip_reason() {
        return Some(reason.to_owned());
    }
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
    // The tools being on PATH is not the same as their working here: on the
    // self-hosted `hlin-1` CI runner `ssh-keygen` exists but cannot write a
    // key into the test's own tempdir ("Saving key ... failed: Permission
    // denied"; CI run 34210798953), which is a host limitation, not a door
    // defect. Probe it the way the kernel features are probed, so the rig
    // self-skips with the reason instead of failing on a host that cannot
    // stand up the rig at all. Odin runs it for real.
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

/// The recording relay: every connection proxd opens on `listener` is
/// forwarded byte-for-byte to the real agent at `agent`; the message kinds
/// on the client→upstream direction land in `seen` (the daemon's own
/// in-process fake records the same thing). Decoding stops silently on a
/// framing fault so the bytes still flow — the rig's positive controls
/// catch a mis-framing loudly.
async fn run_recording_relay(listener: UnixListener, agent: PathBuf, seen: Arc<Mutex<Vec<u8>>>) {
    loop {
        let Ok((client, _)) = listener.accept().await else {
            break;
        };
        let agent = agent.clone();
        let seen = seen.clone();
        tokio::spawn(async move {
            let Ok(upstream) = UnixStream::connect(&agent).await else {
                return;
            };
            let (mut client_read, mut client_write) = client.into_split();
            let (mut upstream_read, mut upstream_write) = upstream.into_split();
            let to_upstream = async move {
                let mut decoder = FrameDecoder::new();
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
                                    Ok(Some(frame)) => seen.lock().unwrap().push(frame.kind()),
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

/// A raw ssh-agent-protocol client over one Unix connection — the rig's
/// "existing agent connection", and the G3 timing probe.
pub(super) struct AgentClient {
    stream: UnixStream,
    decoder: FrameDecoder,
}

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
/// sandbox with its plumbing written by the backend.
pub(super) struct G1Rig {
    pub(super) daemon: LiveDaemon,
    pub(super) launch: proto::LaunchRecipeResponse,
    pub(super) sshd: LiveSshd,
    /// The sshd login user — the test process's own account (sshd runs
    /// unprivileged and authenticates only its own uid).
    pub(super) user: String,
    pub(super) bare_repo: PathBuf,
    /// The relay socket proxd dials as its upstream (`SSH_AUTH_SOCK`).
    /// Message kinds proxd forwarded upstream, in order.
    /// The rig's recording relay in front of the real `ssh-agent` — what
    /// proxd's `SSH_AUTH_SOCK` names, and G3's direct leg.
    pub(super) upstream_socket: PathBuf,
    pub(super) seen: Arc<Mutex<Vec<u8>>>,
    pub(super) key_blob: Vec<u8>,
    pub(super) key_fingerprint: Fingerprint,
    pub(super) host_key_fingerprint: Fingerprint,
    pub(super) presence_capability: String,
    pub(super) recipe_content_hash: String,
    pub(super) policy: serde_json::Value,
    _dir: TempDir,
    _project: TempDir,
    _work: TempDir,
    _agent: tokio::process::Child,
    _relay: tokio::task::JoinHandle<()>,
}

impl G1Rig {
    /// `Ok(None)` = the launch self-skipped (no base image / no youki here);
    /// the reason is printed by the launch helper.
    pub(super) async fn boot(recipe_name: &str) -> Result<Option<Self>> {
        let dir = TempDir::new().context("rig tempdir")?;
        let user = std::env::var("USER").context("USER is unset")?;

        // The destination: a real sshd on loopback; its host key is the
        // operator-side trust the daemon will derive from.
        let sshd = spawn_live_sshd(dir.path()).await?;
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
        wait_for_path(&agent_socket).await?;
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
        let relay = tokio::spawn(run_recording_relay(
            listener,
            agent_socket.clone(),
            seen.clone(),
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
                "[localhost]:{} {}\n",
                sshd.port,
                sshd.host_key_pub_contents.trim()
            ),
        )?;

        // The daemon, at enforcement posture `off` (no [mesh] table), with
        // the two operator-side facts in its env: HOME for the known_hosts
        // derivation, SSH_AUTH_SOCK for the broker's upstream.
        ensure!(
            upstream_socket.exists(),
            "the relay socket must exist before proxd starts, or the create's \
             `unavailable` would masquerade as a base-image self-skip"
        );
        let mut daemon = LiveDaemon::spawn_with_env(&[
            ("HOME", &home.to_string_lossy()),
            ("SSH_AUTH_SOCK", &upstream_socket.to_string_lossy()),
        ])
        .await?;
        let open = open_session(&mut daemon).await?;
        ensure!(open.bindings[0].role_id == "owner");
        let caps = list_capabilities(&mut daemon, "session").await?;
        let recipe_cap = find_cap(&caps, "recipe_manage")?;

        // The recipe: the seeded brokered shape (mounts, HOME=/harness env,
        // container tier) with ONLY the two declarations G1 names — an Ssh
        // destination and agent_brokering. Registered, never a seed edit
        // (harness_egress_policy_is_a_closed_setup_only_allowlist).
        let (policy, policy_proto) = ssh_policy(sshd.port);
        let mut recipe = no_internet_launch_recipe_proto(recipe_name);
        recipe.network_policy = Some(policy_proto);
        recipe.agent_brokering = true;
        recipe.setup_command = None;
        let recipe_id = recipe_register(&mut daemon, &recipe_cap, recipe).await?;
        let project = TempDir::new()?;
        let work = TempDir::new()?;
        let Some(launch) = recipe_launch_or_skip(
            &mut daemon,
            &recipe_cap,
            &recipe_id,
            project.path(),
            work.path(),
            "g1 rig",
        )
        .await?
        else {
            return Ok(None);
        };
        ensure!(
            launch.kind == "native_linux",
            "container tier: {}",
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
            daemon,
            launch,
            sshd,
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
            _dir: dir,
            _project: project,
            _work: work,
            _agent: agent,
            _relay: relay,
        }))
    }

    /// The sandbox's own agent socket, on the host side of the bind.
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
            "ssh://{}@localhost:{}{}",
            self.user,
            self.sshd.port,
            self.bare_repo.display()
        )
    }
}

/// `{localhost, Ssh, ports:[port]}` as the Rust policy and its proto —
/// one source so the registered recipe and the evidence agree.
fn ssh_policy(
    port: u16,
) -> (
    NetworkPolicy,
    proxenos_proto::capabilities::NetworkPolicyProto,
) {
    let policy = NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("localhost").expect("localhost parses"),
                vec![port],
                vec![Protocol::Ssh],
            )
            .expect("one Ssh destination"),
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
fn pub_line_blob(line: &str) -> Result<Vec<u8>> {
    let b64 = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow!("not a public-key line: {line:?}"))?;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .context("decode the key blob")
}

async fn wait_for_path(path: &Path) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .with_context(|| format!("{} did not appear", path.display()))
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

fn rows_of<'a>(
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

/// G1, container tier: clone + push through the door; an undeclared port
/// refused at the proxy; revocation on an EXISTING agent connection; the
/// broker's and the proxy's audit rows for all of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn g1_container_clone_push_refusal_and_revocation() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = g1_skip_reason() {
        eprintln!("skip: g1_container_clone_push_refusal_and_revocation: {reason}");
        return Ok(());
    }
    let Some(mut rig) = G1Rig::boot("g1-door").await? else {
        return Ok(());
    };
    let sandbox_id = rig.launch.sandbox_id.clone();
    let mut evidence = serde_json::Map::new();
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
    // (an older embedded image without the ssh_config.d drop-in fails
    // here, not three steps later).
    let version = rig.exec("ssh -V 2>&1", 10_000).await?;
    ensure!(version.exit == 0, "ssh -V: {}", version.stderr);
    let g = rig.exec("ssh -G localhost", 10_000).await?;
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
                "ssh -p {q} -o BatchMode=yes -o ConnectTimeout=10 {}@localhost true 2>&1",
                rig.user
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
    let helper_line = format!("CONNECT localhost:{q} refused: HTTP/1.1 403");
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
    let socket = rig.sandbox_agent_socket();
    ensure!(socket.exists(), "{} exists", socket.display());
    let mut held = AgentClient::connect(&socket).await?;
    let ids = held.exchange(&identities_request()).await?;
    ensure!(
        ids.kind() == SSH_AGENT_IDENTITIES_ANSWER,
        "REQUEST_IDENTITIES before the revoke: kind {}",
        ids.kind()
    );
    let sign = git_sshsig_sign_request(&rig.key_blob);
    let served = held.exchange(&sign).await?;
    ensure!(
        served.kind() == SSH_AGENT_SIGN_RESPONSE,
        "the positive control: the SAME sign bytes are served before the revoke: kind {}",
        served.kind()
    );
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

    let refused_sign = held.exchange(&sign).await?;
    ensure!(
        refused_sign.kind() == SSH_AGENT_FAILURE,
        "the identical sign after the revoke answers FAILURE: kind {}",
        refused_sign.kind()
    );
    ensure!(
        held.read_eof().await?,
        "the broker drops the held connection"
    );
    ensure!(
        rig.seen_len() == seen_before,
        "the upstream never saw the refused sign: {} → {}",
        seen_before,
        rig.seen_len()
    );
    drop(held);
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
            "held_identities_kind": ids.kind(),
            "held_sign_kind_before": served.kind(),
            "cascade_count": revoked.cascade_count,
            "held_sign_kind_after": refused_sign.kind(),
            "held_connection_eof": true,
            "upstream_kinds_seen_before": seen_before,
            "upstream_kinds_seen_after": rig.seen_len(),
            "sandbox_still_active": true,
            "ssh_add_l_after": { "exit": listed_after.exit, "output": listed_after.stdout.trim() },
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
    let held_row = denied
        .iter()
        .find(|r| r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST))
        .ok_or_else(|| anyhow!("the held connection's refused sign row: {denied:?}"))?;
    ensure!(held_row.outcome == "refused", "{held_row:?}");
    ensure!(held_row.posture == "off", "{held_row:?}");
    ensure!(
        held_row.presence_capability == rig.presence_capability,
        "{held_row:?}"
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
        ensure!(a.destination_host == "localhost", "{a:?}");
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
    emit_evidence("g1.json", &serde_json::Value::Object(evidence));
    Ok(())
}

/// The rig's 13-count on the upstream side: every SIGN_REQUEST the real
/// agent was asked for, whichever leg asked.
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

/// G3 (P3-18, a PROPOSAL): the broker's added latency per signature —
/// the same raw client timing the same SSHSIG request N times through the
/// sandbox's brokered `agent.sock` and N times straight at the rig's
/// upstream relay. Both legs cross the relay and the real `ssh-agent`, so
/// the delta is the door alone (presence check, TBS parse, verdict, the
/// audit row). Nothing is asserted about the numbers: the record carries
/// them and the `< 5 ms` bracket stays a proposal until the fleet at 3.4.
/// Posture `off` (no `[mesh]` table here), which is the limit the record
/// states.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn g3_brokered_sign_latency_vs_direct_upstream() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = g1_skip_reason() {
        eprintln!("skip: g3_brokered_sign_latency_vs_direct_upstream: {reason}");
        return Ok(());
    }
    let Some(mut rig) = G1Rig::boot("g3-baseline").await? else {
        return Ok(());
    };
    let sandbox_id = rig.launch.sandbox_id.clone();
    let n = knob("PROXENOS_BASELINE_SAMPLES", 30);
    let upstream_before = upstream_sign_requests(&rig.seen);

    let brokered = timed_sign_samples(&rig.sandbox_agent_socket(), &rig.key_blob, n).await?;
    let direct = timed_sign_samples(&rig.upstream_socket, &rig.key_blob, n).await?;
    ensure!(
        upstream_sign_requests(&rig.seen) == upstream_before + 2 * n,
        "every sample of both legs reached the real agent exactly once"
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
    let served_sshsig = rows_of(&entries, "agent.request", &sandbox_id)
        .filter_map(|e| audit_proto::AgentRequestPayload::decode(&e.payload[..]).ok())
        .filter(|r| {
            r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST)
                && r.outcome == "served"
                && r.sign_kind == "sshsig"
                && r.namespace == "git"
                && r.key_fingerprint == rig.key_fingerprint.as_str()
        })
        .count();
    ensure!(
        served_sshsig == n,
        "the brokered leg's {n} signatures are {served_sshsig} served sshsig/git rows"
    );

    let brokered_stats = stats(&brokered);
    let direct_stats = stats(&direct);
    let p95 = |v: &serde_json::Value| v["p95"].as_f64().unwrap_or(f64::NAN);
    let delta_p95_us = p95(&brokered_stats) - p95(&direct_stats);
    eprintln!(
        "evidence: G3 brokered p95 {:.0} µs / direct p95 {:.0} µs / delta {delta_p95_us:.0} µs (N = {n}, posture off)",
        p95(&brokered_stats),
        p95(&direct_stats)
    );
    emit_evidence(
        "g3.json",
        &serde_json::json!({
            "n": n,
            "posture": "off",
            "sandbox_id": sandbox_id,
            "recipe_content_hash": rig.recipe_content_hash,
            "key_fingerprint": rig.key_fingerprint.as_str(),
            "samples_us": { "brokered": brokered, "direct": direct },
            "brokered": brokered_stats,
            "direct": direct_stats,
            "delta_p95_us": delta_p95_us,
            "served_sshsig_rows": served_sshsig,
            "notes": [
                "nearest-rank percentiles; no latency is asserted — the < 5 ms bracket is a PROPOSAL",
                "both legs dial the rig's recording relay in front of the real ssh-agent, so the relay hop cancels and the delta is the broker alone",
                "the brokered leg includes the presence-capability check, the TBS parse and verdict, and the hash-chained agent.request audit row",
                "posture off (no [mesh] table): the on-posture verdict cost is unmeasured until the fleet at 3.4",
            ],
        }),
    );
    Ok(())
}
