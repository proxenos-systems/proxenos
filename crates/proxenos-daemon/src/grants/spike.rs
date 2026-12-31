// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The gortyn/1.1 increment-0 spike's live leg (Chunk D) — **G3's
//! instrument**, upgraded by gortyn/2.1 to the thing phase 1 could not
//! prove: a REAL SPLICED `proxenos/ssh/1` stream between two live iroh
//! endpoints — admitted by the production `KernelSshHandler` over a real
//! `GrantPlane`, spliced to a live TCP destination (the rig's stand-in
//! sshd), bytes proven to cross BOTH directions — torn down by a grant-set
//! advance whose seq-2 set revokes the admission by omission. gortyn/1.1
//! measured teardown of PARKED streams only; these runs are the
//! install-wake ≤ gate proof on a real splice (the phase-2 plan's P2-3
//! migration, done deliberately — no parked-stream rig remains).
//!
//! Two runs, two causes, deliberately separated:
//!
//! - **Run A (install-triggered)**: the supervisor's poll tick is parked at
//!   an hour, so after the boot install and the run loop's one immediate
//!   first tick — both long before the stream exists — NOTHING sweeps on a
//!   cadence. The only path from the seq-2 install to a teardown is the
//!   `GrantSweepClient` wake the install gate fires. A teardown observed
//!   within `PATIENCE` therefore discriminates the whole daemon-side chain
//!   (install gate → wake → supervisor sweep → connection close): splice the
//!   wake call out of `install_grant_set` and this run times out.
//! - **Run B (the backstop)**: the same rig with the wake handed `None` and a
//!   short tick — the poll-tick sweep alone tears the stream down, proving
//!   the backstop carries the property without the wake, at tick-bounded
//!   latency.
//!
//! Latency is NEVER asserted — targets finalize after first baselines (house
//! rule). Each run measures install→teardown and, when
//! `PROXENOS_SPIKE_EVIDENCE_DIR` is set, writes the measurement as a small
//! JSON transcript for the Chunk D evidence record; asserts are causal only.
//!
//! The fixture is duplicated from its siblings (the `src/inference.rs`
//! convention): the cert/snapshot builder from the mesh supervisor's test
//! matrix, the grant mint from `crate::ssh`'s rig — reshaped here because
//! this is the one place BOTH must be signed by the SAME `dev_software` root
//! over the LIVE endpoint ids.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use prost::Message as _;
use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditLog, AuditQuery, ChainVerification};
use proxenos_grants::binding::SshAdmissionBindingV1;
use proxenos_grants::{Binding, GrantClass, GrantLedger, LedgerError, encode_binding};
use proxenos_ipc::{AdmissionHook, CloseCause, IrohTransport, MeshTransport as _};
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_mesh::coord::{read_frame, write_frame};
use proxenos_mesh::ssh::{SshDecision, SshOpenFrame, ssh_decision};
use proxenos_mesh::{
    AuthorizedSet, CLOSE_REVOKED, GrantSweepClient, KeepaliveConfig, MeshConfig, MeshStatusClient,
    MeshSupervisor, PRESENCE_ALPN, SSH_ALPN, StaticPeer, VerifierPolicy,
    load_or_create_transport_key,
};
use proxenos_mesh_cert::{
    CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1, GrantRecordPayload, MeshRoot,
};
use tokio_util::sync::CancellationToken;

use super::install::{GrantSetOutcome, GrantSetPoller, GrantSetSource, install_grant_set};
use super::now_unix;
use crate::ssh::{KernelSshHandler, MeshSshDialer, start_flow_audit};

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
/// The rig's served host public key (pin material the acceptance must carry).
const SPIKE_HOST_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISpikeKey";
/// Generous outer bound for every await (the supervisor matrix's ~20x
/// multiplier discipline; re-run, don't debug, if it fires under load).
const PATIENCE: Duration = Duration::from_secs(15);

/// The audit sink (the `RecordingAudit` shape). The live leg reads only how
/// many rows there are: its assertions are transport-observable, and the
/// verdict rows themselves are pinned by the handler's own unit tests.
#[derive(Default)]
struct SinkAudit(Mutex<Vec<AuditEvent>>);

#[async_trait::async_trait]
impl AuditLog for SinkAudit {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        self.0.lock().unwrap().push(event);
        Err(AuditError::ChainBroken(0)) // never read; `append_or_log` discards it
    }
    async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        Ok(vec![])
    }
    async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
        unreachable!("the live leg never verifies the chain")
    }
}

/// An uncounted-grant leg never spends; answering `true` keeps a counted
/// variant honest if one is ever added here.
struct NullLedger;

#[async_trait::async_trait]
impl GrantLedger for NullLedger {
    async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
        Ok(true)
    }
}

fn random_secret() -> iroh::SecretKey {
    let mut seed = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
    iroh::SecretKey::from_bytes(&seed)
}

/// Mint the two-member snapshot binding the LIVE endpoint ids, with
/// wall-clock cert windows (the daemon-fixture rule: no pinned NOW — the
/// plane and handler judge against the real clock).
fn snapshot_bytes(root: &MeshRoot, seat_ep: [u8; 32], dialer_ep: [u8; 32]) -> Vec<u8> {
    snapshot_of(root, &[(seat_ep, SEAT, true), (dialer_ep, DIALER, true)])
}

/// A snapshot of `members`: the endpoint, the device, and whether its
/// capability slot holds a key.
fn snapshot_of(root: &MeshRoot, members: &[([u8; 32], &str, bool)]) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(ep, dev, keyed)| {
            root.mint(CertPayload {
                format_version: 0,
                endpoint_id: ep.to_vec(),
                device_uuid: (*dev).to_owned(),
                role: String::new(),
                allowed_routes: vec![],
                chain_depth: 1,
                not_after_unix: now_unix() + 86_400,
                // The keyless rule (coordinator-roles part 1) refuses a member with an
                // empty slot on every protocol but coordination.
                capability_pubkey: keyed
                    .then(|| proxenos_mesh_cert::CapabilityKey::generate().public_bytes())
                    .map(|key| key.to_vec())
                    .unwrap_or_default(),
                transport_key_kind: 0,
                not_before_unix: now_unix().saturating_sub(86_400),
                key_provenance: 0,
                issuer_key_sec1: vec![],
                user_id: String::new(),
            })
            .expect("mint cert")
        })
        .collect();
    root.sign_snapshot(1, &certs, &[])
        .expect("sign snapshot")
        .encode_to_vec()
}

/// Sign a grant set at `seq`: seq 1 carries the admission grant (DIALER →
/// "ssh" on SEAT, uncounted, wall-clock window); the revoking seq omits it —
/// revocation is BY OMISSION, so the teardown set is the EMPTY one.
fn grant_set_bytes(root: &MeshRoot, seq: u64, with_grant: bool) -> Vec<u8> {
    let records = if with_grant {
        let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: vec![DIALER.into()],
            target_services: vec!["ssh".into()],
        }))
        .expect("fixture binding");
        vec![
            root.mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                GrantRecordPayload {
                    format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                    grant_id: "g-spike-ssh".to_owned(),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GrantClass::SshAdmission.discriminant(),
                    binding,
                    not_before_unix: now_unix() - 60,
                    expires_at_unix: now_unix() + 3600,
                    use_count: None,
                    human_in_loop: false,
                },
            )
            .expect("mint record"),
        ]
    } else {
        vec![]
    };
    root.sign_grant_set(GRANT_SET_PROFILE_V1, seq, now_unix(), None, None, records)
        .expect("sign set")
        .encode_to_vec()
}

/// Write a measurement transcript iff `PROXENOS_SPIKE_EVIDENCE_DIR` is set —
/// the evidence runner's collection seam; the default test run stays silent.
fn emit_evidence(name: &str, value: serde_json::Value) {
    let Ok(dir) = std::env::var("PROXENOS_SPIKE_EVIDENCE_DIR") else {
        return;
    };
    let path = Path::new(&dir).join(name);
    if let Err(e) = std::fs::write(&path, format!("{value:#}\n")) {
        eprintln!("spike evidence write failed at {}: {e}", path.display());
    }
}

/// The live two-endpoint rig: a supervised seat serving `proxenos/ssh/1`
/// through the production handler/plane, and a raw dialer endpoint.
struct LiveLeg {
    _dir: tempfile::TempDir,
    root: MeshRoot,
    root_pub: Vec<u8>,
    plane: Arc<GrantPlane>,
    audit: Arc<SinkAudit>,
    /// The seat's installed membership, as the supervisor publishes it.
    authorized: Arc<RwLock<AuthorizedSet>>,
    /// Connections the stand-in sshd accepted.
    sshd_accepts: Arc<AtomicUsize>,
    status: MeshStatusClient,
    sweep: GrantSweepClient,
    dialer: Arc<IrohTransport>,
    hints: Vec<std::net::SocketAddr>,
    seat_ep: [u8; 32],
    token: CancellationToken,
    run: tokio::task::JoinHandle<()>,
}

impl LiveLeg {
    /// G3 runs posture ON: an `audit` seat never grant-sweeps (the retention
    /// advisory collapse), so it would measure nothing.
    async fn start(poll_interval: Duration) -> Self {
        Self::start_at(poll_interval, EnforcePosture::On).await
    }

    async fn start_at(poll_interval: Duration, posture: EnforcePosture) -> Self {
        let dir = tempfile::tempdir().unwrap();
        crate::custody_dir(dir.path());
        let key_path = dir.path().join("mesh/transport.key");
        let seat_ep = load_or_create_transport_key(&key_path)
            .expect("seat transport key")
            .endpoint_id();
        let dialer_sk = random_secret();
        let dialer_ep = *dialer_sk.public().as_bytes();

        let root = MeshRoot::generate();
        let root_pub = root.root_public_sec1();
        let snap = snapshot_bytes(&root, seat_ep, dialer_ep);
        let root_pub_path = dir.path().join("root-pub.sec1");
        let snapshot_path = dir.path().join("snapshot.bin");
        std::fs::write(&root_pub_path, &root_pub).unwrap();
        std::fs::write(&snapshot_path, &snap).unwrap();

        // The daemon's wiring shape: ONE membership handle, allocated here,
        // read by the plane and written by the supervisor's install gate.
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let plane = Arc::new(GrantPlane::new(
            Arc::new(NullLedger),
            authorized.clone(),
            seat_ep,
            Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            posture,
        ));
        let audit = Arc::new(SinkAudit::default());
        let (flow_audit, _flow_audit_task) = start_flow_audit(audit.clone());

        // gortyn/2.1: an admitted stream SPLICES, so the rig runs a
        // stand-in sshd — a loopback TCP echo — and serves one host public
        // key. The splice destination knob points at the echo's port.
        let sshd = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the stand-in sshd");
        let sshd_port = sshd.local_addr().expect("sshd addr").port();
        let sshd_accepts = Arc::new(AtomicUsize::new(0));
        let accepts = sshd_accepts.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = sshd.accept().await {
                accepts.fetch_add(1, SeqCst);
                tokio::spawn(async move {
                    let (mut r, mut w) = sock.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        let host_keys_dir = dir.path().join("hostkeys");
        std::fs::create_dir_all(&host_keys_dir).unwrap();
        std::fs::write(
            host_keys_dir.join("ssh_host_ed25519_key.pub"),
            format!("{SPIKE_HOST_KEY} root@spike\n"),
        )
        .unwrap();

        let cfg = MeshConfig {
            root_pub_path,
            snapshot_path,
            kept_list: None,
            root_sha256: None,
            transport_key_path: key_path.clone(),
            capability_key_path: key_path.with_file_name("capability.key"),
            policy: VerifierPolicy::AllowDevSoftware,
            relay_urls: vec![],
            relay_selection: None,
            relay_auth_token: None,
            managed_relay_suffixes: vec![],
            entitlement_refresh: None,
            // Never fires within a run: teardown attribution must be the
            // sweep's, not a keepalive's.
            keepalive: KeepaliveConfig {
                interval: Duration::from_secs(600),
                degraded_misses: 2,
                gone_misses: 4,
            },
            poll_interval,
            static_peers: vec![],
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: Some(Arc::new(KernelSshHandler::new(
                plane.clone(),
                audit.clone(),
                flow_audit,
                host_keys_dir,
                sshd_port,
                // The rig's sshd is this test's own listener, never a service.
                None,
            ))),
            // This spike exercises the ssh tenant only.
            ssh_agent_handler: None,
            keryx_handler: None,
            advertise_inference: false,
            serve_coordinator: false,
            authorized: Some(authorized.clone()),
        };
        let sup = MeshSupervisor::start(cfg).await.expect("supervisor start");
        // The boot install ran synchronously inside start(): the seat can
        // already name itself, which the grant-set install below needs.
        assert_eq!(plane.seat_device_uuid().as_deref(), Some(SEAT));
        let sweep = sup.grant_sweep_client();
        let status = sup.mesh_status_client();
        let hints = sup.bound_sockets();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // The dialer: a raw member endpoint (the dial-side membership gate
        // applies symmetrically, so it verifies the SAME snapshot).
        let dialer_set = AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(snap.as_slice()).unwrap(),
            &root_pub,
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("dialer set");
        let dialer = Arc::new(
            IrohTransport::bind_local(
                dialer_sk,
                vec![PRESENCE_ALPN.to_vec()],
                AdmissionHook::new(Arc::new(RwLock::new(dialer_set))),
            )
            .await
            .expect("dialer bind")
            .0,
        );

        Self {
            _dir: dir,
            root,
            root_pub,
            plane,
            audit,
            authorized,
            sshd_accepts,
            status,
            sweep,
            dialer,
            hints,
            seat_ep,
            token,
            run,
        }
    }

    /// Run the ONE install gate exactly as the poller does. `wake` selects
    /// run A (the wire under test) vs run B (the backstop's honest absence).
    async fn install(&self, seq: u64, with_grant: bool, wake: bool) {
        let bytes = grant_set_bytes(&self.root, seq, with_grant);
        let outcome = install_grant_set(
            &self.plane,
            self.plane.seat_device_uuid().as_deref(),
            self.audit.as_ref(),
            &self.root_pub,
            &bytes,
            GrantSetSource::File,
            wake.then_some(&self.sweep),
            false,
            None,
        )
        .await;
        assert_eq!(outcome, GrantSetOutcome::Installed { seq });
    }

    /// Dial, open, be admitted, and prove the stream is a LIVE SPLICE: the
    /// acceptance carries the rig's pin material, and a payload byte crosses
    /// to the stand-in sshd and back (gortyn/2.1 — the parked-stream settle
    /// read this replaced proved only openness, never a byte path). This is
    /// a liveness assertion, not an event-ordering barrier; the supervisor
    /// makes either relative ordering of `SshAdmitted` and
    /// `GrantSetInstalled` safe.
    async fn splice_admitted_stream(
        &self,
    ) -> (
        Arc<dyn proxenos_ipc::MeshConn>,
        Box<dyn proxenos_ipc::MeshStream>,
    ) {
        let conn = tokio::time::timeout(
            PATIENCE,
            self.dialer
                .dial_for_test(self.seat_ep, &self.hints, SSH_ALPN),
        )
        .await
        .expect("dial timed out")
        .expect("member ssh dial admitted");
        let mut stream = conn.open_stream().await.expect("open stream");
        write_frame(
            &mut stream,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .expect("write open frame");
        let decision: SshDecision = tokio::time::timeout(PATIENCE, read_frame(&mut stream))
            .await
            .expect("decision timed out")
            .expect("read decision");
        assert_eq!(
            decision.body,
            Some(ssh_decision::Body::Accepted(
                proxenos_mesh::ssh::SshAccepted {
                    host_keys: vec![SPIKE_HOST_KEY.to_string()],
                }
            )),
            "the dialer is admitted and served the pin material"
        );
        // The stream is RAW from here: a byte to the stand-in sshd and back
        // proves a live byte path in BOTH directions — what the parked rig
        // never could.
        tokio::io::AsyncWriteExt::write_all(&mut stream, b"ping")
            .await
            .expect("write into the splice");
        let mut echo = [0u8; 4];
        tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read_exact(&mut stream, &mut echo),
        )
        .await
        .expect("the echo returns")
        .expect("read the echo");
        assert_eq!(&echo, b"ping", "payload crossed the splice both ways");
        (conn, stream)
    }

    /// Await the connection's close and require the sweep's signature:
    /// application code [`CLOSE_REVOKED`] with the grant plane's reason
    /// bytes, distinguishable from membership revocation's `b"revoked"`.
    async fn await_grant_revoked_close(&self, conn: &dyn proxenos_ipc::MeshConn) {
        let cause = tokio::time::timeout(PATIENCE, conn.closed())
            .await
            .expect("the sweep must close the parked ssh connection");
        match cause {
            CloseCause::Peer { code, reason } => {
                assert_eq!(code, u64::from(CLOSE_REVOKED));
                assert_eq!(reason, b"grant-revoked".to_vec());
            }
            other => panic!("expected the grant-revoked close, got {other:?}"),
        }
    }

    async fn stop(self) {
        self.token.cancel();
        let _ = self.run.await;
    }
}

/// **G3, run A — the install-triggered sweep, on a REAL SPLICED SESSION**
/// (gortyn/2.1: what phase 1 proved only for parked streams). The poll tick
/// is parked at an hour: after the boot install and the run loop's one
/// immediate first tick (both before the stream exists), NO cadence can
/// sweep within `PATIENCE`. The teardown observed here is therefore caused
/// by the seq-2 install's wake, end to end through the production chain:
/// `install_grant_set` → `GrantSweepClient` → `Event::GrantSetInstalled` →
/// `sweep()` → `KernelSshHandler::retains` (false: the empty set revoked by
/// omission) → connection close, observed by the dialer as the live splice
/// dying and the grant-revoked close cause.
#[tokio::test]
async fn g3_an_installed_revocation_tears_down_a_live_spliced_stream_without_a_tick() {
    let leg = LiveLeg::start(Duration::from_secs(3600)).await;
    leg.install(1, true, false).await;
    let (conn, _stream) = leg.splice_admitted_stream().await;

    let t_install = Instant::now();
    leg.install(2, false, true).await;
    let installed_in = t_install.elapsed();
    leg.await_grant_revoked_close(conn.as_ref()).await;
    let install_to_teardown = t_install.elapsed();

    emit_evidence(
        "g3-run-a-install-triggered.json",
        serde_json::json!({
            "leg": "g3-run-a-install-triggered",
            "poll_interval_secs": 3600,
            "install_ms": installed_in.as_millis() as u64,
            "install_us": installed_in.as_micros() as u64,
            "install_to_teardown_ms": install_to_teardown.as_millis() as u64,
            "install_to_teardown_us": install_to_teardown.as_micros() as u64,
            "close_code": CLOSE_REVOKED,
            "close_reason": "grant-revoked",
        }),
    );
    leg.stop().await;
}

/// Coordinator-roles part 1, pin 14, at each ssh posture with the production
/// handler: a dialer that loses its key, or its membership, opens one more
/// stream on the connection it still holds, before any sweep. The handler is
/// never asked: it writes a row for every admission it judges, and no row
/// appears. `audit` is why the check stands outside it. With no grant at all
/// that posture still admits the first stream, and it would admit the second
/// the same way. The splice that was admitted before stays up; closing the
/// connection is the sweep's.
async fn a_lost_carriers_next_ssh_stream_reaches_no_handler(posture: EnforcePosture) {
    for keyed in [Some(false), None] {
        let lost = if keyed.is_some() { "key" } else { "membership" };
        let leg = LiveLeg::start_at(Duration::from_secs(3600), posture).await;
        if posture != EnforcePosture::Audit {
            leg.install(1, true, false).await;
        }
        let (conn, mut live) = leg.splice_admitted_stream().await;
        // That admission queued a sweep before its echo came back, so an
        // answer on the same queue means the sweep has run.
        leg.status.status().await.expect("the seat's status");
        let rows = leg.audit.0.lock().unwrap().len();

        let dialer_ep = leg.dialer.local_id();
        let members: Vec<_> = std::iter::once((leg.seat_ep, SEAT, true))
            .chain(keyed.map(|keyed| (dialer_ep, DIALER, keyed)))
            .collect();
        let next = AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(
                snapshot_of(&leg.root, &members).as_slice(),
            )
            .unwrap(),
            &leg.root_pub,
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("the next set");
        *leg.authorized.write().unwrap() = next;

        let mut refused = conn.open_stream().await.expect("the connection stands");
        write_frame(
            &mut refused,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .expect("write open frame");
        let mut answer = Vec::new();
        let ended = tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read_to_end(&mut refused, &mut answer),
        )
        .await
        .expect("the seat ends the stream");
        assert_eq!(
            leg.audit.0.lock().unwrap().len(),
            rows,
            "no {lost}: the handler judged the stream"
        );
        assert_eq!(answer, b"", "no {lost}: the stream was answered");
        assert!(ended.is_ok(), "no {lost}: the connection fell: {ended:?}");
        assert_eq!(
            leg.sshd_accepts.load(SeqCst),
            1,
            "no {lost}: a second splice"
        );

        tokio::io::AsyncWriteExt::write_all(&mut live, b"pong")
            .await
            .expect("write into the earlier splice");
        let mut echo = [0u8; 4];
        tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read_exact(&mut live, &mut echo),
        )
        .await
        .expect("the earlier splice still echoes")
        .expect("read the echo");
        assert_eq!(&echo, b"pong");
        leg.stop().await;
    }
}

#[tokio::test]
async fn a_lost_carriers_next_ssh_stream_reaches_no_handler_at_off() {
    a_lost_carriers_next_ssh_stream_reaches_no_handler(EnforcePosture::Off).await;
}

#[tokio::test]
async fn a_lost_carriers_next_ssh_stream_reaches_no_handler_at_audit() {
    a_lost_carriers_next_ssh_stream_reaches_no_handler(EnforcePosture::Audit).await;
}

#[tokio::test]
async fn a_lost_carriers_next_ssh_stream_reaches_no_handler_at_on() {
    a_lost_carriers_next_ssh_stream_reaches_no_handler(EnforcePosture::On).await;
}

/// **G6, the SIMULATED leg** (the PRD's own fallback: "use the real phone iff
/// the ceremony-v5 increment is ready, else record the simulated gesture and
/// say so" — ceremony v5's grant block is Chunk E, so this is the simulated
/// gesture, and the evidence row says so). The round trip is the runbook's:
/// compose → sign → export → courier gesture → the REAL file poller installs
/// → read back. The dev_software root stands in for the phone's FaceID
/// ceremony and an `fs::rename` for AirDrop; what this measures is the
/// MECHANICAL floor of the file gesture — the human-mediated baseline
/// (minutes, not seconds) is the deferred measurement, named in the close
/// text with its Chunk-E trigger.
#[tokio::test]
async fn g6_simulated_standing_mint_ceremony_round_trip_installs_and_reads_back() {
    fn endpoint(n: u8) -> [u8; 32] {
        let mut id = [0u8; 32];
        id[0] = n;
        id
    }

    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let root = MeshRoot::generate();
    let seat_ep = endpoint(1);
    let snap = snapshot_bytes(&root, seat_ep, endpoint(2));
    let set = AuthorizedSet::from_snapshot(
        &proxenos_mesh_cert::SignedSnapshot::decode(snap.as_slice()).unwrap(),
        &root.root_public_sec1(),
        now_unix(),
        VerifierPolicy::AllowDevSoftware,
    )
    .expect("membership set");
    let plane = Arc::new(GrantPlane::new(
        Arc::new(NullLedger),
        Arc::new(RwLock::new(set)),
        seat_ep,
        Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
        proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        // Install runs in EVERY posture (the arming runbook's staging rule:
        // deliver, watch it install, read it back, only then arm) — the
        // ceremony round trip ends at the read-back, not at enforcement.
        EnforcePosture::Off,
    ));
    let audit = Arc::new(SinkAudit::default());

    let t0 = Instant::now();
    // ①② compose + sign — the dev_software root standing in for FaceID.
    let bytes = grant_set_bytes(&root, 1, true);
    // ③ export: the signing side writes its artifact to an outbox…
    let outbox = dir.path().join("outbox/grant-set.bin");
    std::fs::create_dir_all(outbox.parent().unwrap()).unwrap();
    std::fs::write(&outbox, &bytes).unwrap();
    // ④ …the courier gesture (the AirDrop stand-in) lands it at the seat's
    // configured `[grants].set_path`…
    let delivered = dir.path().join("mesh/grant-set.bin");
    std::fs::create_dir_all(delivered.parent().unwrap()).unwrap();
    std::fs::rename(&outbox, &delivered).unwrap();
    // ⑤ …the REAL file poller's tick judges the delivered bytes…
    let mut poller = GrantSetPoller::new(plane.clone(), audit.clone(), root.root_public_sec1());
    let outcome = poller.on_tick(tokio::fs::read(&delivered).await.ok()).await;
    assert_eq!(outcome, Some(GrantSetOutcome::Installed { seq: 1 }));
    // ⑥ …and the installed set reads back (the runbook's inspection step).
    let installed = plane.installed().expect("installed set readable");
    assert_eq!(installed.seq(), 1);
    assert_eq!(installed.records().len(), 1);
    let elapsed = t0.elapsed();

    emit_evidence(
        "g6-simulated-ceremony.json",
        serde_json::json!({
            "leg": "g6-simulated-ceremony",
            "simulated": true,
            "descope": "ceremony-v5's grant block is Chunk E: the phone-signed, human-mediated \
                        baseline (compose → AirDrop → FaceID → export → install; minutes) is \
                        NOT measured here — this leg times the mechanical floor of the same \
                        file gesture with a dev_software root standing in for the phone",
            "round_trip_ms": elapsed.as_millis() as u64,
            "round_trip_us": elapsed.as_micros() as u64,
        }),
    );
}

/// **G3, run B — the poll tick is the backstop.** The same rig with the wake
/// deliberately absent (`None` at the install gate) and a short tick: the
/// every-tick sweep alone finds the coverage-lost stream and tears it down,
/// at tick-bounded latency. This is the leg that proves the backstop carries
/// the property on its own — and what a seat without the wake (a stopped
/// supervisor's fire-and-forget miss) degrades to.
#[tokio::test]
async fn g3_backstop_the_poll_tick_tears_down_without_the_wake() {
    let leg = LiveLeg::start(Duration::from_millis(500)).await;
    leg.install(1, true, false).await;
    let (conn, _stream) = leg.splice_admitted_stream().await;

    let t_install = Instant::now();
    leg.install(2, false, false).await;
    let installed_in = t_install.elapsed();
    leg.await_grant_revoked_close(conn.as_ref()).await;
    let install_to_teardown = t_install.elapsed();

    emit_evidence(
        "g3-run-b-tick-backstop.json",
        serde_json::json!({
            "leg": "g3-run-b-tick-backstop",
            "poll_interval_ms": 500,
            "install_ms": installed_in.as_millis() as u64,
            "install_us": installed_in.as_micros() as u64,
            "install_to_teardown_ms": install_to_teardown.as_millis() as u64,
            "install_to_teardown_us": install_to_teardown.as_micros() as u64,
            "close_code": CLOSE_REVOKED,
            "close_reason": "grant-revoked",
        }),
    );
    leg.stop().await;
}

// =============================================================================
// The two-supervisor dial-plane rig (gortyn/2.1 P2-2)
// =============================================================================

/// The dialer's synthetic local session (the 2.2 door supplies a real one).
const DIAL_SESSION: &str = "7f000000-aaaa-4bbb-8ccc-000000000002";

fn dial_actors() -> (proxenos_types::UserId, proxenos_types::SessionId) {
    (
        proxenos_types::UserId(USER.parse().expect("fixture uuid")),
        proxenos_types::SessionId(DIAL_SESSION.parse().expect("fixture uuid")),
    )
}

/// The two-SUPERVISOR rig: the same production target seat as [`LiveLeg`],
/// but the dialer is a FULL second `MeshSupervisor` driven through the
/// daemon's [`MeshSshDialer`] — a real `Event::SshDial`, the loop's
/// membership + address resolution (the static-peer override branch), the
/// dial leg's register-before-first-use, and the dialed-direction flow row,
/// all in one run. `LiveLeg` stays untouched: its raw dialer is exactly
/// right for G3/G6, and its evidence is landed.
struct TwoSeatRig {
    _dir: tempfile::TempDir,
    root: MeshRoot,
    root_pub: Vec<u8>,
    plane: Arc<GrantPlane>,
    target_audit: Arc<SinkAudit>,
    sweep: GrantSweepClient,
    dialer: MeshSshDialer,
    dialer_audit: Arc<SinkAudit>,
    target_token: CancellationToken,
    target_run: tokio::task::JoinHandle<()>,
    dialer_token: CancellationToken,
    dialer_run: tokio::task::JoinHandle<()>,
}

impl TwoSeatRig {
    /// Both ticks parked at an hour: teardown attribution is the install
    /// WAKE's (the P2-2 e2e and the G4 run A).
    async fn start() -> Self {
        Self::start_with(Duration::from_secs(3600)).await
    }

    /// `target_tick` is the TARGET supervisor's poll tick — the only tick
    /// that sweeps served connections; the dialer's stays parked (its tick
    /// sweeps nothing this rig admits). The G4 run B sets it short.
    async fn start_with(target_tick: Duration) -> Self {
        let dir = tempfile::tempdir().unwrap();
        crate::custody_dir(dir.path());
        let seat_key_path = dir.path().join("seat/mesh/transport.key");
        let seat_ep = load_or_create_transport_key(&seat_key_path)
            .expect("seat transport key")
            .endpoint_id();
        // The dialer's identity comes from ITS OWN key file — a supervisor
        // reads its identity from `transport_key_path`, so the snapshot must
        // bind the id that file will yield.
        let dialer_key_path = dir.path().join("dialer/mesh/transport.key");
        let dialer_ep = load_or_create_transport_key(&dialer_key_path)
            .expect("dialer transport key")
            .endpoint_id();

        let root = MeshRoot::generate();
        let root_pub = root.root_public_sec1();
        let snap = snapshot_bytes(&root, seat_ep, dialer_ep);
        // One root, one snapshot, two seats: both configs read the SAME
        // files — that shared membership is what makes them mutually member.
        let root_pub_path = dir.path().join("root-pub.sec1");
        let snapshot_path = dir.path().join("snapshot.bin");
        std::fs::write(&root_pub_path, &root_pub).unwrap();
        std::fs::write(&snapshot_path, &snap).unwrap();

        // ---- the target seat: LiveLeg's wiring, restated ----
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let plane = Arc::new(GrantPlane::new(
            Arc::new(NullLedger),
            authorized.clone(),
            seat_ep,
            Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            EnforcePosture::On,
        ));
        let target_audit = Arc::new(SinkAudit::default());
        let (target_flow_audit, _target_flow_audit_task) = start_flow_audit(target_audit.clone());
        let sshd = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the stand-in sshd");
        let sshd_port = sshd.local_addr().expect("sshd addr").port();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = sshd.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = sock.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        let host_keys_dir = dir.path().join("hostkeys");
        std::fs::create_dir_all(&host_keys_dir).unwrap();
        std::fs::write(
            host_keys_dir.join("ssh_host_ed25519_key.pub"),
            format!("{SPIKE_HOST_KEY} root@spike\n"),
        )
        .unwrap();
        let target_cfg = MeshConfig {
            root_pub_path: root_pub_path.clone(),
            snapshot_path: snapshot_path.clone(),
            kept_list: None,
            root_sha256: None,
            transport_key_path: seat_key_path.clone(),
            capability_key_path: seat_key_path.with_file_name("capability.key"),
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
            poll_interval: target_tick,
            static_peers: vec![],
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: Some(Arc::new(KernelSshHandler::new(
                plane.clone(),
                target_audit.clone(),
                target_flow_audit,
                host_keys_dir,
                sshd_port,
                // The rig's sshd is this test's own listener, never a service.
                None,
            ))),
            // This spike exercises the ssh tenant only.
            ssh_agent_handler: None,
            keryx_handler: None,
            advertise_inference: false,
            serve_coordinator: false,
            authorized: Some(authorized.clone()),
        };
        let target_sup = MeshSupervisor::start(target_cfg)
            .await
            .expect("target supervisor start");
        assert_eq!(plane.seat_device_uuid().as_deref(), Some(SEAT));
        let sweep = target_sup.grant_sweep_client();
        let seat_hints = target_sup.bound_sockets();
        let target_token = CancellationToken::new();
        let target_run = tokio::spawn(target_sup.run(target_token.clone()));

        // ---- the dialer seat: a dialer-only supervisor (`ssh_handler:
        // None` — legal by design; the ALPN offer gates only serving) whose
        // static peer entry is the production route to the target ----
        let dialer_cfg = MeshConfig {
            root_pub_path,
            snapshot_path,
            kept_list: None,
            root_sha256: None,
            transport_key_path: dialer_key_path.clone(),
            capability_key_path: dialer_key_path.with_file_name("capability.key"),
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
            poll_interval: Duration::from_secs(3600),
            static_peers: vec![StaticPeer {
                id: seat_ep,
                relay_url: None,
                hints: seat_hints,
            }],
            coordinators: vec![],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            // This spike exercises the ssh tenant only.
            ssh_agent_handler: None,
            keryx_handler: None,
            advertise_inference: false,
            serve_coordinator: false,
            authorized: None,
        };
        let dialer_sup = MeshSupervisor::start(dialer_cfg)
            .await
            .expect("dialer supervisor start");
        let dialer_audit = Arc::new(SinkAudit::default());
        let (dialer_flow_audit, _dialer_flow_audit_task) = start_flow_audit(dialer_audit.clone());
        let dialer = MeshSshDialer::new(dialer_sup.ssh_client(), dialer_flow_audit);
        let dialer_token = CancellationToken::new();
        let dialer_run = tokio::spawn(dialer_sup.run(dialer_token.clone()));

        Self {
            _dir: dir,
            root,
            root_pub,
            plane,
            target_audit,
            sweep,
            dialer,
            dialer_audit,
            target_token,
            target_run,
            dialer_token,
            dialer_run,
        }
    }

    /// The target seat's install gate — [`LiveLeg::install`], restated.
    async fn install(&self, seq: u64, with_grant: bool, wake: bool) {
        let bytes = grant_set_bytes(&self.root, seq, with_grant);
        self.install_prepared(seq, &bytes, wake).await;
    }

    /// Install bytes prepared outside the measured span. G4 measures the
    /// production install gate and teardown, not fixture signing on the
    /// caller side.
    async fn install_prepared(&self, seq: u64, bytes: &[u8], wake: bool) {
        let outcome = install_grant_set(
            &self.plane,
            self.plane.seat_device_uuid().as_deref(),
            self.target_audit.as_ref(),
            &self.root_pub,
            bytes,
            GrantSetSource::File,
            wake.then_some(&self.sweep),
            false,
            None,
        )
        .await;
        assert_eq!(outcome, GrantSetOutcome::Installed { seq });
    }

    /// One production dial: `Event::SshDial` through the daemon seam, with
    /// the synthetic local session in the actor tuple.
    async fn open_ssh(&self) -> proxenos_kernel::ssh::SshDialed {
        use proxenos_kernel::ssh::SshDialer as _;
        let (user, session) = dial_actors();
        tokio::time::timeout(
            PATIENCE,
            self.dialer.open_ssh(
                SEAT.into(),
                "ssh".into(),
                proxenos_kernel::ssh::SshDialActor {
                    user: Some(user),
                    session: Some(session),
                    sandbox: None,
                },
                None,
            ),
        )
        .await
        .expect("the dial resolves within the bound")
        .expect("the covering grant admits the dial")
    }

    /// Await one `ssh.stream_closed` row in `sink` whose direction matches,
    /// returning the decoded payload and the row's actor columns.
    async fn await_flow_row(
        sink: &SinkAudit,
        direction: &str,
    ) -> (
        proxenos_proto::audit::SshStreamClosedPayload,
        Option<proxenos_types::UserId>,
        Option<proxenos_types::SessionId>,
    ) {
        use proxenos_audit::AuditPayload as _;
        tokio::time::timeout(PATIENCE, async {
            loop {
                {
                    let events = sink.0.lock().unwrap();
                    if let Some((payload, user, session)) = events.iter().find_map(|e| {
                        if e.kind != proxenos_proto::audit::SshStreamClosedPayload::KIND {
                            return None;
                        }
                        let p = proxenos_proto::audit::SshStreamClosedPayload::decode(
                            e.payload.as_slice(),
                        )
                        .expect("decode flow row");
                        (p.direction == direction).then_some((p, e.actor_user, e.actor_session))
                    }) {
                        return (payload, user, session);
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the {direction} flow row arrives"))
    }

    /// Await at least `count` `ssh.stream_closed` rows of `direction` in
    /// `sink`, returned in append order — the sampled runs read the k-th.
    async fn await_flow_rows(
        sink: &SinkAudit,
        direction: &str,
        count: usize,
    ) -> Vec<proxenos_proto::audit::SshStreamClosedPayload> {
        use proxenos_audit::AuditPayload as _;
        tokio::time::timeout(PATIENCE, async {
            loop {
                let rows: Vec<_> = {
                    let events = sink.0.lock().unwrap();
                    events
                        .iter()
                        .filter(|e| e.kind == proxenos_proto::audit::SshStreamClosedPayload::KIND)
                        .map(|e| {
                            proxenos_proto::audit::SshStreamClosedPayload::decode(
                                e.payload.as_slice(),
                            )
                            .expect("decode flow row")
                        })
                        .filter(|p| p.direction == direction)
                        .collect()
                };
                if rows.len() >= count {
                    return rows;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{count} {direction} flow rows arrive"))
    }

    async fn stop(self) {
        self.dialer_token.cancel();
        let _ = self.dialer_run.await;
        self.target_token.cancel();
        let _ = self.target_run.await;
    }
}

/// **The P2-2 E2E, ordering A: a real `Event::SshDial` → admission →
/// splice → revoke-mid-session, across TWO live supervisors.** The dial
/// runs the production plane end to end (loop resolution over the static
/// peer, register-before-first-use, handshake, pin material), payload
/// crosses both ways, then the target's seq-2 install (revocation by
/// omission, wake fired, poll parked at an hour) kills the live splice
/// under the dialer's reader — and BOTH flow rows land: the target's
/// "served" row and the dialer's "dialed" row with the LOCAL session in the
/// actor columns.
#[tokio::test]
async fn e2e_a_supervisor_driven_ssh_dial_splices_and_a_revocation_tears_it_down_mid_session() {
    let rig = TwoSeatRig::start().await;
    rig.install(1, true, false).await;

    let mut dialed = rig.open_ssh().await;
    assert_eq!(
        dialed.host_keys,
        vec![SPIKE_HOST_KEY.to_string()],
        "the acceptance carries the target's pin material"
    );
    tokio::io::AsyncWriteExt::write_all(&mut dialed.stream, b"ping")
        .await
        .expect("write into the splice");
    let mut echo = [0u8; 4];
    tokio::time::timeout(
        PATIENCE,
        tokio::io::AsyncReadExt::read_exact(&mut dialed.stream, &mut echo),
    )
    .await
    .expect("the echo returns")
    .expect("read the echo");
    assert_eq!(&echo, b"ping", "payload crossed the dial plane both ways");

    let t_install = Instant::now();
    rig.install(2, false, true).await;
    // The splice dies under the reader: the next read observes the
    // teardown (an error from the closed connection, or a bare EOF) —
    // never further payload.
    let mut buf = [0u8; 1];
    let outcome = tokio::time::timeout(
        PATIENCE,
        tokio::io::AsyncReadExt::read(&mut dialed.stream, &mut buf),
    )
    .await
    .expect("the revocation must kill the live splice");
    let saw_eof = matches!(outcome, Ok(0));
    assert!(
        saw_eof || outcome.is_err(),
        "no further payload crosses after the teardown"
    );
    let install_to_teardown = t_install.elapsed();

    drop(dialed);
    let (row, user, session) = TwoSeatRig::await_flow_row(&rig.dialer_audit, "dialed").await;
    let (want_user, want_session) = dial_actors();
    assert_eq!(
        user,
        Some(want_user),
        "the LOCAL user rides the actor column"
    );
    assert_eq!(
        session,
        Some(want_session),
        "the LOCAL session rides the actor column"
    );
    assert_eq!(row.peer_device_uuid, SEAT);
    assert_eq!(row.target_service, "ssh");
    assert_eq!(row.bytes_up, 4, "one ping up (dialer-POV counts)");
    assert_eq!(row.bytes_down, 4, "one echo down");
    // The guard's `clean` mirrors what the reader observed: a hard error is
    // not clean; a bare EOF is (the one-ended `clean` contract).
    assert_eq!(row.clean, saw_eof, "clean iff the teardown surfaced as EOF");
    assert_eq!(
        row.dial_kind, "cold",
        "the first dial after boot found no connection to reuse (P2-13)"
    );

    let (served, s_user, s_session) = TwoSeatRig::await_flow_row(&rig.target_audit, "served").await;
    assert!(
        s_user.is_none() && s_session.is_none(),
        "the served row keeps all-None actors (foreign principal in-payload)"
    );
    assert_eq!(served.peer_device_uuid, DIALER);
    assert_eq!(served.bytes_up, 4);
    assert_eq!(served.bytes_down, 4);

    emit_evidence(
        "p2-2-e2e-revoke-mid-session.json",
        serde_json::json!({
            "leg": "p2-2-e2e-revoke-mid-session",
            "poll_interval_secs": 3600,
            "install_to_teardown_ms": install_to_teardown.as_millis() as u64,
            "install_to_teardown_us": install_to_teardown.as_micros() as u64,
        }),
    );
    rig.stop().await;
}

/// **The P2-2 E2E, ordering B: the dead-conn re-dial.** The first session's
/// connection is killed by a revocation; a re-grant then re-dials — and the
/// dial plane must succeed IN ONE request whichever race it lands in: the
/// watcher already reaped the dead registry entry (fresh dial), or the
/// stale entry is still cached and its `open_stream` failure falls through
/// to the fresh dial (dead conn = cache miss). The second splice carries
/// payload both ways.
#[tokio::test]
async fn e2e_a_dead_conn_re_dials_and_the_second_session_splices() {
    let rig = TwoSeatRig::start().await;
    rig.install(1, true, false).await;

    let mut first = rig.open_ssh().await;
    tokio::io::AsyncWriteExt::write_all(&mut first.stream, b"ping")
        .await
        .expect("write into the first splice");
    let mut echo = [0u8; 4];
    tokio::time::timeout(
        PATIENCE,
        tokio::io::AsyncReadExt::read_exact(&mut first.stream, &mut echo),
    )
    .await
    .expect("the first echo returns")
    .expect("read the first echo");

    // Revoke: the target sweep closes the ssh CONNECTION under the session.
    rig.install(2, false, true).await;
    let _ = tokio::time::timeout(
        PATIENCE,
        tokio::io::AsyncReadExt::read(&mut first.stream, &mut [0u8; 1]),
    )
    .await
    .expect("the revocation must kill the first splice");
    drop(first);

    // Re-grant and re-dial: one request, either race arm.
    rig.install(3, true, true).await;
    let mut second = rig.open_ssh().await;
    tokio::io::AsyncWriteExt::write_all(&mut second.stream, b"ping")
        .await
        .expect("write into the second splice");
    let mut echo2 = [0u8; 4];
    tokio::time::timeout(
        PATIENCE,
        tokio::io::AsyncReadExt::read_exact(&mut second.stream, &mut echo2),
    )
    .await
    .expect("the second echo returns")
    .expect("read the second echo");
    assert_eq!(&echo2, b"ping", "the re-dialed session splices payload");

    drop(second);
    rig.stop().await;
}

// =============================================================================
// G4 sampled runs (gortyn/2.3 P2-13): revocation → teardown, N samples
// =============================================================================

/// `PROXENOS_BASELINE_SAMPLES`: a positive integer, else 3 (the gate's
/// small run; the collection runner sets 30).
fn baseline_samples() -> usize {
    std::env::var("PROXENOS_BASELINE_SAMPLES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or(3)
}

/// Nearest-rank `(p50, p95, max)` in ms over µs samples (`p95` at N = 30
/// is the second-largest sample; at N ≤ 20 it is the max).
fn percentiles_ms(samples_us: &[u64]) -> (f64, f64, f64) {
    let mut sorted = samples_us.to_vec();
    sorted.sort_unstable();
    let rank = |p: f64| sorted[((p * sorted.len() as f64).ceil() as usize).max(1) - 1] as f64 / 1e3;
    (rank(0.50), rank(0.95), rank(1.0))
}

/// Wait from an observed tick until the next occurrence of `target_phase`.
/// Setup may cross one or more ticks; sleeping the phase itself would shift
/// from "phase within the cadence" to "time since setup completed".
fn wait_to_tick_phase(elapsed: Duration, period: Duration, target_phase: Duration) -> Duration {
    assert!(!period.is_zero() && target_phase < period);
    let period_ns = period.as_nanos();
    let current_ns = elapsed.as_nanos() % period_ns;
    let target_ns = target_phase.as_nanos();
    let wait_ns = if current_ns <= target_ns {
        target_ns - current_ns
    } else {
        period_ns - current_ns + target_ns
    };
    Duration::from_nanos(u64::try_from(wait_ns).expect("one tick fits in u64 nanoseconds"))
}

fn tick_phase(elapsed: Duration, period: Duration) -> Duration {
    Duration::from_nanos(
        u64::try_from(elapsed.as_nanos() % period.as_nanos())
            .expect("one tick fits in u64 nanoseconds"),
    )
}

#[test]
fn g4_phase_scheduler_wraps_to_the_same_phase_of_the_next_tick() {
    let tick = Duration::from_millis(500);
    assert_eq!(
        wait_to_tick_phase(Duration::from_millis(490), tick, Duration::from_millis(483)),
        Duration::from_millis(493),
        "a missed late phase wraps to that phase next tick, not one whole phase after now"
    );
}

/// **G4, sampled** — the P2-2 e2e's revoke-mid-session, N times on fresh
/// splices, timed at the dialer: `install(2k−1, grant)` (admission needs
/// no tick — the plane updates synchronously) → a production dial + one
/// echo → `t0` → `install(2k, empty, wake?)` → the dialer's next read
/// observes the teardown → `t0.elapsed()`. Run A hands the install gate
/// the wake with the target's tick parked (the sample is the wake → sweep
/// → close chain, end to end); run B hands it `None` with a short target
/// tick (the sample is the backstop, tick-bounded: the sweep's own cost
/// plus the wait to the next tick). Run B first observes one real tick-driven
/// teardown, then places each revoking install at phase `(k−1)·tick/N`
/// relative to the previously observed tick. Setup time is folded modulo the
/// cadence, so a late target wraps to the same phase of the next tick instead
/// of adding a fixed sleep after the echo. Every dial after
/// the first is the dead-connection re-dial (the previous connection was
/// closed by the revocation, so the dial plane must dial again) and its
/// row is `cold` by the observable — recorded per sample as a fact and
/// asserted. Latency is never asserted; `PATIENCE` is the liveness bound.
async fn g4_sampled_run(leg: &str, target_tick: Duration, wake: bool, summary: &str) {
    let n = baseline_samples();
    let rig = TwoSeatRig::start_with(target_tick).await;
    let mut samples_us = Vec::with_capacity(n);
    let mut phase_targets_ms = Vec::with_capacity(n);
    let mut phase_offsets_ms = Vec::with_capacity(n);
    let mut dial_kinds = Vec::with_capacity(n);
    let mut teardowns = Vec::with_capacity(n);
    let mut tick_anchor = None;
    let seq_offset = if wake {
        0
    } else {
        // A production no-wake teardown is the clock edge. The read observes
        // it a small constant propagation later and gives subsequent samples
        // a real cadence anchor instead of an arbitrary rig-start timestamp.
        rig.install(1, true, false).await;
        let mut calibration = rig.open_ssh().await;
        tokio::io::AsyncWriteExt::write_all(&mut calibration.stream, b"ping")
            .await
            .expect("write calibration ping");
        let mut echo = [0u8; 4];
        tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read_exact(&mut calibration.stream, &mut echo),
        )
        .await
        .expect("the calibration echo returns")
        .expect("read the calibration echo");
        rig.install(2, false, false).await;
        let outcome = tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read(&mut calibration.stream, &mut [0u8; 1]),
        )
        .await
        .expect("the calibration tick tears the splice down");
        assert!(
            matches!(outcome, Ok(0)) || outcome.is_err(),
            "the calibration tick allows no further payload"
        );
        tick_anchor = Some(Instant::now());
        drop(calibration);
        TwoSeatRig::await_flow_rows(&rig.dialer_audit, "dialed", 1).await;
        TwoSeatRig::await_flow_rows(&rig.target_audit, "served", 1).await;
        rig.dialer_audit.0.lock().unwrap().clear();
        rig.target_audit.0.lock().unwrap().clear();
        2
    };
    for k in 1..=n {
        let seq = 2 * k as u64 + seq_offset;
        rig.install(seq - 1, true, false).await;
        let mut dialed = rig.open_ssh().await;
        tokio::io::AsyncWriteExt::write_all(&mut dialed.stream, b"ping")
            .await
            .expect("write into the splice");
        let mut echo = [0u8; 4];
        tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read_exact(&mut dialed.stream, &mut echo),
        )
        .await
        .expect("the echo returns")
        .expect("read the echo");
        assert_eq!(&echo, b"ping", "sample {k}: payload crossed both ways");

        let revocation = grant_set_bytes(&rig.root, seq, false);
        let revocation_prepared = Instant::now();
        // Run B only: align to a phase of the observed cadence, not a fixed
        // delay from this echo. Run A's tick is parked and uses no phase.
        let phase_target = if wake {
            Duration::ZERO
        } else {
            target_tick.mul_f64((k - 1) as f64 / n as f64)
        };
        if let Some(anchor) = tick_anchor {
            tokio::time::sleep(wait_to_tick_phase(
                anchor.elapsed(),
                target_tick,
                phase_target,
            ))
            .await;
            phase_offsets_ms.push(tick_phase(anchor.elapsed(), target_tick).as_secs_f64() * 1e3);
        } else {
            phase_offsets_ms.push(0.0);
        }
        phase_targets_ms.push(phase_target.as_secs_f64() * 1e3);

        let t_install = Instant::now();
        assert!(
            revocation_prepared <= t_install,
            "sample {k}: fixture signing completes before the install→teardown clock starts"
        );
        rig.install_prepared(seq, &revocation, wake).await;
        let mut buf = [0u8; 1];
        let outcome = tokio::time::timeout(
            PATIENCE,
            tokio::io::AsyncReadExt::read(&mut dialed.stream, &mut buf),
        )
        .await
        .unwrap_or_else(|_| {
            panic!("sample {k}: the revocation must tear the live splice down within {PATIENCE:?}")
        });
        let install_to_teardown = t_install.elapsed();
        if !wake {
            tick_anchor = Some(Instant::now());
        }
        let saw_eof = matches!(outcome, Ok(0));
        assert!(
            saw_eof || outcome.is_err(),
            "sample {k}: no further payload crosses after the teardown"
        );
        drop(dialed);

        let rows = TwoSeatRig::await_flow_rows(&rig.dialer_audit, "dialed", k).await;
        let row = &rows[k - 1];
        assert_eq!(row.bytes_up, 4, "sample {k}: one ping up");
        assert_eq!(row.bytes_down, 4, "sample {k}: one echo down");
        assert_eq!(
            row.dial_kind, "cold",
            "sample {k}: the first dial after boot, and every re-dial after a revocation closed the connection, dials (P2-13)"
        );
        samples_us.push(u64::try_from(install_to_teardown.as_micros()).unwrap_or(u64::MAX));
        dial_kinds.push(row.dial_kind.clone());
        teardowns.push(if saw_eof { "eof" } else { "error" });
    }
    let (p50_ms, p95_ms, max_ms) = percentiles_ms(&samples_us);
    emit_evidence(
        &format!("{leg}.json"),
        serde_json::json!({
            "leg": leg,
            "gate": "G4 (phase-2 numbering; the g3-run-* files beside it are phase-1's G3 — the same install→teardown property, one sample each)",
            "tick_ms": target_tick.as_millis() as u64,
            "wake": wake,
            "n": n,
            "samples_us": samples_us,
            "phase_targets_ms": phase_targets_ms,
            "phase_offsets_ms": phase_offsets_ms,
            "p50_ms": p50_ms,
            "p95_ms": p95_ms,
            "max_ms": max_ms,
            "dial_kinds": dial_kinds,
            "teardown_observed": teardowns,
            "summary": summary,
        }),
    );
    rig.stop().await;
}

/// **G4, run A (sampled) — the install wake.** Target tick parked at an
/// hour: every teardown within `PATIENCE` is the wake's (splice the wake
/// out of `install_grant_set` and sample 1 times out).
#[tokio::test]
async fn g4_sampled_install_wake_teardown() {
    g4_sampled_run(
        "g4-run-a-install-wake",
        Duration::from_secs(3600),
        true,
        "install wake → supervisor sweep → connection close, observed at the dialer's reader; the sweep's own cost",
    )
    .await;
}

/// **G4, run B (sampled) — the tick backstop.** No wake, target tick
/// 500 ms: every teardown is the every-tick sweep's (park the tick and
/// sample 1 times out); the revoking installs are stratified over the
/// tick's phase, so the series spans `[sweep cost, tick + sweep cost]`.
#[tokio::test]
async fn g4_sampled_tick_backstop_teardown() {
    g4_sampled_run(
        "g4-run-b-tick-backstop",
        Duration::from_millis(500),
        false,
        "tick-bounded: the sweep's own cost + the wait to the next tick; phase_targets_ms are stratified (k−1)·tick/N and phase_offsets_ms are the observed install phases relative to the preceding tick-driven teardown; no wake",
    )
    .await;
}
