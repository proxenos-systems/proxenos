// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! **G5 — the two-seat end-to-end rig, and the forwarding baseline**
//! (gortyn/4.3 P4-46).
//!
//! Everything else in this module drives ONE seat. This is the only place
//! both halves of `proxenos/ssh-agent/1` run at once: a sandbox's signing request
//! leaves a forwarding door on the DIALING seat R, crosses a real mesh, is
//! judged by the real `KernelSshAgentHandler` on the KEY-HOLDING seat K, reaches
//! a real `ssh-agent`, and comes back. Nothing below fakes a seam.
//!
//! # Why in-module, and why one process
//!
//! `proxd` is a binary crate: neither `KernelSshAgentHandler` nor the forwarding
//! door is constructible from a `tests/` binary. Both seats therefore live in
//! one test process — two `MeshSupervisor`s over loopback iroh, each with its
//! own store, audit chain and grant plane, which is what makes the cross-seat
//! join (decision 8) assertable at all: the two rows come from two DIFFERENT
//! chains, exactly as they would on two machines.
//!
//! It is still a RIG. One host, loopback, no sandbox, no child daemons. The
//! dialing legs on real tiers are gortyn/4.6's (P4-56), and what that costs
//! the numbers is stated where the numbers are.
//!
//! # The upstream is REAL, and that is load-bearing
//!
//! The upstream is OpenSSH's own `ssh-agent`, as G3 did (`ssh_e2e/g1.rs`) and
//! as 4.2's sign measurement does: `added` is a DIFFERENCE of two durations
//! that both contain the upstream's own time, so the upstream cancels out —
//! but only if it behaves like one. A fake that answers instantly would make
//! the subtraction trivially exact and prove nothing about it. Missing
//! OpenSSH is a FAILURE here, never a skip: a measurement that skipped would
//! read as a number.

use super::*;
use prost::Message as _;
use proxenos_capabilities::CapabilityGrant;
use proxenos_mesh::{
    KeepaliveConfig, MeshConfig, MeshSupervisor, StaticPeer, load_or_create_transport_key,
};
use proxenos_sandbox::agent::{
    AgentChannelHandle, AgentConnectionSink as _, AgentForwardScope, AgentScope,
};
use proxenos_ssh_agent_broker::framing::{Frame, encode_frame};
use proxenos_ssh_agent_broker::identities::parse_identities_answer;
use proxenos_types::{CapabilityId, SandboxId};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

use crate::agent::AgentBroker;
use crate::agent::forward::AgentDoors;

/// Generous outer bound for every await — the supervisor-matrix discipline.
const PATIENCE: Duration = Duration::from_secs(20);

/// K is the key-holding seat, R the dialing one. `SEAT` and `PEER` are this
/// module's own uuids; the grant K installs names R as its requester.
const SEAT_K: &str = SEAT;
const SEAT_R: &str = PEER;

/// The slot's recipe hash. Any 64 lowercase hex string; the value is
/// audit-only and never authority.
const RECIPE_HASH: &str = "5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f";

/// The two-seat rig.
pub(super) struct G5 {
    /// The forwarding door on R, with the REAL mesh adapter in its slot.
    doors: AgentDoors,
    scope: AgentScope,
    forward: AgentForwardScope,
    /// One accepted door; clients are duplex streams pushed into it.
    door: AgentChannelHandle,
    /// R's chain (the dialed rows) and K's (the served rows) — separate on
    /// purpose, so a join that silently read one chain twice cannot pass.
    r_audit: Arc<SqliteAuditLog>,
    k_audit: Arc<SqliteAuditLog>,
    /// Streams this door opened, counted in front of the real adapter.
    opens: Arc<std::sync::atomic::AtomicUsize>,
    /// A tag-29 capability naming R itself — the self-dial leg's.
    self_forward: CapabilityId,
    /// What the path instrument actually injected, per request.
    realized: Arc<Mutex<Vec<i64>>>,
    /// The real upstream's key blob, read from the agent itself.
    key_blob: Vec<u8>,
    /// The destination host key the session-bind presents. The rig owns it
    /// because K's grant names its fingerprint: a bind against some other
    /// host would be refused, which is a different test.
    host: TestKey,
    /// K's upstream socket — the rig signs against it directly for the
    /// deterministic control.
    upstream_socket: std::path::PathBuf,
    #[allow(dead_code, reason = "held to keep the agent alive for the run")]
    upstream: Upstream,
    #[allow(dead_code, reason = "holds the delaying proxy's socket directory")]
    _proxy_dir: Option<tempfile::TempDir>,
    r_token: CancellationToken,
    k_token: CancellationToken,
    r_run: tokio::task::JoinHandle<()>,
    k_run: tokio::task::JoinHandle<()>,
    _r_dir: tempfile::TempDir,
    _k_dir: tempfile::TempDir,
    _r_store: proxenos_store::Store,
    _k_store: proxenos_store::Store,
}

/// Counts stream OPENS while delegating everything to the real adapter.
///
/// The rig owns the forwarder slot, so this rides in front of the production
/// `MeshAgentForwarder` and hands back ITS stream untouched — the measured
/// path is production's, and "how many streams did this door open" becomes
/// observable without a seam change or a scraped log line. It is what makes
/// "one connection, one stream, for life" and "a self-target never dials"
/// assertable against a REAL supervisor rather than a fake.
struct CountingForwarder {
    inner: Arc<dyn crate::agent::forward::AgentForwarder>,
    opens: Arc<std::sync::atomic::AtomicUsize>,
    /// A CALIBRATED delay on the PATH, for the instrument proof. Split in
    /// half around the round trip so it lands on the wire in both
    /// directions, exactly where real path latency would.
    path_delay: Option<Duration>,
    /// Per-request realized injections, reported by the decorator itself.
    realized: Arc<Mutex<Vec<i64>>>,
}

#[async_trait::async_trait]
impl crate::agent::forward::AgentForwarder for CountingForwarder {
    async fn open(
        &self,
        target_device_uuid: &str,
        correlation_id: &str,
        slot: Option<crate::agent::forward::ForwardSlot>,
    ) -> Result<
        Box<dyn crate::agent::forward::ForwardStream>,
        crate::agent::forward::ForwardOpenError,
    > {
        self.opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let stream = self
            .inner
            .open(target_device_uuid, correlation_id, slot)
            .await?;
        Ok(match self.path_delay {
            None => stream,
            Some(delay) => Box::new(DelayedStream {
                inner: stream,
                half: delay / 2,
                realized: self.realized.clone(),
            }),
        })
    }
}

/// The real mesh-backed stream with a known delay around each round trip.
///
/// The sleep is on the REAL clock, and this whole measurement runs on a
/// multi-thread runtime for that reason: `tokio::time::pause` and a
/// calibrated real-clock delay do not mix, and a paused clock would make the
/// delay free — the instrument would "prove" the path is free of cost.
struct DelayedStream {
    inner: Box<dyn crate::agent::forward::ForwardStream>,
    half: Duration,
    /// What this decorator ACTUALLY spent sleeping, per request. A `sleep`
    /// does not return after exactly its nominal duration — especially on a
    /// busy runtime — so the proof compares `added` against what the
    /// instrument really injected, never against what it was asked for.
    realized: Arc<Mutex<Vec<i64>>>,
}

#[async_trait::async_trait]
impl crate::agent::forward::ForwardStream for DelayedStream {
    async fn request(
        &mut self,
        message: zeroize::Zeroizing<Vec<u8>>,
    ) -> Result<zeroize::Zeroizing<Vec<u8>>, crate::agent::forward::ForwardError> {
        let before = Instant::now();
        tokio::time::sleep(self.half).await;
        let outbound = before.elapsed();
        let answer = self.inner.request(message).await;
        let after = Instant::now();
        tokio::time::sleep(self.half).await;
        self.realized
            .lock()
            .unwrap()
            .push(i64::try_from((outbound + after.elapsed()).as_micros()).unwrap());
        answer
    }

    async fn idle(&mut self) -> crate::agent::forward::StreamGone {
        self.inner.idle().await
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

/// How a rig is built. Both delays are INSTRUMENTS, not behaviour: the
/// baseline run sets neither.
#[derive(Default, Clone, Copy)]
pub(super) struct Instruments {
    /// Delay injected at the UPSTREAM, in front of K's `ssh-agent`. It must
    /// leave `added` UNCHANGED — both seats' durations grow by it.
    upstream_delay: Option<Duration>,
    /// Delay injected on the PATH, at R's forwarder seam. It must MOVE
    /// `added` by that amount.
    path_delay: Option<Duration>,
}

/// A real `ssh-agent` and the key it holds.
struct Upstream {
    process: tokio::process::Child,
    _dir: tempfile::TempDir,
}

impl Drop for Upstream {
    fn drop(&mut self) {
        let _ = self.process.start_kill();
    }
}

/// `Some(reason)` when this host cannot stand the rig up at all.
///
/// Two conditions, and the second is not implied by the first. The tools must
/// be on PATH — and `ssh-keygen` must actually be able to WRITE a key into a
/// tempdir here, which a host whose MAC policy confines it may not allow
/// ("Saving key ... failed: Permission denied" on a self-hosted CI runner
/// until 2026-10-10). `ssh_e2e`'s `host_tools_skip_reason` probes the same
/// limitation the same way; this rig hit it the first time it ran there,
/// having checked only PATH.
///
/// How callers use it is deliberately split: the default-gate legs SELF-SKIP
/// with the reason, because a host that cannot create a key is a host
/// limitation and not a door defect, while the opt-in MEASUREMENT panics —
/// once someone has asked for a number, a silent skip would read as one. And
/// where `PROXENOS_REQUIRE_SSH_TOOLS` is set (ci.yml's `linux` job), the
/// default-gate legs fail too ([`G5::start_or_skip`]).
fn rig_skip_reason() -> Option<String> {
    for tool in ["ssh-agent", "ssh-add", "ssh-keygen"] {
        if which(tool).is_none() {
            return Some(format!("{tool} is not on PATH"));
        }
    }
    let dir = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(e) => return Some(format!("no tempdir for the rig: {e}")),
    };
    let probe = dir.path().join("probe");
    let out = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&probe)
        .output();
    match out {
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(format!(
            "ssh-keygen cannot generate a key under {}: {}",
            dir.path().display(),
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Err(e) => Some(format!("ssh-keygen could not be run: {e}")),
    }
}

fn which(tool: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(tool))
            .find(|candidate| candidate.is_file())
    })
}

async fn run_tool(dir: &std::path::Path, socket: &std::path::Path, program: &str, args: &[&str]) {
    let output = tokio::process::Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("SSH_AUTH_SOCK", socket)
        .env("HOME", dir)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "INSTRUMENT: {program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A UDS proxy in front of the real agent that adds a known delay to every
/// round trip. The instrument for "a delay at the UPSTREAM leaves `added`
/// unchanged": it sits where the upstream's own cost sits, so BOTH seats'
/// `duration_us` grow by it and the subtraction must cancel it out.
async fn spawn_delaying_proxy(
    agent: &std::path::Path,
    delay: Duration,
) -> (std::path::PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("delayed.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let agent = agent.to_path_buf();
    tokio::spawn(async move {
        loop {
            let Ok((mut client, _)) = listener.accept().await else {
                break;
            };
            let agent = agent.clone();
            tokio::spawn(async move {
                let Ok(mut upstream) = tokio::net::UnixStream::connect(&agent).await else {
                    return;
                };
                // Frame-by-frame rather than a byte pump: the delay must be
                // per REQUEST, like an agent that is slow to answer, not a
                // one-off cost amortized over a connection.
                while let Ok(frame) = read_frame(&mut client).await {
                    tokio::time::sleep(delay).await;
                    let relayed = encode_frame(frame.kind(), frame.payload()).unwrap();
                    if upstream.write_all(&relayed).await.is_err() {
                        break;
                    }
                    let Ok(answer) = read_frame(&mut upstream).await else {
                        break;
                    };
                    let back = encode_frame(answer.kind(), answer.payload()).unwrap();
                    if client.write_all(&back).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (path, dir)
}

/// Spawn a non-prompting `ssh-agent` holding one fresh ed25519 key, and read
/// that key's blob back FROM THE AGENT rather than from the file — the blob
/// the grant is written against has to be the one the agent will offer.
async fn spawn_real_upstream() -> (Upstream, std::path::PathBuf, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("upstream.sock");
    run_tool(
        dir.path(),
        &socket,
        "ssh-keygen",
        &["-q", "-t", "ed25519", "-N", "", "-f", "key"],
    )
    .await;
    let process = tokio::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&socket)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !socket.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("INSTRUMENT: ssh-agent never bound its socket");
    run_tool(dir.path(), &socket, "ssh-add", &["key"]).await;

    let mut probe = tokio::net::UnixStream::connect(&socket).await.unwrap();
    probe
        .write_all(&encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap())
        .await
        .unwrap();
    let answer = read_frame(&mut probe).await.unwrap();
    let key_blob = parse_identities_answer(answer.payload()).unwrap()[0]
        .blob
        .to_vec();
    drop(probe);

    (Upstream { process, _dir: dir }, socket, key_blob)
}

impl G5 {
    pub(super) async fn start() -> Self {
        Self::start_with(Instruments::default()).await
    }

    /// The default-gate legs' entry point: `None` when this host cannot run
    /// the rig, with the reason already printed. A failure instead where
    /// `PROXENOS_REQUIRE_SSH_TOOLS` is set: the legs' one skip site.
    pub(super) async fn start_or_skip() -> Option<Self> {
        if let Some(reason) = rig_skip_reason() {
            assert!(
                std::env::var_os("PROXENOS_REQUIRE_SSH_TOOLS").is_none(),
                "PROXENOS_REQUIRE_SSH_TOOLS is set, but the G5 end-to-end rig cannot run \
                 here: {reason}"
            );
            eprintln!("DEFERRED[host]: the G5 end-to-end rig cannot run here — {reason}");
            return None;
        }
        Some(Self::start().await)
    }

    pub(super) async fn start_with(instruments: Instruments) -> Self {
        assert!(
            rig_skip_reason().is_none(),
            "INSTRUMENT: {}",
            rig_skip_reason().unwrap_or_default()
        );
        let (upstream, agent_socket, key_blob) = spawn_real_upstream().await;
        // The control always signs against the REAL agent socket, never
        // through a delaying proxy: it is the signature's origin that is
        // being established, not its timing.
        let control_socket = agent_socket.clone();
        // K reaches the upstream through a delaying proxy iff the instrument
        // asks for one. The proxy is in front of the agent, so BOTH seats'
        // durations contain it — which is the whole point of that leg.
        let (upstream_socket, proxy_dir) = match instruments.upstream_delay {
            None => (agent_socket, None),
            Some(delay) => {
                let (path, dir) = spawn_delaying_proxy(&agent_socket, delay).await;
                (path, Some(dir))
            }
        };

        let k_dir = tempfile::tempdir().unwrap();
        let r_dir = tempfile::tempdir().unwrap();

        // Both transport keys FIRST: each seat's endpoint id must be known
        // before the snapshot that admits them both is signed, or a seat
        // would need a second epoch and the rig would be pinning
        // re-enrollment instead of forwarding.
        let k_key_path = k_dir.path().join("mesh/transport.key");
        let r_key_path = r_dir.path().join("mesh/transport.key");
        let k_ep = load_or_create_transport_key(&k_key_path)
            .expect("K transport key")
            .endpoint_id();
        let r_ep = load_or_create_transport_key(&r_key_path)
            .expect("R transport key")
            .endpoint_id();

        let root = MeshRoot::generate();
        let snap = snapshot_of(&root, &[(k_ep, SEAT_K), (r_ep, SEAT_R)]);

        // --- K, the key-holding seat -------------------------------------
        let k_store = proxenos_store::Store::open(k_dir.path()).await.unwrap();
        let k_audit = Arc::new(SqliteAuditLog::open(k_store.pool().clone()).await.unwrap());
        let k_membership = Arc::new(RwLock::new(AuthorizedSet::default()));
        let k_plane = Arc::new(GrantPlane::new(
            Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                k_store.pool().clone(),
            )),
            k_membership.clone(),
            k_ep,
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            // `on` deliberately: the tenant enforces at every posture, and a
            // dialing seat must not be able to relax the key holder's rules.
            EnforcePosture::On,
        ));
        let k_cfg = mesh_config(
            &root,
            &snap,
            k_dir.path(),
            &k_key_path,
            Some(Arc::new(KernelSshAgentHandler::new(
                k_plane.clone(),
                k_audit.clone(),
                Arc::new(proxenos_kernel::ssh::SshPinStore::new(k_dir.path())),
                upstream_socket,
                k_ep,
                tokio_util::task::TaskTracker::new(),
            ))),
            k_membership.clone(),
            vec![],
        );
        let k_sup = MeshSupervisor::start(k_cfg).await.expect("K supervisor");
        assert_eq!(k_plane.seat_device_uuid().as_deref(), Some(SEAT_K));
        let k_hints = k_sup.bound_sockets();
        let k_token = CancellationToken::new();
        let k_run = tokio::spawn(k_sup.run(k_token.clone()));

        // The grant K enforces: R may ask, for THIS key, sshsig in `git`.
        let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]);
        install_forwarding_grant(&k_plane, &root, 1, &key_blob, &host);

        // --- R, the dialing seat -----------------------------------------
        let r_store = proxenos_store::Store::open(r_dir.path()).await.unwrap();
        let r_audit = Arc::new(SqliteAuditLog::open(r_store.pool().clone()).await.unwrap());
        let r_membership = Arc::new(RwLock::new(AuthorizedSet::default()));
        let r_plane = Arc::new(GrantPlane::new(
            Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                r_store.pool().clone(),
            )),
            r_membership.clone(),
            r_ep,
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            // R's OWN posture is `on` too, and no forwarded request may be
            // judged by it (P4-36). A seat that read its own grants here
            // would refuse every sign below `key_not_covered`, because R
            // holds no record for this key at all — which is exactly the
            // discrimination this choice buys.
            EnforcePosture::On,
        ));
        // R serves no agent tenant: it DIALS. `ssh_agent_handler: None` means the
        // ALPN is never offered on R's endpoint, so the rig cannot
        // accidentally measure R answering itself.
        let r_cfg = mesh_config(
            &root,
            &snap,
            r_dir.path(),
            &r_key_path,
            None,
            r_membership.clone(),
            vec![StaticPeer {
                id: k_ep,
                relay_url: None,
                hints: k_hints,
            }],
        );
        let r_sup = MeshSupervisor::start(r_cfg).await.expect("R supervisor");
        let agent_client = r_sup.agent_client();
        let r_token = CancellationToken::new();
        let r_run = tokio::spawn(r_sup.run(r_token.clone()));

        let (scope, forward, self_forward) = seed_forwarding_sandbox(r_store.pool()).await;
        let opens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let realized = Arc::new(Mutex::new(Vec::new()));
        let forwarder = crate::agent::forward::ForwarderSlot::default();
        forwarder
            .set(Arc::new(CountingForwarder {
                inner: Arc::new(crate::agent::mesh_forward::MeshAgentForwarder::new(
                    agent_client,
                )),
                opens: opens.clone(),
                path_delay: instruments.path_delay,
                realized: realized.clone(),
            }))
            .ok()
            .expect("the forwarder slot is set once");
        let doors = AgentDoors {
            broker: AgentBroker {
                capabilities: Arc::new(proxenos_capabilities::CapabilityEngineImpl::new(
                    r_store.pool().clone(),
                    r_audit.clone(),
                )),
                shutdown: CancellationToken::new(),
                work: tokio_util::task::TaskTracker::new(),
                // R has NO upstream agent of its own. Nothing may fall back
                // to one, and this is how the rig proves there was none.
                upstream: None,
                mesh_configured: true,
                plane: r_plane,
                // gortyn/6.4c: no helper, so no factor — this door never asks.
                approvals: Arc::new(crate::grants::signing::ask::Approvals::new(
                    &crate::approval::Settings {
                        timeout_secs: 30,
                        prefer_factor: None,
                    },
                    crate::approval::Helpers::default(),
                    r_dir.path(),
                    0,
                )),
                sheets: Arc::new(crate::approval::sheet::SheetSources::new(
                    proxenos_sandbox::SandboxStore::new(r_store.pool().clone()),
                    Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                        r_store.pool().clone(),
                        r_audit.clone(),
                    )),
                    Arc::new(proxenos_kernel::ssh::SshPinStore::new(r_dir.path())),
                    Vec::new(),
                )),
                audit: r_audit.clone(),
                pins: Arc::new(proxenos_kernel::ssh::SshPinStore::new(r_dir.path())),
            },
            forwarder,
        };
        let door = doors.open_forward(scope, forward.clone());

        Self {
            doors,
            scope,
            forward,
            door,
            r_audit,
            k_audit,
            opens,
            self_forward,
            realized,
            key_blob,
            host,
            upstream_socket: control_socket,
            upstream,
            _proxy_dir: proxy_dir,
            r_token,
            k_token,
            r_run,
            k_run,
            _r_dir: r_dir,
            _k_dir: k_dir,
            _r_store: r_store,
            _k_store: k_store,
        }
    }

    /// One client connection: a duplex pair whose far half is pushed into the
    /// door, exactly as a sandbox's accepted socket would be.
    fn connect(&self) -> tokio::io::DuplexStream {
        let (client, server) = tokio::io::duplex(64 * 1024);
        assert!(
            self.door.push(Box::new(server)),
            "the door must accept the connection"
        );
        client
    }

    /// Every `agent.request` row on a seat's own chain, in chain order.
    async fn rows_of(audit: &Arc<SqliteAuditLog>) -> Vec<AgentRequestPayload> {
        audit
            .query(AuditQuery {
                event_kind: Some("agent.request".into()),
                ..Default::default()
            })
            .await
            .unwrap()
            .into_iter()
            .map(|entry| AgentRequestPayload::decode(entry.payload.as_slice()).unwrap())
            .collect()
    }

    async fn r_rows(&self) -> Vec<AgentRequestPayload> {
        Self::rows_of(&self.r_audit).await
    }

    async fn k_rows(&self) -> Vec<AgentRequestPayload> {
        Self::rows_of(&self.k_audit).await
    }

    /// Both chains, rendered for an assertion message — a refusal here is
    /// otherwise just a FAILURE byte with no cause attached.
    async fn why(&self) -> String {
        let render = |rows: Vec<AgentRequestPayload>| {
            rows.into_iter()
                .map(|r| {
                    format!(
                        "{{type {} {} {} {} idx {:?}}}",
                        r.message_type, r.outcome, r.reason, r.detail, r.request_index
                    )
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "R(dialed): [{}] | K(served): [{}]",
            render(self.r_rows().await),
            render(self.k_rows().await)
        )
    }

    fn opens(&self) -> usize {
        self.opens.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// R's HOST door (gortyn/4.4), armed as the OWNER would arm it: two
    /// User-bound capabilities through the ordinary columns, issued from the
    /// rig's existing session. Nothing about the door is pre-issued or
    /// pre-scoped — it finds this pair per request, like the real one.
    async fn armed_host_door(&self) -> AgentChannelHandle {
        use time::{OffsetDateTime, format_description::well_known::Rfc3339};
        let pool = self._r_store.pool().clone();
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let issuer: String = sqlx::query_scalar("SELECT id FROM sessions LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        for (kind, grant) in [
            (
                "agent_brokering",
                CapabilityGrant::agent_brokering_presence(),
            ),
            (
                "agent_forward",
                CapabilityGrant::AgentForward {
                    target_device_uuids: vec![SEAT_K.to_owned()],
                },
            ),
        ] {
            // bound_to_session and bound_to_task both ABSENT: User-bound is
            // the binding the host door's selector looks for, and the one a
            // session-bound leftover must not satisfy.
            sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, issued_by_session, issued_at, label) VALUES (?, ?, ?, ?, ?, ?, 'ssh-agent-forward')")
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(kind)
                .bind(proxenos_capabilities::encode_grant(&grant))
                .bind(USER)
                .bind(&issuer)
                .bind(&now)
                .execute(&pool)
                .await
                .unwrap();
        }
        let door = Arc::new(crate::agent::host_door::HostDoor::new(SEAT_K.to_owned()));
        let doors = self.doors.clone();
        crate::agent::open_door(
            &self.doors.broker.shutdown,
            &self.doors.broker.work,
            move |stream, stop| {
                let doors = doors.clone();
                let door = door.clone();
                async move { doors.serve_host(&door, stream, stop).await }
            },
        )
    }

    /// One client on an arbitrary door — the host door's twin of `connect`.
    fn connect_to(door: &AgentChannelHandle) -> tokio::io::DuplexStream {
        let (client, server) = tokio::io::duplex(64 * 1024);
        assert!(
            door.push(Box::new(server)),
            "the door must accept the connection"
        );
        client
    }

    /// R's `agent.request` ENTRIES — the actor columns, which P4-50 is about
    /// and which a decoded payload alone cannot show.
    async fn r_entries(&self) -> Vec<proxenos_audit::AuditEntry> {
        self.r_audit
            .query(AuditQuery {
                event_kind: Some("agent.request".into()),
                ..Default::default()
            })
            .await
            .unwrap()
    }

    /// A door whose forwarding target is R ITSELF, sharing this rig's seats.
    /// Used only by the self-dial leg.
    fn self_targeted_door(&self) -> AgentChannelHandle {
        self.doors.open_forward(
            self.scope,
            AgentForwardScope {
                target_device_uuid: SEAT_R.to_owned(),
                capability: self.self_forward,
                recipe_content_hash: RECIPE_HASH.into(),
            },
        )
    }

    async fn shutdown(self) {
        self.r_token.cancel();
        self.k_token.cancel();
        let _ = tokio::time::timeout(PATIENCE, self.r_run).await;
        let _ = tokio::time::timeout(PATIENCE, self.k_run).await;
    }
}

/// One request/response on a client connection.
async fn exchange(client: &mut tokio::io::DuplexStream, request: &[u8]) -> Frame {
    tokio::time::timeout(PATIENCE, async {
        client.write_all(request).await.unwrap();
        read_frame(client).await.unwrap()
    })
    .await
    .expect("the forwarding door must answer")
}

fn snapshot_of(root: &MeshRoot, members: &[(MeshId, &str)]) -> Vec<u8> {
    let now = now_unix();
    let certs: Vec<_> = members
        .iter()
        .map(|(id, uuid)| {
            root.mint(CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: (*uuid).to_owned(),
                chain_depth: 1,
                not_before_unix: now - 60,
                not_after_unix: now + 3600,
                // Keyed: the keyless rule (coordinator-roles part 1) refuses
                // a member with an empty slot on every protocol but
                // coordination.
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                ..Default::default()
            })
            .expect("mint")
        })
        .collect();
    root.sign_snapshot(1, &certs, &[])
        .expect("sign snapshot")
        .encode_to_vec()
}

#[allow(clippy::too_many_arguments, reason = "a test-only config assembler")]
fn mesh_config(
    root: &MeshRoot,
    snap: &[u8],
    dir: &std::path::Path,
    key_path: &std::path::Path,
    ssh_agent_handler: Option<Arc<KernelSshAgentHandler>>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    static_peers: Vec<StaticPeer>,
) -> MeshConfig {
    let root_pub_path = dir.join("root-pub.sec1");
    let snapshot_path = dir.join("snapshot.bin");
    std::fs::write(&root_pub_path, root.root_public_sec1()).unwrap();
    std::fs::write(&snapshot_path, snap).unwrap();
    MeshConfig {
        root_pub_path,
        snapshot_path,
        kept_list: None,
        transport_key_path: key_path.to_path_buf(),
        capability_key_path: key_path.with_file_name("capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![],
        relay_selection: None,
        relay_auth_token: None,
        managed_relay_suffixes: vec![],
        entitlement_refresh: None,
        // Never fires within a run: nothing here may be attributed to a
        // keepalive, and a keepalive round trip would perturb the baseline.
        keepalive: KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        poll_interval: Duration::from_millis(50),
        static_peers,
        coordinators: vec![],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        stoa_handler: None,
        inference_handler: None,
        ssh_handler: None,
        ssh_agent_handler: ssh_agent_handler.map(|h| h as Arc<dyn proxenos_mesh::SshAgentHandler>),
        keryx_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: Some(authorized),
    }
}

/// The grant K enforces, naming R as the requester — the cross-seat shape the
/// local door never exercises.
fn install_forwarding_grant(
    plane: &Arc<GrantPlane>,
    root: &MeshRoot,
    seq: u64,
    key_blob: &[u8],
    host: &TestKey,
) {
    let now = now_unix();
    let binding = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: false,
        requester_device_uuids: vec![SEAT_R.into()],
        key_fingerprints: vec![Fingerprint::of_blob(key_blob).to_string()],
        // Both sign kinds: the leg signs an sshsig BEFORE binding (commit
        // signing) and a userauth AFTER it (ssh auth), and phase 3's hygiene
        // refuses a non-userauth sign on a BOUND connection, so one grant
        // cannot cover the leg with only one kind.
        kinds: vec!["sshsig".into(), "userauth".into()],
        users: vec!["git".into()],
        dest_hostkey_fingerprints: vec![Fingerprint::of_blob(&host.public_blob()).to_string()],
        sshsig_namespaces: vec!["git".into()],
        ..Default::default()
    });
    let record = root
        .mint_grant_record(
            GRANT_SSH_SIGNING_PROFILE_V1,
            GrantRecordPayload {
                format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                grant_id: "g5".into(),
                subject_user: USER.into(),
                seat_device_uuid: SEAT_K.into(),
                class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                binding: encode_binding(&binding).unwrap(),
                not_before_unix: now - 60,
                expires_at_unix: now + 3600,
                use_count: None,
                human_in_loop: false,
            },
        )
        .unwrap();
    let set = root
        .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![record])
        .unwrap();
    plane.install_if_greater(verify_grant_set(&set, &root.root_public_sec1(), SEAT_K).unwrap());
}

/// R's sandbox row plus BOTH engine-plane capabilities the forwarding door
/// checks per request: tag 28 `AgentBrokering` and tag 29
/// `AgentForward{[K]}` — the exact-set value, never an empty one.
async fn seed_forwarding_sandbox(
    pool: &sqlx::SqlitePool,
) -> (AgentScope, AgentForwardScope, CapabilityId) {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    let auth = uuid::Uuid::new_v4().to_string();
    let session = uuid::Uuid::new_v4().to_string();
    let lifecycle = uuid::Uuid::new_v4().to_string();
    let sandbox = SandboxId(uuid::Uuid::new_v4());
    sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'g5', 'G5 rig', ?, ?)")
        .bind(USER).bind(&now).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{}', ?)")
        .bind(&auth).bind(USER).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'g5', '0', 'localhost', ?, ?)")
        .bind(&session).bind(USER).bind(&auth).bind(&now).bind(&later).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'sandbox_lifecycle', ?, ?, ?, ?, ?, 'g5')")
        .bind(&lifecycle).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::sandbox_lifecycle_any()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', 'g5', ?, ?, ?, X'', X'', 1000, ?, 'g5')")
        .bind(sandbox.0.to_string()).bind(USER).bind(&session).bind(&lifecycle).bind(&now).execute(pool).await.unwrap();

    let brokering = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'agent_brokering', ?, ?, ?, ?, ?, 'g5')")
        .bind(brokering.to_string()).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::agent_brokering_presence()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    let forward = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'agent_forward', ?, ?, ?, ?, ?, 'g5')")
        .bind(forward.to_string()).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::AgentForward {
            target_device_uuids: vec![SEAT_K.to_owned()],
        }))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();

    // A SECOND tag-29 capability, naming R itself. The self-dial leg needs
    // it: the capability site runs BEFORE the self-target check, so a
    // capability that does not cover the target refuses `capability_denied`
    // first and the self-dial refusal is never reached. Both refuse without
    // dialing; only this one isolates the rule P4-43 is about.
    let self_forward = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'agent_forward', ?, ?, ?, ?, ?, 'g5-self')")
        .bind(self_forward.to_string()).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::AgentForward {
            target_device_uuids: vec![SEAT_R.to_owned()],
        }))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();

    (
        AgentScope {
            sandbox,
            session: proxenos_types::SessionId(session.parse().unwrap()),
            capability: CapabilityId(brokering),
        },
        AgentForwardScope {
            target_device_uuid: SEAT_K.to_owned(),
            capability: CapabilityId(forward),
            // 64 lowercase hex: the mesh layer owns the open frame's GRAMMAR
            // and refuses anything else `malformed` before K's handler is
            // consulted, so a readable placeholder here would never cross.
            recipe_content_hash: RECIPE_HASH.into(),
        },
        CapabilityId(self_forward),
    )
}

/// Ask the REAL upstream directly for a signature over `tbs`, on its own
/// connection. Ed25519 is deterministic (RFC 8032), so a signature produced
/// here is byte-identical to one the same agent produces for the same
/// to-be-signed bytes — which is how the end-to-end leg proves the bytes a
/// sandbox received are the KEY-HOLDING seat's upstream's, with no verifier
/// and no new dependency.
async fn sign_at_the_upstream(socket: &std::path::Path, key_blob: &[u8], tbs: &[u8]) -> Vec<u8> {
    let mut direct = tokio::net::UnixStream::connect(socket).await.unwrap();
    direct
        .write_all(
            &encode_frame(
                kind::SIGN_REQUEST,
                &encode_sign_request(key_blob, tbs, 0).bytes,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    let frame = read_frame(&mut direct).await.unwrap();
    assert_eq!(frame.kind(), 14, "the upstream must sign for the control");
    frame.payload().to_vec()
}

/// A `publickey` userauth to-be-signed blob over a RAW key blob — the shared
/// helper takes a `TestKey`, and this rig's key lives inside a real
/// `ssh-agent`.
fn userauth_blob(key_blob: &[u8], user: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_string(&[8; 32])
        .put_u8(50)
        .put_string(user.as_bytes())
        .put_string(b"ssh-connection")
        .put_string(b"publickey")
        .put_u8(1)
        .put_string(b"ssh-ed25519")
        .put_string(key_blob);
    w.into_bytes()
}

// ---- the end-to-end leg (default gate) ----

/// **P4-46, the leg that must hold before any number is taken.** A sandbox on
/// the dialing seat asks for identities, binds its session, and signs — and
/// every one of those crosses the mesh to a seat that holds the key, judges
/// the request under ITS grant, and answers from a real `ssh-agent`.
///
/// What makes the signature's origin unambiguous: R is built with `upstream:
/// None`, so there is no agent on the dialing seat to fall back to, and the
/// bytes the client receives are compared against the SAME upstream's own
/// deterministic signature for the same to-be-signed blob.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g5_a_sandbox_sign_crosses_both_seats() {
    let Some(rig) = G5::start_or_skip().await else {
        return;
    };
    let mut client = rig.connect();

    // 1. Identities: the answer is K's upstream's, relayed unfiltered — R
    //    runs no coverage filter on a forwarded request (P4-36).
    let answer = exchange(
        &mut client,
        &encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap(),
    )
    .await;
    assert_eq!(
        answer.kind(),
        12,
        "the identities answer must be K's: {}",
        rig.why().await
    );
    let listed = parse_identities_answer(answer.payload()).unwrap();
    assert!(
        listed.iter().any(|identity| identity.blob == rig.key_blob),
        "K's upstream holds the key, so the sandbox must see it listed"
    );

    // 2. An sshsig sign, on a connection with no bind yet — commit signing.
    let tbs = sshsig("git");
    let signed = exchange(
        &mut client,
        &encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(&rig.key_blob, &tbs, 0).bytes,
        )
        .unwrap(),
    )
    .await;
    assert_eq!(
        signed.kind(),
        14,
        "the sandbox must receive a SIGNATURE: {}",
        rig.why().await
    );
    assert_eq!(
        signed.payload(),
        sign_at_the_upstream(&rig.upstream_socket, &rig.key_blob, &tbs)
            .await
            .as_slice(),
        "the bytes the sandbox received must be the KEY-HOLDING seat's upstream's"
    );

    // 3. A SERVED session-bind crosses too (P4-37): the local driver would
    //    answer it itself, and K must see it to prove destinations on its
    //    own state.
    let host = &rig.host;
    let bind = encode_session_bind(&host.public_blob(), &[8; 32], &host.sign(&[8; 32]), 0);
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6,
        "the bind must be answered by K, not locally"
    );

    // 4. And a userauth sign AFTER the bind — the only sign kind phase 3's
    //    hygiene admits on a bound connection.
    let auth_tbs = userauth_blob(&rig.key_blob, "git");
    let authed = exchange(
        &mut client,
        &encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(&rig.key_blob, &auth_tbs, 0).bytes,
        )
        .unwrap(),
    )
    .await;
    assert_eq!(
        authed.kind(),
        14,
        "a userauth sign on the bound connection must be served: {}",
        rig.why().await
    );
    assert_eq!(
        authed.payload(),
        sign_at_the_upstream(&rig.upstream_socket, &rig.key_blob, &auth_tbs)
            .await
            .as_slice(),
        "the userauth signature must be the key-holding seat's upstream's too"
    );

    rig.shutdown().await;
}

/// **gortyn/4.4's host door, end to end across two REAL seats (P4-49, P4-50).**
///
/// The same mesh, the same key-holding seat, the same real `ssh-agent` — and
/// no sandbox anywhere. R's HOST door is armed with the owner's User-bound
/// pair, a real signature crosses, and the two chains are then read for the
/// property decision 9 exists to give an operator:
///
/// **K's served row carries an EMPTY `peer_attested_sandbox_id`.** On an
/// honest seat an absent attestation slot MEANS a host-side request, and this
/// is the leg that proves the host door actually sends none — the sandbox
/// legs above assert the opposite on the same field, from the same rig, which
/// is what makes the emptiness here a signal rather than an unset default.
/// ("Host-side" means a process that can reach the daemon's runtime directory.
/// The meaning holds only because a SANDBOX cannot reach the host door: it
/// lives beside the IPC socket, never under the state dir — before it moved, a
/// container-tier sandbox with a state-dir bind produced exactly this row. This
/// leg never touches a path; `sandbox_live_e2e::host_door` is that pin.)
///
/// And on R's side, the dialed row names the OWNER with no session and no
/// sandbox, and its `sandbox_id` is EMPTY rather than a nil uuid.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g5_a_host_door_sign_crosses_both_seats_and_attests_nothing() {
    let Some(rig) = G5::start_or_skip().await else {
        return;
    };
    let door = rig.armed_host_door().await;
    let mut client = G5::connect_to(&door);

    // A real sshsig sign, through the host door, over the real mesh.
    let tbs = sshsig("git");
    let signed = exchange(
        &mut client,
        &encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(&rig.key_blob, &tbs, 0).bytes,
        )
        .unwrap(),
    )
    .await;
    assert_eq!(
        signed.kind(),
        14,
        "the host door must receive a SIGNATURE: {}",
        rig.why().await
    );
    // R has NO upstream agent of its own, so the only place these bytes can
    // have come from is K's.
    assert_eq!(
        signed.payload(),
        sign_at_the_upstream(&rig.upstream_socket, &rig.key_blob, &tbs)
            .await
            .as_slice(),
        "the bytes must be the KEY-HOLDING seat's upstream's"
    );

    // K's side: decision 9's detection property.
    let k_rows = rig.k_rows().await;
    let served: Vec<_> = k_rows.iter().filter(|r| r.outcome == "served").collect();
    assert!(
        !served.is_empty(),
        "K served the request: {}",
        rig.why().await
    );
    for row in &served {
        assert_eq!(
            row.peer_attested_sandbox_id, "",
            "a HOST-side request attests no sandbox — an absent slot is what \
             tells an operator it was host-side"
        );
        assert_eq!(
            row.peer_attested_recipe_content_hash, "",
            "and no recipe hash either"
        );
        assert_eq!(row.direction, "served");
        assert_eq!(row.peer_device_uuid, SEAT_R, "K names R as the peer");
    }

    // R's side: P4-50's attribution.
    let owner = proxenos_types::UserId(USER.parse().unwrap());
    let entries = rig.r_entries().await;
    assert!(!entries.is_empty(), "R wrote its dialed rows");
    for entry in &entries {
        assert_eq!(entry.actor_user, Some(owner), "the OWNER is the actor");
        assert_eq!(entry.actor_session, None, "no session");
        assert_eq!(entry.actor_sandbox, None, "no sandbox");
        let row = AgentRequestPayload::decode(entry.payload.as_slice()).unwrap();
        assert_eq!(row.sandbox_id, "", "EMPTY, never a nil uuid");
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.peer_device_uuid, SEAT_K, "R names K as the peer");
        assert_eq!(row.posture, "", "no local grant verdict ran on a forward");
    }

    // The two chains join on the correlation id, exactly as the sandbox legs
    // do — the host door is a second asker of the same driver, not a second
    // reporting shape.
    let r_rows: Vec<AgentRequestPayload> = entries
        .iter()
        .map(|e| AgentRequestPayload::decode(e.payload.as_slice()).unwrap())
        .collect();
    let dialed = r_rows
        .iter()
        .find(|r| r.outcome == "served")
        .expect("a served dialed row");
    assert!(
        !dialed.correlation_id.is_empty(),
        "R asserted a correlation id"
    );
    assert!(
        served
            .iter()
            .any(|k| k.correlation_id == dialed.correlation_id),
        "K's served row joins R's dialed row on the correlation id"
    );

    rig.shutdown().await;
}

// ---- the rows both seats wrote, and the join between them ----

/// **Decision 8's cross-seat record, on two REAL chains.** Every forwarded
/// request leaves a `dialed` row on R and a `served` row on K, and the two
/// are joinable on (R, K, correlation id, `request_index`) — the match
/// candidate rule, not equality of the raw peer fields.
///
/// The rows come from two separate SQLite chains in two separate state dirs,
/// which is what makes this more than a formatting check: a join that read
/// one chain twice would find no `served` rows at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g5_both_seats_write_joinable_rows_for_the_same_request() {
    let Some(rig) = G5::start_or_skip().await else {
        return;
    };
    let mut client = rig.connect();
    let tbs = sshsig("git");
    for _ in 0..3 {
        assert_eq!(
            exchange(
                &mut client,
                &encode_frame(
                    kind::SIGN_REQUEST,
                    &encode_sign_request(&rig.key_blob, &tbs, 0).bytes,
                )
                .unwrap(),
            )
            .await
            .kind(),
            14,
            "every sign in the join leg must be served: {}",
            rig.why().await
        );
    }

    let dialed = rig.r_rows().await;
    let served = rig.k_rows().await;
    assert_eq!(dialed.len(), 3, "R writes one row per forwarded request");
    assert_eq!(served.len(), 3, "K writes one row per received request");

    // R's side: every field decision 8 puts on a dialed row, and the three
    // that must stay EMPTY because no local grant verdict ran (P4-36).
    let correlation = dialed[0].correlation_id.clone();
    assert!(
        !correlation.is_empty(),
        "the dialer asserts a correlation id once an open is attempted"
    );
    for (index, row) in dialed.iter().enumerate() {
        assert_eq!(row.direction, "dialed");
        assert_eq!(row.peer_device_uuid, SEAT_K, "the peer is the key holder");
        assert_eq!(row.correlation_id, correlation, "one stream, one id");
        assert_eq!(row.request_index, Some(index as u64));
        assert_eq!(row.outcome, "served");
        assert_eq!(
            row.presence_capability,
            rig.scope.capability.0.to_string(),
            "tag 28 passed the site for this request"
        );
        assert_eq!(
            row.forward_capability,
            rig.forward.capability.0.to_string(),
            "and so did tag 29, naming its target"
        );
        // No verdict ran here, so there is nothing to report.
        assert_eq!(row.posture, "", "a forwarding door reads no posture");
        assert_eq!(row.key_covered, None, "and answers no coverage question");
        assert_eq!(row.advisory_denial, "");
    }

    // K's side: the attestation slot the sandbox door always sends, and the
    // direction that makes the normalization unambiguous.
    for (index, row) in served.iter().enumerate() {
        assert_eq!(row.direction, "served");
        assert_eq!(row.peer_device_uuid, SEAT_R, "the peer is the dialer");
        assert_eq!(row.correlation_id, correlation);
        assert_eq!(row.request_index, Some(index as u64));
        assert_eq!(row.outcome, "served");
        assert_eq!(
            row.peer_attested_sandbox_id,
            rig.scope.sandbox.0.to_string(),
            "the slot a sandbox door ALWAYS sends"
        );
        assert_eq!(row.peer_attested_recipe_content_hash, RECIPE_HASH);
        // The slot is the PEER's claim, never this seat's own attribution.
        assert_eq!(row.sandbox_id, "", "K has no sandbox of its own here");
    }

    // The join itself, normalized by source and direction: a dialed row's
    // source is R and peer K; a served row's source is K and peer R.
    for index in 0..3u64 {
        let r = dialed
            .iter()
            .find(|row| row.correlation_id == correlation && row.request_index == Some(index))
            .expect("a dialed row for this index");
        let k = served
            .iter()
            .find(|row| row.correlation_id == correlation && row.request_index == Some(index))
            .expect("a served row for this index");
        assert_eq!(
            (r.peer_device_uuid.as_str(), k.peer_device_uuid.as_str()),
            (SEAT_K, SEAT_R)
        );
        assert_eq!(
            r.key_fingerprint, k.key_fingerprint,
            "the two seats' rows describe the SAME request"
        );
    }

    // One local connection, one stream, for life (P4-39): three requests,
    // one open.
    assert_eq!(rig.opens(), 1, "three requests must ride ONE stream");
    rig.shutdown().await;
}

/// **P4-39 / P4-44 end to end.** A SECOND local connection opens a second
/// stream — and signs successfully over the connection the dial leg already
/// holds to K. (That the underlying QUIC connection is reused rather than
/// re-dialed is the dial leg's own pin, P4-44; what this adds is that a
/// second sandbox connection works at all against a real peer.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g5_a_second_connection_opens_its_own_stream_and_signs() {
    let Some(rig) = G5::start_or_skip().await else {
        return;
    };
    let tbs = sshsig("git");
    let mut first = rig.connect();
    assert_eq!(
        exchange(
            &mut first,
            &encode_frame(
                kind::SIGN_REQUEST,
                &encode_sign_request(&rig.key_blob, &tbs, 0).bytes
            )
            .unwrap(),
        )
        .await
        .kind(),
        14
    );
    let mut second = rig.connect();
    assert_eq!(
        exchange(
            &mut second,
            &encode_frame(
                kind::SIGN_REQUEST,
                &encode_sign_request(&rig.key_blob, &tbs, 0).bytes
            )
            .unwrap(),
        )
        .await
        .kind(),
        14,
        "a second sandbox connection must sign too: {}",
        rig.why().await
    );
    assert_eq!(rig.opens(), 2, "each local connection opens its own stream");

    // Two streams, two correlation ids — the id is per stream, not per door.
    let ids: std::collections::BTreeSet<String> = rig
        .r_rows()
        .await
        .into_iter()
        .map(|row| row.correlation_id)
        .collect();
    assert_eq!(ids.len(), 2, "each stream asserts its own correlation id");
    rig.shutdown().await;
}

/// **P4-43 against a REAL supervisor.** A forwarding target equal to this
/// seat is refused and NEVER dials. S4b pinned the refusal against a fake;
/// what a real mesh adds is that nothing reached the wire — the forwarder
/// was not called, and the key-holding seat saw no request at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g5_a_self_targeted_door_never_dials() {
    let Some(rig) = G5::start_or_skip().await else {
        return;
    };
    let door = rig.self_targeted_door();
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    assert!(door.push(Box::new(server)));

    let tbs = sshsig("git");
    let refused = exchange(
        &mut client,
        &encode_frame(
            kind::SIGN_REQUEST,
            &encode_sign_request(&rig.key_blob, &tbs, 0).bytes,
        )
        .unwrap(),
    )
    .await;
    assert_eq!(refused.kind(), 5, "a self-target must be refused");
    assert_eq!(
        rig.opens(),
        0,
        "a self-target must never reach the forwarder, let alone the wire"
    );
    assert!(
        rig.k_rows().await.is_empty(),
        "and the key-holding seat must never have been asked"
    );
    let reasons: Vec<String> = rig
        .r_rows()
        .await
        .into_iter()
        .map(|row| row.reason)
        .collect();
    assert_eq!(reasons, vec!["self_dial".to_string()]);
    rig.shutdown().await;
}

// ---- the measurement (opt-in) ----

/// The env gate. The baseline spends real wall clock and needs OpenSSH; it
/// must never run in the default gate, and once opted in it must FAIL rather
/// than skip when an instrument is missing.
const BASELINE_GATE: &str = "PROXENOS_LIVE_AGENT_G5_BASELINE";

/// WARM samples the bracket needs (the PRD's N ≥ 30).
const WARM_SAMPLES: usize = 40;

/// A cold sample is the first stream of a RIG, so more cold samples means
/// more rigs. Five also gives the warm series a between-rig spread rather
/// than one process's mood.
const RIGS: usize = 5;

/// Assert that the config the rig actually builds offers NO relay.
///
/// A relay-forced path would make every sample a different measurement. On
/// this rig it is impossible because there is nothing to fall back to — and
/// this reads `mesh_config`'s real output rather than asserting a constant,
/// so that adding a relay to the rig fails here instead of silently changing
/// what the baseline measures.
fn assert_no_relay_configured() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let snap = snapshot_of(&root, &[([9u8; 32], SEAT_K)]);
    let cfg = mesh_config(
        &root,
        &snap,
        dir.path(),
        &dir.path().join("k"),
        None,
        Arc::new(RwLock::new(AuthorizedSet::default())),
        vec![],
    );
    assert!(cfg.relay_urls.is_empty(), "the rig must configure no relay");
    assert!(cfg.relay_selection.is_none());
    assert!(cfg.managed_relay_suffixes.is_empty());
    assert!(cfg.loopback_only, "and must stay on loopback");
}

/// One forwarded request seen from BOTH seats.
#[derive(Debug, Clone, Copy)]
struct Sample {
    /// `accepted` (warm) · `fresh` (the sign opened its stream) · `cold`
    /// (the sign also dialed). Only `accepted` feeds the bracket.
    label: &'static str,
    /// `dialed.duration_us − served.duration_us` for the SAME request.
    added_us: i64,
}

fn percentile(sorted: &[i64], p: usize) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    // Nearest-rank, the house convention (M2.3): at N = 30, p95 is the
    // 2nd-largest sample.
    let rank = (p * sorted.len()).div_ceil(100).max(1);
    sorted[rank - 1]
}

fn summarize(samples: &[Sample], label: &str) -> Option<(i64, i64, i64, usize)> {
    let mut values: Vec<i64> = samples
        .iter()
        .filter(|s| s.label == label)
        .map(|s| s.added_us)
        .collect();
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some((
        percentile(&values, 50),
        percentile(&values, 95),
        *values.last().unwrap(),
        values.len(),
    ))
}

impl G5 {
    /// Drive one connection: optionally open it with an identities request,
    /// then sign `signs` times. Returns nothing — the evidence is the rows.
    async fn drive(&self, open_with_identities: bool, signs: usize) {
        let mut client = self.connect();
        if open_with_identities {
            assert_eq!(
                exchange(
                    &mut client,
                    &encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap()
                )
                .await
                .kind(),
                12
            );
        }
        let tbs = sshsig("git");
        for _ in 0..signs {
            let reply = exchange(
                &mut client,
                &encode_frame(
                    kind::SIGN_REQUEST,
                    &encode_sign_request(&self.key_blob, &tbs, 0).bytes,
                )
                .unwrap(),
            )
            .await;
            assert_eq!(
                reply.kind(),
                14,
                "a sample that was REFUSED is not a measurement: {}",
                self.why().await
            );
        }
    }

    /// A round trip K answers WITHOUT contacting its upstream — a sign in a
    /// namespace the grant does not cover, which 4.2 pins as never reaching
    /// the agent. Timed whole, at the rig, with no clock but this one.
    ///
    /// It is an UPPER BOUND on the path round trip, not the path RTT: it
    /// contains K's own verdict cost. Reported as such.
    async fn echo_us(&self) -> u64 {
        let mut client = self.connect();
        let tbs = sshsig("not-git");
        let started = Instant::now();
        let refused = exchange(
            &mut client,
            &encode_frame(
                kind::SIGN_REQUEST,
                &encode_sign_request(&self.key_blob, &tbs, 0).bytes,
            )
            .unwrap(),
        )
        .await;
        let elapsed = started.elapsed();
        assert_eq!(
            refused.kind(),
            5,
            "the echo must be REFUSED, or it contacted the upstream"
        );
        u64::try_from(elapsed.as_micros()).unwrap()
    }

    /// Join both chains into per-request samples, labelled by how each
    /// stream was opened — by CONSTRUCTION, never by reading telemetry.
    async fn samples(&self) -> Vec<Sample> {
        let dialed = self.r_rows().await;
        let served = self.k_rows().await;

        // Correlation ids in the order R first used them: the first is the
        // stream that also DIALED the peer.
        let mut order: Vec<String> = Vec::new();
        for row in &dialed {
            if !row.correlation_id.is_empty() && !order.contains(&row.correlation_id) {
                order.push(row.correlation_id.clone());
            }
        }

        let mut samples = Vec::new();
        for row in dialed
            .iter()
            .filter(|r| r.message_type == 13 && r.outcome == "served")
        {
            let Some(index) = row.request_index else {
                continue;
            };
            let stream_position = order
                .iter()
                .position(|id| *id == row.correlation_id)
                .expect("every forwarded row names a stream");
            let label = label_for(index, stream_position);
            let peer = served
                .iter()
                .find(|k| k.correlation_id == row.correlation_id && k.request_index == Some(index))
                .expect("a served row for every forwarded request — else the join is wrong");
            let added_us =
                i64::try_from(row.duration_us).unwrap() - i64::try_from(peer.duration_us).unwrap();
            samples.push(Sample { label, added_us });
        }
        samples
    }
}

/// Sign-first connections per rig, after the cold one: each contributes a
/// `fresh` sample (a sign that opened its stream, on a peer connection that
/// already exists).
const FRESH_SAMPLES: usize = 5;

/// Which population a sign belongs to, from how its stream was opened.
///
/// `index` counts forwarded requests on the stream, `stream_position` is the
/// stream's order within the rig. The rule is the PRD's:
///
/// - anything after the first request on a stream rides an ALREADY-ACCEPTED
///   stream — `accepted`, the WARM case, and the only one that feeds the
///   bracket;
/// - the first request on the rig's FIRST stream also dialled the peer —
///   `cold`;
/// - the first request on any later stream opened that stream but not the
///   connection — `fresh`.
///
/// Extracted and pinned because mislabelling is the escape that makes a
/// plausible-looking table describe a different quantity: fold `fresh` into
/// `accepted` and the bracket silently starts including a stream open.
fn label_for(index: u64, stream_position: usize) -> &'static str {
    if index > 0 {
        "accepted"
    } else if stream_position == 0 {
        "cold"
    } else {
        "fresh"
    }
}

/// Collect a labelled sample set from one rig: one cold stream, several
/// fresh ones, and a warm stream carrying `WARM_SAMPLES` signs.
async fn collect(rig: &G5) -> Vec<Sample> {
    // The FIRST stream of the process dials the peer: its opening sign is
    // the `cold` sample. There is exactly one per rig, by definition — more
    // cold samples means more rigs.
    rig.drive(false, 1).await;
    for _ in 0..FRESH_SAMPLES {
        rig.drive(false, 1).await;
    }
    // And the warm series: opened with identities, measured on the signs.
    rig.drive(true, WARM_SAMPLES).await;
    rig.samples().await
}

fn opted_in() -> bool {
    if std::env::var_os(BASELINE_GATE).is_none() {
        eprintln!(
            "DEFERRED[opt-in]: set {BASELINE_GATE}=1 to run the gortyn/4.3 G5 forwarding \
             baseline (needs OpenSSH; spends real wall clock)"
        );
        return false;
    }
    true
}

impl G5 {
    /// p50 of K's OWN duration for served signs — the quantity an upstream
    /// delay must move and a path delay must not.
    async fn served_sign_p50(&self) -> i64 {
        let mut values: Vec<i64> = self
            .k_rows()
            .await
            .into_iter()
            .filter(|r| r.message_type == 13 && r.outcome == "served")
            .map(|r| i64::try_from(r.duration_us).unwrap())
            .collect();
        values.sort_unstable();
        percentile(&values, 50)
    }
}

/// The delay both instrument proofs inject. Large enough to dwarf the
/// no-delay spread on any host this runs on, small enough that 40 warm
/// samples stay quick.
const INJECTED: Duration = Duration::from_millis(20);

/// **Instrument proof (i): a delay at the UPSTREAM must very nearly cancel
/// out of `added`.** Both seats' durations contain the upstream's own time,
/// so the subtraction removes it — and a run where an upstream delay moved
/// `added` by the FULL delay has joined the wrong rows, making every number
/// from it fiction.
///
/// # What "very nearly" means, and why it is not "exactly"
///
/// The kickoff predicted `added` would be UNCHANGED. Measured, it is not: it
/// retains a few percent of whatever the upstream costs — 832 µs at no delay,
/// 1,233 / 1,558 / 1,814 / 2,708 µs at 5 / 10 / 20 / 40 ms of injected delay.
/// The residual GROWS with the delay, so it is a leak, not a fixed offset. A
/// path delay shows the same order of excess, so the cause is not the
/// upstream: R's per-request clock includes a scheduler wake whose cost grows
/// with how long the request took.
///
/// Its SIZE is not stable and this must not be quoted as a coefficient: six
/// runs across two hosts gave 0.5% to 6%, and the same Linux box gave 0.5%
/// under load and 4% idle — an idle CPU parks in deeper C-states and wakes
/// slower, so a quiet box makes this bias LARGER. Recorded beside the
/// baseline; it does not vanish on the fleet, where a Bitwarden-backed seat
/// (phase 3: 8,380 µs p50) would carry several hundred µs of it.
///
/// The assertion is therefore a DISCRIMINATION, not a physical constant: a
/// sound join leaks a few percent, a join that paired a dialed row with the
/// wrong served row leaks ~100%, and the threshold sits between two
/// hypotheses that are twenty times apart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn measure_g5_an_upstream_delay_all_but_cancels_out_of_added() {
    if !opted_in() {
        return;
    }
    let plain = G5::start().await;
    let baseline = collect(&plain).await;
    let (p50, _, _, _) = summarize(&baseline, "accepted").expect("warm samples");
    let served_plain = plain.served_sign_p50().await;
    plain.shutdown().await;

    let delayed = G5::start_with(Instruments {
        upstream_delay: Some(INJECTED),
        ..Default::default()
    })
    .await;
    let delayed_samples = collect(&delayed).await;
    let (delayed_p50, _, _, _) = summarize(&delayed_samples, "accepted").expect("warm samples");
    let served_delayed = delayed.served_sign_p50().await;
    delayed.shutdown().await;

    let injected_us = i64::try_from(INJECTED.as_micros()).unwrap();
    // The CONTROL: the delay reached the upstream at all. Without it, a
    // proxy that silently did nothing would make the property vacuous.
    assert!(
        served_delayed - served_plain > injected_us / 2,
        "INSTRUMENT: the upstream delay never landed — K's served p50 moved {} µs for a \
         {injected_us} µs delay, so a cancelled `added` would prove nothing",
        served_delayed - served_plain
    );
    let leaked = delayed_p50 - p50;
    assert!(
        leaked * 4 <= injected_us,
        "an upstream delay must all but cancel out of `added`: it moved {leaked} µs of an \
         injected {injected_us} µs ({}%). A sound join leaks a few percent; a join that \
         paired the wrong rows leaks ~100%",
        leaked * 100 / injected_us.max(1)
    );
    eprintln!(
        "G5 instrument (i): upstream +{injected_us} µs -> served p50 {served_plain} -> \
         {served_delayed} µs, added p50 {p50} -> {delayed_p50} µs (leaked {leaked} µs, {}%)",
        leaked * 100 / injected_us.max(1)
    );
}

/// **Instrument proof (ii): a CALIBRATED delay on the PATH must move `added`
/// by that delay.** This is the half that says the subtraction measures path
/// cost at all — and it is immune to the two seats' clocks having different
/// origins, because a constant offset cancels in the DIFFERENCE between the
/// delayed and undelayed runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn measure_g5_a_calibrated_path_delay_moves_added() {
    if !opted_in() {
        return;
    }
    let plain = G5::start().await;
    let baseline = collect(&plain).await;
    let (p50, _p95, _, _) = summarize(&baseline, "accepted").expect("warm samples");
    let served_plain = plain.served_sign_p50().await;
    plain.shutdown().await;

    let delayed = G5::start_with(Instruments {
        path_delay: Some(INJECTED),
        ..Default::default()
    })
    .await;
    let delayed_samples = collect(&delayed).await;
    let (delayed_p50, _, _, _) = summarize(&delayed_samples, "accepted").expect("warm samples");
    let served_delayed = delayed.served_sign_p50().await;
    // What the instrument REALLY injected, per request, measured by the
    // decorator itself rather than assumed from the nominal delay.
    let realized = {
        let mut values = delayed.realized.lock().unwrap().clone();
        values.sort_unstable();
        percentile(&values, 50)
    };
    delayed.shutdown().await;
    let injected_us = i64::try_from(INJECTED.as_micros()).unwrap();
    assert!(
        realized >= injected_us,
        "INSTRUMENT: the path decorator injected {realized} µs for a {injected_us} µs \
         nominal delay — a sleep cannot return early, so the instrument is not what it claims"
    );
    // The same few-percent bias proof (i) measured applies here too, so the
    // band is a FRACTION of what was injected rather than the between-run
    // null: at 20 ms the bias alone is larger than the whole null.
    let tolerance = realized / 4;
    assert!(
        (delayed_p50 - p50 - realized).abs() <= tolerance,
        "a calibrated path delay must move `added` by what it actually injected: injected \
         {realized} µs (nominal {injected_us}), `added` moved {} µs (tolerance {tolerance} µs \
         — a quarter of the injection, the same discrimination band as proof (i))",
        delayed_p50 - p50
    );
    // The mirror of proof (i)'s control: a PATH delay must NOT move the
    // key-holding seat's own duration — it is upstream of nothing.
    assert!(
        (served_delayed - served_plain).abs() <= realized / 4,
        "a path delay must not move K's own served duration: moved {} µs",
        served_delayed - served_plain
    );
    eprintln!(
        "G5 instrument (ii): path +{injected_us} µs -> added p50 {p50} -> {delayed_p50} µs, \
         served p50 {served_plain} -> {served_delayed} µs (tolerance {tolerance})"
    );
}

/// The tolerance both proofs use, DERIVED rather than chosen (the kickoff's
/// OPEN QUESTION 2) — and derived from the RIGHT spread, which took two
/// wrong ones to find.
///
/// The kickoff proposed the no-delay run's own p95−p50. Both proofs compare
/// a p50 taken on one rig against a p50 taken on ANOTHER rig, in another
/// process state, and within-run spread says nothing about between-run
/// variation: on this host the within-run spread is 59–224 µs while two
/// identical no-delay runs move their p50 by about 1 ms. A tolerance built
/// from the former fails an instrument that is working perfectly.
///
/// So the null is MEASURED: several no-delay rigs, the largest movement
/// observed between any two of them. That is precisely the quantity both
/// proofs must clear — "is this movement bigger than the movement I get from
/// changing nothing at all" — and it is an observation, not a choice.
///
/// (The first attempt at the same problem compared `added` against the
/// delay's NOMINAL value and missed by 4.5 ms on a 20 ms injection, because
/// `sleep` overshoots more on a busy runtime than on an idle one. That error
/// term is gone for a different reason: the decorator now reports what it
/// actually injected.)
async fn measured_null_movement() -> i64 {
    let mut p50s = Vec::new();
    for _ in 0..3 {
        let rig = G5::start().await;
        let samples = collect(&rig).await;
        let (p50, _, _, _) = summarize(&samples, "accepted").expect("warm samples");
        p50s.push(p50);
        rig.shutdown().await;
    }
    let (min, max) = (*p50s.iter().min().unwrap(), *p50s.iter().max().unwrap());
    max - min
}

/// SCRATCH exploration (not evidence): how does `added` respond to upstream
/// delays of several sizes? A constant residual is an offset; one that grows
/// with the injection is a LEAK, and the difference decides whether the
/// subtraction is sound.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn explore_g5_upstream_delay_response() {
    if std::env::var_os("PROXENOS_G5_EXPLORE").is_none() {
        return;
    }
    eprintln!("\n=== added vs upstream delay ===");
    eprintln!(
        "{:>10}  {:>12}  {:>12}",
        "upstream", "served p50", "added p50"
    );
    for ms in [0u64, 5, 10, 20, 40] {
        let instruments = Instruments {
            upstream_delay: (ms > 0).then(|| Duration::from_millis(ms)),
            ..Default::default()
        };
        let rig = G5::start_with(instruments).await;
        let samples = collect(&rig).await;
        let (p50, _, _, _) = summarize(&samples, "accepted").expect("warm");
        let served = rig.served_sign_p50().await;
        eprintln!("{ms:>8} ms  {served:>12}  {p50:>12}");
        rig.shutdown().await;
    }
}

/// **The G5 baseline (P4-46).** The table the bracket is proposed from.
///
/// Opt-in, and it FAILS rather than skips once opted in: a missing OpenSSH is
/// an instrument fault, and a short sample is not a number. Nothing here
/// rules on anything — 4.6 does, on fleet data.
///
/// # What a one-host loopback rig can and cannot say
///
/// Both seats, the mesh and the agent are one process on one machine, so the
/// path cost is a FLOOR: the real question is what a direct fleet path adds,
/// and that measurement is P4-56's. What this rig does establish is the
/// overhead that is NOT path — framing, the door's own work, two audit
/// chains — which is the part a faster network cannot remove.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn measure_the_g5_forwarding_baseline() {
    if !opted_in() {
        return;
    }
    // A relayed path would make every number a different measurement. On
    // this rig it is impossible BY CONSTRUCTION rather than by observation:
    // no relay is configured, so there is nothing to fall back to. Asserted
    // here because "impossible by construction" is a claim about the config,
    // and the config is right there.
    let mut samples = Vec::new();
    let mut echoes: Vec<i64> = Vec::new();
    let mut served_p50s: Vec<i64> = Vec::new();
    for _ in 0..RIGS {
        let rig = G5::start().await;
        samples.extend(collect(&rig).await);
        for _ in 0..4 {
            echoes.push(i64::try_from(rig.echo_us().await).unwrap());
        }
        served_p50s.push(rig.served_sign_p50().await);
        rig.shutdown().await;
    }
    echoes.sort_unstable();
    served_p50s.sort_unstable();
    let echo_p50 = percentile(&echoes, 50);
    let echo_p95 = percentile(&echoes, 95);
    let served_p50 = percentile(&served_p50s, 50);

    let warm = summarize(&samples, "accepted").expect("the bracket needs WARM samples");
    let fresh = summarize(&samples, "fresh").expect("fresh samples");
    let cold = summarize(&samples, "cold").expect("cold samples");
    assert!(
        warm.3 >= 30,
        "INSTRUMENT: {} WARM samples is short of the PRD's N >= 30",
        warm.3
    );

    // --- the escapes this table would otherwise leave open ---------------

    // (a) WARM silently including `fresh`. The labels are assigned by
    //     construction, so a labelling error shows up as the wrong COUNT —
    //     the rig knows exactly how many of each it drove.
    assert_eq!(
        (warm.3, fresh.3, cold.3),
        (RIGS * WARM_SAMPLES, RIGS * FRESH_SAMPLES, RIGS),
        "the labelled populations must be exactly what the rig drove; a mislabelled \
         sample set is a different measurement wearing this one's name"
    );
    // (b) ...and as a population that no longer separates. Opening a stream
    //     costs a round trip, dialing costs more: if these orders ever
    //     collapse, the labels are not tracking what they claim to.
    assert!(
        warm.0 < fresh.0 && fresh.0 < cold.0,
        "WARM < fresh < cold must hold by construction: {} / {} / {} us",
        warm.0,
        fresh.0,
        cold.0
    );
    // (c) A relayed path. Impossible by construction on this rig — no relay
    //     is configured, so there is nothing to fall back to — and the
    //     config is asserted rather than assumed.
    assert_no_relay_configured();
    // (d) Reading ONE chain twice, which would make `added` ~0. `samples()`
    //     panics when a dialed row has no served twin, and the two chains
    //     live in two stores; a nonzero, stable `added` is the observable.
    assert!(
        warm.0 > 0,
        "a non-positive `added` means R's row was paired with R's own"
    );

    let null = measured_null_movement().await;

    eprintln!("\n=== gortyn/4.3 G5 — forwarding overhead, one-host loopback rig ===");
    eprintln!("host: {}", std::env::consts::OS);
    eprintln!(
        "\n{:>10}  {:>10}  {:>10}  {:>10}  {:>6}",
        "label", "p50 us", "p95 us", "max us", "N"
    );
    for label in ["accepted", "fresh", "cold"] {
        match summarize(&samples, label) {
            Some((p50, p95, max, n)) => {
                eprintln!("{label:>10}  {p50:>10}  {p95:>10}  {max:>10}  {n:>6}")
            }
            None => eprintln!("{label:>10}  {:>10}", "-"),
        }
    }
    eprintln!(
        "\nadded = R.duration_us - K.duration_us for the SAME request \
         (joined on correlation id + request_index, on two separate chains)"
    );
    eprintln!("K's own served-sign p50:         {served_p50} us");
    eprintln!("between-run p50 movement (null): {null} us over 3 identical no-delay runs");
    eprintln!("\nrig-timed REFUSED round trip:    p50 {echo_p50} us, p95 {echo_p95} us");
    eprintln!(
        "  NOT a path RTT and NOT subtracted: it is a whole round trip through both doors \
         and K's verdict, and on this rig it EXCEEDS `added` itself ({} vs {} us p50), so \
         `added - echo` would be negative. No instrument here isolates the loopback path's \
         own RTT, and on loopback that RTT is a rounding error against the {} us of \
         non-path overhead `added` reports. The path term is 4.6's to measure, on a fleet \
         where it is not.",
        echo_p50, warm.0, warm.0
    );
    eprintln!(
        "\nInstrument bias: `added` retains a small fraction of what the request costs — \
         0.5-6% of a 20 ms injection across six runs on two hosts, LARGER on an idle box \
         (deeper C-states wake slower). Bounded, not constant; NOT corrected for here. \
         See M4.3-baselines.md.\n"
    );
}

/// **The label rule, in the default gate.** The baseline itself is opt-in, so
/// without this the rule that decides which samples feed the bracket would
/// only ever be exercised by a run nobody makes by default.
#[test]
fn g5_labels_separate_warm_from_stream_opens_and_dials() {
    // The rig's own first stream: its opening request dialled the peer.
    assert_eq!(label_for(0, 0), "cold");
    // A later stream's opening request: the stream is new, the connection
    // is not.
    assert_eq!(label_for(0, 1), "fresh");
    assert_eq!(label_for(0, 7), "fresh");
    // Anything after the first request on a stream is WARM, whichever
    // stream it is — that is what "already accepted" means.
    for position in [0usize, 1, 7] {
        for index in [1u64, 2, 39] {
            assert_eq!(
                label_for(index, position),
                "accepted",
                "index {index} on stream {position} rides an accepted stream"
            );
        }
    }
    // The distinctions the bracket depends on: no opening request is ever
    // WARM, and a dial is never confused with a stream open.
    assert_ne!(label_for(0, 0), label_for(0, 1));
    assert_ne!(label_for(0, 1), label_for(1, 1));
}
