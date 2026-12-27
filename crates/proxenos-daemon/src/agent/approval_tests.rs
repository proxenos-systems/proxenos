// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/6.4c — the door goes live, pinned AT the door: P6-22's coverage
//! table (listing, order, comment and an explicit request's verdict, over
//! posture × axis × factor), Q13's order case, a revoked tag 28, P6-24's sheet
//! through the door, the notice's timeout, and the door-level pins 6.4b owed
//! (its call G): the request row's join to its close row, EOF just before and
//! just after the helper's answer, a sandbox stop mid-sheet, and the pipelined
//! replay.
//!
//! The helper is a FAKE — 6.4b's `/bin/sh` puppet, restated here (the repo's
//! duplicate-over-cross-module-test-deps convention) — driven through files,
//! so every ordering is set by the test, never by a sleep. Nothing here starts
//! an installed `proxenos-approval` or raises a real sheet.

use super::*;
use base64::Engine as _;
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use prost::Message as _;
use proxenos_audit::{AuditQuery, SqliteAuditLog};
use proxenos_capabilities::AgentApproval;
use proxenos_grants::binding::{SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH, SshSigningBindingV1};
use proxenos_grants::{Binding, encode_binding};
use proxenos_mesh_cert::{
    AuthorizedSet, CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_SIGNING_PROFILE_V1,
    GrantRecordPayload, MeshRoot, VerifierPolicy, verify_grant_set,
};
use proxenos_proto::audit::{GrantAllowedPayload, GrantDeniedPayload};
use proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, TestKey, encode_session_bind, encode_sign_request,
};
use proxenos_ssh_agent_broker::identities::{
    Identity, encode_identities_answer, parse_identities_answer,
};
use proxenos_ssh_agent_broker::tbs::parse_sign_request;
use proxenos_ssh_agent_broker::wire::Writer;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Mutex, RwLock};
use std::task::{Context, Poll};
use tokio::io::ReadBuf;
use tokio::net::{UnixListener, UnixStream};

use crate::approval::sheet::SheetSources;
use crate::grants::signing::ask::{Approvals, SandboxLine};

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
/// The approval timeout the door rows carry (config seconds, real seconds).
const TIMEOUT_SECS: u32 = 30;

/// How long a rig `until` runs before it panics. As in the ask table's rig
/// (future/0212): each `until` waits on a step the ask must take before its
/// own bound, so [`approvals`] asserts each ask ends `WAIT_SLACK` before an
/// `until` does, and one that runs out means the ask ENDED without the step.
/// The default ask here is 30 real seconds, hence 35 s; a pass never waits
/// near it (a fresh helper's worst measured start is about 2 s). The rig's
/// other bounded waits are not under this rule: `reply`/`exchange` wait 10 s
/// on the client socket and `gone` polls 5 s for a kill (none missed in 20
/// measured runs).
const WAIT: std::time::Duration = std::time::Duration::from_secs(35);
const WAIT_SLACK: std::time::Duration = std::time::Duration::from_secs(3);

/// The door's approvals: `timeout_secs` "seconds" of `second` each, held
/// inside the rig's [`WAIT`].
fn approvals(
    timeout_secs: u32,
    second: std::time::Duration,
    helper: Option<std::path::PathBuf>,
    factors: std::path::PathBuf,
) -> Arc<Approvals> {
    assert!(
        second * timeout_secs + WAIT_SLACK <= WAIT,
        "a rig's ask ({timeout_secs} x {second:?}) must end WAIT_SLACK before its waits do"
    );
    Arc::new(Approvals::scaled(
        timeout_secs,
        helper,
        factors,
        rustix::process::geteuid().as_raw(),
        second,
    ))
}
const ASKABLE: &str =
    "proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal";
const UNAVAILABLE: &str =
    "proxenos: some uses may not be available to this sandbox; why: /run/proxenos/agent-refusal";

/// 6.4b's puppet, restated: records its pid; prints the version and `ready`;
/// reads the request and the sheet; appends the sheet to `sheets` and
/// publishes the request as `req.<pid>`; then prints whatever the test writes
/// to `answer.<pid>`. A puppet whose rig is gone exits; so does one whose test
/// process is gone, or that has waited `PUPPET_DEADLINE` seconds (600 unset):
/// a test killed outright never drops its TempDir (t13/161). Its parent is
/// read fresh against the pid the runner passes, never a first `$PPID` (taken
/// after the parent died, that is the reaper) nor a `kill -0` (pid reuse),
/// and only every 25th turn, so a waiting puppet forks `ps` twice a second.
fn puppet(dir: &Path) -> String {
    format!(
        r#"#!/bin/sh
D='{dir}'
P="$PROXENOS_APPROVAL_PARENT_PID"; T=$(( $(date +%s) + ${{PUPPET_DEADLINE:-600}} )); n=0
gone() {{ n=$((n + 1)); [ $((n % 25)) -eq 0 ] || return 1; [ $(ps -o ppid= -p $$) -ne "$P" ] || [ $(date +%s) -ge $T ]; }}
echo $$ >> "$D/started"
echo proxenos-approval/1
echo ready
IFS= read -r req || exit 0
IFS= read -r sheet || exit 0
printf '%s\n' "$sheet" >> "$D/sheets"
printf '%s' "$req" > "$D/.req.$$"
mv "$D/.req.$$" "$D/req.$$"
while [ ! -f "$D/answer.$$" ]; do [ -d "$D" ] || exit 0; gone && exit 0; sleep 0.02; done
cat "$D/answer.$$"
"#,
        dir = dir.display()
    )
}

/// Spawns `helper` the way the runner does, but under a stand-in parent shell
/// (`PROXENOS_APPROVAL_PARENT_PID` = the stand-in's pid), waits until a file
/// named `marker…` shows it is mid-wait, then SIGKILLs the stand-in (a test
/// killed outright) or, with `kill_parent` false, leaves it alive with a 1 s
/// deadline. The puppet and its `sleep`s inherit the stand-in's stdout pipe,
/// so EOF there within `bound` means none of them is left: no pid probe, and
/// no reliance on whatever reaps orphans on the box.
fn puppet_gone_within(
    helper: &Path,
    dir: &Path,
    marker: &str,
    kill_parent: bool,
    bound: std::time::Duration,
) -> bool {
    use std::io::Read as _;
    let mut parent = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            r#"PROXENOS_APPROVAL_PARENT_PID=$$ "$0" sign f < "$1" & wait"#,
        ])
        .arg(helper)
        .arg(dir.join("in"))
        .env("PUPPET_DEADLINE", if kill_parent { "600" } else { "1" })
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = parent.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = out.read_to_end(&mut Vec::new());
        let _ = tx.send(());
    });
    let waiting = (0..250).any(|_| {
        let seen = std::fs::read_dir(dir).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(marker)
        });
        if !seen {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        seen
    });
    if kill_parent {
        parent.kill().unwrap();
    }
    let gone = waiting && rx.recv_timeout(bound).is_ok();
    let _ = parent.kill();
    let _ = parent.wait();
    assert!(
        waiting,
        "the puppet never reached its wait (no `{marker}…`)"
    );
    gone
}

/// t13/161: the puppet waiting on its answer exits within 5 s of its test
/// process's death, and with the process alive once its deadline passes.
#[test]
fn a_puppet_exits_when_its_test_process_dies_or_its_deadline_passes() {
    for (label, kill_parent) in [("answer/parent-killed", true), ("answer/deadline", false)] {
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("puppet");
        std::fs::write(&helper, puppet(dir.path())).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(dir.path().join("in"), "req\nsheet\n").unwrap();
        let gone = puppet_gone_within(
            &helper,
            dir.path(),
            "req.",
            kill_parent,
            std::time::Duration::from_secs(5),
        );
        assert!(gone, "{label}: the puppet was still running after 5 s");
    }
}

/// Where this seat's approval factor stands, for the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Factor {
    /// The puppet helper and an enrollment: this seat can ask.
    Enrolled,
    /// No helper (every non-Mac seat): no factor, the enrollment never read.
    NoHelper,
    /// A helper, but nothing enrolled.
    NoEnrollment,
}

/// One grant record, as a test names it.
struct Rec {
    id: &'static str,
    keys: Vec<usize>,
    kinds: &'static [&'static str],
    human_in_loop: bool,
    uses: Option<u32>,
    any_user: bool,
}

fn standing(id: &'static str, keys: &[usize], kinds: &'static [&'static str]) -> Rec {
    Rec {
        id,
        keys: keys.to_vec(),
        kinds,
        human_in_loop: false,
        uses: None,
        any_user: false,
    }
}

fn allowance(id: &'static str, keys: &[usize], kinds: &'static [&'static str]) -> Rec {
    Rec {
        human_in_loop: true,
        ..standing(id, keys, kinds)
    }
}

const USERAUTH: &[&str] = &[SIGN_KIND_USERAUTH];
const SSHSIG: &[&str] = &[SIGN_KIND_SSHSIG];
const BOTH: &[&str] = &[SIGN_KIND_SSHSIG, SIGN_KIND_USERAUTH];

struct Rig {
    broker: Arc<AgentBroker>,
    root: MeshRoot,
    scope: AgentScope,
    notice: RefusalNotice,
    notice_dir: std::path::PathBuf,
    line: Arc<SandboxLine>,
    /// The upstream's keys, by the index tests name them with (the upstream
    /// lists them in the order its rig was built with).
    keys: Vec<TestKey>,
    host: TestKey,
    seen: Arc<Mutex<Vec<u8>>>,
    factor_key: SigningKey,
    upstream_task: tokio::task::JoinHandle<()>,
    dir: tempfile::TempDir,
    store: proxenos_store::Store,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.upstream_task.abort();
    }
}

impl Rig {
    async fn new(posture: EnforcePosture, axis: AgentApproval, factor: Factor) -> Self {
        Self::listing(posture, axis, factor, &[0, 1, 2, 3]).await
    }

    /// A rig whose upstream lists its four keys in `listing_order`.
    async fn listing(
        posture: EnforcePosture,
        axis: AgentApproval,
        factor: Factor,
        listing_order: &[usize],
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = proxenos_store::Store::open(dir.path()).await.unwrap();
        let audit = Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let recipe = proxenos_recipes::claude_code_broker_recipe();
        let hash = proxenos_recipes::content_hash(&recipe).unwrap();
        let recipes =
            proxenos_recipes::SqliteRecipeRegistry::new(store.pool().clone(), audit.clone());
        recipes.seed_recipes(&[recipe]).await.unwrap();
        let scope = seed_sandbox(store.pool(), axis, "demo-agent", &hash).await;
        let root = MeshRoot::generate();
        let now = now_unix();
        let endpoint = [1u8; 32];
        let cert = root
            .mint(CertPayload {
                endpoint_id: endpoint.to_vec(),
                device_uuid: SEAT.to_owned(),
                chain_depth: 1,
                not_before_unix: now - 60,
                not_after_unix: now + 3600,
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                ..Default::default()
            })
            .unwrap();
        let membership = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &[cert], &[]).unwrap(),
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let plane = Arc::new(GrantPlane::new(
            Arc::new(proxenos_kernel::SqliteGrantLedger::new(
                store.pool().clone(),
            )),
            Arc::new(RwLock::new(membership)),
            endpoint,
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            posture,
        ));
        let keys: Vec<TestKey> = (1..=4)
            .map(|seed| TestKey::from_seed(KeyAlgorithm::Ed25519, [seed; 32]))
            .collect();
        let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [9; 32]);
        let listener = UnixListener::bind(dir.path().join("upstream.sock")).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fake_seen = seen.clone();
        let order = listing_order.to_vec();
        let upstream_task = tokio::spawn(async move {
            let keys: Vec<TestKey> = (1..=4)
                .map(|seed| TestKey::from_seed(KeyAlgorithm::Ed25519, [seed; 32]))
                .collect();
            let keys = Arc::new(keys);
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (mut socket, _) = accepted.unwrap();
                        let (seen, keys, order) = (fake_seen.clone(), keys.clone(), order.clone());
                        clients.spawn(async move {
                            while let Ok(frame) = read_frame(&mut socket).await {
                                seen.lock().unwrap().push(frame.kind());
                                let response = match frame.kind() {
                                    11 => {
                                        let blobs: Vec<Vec<u8>> =
                                            order.iter().map(|i| keys[*i].public_blob()).collect();
                                        let listed: Vec<Identity<'_>> = blobs
                                            .iter()
                                            .map(|blob| Identity { blob, comment: b"operator label" })
                                            .collect();
                                        encode_identities_answer(&listed).unwrap()
                                    }
                                    13 => {
                                        let request = parse_sign_request(frame.payload()).unwrap();
                                        let key = keys
                                            .iter()
                                            .find(|k| k.public_blob() == request.key_blob)
                                            .unwrap();
                                        let mut w = Writer::new();
                                        w.put_string(&key.sign(request.data));
                                        encode_frame(14, &w.into_bytes()).unwrap()
                                    }
                                    other => panic!("unexpected upstream message {other}"),
                                };
                                if socket.write_all(&response).await.is_err() { break; }
                            }
                        });
                    }
                    Some(done) = clients.join_next() => { done.unwrap(); }
                }
            }
        });
        // The factor: a P-256 key standing in for the Secure Enclave's.
        let mut scalar = [0u8; 32];
        scalar[0] = 0x21;
        scalar[31] = 0x07;
        let factor_key = SigningKey::from_slice(&scalar).unwrap();
        let factors = dir.path().join("factors");
        std::fs::create_dir(&factors).unwrap();
        std::fs::set_permissions(&factors, std::fs::Permissions::from_mode(0o700)).unwrap();
        if factor == Factor::Enrolled {
            let enrollment = factors.join("macos_secure_enclave.json");
            std::fs::write(
                &enrollment,
                serde_json::json!({
                    "format": 1,
                    "factor_kind": "macos_secure_enclave",
                    "policy": "biometry_current_set",
                    "public_key_sec1_hex": crate::approval::encode_lower_hex(
                        factor_key.verifying_key().to_sec1_point(false).as_bytes()
                    ),
                    "blob_hex": "ab".repeat(569),
                    "domain_state_hash_hex": "59".repeat(32),
                    "created_at": "2026-09-30T01:02:03Z",
                })
                .to_string(),
            )
            .unwrap();
            std::fs::set_permissions(&enrollment, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let helper = match factor {
            Factor::NoHelper => None,
            Factor::Enrolled | Factor::NoEnrollment => {
                let path = dir.path().join("proxenos-approval");
                std::fs::write(&path, puppet(dir.path())).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
                Some(path)
            }
        };
        // The operator's trust store names the host key `github.com`.
        let known_hosts = dir.path().join("known_hosts");
        std::fs::write(
            &known_hosts,
            format!(
                "github.com ssh-ed25519 {}\n",
                base64::engine::general_purpose::STANDARD.encode(host.public_blob())
            ),
        )
        .unwrap();
        let pins = Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path()));
        let notice_dir = dir.path().join("control");
        std::fs::create_dir(&notice_dir).unwrap();
        let broker = Arc::new(AgentBroker {
            pins: pins.clone(),
            shutdown: CancellationToken::new(),
            work: TaskTracker::new(),
            capabilities: Arc::new(proxenos_capabilities::CapabilityEngineImpl::new(
                store.pool().clone(),
                audit.clone(),
            )),
            upstream: Some(dir.path().join("upstream.sock")),
            mesh_configured: false,
            plane,
            approvals: approvals(
                TIMEOUT_SECS,
                std::time::Duration::from_secs(1),
                helper,
                factors,
            ),
            sheets: Arc::new(SheetSources::new(
                proxenos_sandbox::SandboxStore::new(store.pool().clone()),
                Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                    store.pool().clone(),
                    audit.clone(),
                )),
                pins,
                vec![known_hosts],
            )),
            audit,
        });
        Self {
            notice: RefusalNotice::control_dir(notice_dir.clone()),
            notice_dir,
            line: Arc::new(SandboxLine::new()),
            broker,
            root,
            scope,
            keys,
            host,
            seen,
            factor_key,
            upstream_task,
            dir,
            store,
        }
    }

    fn fp(&self, key: usize) -> Fingerprint {
        Fingerprint::of_blob(&self.keys[key].public_blob())
    }

    fn install(&self, seq: u64, records: &[Rec]) {
        let now = now_unix();
        let host_fp = Fingerprint::of_blob(&self.host.public_blob()).to_string();
        let records = records
            .iter()
            .map(|rec| {
                let binding = SshSigningBindingV1 {
                    allow_self_requester: true,
                    key_fingerprints: rec.keys.iter().map(|k| self.fp(*k).to_string()).collect(),
                    kinds: rec.kinds.iter().map(|k| (*k).to_owned()).collect(),
                    any_user: rec.kinds.contains(&SIGN_KIND_USERAUTH) && rec.any_user,
                    users: if rec.kinds.contains(&SIGN_KIND_USERAUTH) && !rec.any_user {
                        vec!["git".into()]
                    } else {
                        vec![]
                    },
                    dest_hostkey_fingerprints: if rec.kinds.contains(&SIGN_KIND_USERAUTH) {
                        vec![host_fp.clone()]
                    } else {
                        vec![]
                    },
                    sshsig_namespaces: if rec.kinds.contains(&SIGN_KIND_SSHSIG) {
                        vec!["git".into()]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                };
                self.root
                    .mint_grant_record(
                        GRANT_SSH_SIGNING_PROFILE_V1,
                        GrantRecordPayload {
                            format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                            grant_id: rec.id.into(),
                            subject_user: USER.into(),
                            seat_device_uuid: SEAT.into(),
                            class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                            binding: encode_binding(&Binding::SshSigningV1(binding)).unwrap(),
                            not_before_unix: now - 60,
                            expires_at_unix: now + 3600,
                            use_count: rec.uses,
                            human_in_loop: rec.human_in_loop,
                        },
                    )
                    .unwrap()
            })
            .collect();
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, records)
            .unwrap();
        self.broker.plane.install_if_greater(
            verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
    }

    fn serve<S>(&self, socket: S) -> (CancellationToken, tokio::task::JoinHandle<()>)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let stop = CancellationToken::new();
        let child = stop.clone();
        let broker = self.broker.clone();
        let (scope, notice, line) = (self.scope, self.notice.clone(), self.line.clone());
        let task = tokio::spawn(async move {
            broker.serve(scope, notice, line, socket, child).await;
        });
        (stop, task)
    }

    fn connect(&self) -> (UnixStream, CancellationToken, tokio::task::JoinHandle<()>) {
        let (client, socket) = UnixStream::pair().unwrap();
        let (stop, task) = self.serve(socket);
        (client, stop, task)
    }

    /// The door's socket wrapped so the test learns when the door READ its
    /// client's EOF — the instant the door's watch saw the caller go.
    fn connect_watched(
        &self,
    ) -> (
        UnixStream,
        Arc<tokio::sync::Notify>,
        CancellationToken,
        tokio::task::JoinHandle<()>,
    ) {
        let (client, socket) = UnixStream::pair().unwrap();
        let eof = Arc::new(tokio::sync::Notify::new());
        let (stop, task) = self.serve(EofWatched {
            inner: socket,
            eof: eof.clone(),
        });
        (client, eof, stop, task)
    }

    /// The identities answer: (fingerprint, comment) in listed order.
    async fn identities(&self, client: &mut UnixStream) -> Vec<(Fingerprint, String)> {
        let answer = exchange(client, &[0, 0, 0, 1, 11]).await;
        assert_eq!(answer.kind(), 12);
        parse_identities_answer(answer.payload())
            .unwrap()
            .iter()
            .map(|id| {
                (
                    Fingerprint::of_blob(id.blob),
                    String::from_utf8(id.comment.to_vec()).unwrap(),
                )
            })
            .collect()
    }

    /// Bind the connection to the host, so a login proves its destination.
    async fn bind(&self, client: &mut UnixStream) {
        let bind = encode_session_bind(
            &self.host.public_blob(),
            &[8; 32],
            &self.host.sign(&[8; 32]),
            0,
        );
        assert_eq!(
            exchange(client, &encode_frame(27, &bind.bytes).unwrap())
                .await
                .kind(),
            6
        );
    }

    /// A login's to-be-signed data for `key`.
    fn login_data(&self, key: usize) -> Vec<u8> {
        let mut w = Writer::new();
        w.put_string(&[8; 32])
            .put_u8(50)
            .put_string(b"git")
            .put_string(b"ssh-connection")
            .put_string(b"publickey")
            .put_u8(1)
            .put_string(b"ssh-ed25519")
            .put_string(&self.keys[key].public_blob());
        w.into_bytes()
    }

    fn login(&self, key: usize) -> Vec<u8> {
        encode_frame(
            13,
            &encode_sign_request(&self.keys[key].public_blob(), &self.login_data(key), 0).bytes,
        )
        .unwrap()
    }

    fn commit(&self, key: usize) -> Vec<u8> {
        Self::commit_with(&self.keys[key])
    }

    /// A commit signature's request for any key, the upstream's or not.
    fn commit_with(key: &TestKey) -> Vec<u8> {
        let mut w = Writer::new();
        w.put_raw(b"SSHSIG")
            .put_string(b"git")
            .put_string(b"")
            .put_string(b"sha256")
            .put_string(&[7; 32]);
        encode_frame(
            13,
            &encode_sign_request(&key.public_blob(), &w.into_bytes(), 0).bytes,
        )
        .unwrap()
    }

    fn notice_file(&self) -> Option<String> {
        std::fs::read_to_string(self.notice_dir.join(AGENT_REFUSAL_FILENAME)).ok()
    }

    async fn entries(&self) -> Vec<proxenos_audit::AuditEntry> {
        self.broker
            .audit
            .query(AuditQuery::default())
            .await
            .unwrap()
    }

    async fn rows(&self) -> Vec<AgentRequestPayload> {
        self.entries()
            .await
            .into_iter()
            .filter(|e| e.event_kind == "agent.request")
            .map(|e| AgentRequestPayload::decode(e.payload.as_slice()).unwrap())
            .collect()
    }

    async fn allowed(&self) -> Vec<GrantAllowedPayload> {
        self.entries()
            .await
            .into_iter()
            .filter(|e| e.event_kind == "grant.allowed")
            .map(|e| GrantAllowedPayload::decode(e.payload.as_slice()).unwrap())
            .collect()
    }

    async fn denied(&self) -> Vec<GrantDeniedPayload> {
        self.entries()
            .await
            .into_iter()
            .filter(|e| e.event_kind == "grant.denied")
            .map(|e| GrantDeniedPayload::decode(e.payload.as_slice()).unwrap())
            .collect()
    }

    async fn closed(&self) -> Vec<AgentConnectionClosedPayload> {
        self.entries()
            .await
            .into_iter()
            .filter(|e| e.event_kind == "agent.connection_closed")
            .map(|e| AgentConnectionClosedPayload::decode(e.payload.as_slice()).unwrap())
            .collect()
    }

    // ---- the puppet ----

    fn lines(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn started(&self) -> Vec<String> {
        self.lines("started")
    }

    fn sheets(&self) -> Vec<String> {
        self.lines("sheets")
    }

    /// Poll `done` until it holds, or panic at [`WAIT`] naming the wait, the
    /// time it ran and what the ask had recorded by then.
    async fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        loop {
            // Checked before the deadline: a step landing at the deadline counts.
            if done() {
                return;
            }
            let waited = start.elapsed();
            if waited >= WAIT {
                let denied: Vec<String> = self
                    .denied()
                    .await
                    .into_iter()
                    .map(|r| {
                        let ms = r
                            .approval_wait_ms
                            .map_or("-".to_owned(), |ms| ms.to_string());
                        format!("{} (waited {ms} ms)", r.reason)
                    })
                    .collect();
                panic!(
                    "timed out waiting for {what} after {:.2} s (deadline {} s); helpers \
                     started: {:?}; denials so far: {denied:?}",
                    waited.as_secs_f64(),
                    WAIT.as_secs(),
                    self.started()
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    /// The `n`-th helper's pid, once it is showing its sheet (its request
    /// published).
    async fn sheet_up(&self, n: usize) -> String {
        self.until("a helper to start", || self.started().len() >= n)
            .await;
        let pid = self.started()[n - 1].clone();
        let path = self.dir.path().join(format!("req.{pid}"));
        self.until("its sheet", || path.exists()).await;
        pid
    }

    fn answer(&self, pid: &str, line: &str) {
        let tmp = self.dir.path().join(format!(".answer.{pid}"));
        std::fs::write(&tmp, format!("{line}\n")).unwrap();
        std::fs::rename(tmp, self.dir.path().join(format!("answer.{pid}"))).unwrap();
    }

    /// A human's touch: sign exactly what helper `pid` was asked.
    fn approve(&self, pid: &str) {
        let request = crate::approval::decode_lower_hex(
            &std::fs::read_to_string(self.dir.path().join(format!("req.{pid}"))).unwrap(),
        )
        .unwrap();
        let signature: Signature = self.factor_key.sign(&request);
        self.answer(
            pid,
            &format!(
                "ok {}",
                crate::approval::encode_lower_hex(&signature.to_bytes())
            ),
        );
    }

    /// Whether helper `pid` has exited (or is a zombie awaiting its reap).
    async fn gone(&self, pid: &str) -> bool {
        for _ in 0..100 {
            let out = std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", pid])
                .output()
                .unwrap();
            let stat = String::from_utf8_lossy(&out.stdout);
            if stat.trim().is_empty() || stat.trim_start().starts_with('Z') {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        false
    }
}

/// Holds one kind's append until released (the door tests' `PausedAudit`,
/// restated): so a verdict cannot finish while the test stages what happens
/// around it.
struct PausedAudit {
    kind: &'static str,
    inner: Arc<dyn AuditLog>,
    entered: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl AuditLog for PausedAudit {
    async fn append(
        &self,
        event: proxenos_audit::AuditEvent,
    ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
        if event.kind == self.kind {
            self.entered.notify_one();
            self.release.notified().await;
        }
        self.inner.append(event).await
    }

    async fn query(
        &self,
        query: AuditQuery,
    ) -> Result<Vec<proxenos_audit::AuditEntry>, proxenos_audit::AuditError> {
        self.inner.query(query).await
    }

    async fn verify_chain(
        &self,
        include_payloads: bool,
    ) -> Result<proxenos_audit::ChainVerification, proxenos_audit::AuditError> {
        self.inner.verify_chain(include_payloads).await
    }
}

/// The door's side of a socket, reporting when the door reads EOF.
struct EofWatched {
    inner: UnixStream,
    eof: Arc<tokio::sync::Notify>,
}

impl AsyncRead for EofWatched {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let room = buf.remaining();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(poll, Poll::Ready(Ok(()))) && room > 0 && buf.filled().len() == before {
            self.eof.notify_one();
        }
        poll
    }
}

impl AsyncWrite for EofWatched {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// The sandbox's parents, its row (`label`, launched from a recipe with
/// `hash`), and its tag-28 capability at `axis`.
async fn seed_sandbox(
    pool: &sqlx::SqlitePool,
    axis: AgentApproval,
    label: &str,
    hash: &str,
) -> AgentScope {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    let auth = uuid::Uuid::new_v4().to_string();
    let session = uuid::Uuid::new_v4().to_string();
    let capability = uuid::Uuid::new_v4().to_string();
    let sandbox = SandboxId(uuid::Uuid::new_v4());
    let spec = proxenos_proto::sandbox::SandboxSpecProto {
        recipe_content_hash: hash.to_owned(),
        ..Default::default()
    }
    .encode_to_vec();
    sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'agent-test', 'Agent test', ?, ?)")
        .bind(USER).bind(&now).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{}', ?)")
        .bind(&auth).bind(USER).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'agent-test', '0', 'localhost', ?, ?)")
        .bind(&session).bind(USER).bind(&auth).bind(&now).bind(&later).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'sandbox_lifecycle', ?, ?, ?, ?, ?, 'agent-test')")
        .bind(&capability).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::sandbox_lifecycle_any()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', 'agent-test', ?, ?, ?, ?, X'', 1000, ?, ?)")
        .bind(sandbox.0.to_string()).bind(USER).bind(&session).bind(&capability).bind(&spec).bind(&now).bind(label)
        .execute(pool).await.unwrap();
    let agent = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'agent_brokering', ?, ?, ?, ?, ?, 'agent-test')")
        .bind(agent.to_string())
        .bind(proxenos_capabilities::encode_grant(&CapabilityGrant::AgentBrokering { approval: axis }))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    AgentScope {
        sandbox,
        session: proxenos_types::SessionId(session.parse().unwrap()),
        capability: proxenos_types::CapabilityId(agent),
    }
}

async fn exchange(socket: &mut UnixStream, request: &[u8]) -> Frame {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        socket.write_all(request).await.unwrap();
        read_frame(socket).await.unwrap()
    })
    .await
    .expect("broker must answer")
}

async fn reply(socket: &mut UnixStream) -> Frame {
    tokio::time::timeout(std::time::Duration::from_secs(10), read_frame(socket))
        .await
        .expect("broker must answer")
        .unwrap()
}

fn notice_field<'a>(line: &'a str, name: &str) -> &'a str {
    line.split(' ')
        .find_map(|field| field.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_else(|| panic!("no {name} in {line:?}"))
}

/// The three postures' identities at the door: key 0 standing-only, key 1
/// allowance-only, key 2 MIXED (standing `sshsig`, an allowance for
/// `userauth`), key 3 covered by nothing — listed upstream as 1, 2, 0, 3 so
/// the three tiers REORDER them.
fn table_records() -> Vec<Rec> {
    vec![
        standing("standing-0", &[0], BOTH),
        allowance("allowance-1", &[1], USERAUTH),
        standing("standing-2", &[2], SSHSIG),
        allowance("allowance-2", &[2], USERAUTH),
    ]
}

/// P6-22's coverage table over posture × axis × factor — the listing (which
/// keys, in which order, with which comment) and the verdict for an
/// explicit request naming the allowance-only key.
///
/// - `off`: today's unevaluated listing — every plain upstream key, in
///   upstream order, each comment its fingerprint and `Unavailable`'s notice
///   pointer (`future/0214`: the local door's keys all point at the notice,
///   at every posture; the operator's Q5 ruling, 2026-11-04); the request is
///   signed.
/// - `audit`: the same listing (no tiers, never the askable pointer, Q06);
///   the request is
///   signed, its verdict advisory — the would-be ask where the sandbox could
///   ask (P6-23), `prompt_unavailable` otherwise.
/// - `on`: the three tiers (standing only, mixed, allowance only; Q13), the
///   uncovered key withheld, the human-in-loop keys' comment the pointer TRUE
///   for this sandbox (O6, Q06) and the standing-only key's `Unavailable`'s
///   (`future/0214`); the request reaches the verdict (never
///   `key_not_covered`): `prompt_unavailable` with the notice where the
///   sandbox cannot ask, an ask (a sheet) where it can.
///
/// Splices: tiers dropped, tiers or the pointer at `audit`, the pointer
/// blind to the axis, and the allowance keys dropped from the pre-check
/// each turn a row red.
#[tokio::test]
async fn the_coverage_table() {
    for posture in [
        EnforcePosture::Off,
        EnforcePosture::Audit,
        EnforcePosture::On,
    ] {
        for axis in [AgentApproval::Deny, AgentApproval::Prompt] {
            for factor in [Factor::Enrolled, Factor::NoHelper, Factor::NoEnrollment] {
                let case = format!("{posture:?} × {axis:?} × {factor:?}");
                let rig = Rig::listing(posture, axis, factor, &[1, 2, 0, 3]).await;
                rig.install(1, &table_records());
                let can_ask = axis == AgentApproval::Prompt && factor == Factor::Enrolled;
                let (mut client, stop, task) = rig.connect();

                let listed = rig.identities(&mut client).await;
                let unavailable = |k: usize| (rig.fp(k), format!("{} {UNAVAILABLE}", rig.fp(k)));
                let pointed = |k: usize| {
                    let pointer = if can_ask { ASKABLE } else { UNAVAILABLE };
                    (rig.fp(k), format!("{} {pointer}", rig.fp(k)))
                };
                let want = match posture {
                    EnforcePosture::Off | EnforcePosture::Audit => {
                        vec![
                            unavailable(1),
                            unavailable(2),
                            unavailable(0),
                            unavailable(3),
                        ]
                    }
                    EnforcePosture::On => vec![unavailable(0), pointed(2), pointed(1)],
                };
                assert_eq!(listed, want, "{case}: the listing");

                rig.bind(&mut client).await;
                let t0 = time::OffsetDateTime::now_utc()
                    .replace_nanosecond(0)
                    .unwrap();
                client.write_all(&rig.login(1)).await.unwrap();
                if posture == EnforcePosture::On && can_ask {
                    let pid = rig.sheet_up(1).await;
                    rig.answer(&pid, "declined");
                }
                let answer = reply(&mut client).await;
                let last = rig.rows().await.last().unwrap().clone();
                let reason = last.reason.clone();
                // The row's `key_covered` says what `on` does (the arbiter's
                // call B): absent at `off` (no check ran), and TRUE for an
                // allowance-covered key at `audit` and `on` — it reaches the
                // verdict, never `key_not_covered`.
                assert_eq!(
                    last.key_covered,
                    posture.evaluates().then_some(true),
                    "{case}: key_covered"
                );
                match posture {
                    EnforcePosture::Off | EnforcePosture::Audit => {
                        assert_eq!(answer.kind(), 14, "{case}: signed");
                        assert_eq!(reason, "", "{case}: served");
                    }
                    EnforcePosture::On => {
                        assert_eq!(answer.kind(), 5, "{case}: refused");
                        let want = if can_ask {
                            "approval_declined"
                        } else {
                            "prompt_unavailable"
                        };
                        assert_eq!(reason, want, "{case}");
                        let line = rig.notice_file().expect("the notice");
                        assert_eq!(notice_field(&line, "reason"), want, "{case}");
                        assert_eq!(
                            notice_field(&line, "timeout_secs"),
                            if can_ask { "30" } else { "-" },
                            "{case}: an ask's refusal carries its timeout (6.2's slot)"
                        );
                        let at = time::OffsetDateTime::parse(
                            notice_field(&line, "at"),
                            &time::format_description::well_known::Rfc3339,
                        )
                        .unwrap();
                        assert!(at >= t0, "{case}: this refusal's notice");
                    }
                }
                let grant = rig.entries().await;
                let grant: Vec<_> = grant
                    .iter()
                    .filter(|e| e.event_kind.starts_with("grant."))
                    .collect();
                match (posture, can_ask) {
                    (EnforcePosture::Off, _) => assert!(grant.is_empty(), "{case}: unevaluated"),
                    (EnforcePosture::Audit, true) => {
                        let row = GrantAllowedPayload::decode(grant[0].payload.as_slice()).unwrap();
                        assert!(
                            row.advisory && row.human_in_loop == Some(true),
                            "{case}: {row:?}"
                        );
                    }
                    (EnforcePosture::Audit, false) => {
                        let row = GrantDeniedPayload::decode(grant[0].payload.as_slice()).unwrap();
                        assert!(row.advisory, "{case}");
                        assert_eq!(row.reason, "prompt_unavailable", "{case}");
                    }
                    (EnforcePosture::On, _) => {
                        let row = GrantDeniedPayload::decode(grant[0].payload.as_slice()).unwrap();
                        assert!(!row.advisory, "{case}");
                    }
                }
                assert_eq!(
                    rig.started().len(),
                    usize::from(posture == EnforcePosture::On && can_ask),
                    "{case}: a helper only where a sheet can appear"
                );

                if posture == EnforcePosture::On {
                    // The uncovered key is still refused at the pre-check.
                    assert_eq!(exchange(&mut client, &rig.login(3)).await.kind(), 5);
                    assert_eq!(rig.rows().await.last().unwrap().reason, "key_not_covered");
                }
                stop.cancel();
                task.await.unwrap();
            }
        }
    }
}

/// Q13's case (P6-22's pin): key A — standing for `sshsig`, an allowance for
/// `userauth` — and key B — standing for `userauth` — list B first whatever
/// the upstream order; exhausting B's COUNTED standing record does not move
/// its tier (coverage reads no budget), and B's sign then reports the
/// exhaustion.
#[tokio::test]
async fn the_standing_only_key_lists_before_the_mixed_key_and_stays_there() {
    let rig = Rig::listing(
        EnforcePosture::On,
        AgentApproval::Prompt,
        Factor::Enrolled,
        &[0, 1],
    )
    .await;
    let mut b = standing("b-userauth", &[1], USERAUTH);
    b.uses = Some(1);
    rig.install(
        1,
        &[
            standing("a-sshsig", &[0], SSHSIG),
            allowance("a-userauth", &[0], USERAUTH),
            b,
        ],
    );
    let (mut client, stop, task) = rig.connect();
    let order = |listed: Vec<(Fingerprint, String)>| -> Vec<Fingerprint> {
        listed.into_iter().map(|(fp, _)| fp).collect()
    };
    assert_eq!(
        order(rig.identities(&mut client).await),
        [rig.fp(1), rig.fp(0)],
        "B (standing only) before A (mixed), though the upstream lists A first"
    );
    rig.bind(&mut client).await;
    assert_eq!(exchange(&mut client, &rig.login(1)).await.kind(), 14);
    assert_eq!(
        order(rig.identities(&mut client).await),
        [rig.fp(1), rig.fp(0)],
        "an exhausted standing record keeps its key's tier"
    );
    assert_eq!(exchange(&mut client, &rig.login(1)).await.kind(), 5);
    assert_eq!(rig.rows().await.last().unwrap().reason, "budget_exhausted");
    stop.cancel();
    task.await.unwrap();
    // A's `sshsig` is standing-covered: the mixed key's standing use signs at
    // once, with no helper — standing first, per request (step 2). On a fresh
    // connection: a bound one refuses SSHSIG.
    let (mut client, stop, task) = rig.connect();
    assert_eq!(exchange(&mut client, &rig.commit(0)).await.kind(), 14);
    assert!(rig.started().is_empty(), "no sheet for a standing use");
    stop.cancel();
    task.await.unwrap();
}

/// P6-22's pin: a tag-28 capability revoked under an open connection refuses
/// the next request `capability_denied` at the ONE capability site — before
/// any verdict, so before any sheet: no helper starts.
#[tokio::test]
async fn a_revoked_tag_28_refuses_before_any_sheet() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    rig.install(1, &[allowance("allowance-1", &[1], USERAUTH)]);
    let (mut client, _stop, task) = rig.connect();
    rig.bind(&mut client).await;
    sqlx::query(
        "UPDATE capabilities SET revoked_at = issued_at, revoke_reason = 'test' WHERE id = ?",
    )
    .bind(rig.scope.capability.0.to_string())
    .execute(rig.store.pool())
    .await
    .unwrap();
    assert_eq!(exchange(&mut client, &rig.login(1)).await.kind(), 5);
    task.await.unwrap();
    assert_eq!(rig.rows().await.last().unwrap().reason, "capability_denied");
    assert!(rig.started().is_empty(), "no helper, no sheet");
    assert!(rig.denied().await.is_empty(), "no verdict ran");
}

/// The door goes live end to end: a request only an allowance covers, from a
/// sandbox that may ask, raises ONE sheet whose text is the daemon's (P6-24:
/// the destination from the operator's `known_hosts`, the sandbox label and
/// its recipe by content hash, the short key fingerprint, the SPENT
/// allowance — an unlimited one here, which the ask draws on, X1); a touch
/// signs it — the sign forwarded upstream and its row the human's approval.
#[tokio::test]
async fn an_approved_ask_signs_and_its_sheet_is_the_daemons_text() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    let mut any = allowance("github-push-mac-dev", &[1], USERAUTH);
    any.any_user = true;
    rig.install(1, &[any]);
    let (mut client, stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    let digest = rig.fp(1).to_string();
    let digest = digest.strip_prefix("SHA256:").unwrap();
    // The seeded recipe the sandbox was launched from, by its content hash.
    let recipe_hash =
        proxenos_recipes::content_hash(&proxenos_recipes::claude_code_broker_recipe()).unwrap();
    assert_eq!(
        rig.sheets(),
        [format!(
            "sign in to github.com as \"git\" (any user permitted) for sandbox \"demo-agent\" \
             (recipe claude-code #{}…) with key SHA256:{}…{} — one signature; this ask draws \
             on unlimited allowance \"github-push-mac-dev\"",
            &recipe_hash[..12],
            &digest[..4],
            &digest[digest.len() - 2..]
        )]
    );
    // P6-2 at the door: what the factor was asked to sign is the digest of
    // the FORWARDED frame — this key blob, this data, these flags — with the
    // spent allowance and this sandbox (the nonce is the ask's own).
    let request = crate::approval::decode_lower_hex(
        &std::fs::read_to_string(rig.dir.path().join(format!("req.{pid}"))).unwrap(),
    )
    .unwrap();
    let nonce: [u8; proxenos_grants::approval::APPROVAL_NONCE_LEN] = request
        [request.len() - 64..request.len() - 32]
        .try_into()
        .unwrap();
    let sandbox_id = rig.scope.sandbox.0.to_string();
    assert_eq!(
        request,
        proxenos_grants::approval::ApprovalRequest::ssh_sign(
            &nonce,
            &proxenos_grants::approval::SshSignApproval {
                key_blob: &rig.keys[1].public_blob(),
                data: &rig.login_data(1),
                flags: 0,
                grant_id: "github-push-mac-dev",
                sandbox_id: &sandbox_id,
            },
        )
        .as_bytes(),
        "the approved request is the forwarded one"
    );
    rig.approve(&pid);
    assert_eq!(reply(&mut client).await.kind(), 14, "signed");
    assert!(rig.seen.lock().unwrap().contains(&13), "forwarded upstream");
    let allowed = rig.allowed().await;
    assert_eq!(allowed.len(), 1);
    assert_eq!(allowed[0].grant_id, "github-push-mac-dev");
    assert_eq!(allowed[0].human_in_loop, Some(true));
    assert_eq!(allowed[0].factor_kind, "macos_secure_enclave");
    assert_eq!(allowed[0].approval_timeout_secs, Some(TIMEOUT_SECS));
    let row = rig.rows().await.last().unwrap().clone();
    assert_eq!(row.outcome, "served");
    assert_eq!(row.grant_id, "github-push-mac-dev");
    assert!(rig.gone(&pid).await, "the helper exits after its answer");
    stop.cancel();
    task.await.unwrap();
}

/// 6.4b's call G, the EOF case: the caller closes while its sheet is up —
/// the watch sees the EOF, the ask is WITHDRAWN (its sheet dismissed, the
/// helper killed), and the connection's close row reads `eof`; the
/// request's own row, refused `approval_withdrawn`, joins it by
/// `connection_id` (O1: the close row names the actor). Splice: the watch
/// left unwired turns this red (the ask waits out its timeout).
#[tokio::test]
async fn eof_before_the_answer_withdraws_the_ask_and_closes_eof() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    let mut finite = allowance("allowance-1", &[1], USERAUTH);
    finite.uses = Some(5);
    rig.install(1, &[finite]);
    let (mut client, _stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    drop(client);
    tokio::time::timeout(std::time::Duration::from_secs(10), task)
        .await
        .expect("the door ends on the caller's EOF, not the ask's timeout")
        .unwrap();
    assert!(rig.gone(&pid).await, "the sheet is dismissed");
    let denied = rig.denied().await;
    assert_eq!(denied.len(), 1);
    assert_eq!(denied[0].reason, "approval_withdrawn");
    assert_eq!(
        denied[0].counted,
        Some(true),
        "the sheet was up: a use spent"
    );
    let row = rig.rows().await.last().unwrap().clone();
    assert_eq!(row.reason, "approval_withdrawn");
    let closed = rig.closed().await;
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].reason, "eof");
    assert_eq!(
        closed[0].connection_id, row.connection_id,
        "joined by connection"
    );
}

/// 6.4b's call G, the stop case: the sandbox stops while a sheet is up —
/// `serve` drops the door's future (phase-3's biased stop), the drop guard
/// withdraws the DETACHED ask, whose `grant.denied approval_withdrawn` still
/// lands, and the close row reads `sandbox_closed`. No `agent.request` row
/// is written for that request (phase-3's documented teardown gap, the
/// module doc): the stop case joins by SANDBOX — the grant row's
/// `actor_sandbox`. Splice: the drop guard removed turns this red (the sheet
/// stays up until its timeout).
#[tokio::test]
async fn a_sandbox_stop_mid_sheet_withdraws_the_ask_and_closes_sandbox_closed() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    rig.install(1, &[allowance("allowance-1", &[1], USERAUTH)]);
    let (mut client, stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    stop.cancel();
    task.await.unwrap();
    for _ in 0..500 {
        if !rig.denied().await.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let denied: Vec<_> = rig
        .entries()
        .await
        .into_iter()
        .filter(|e| e.event_kind == "grant.denied")
        .collect();
    assert_eq!(denied.len(), 1, "the withdrawn ask's row lands");
    assert_eq!(
        GrantDeniedPayload::decode(denied[0].payload.as_slice())
            .unwrap()
            .reason,
        "approval_withdrawn"
    );
    assert_eq!(denied[0].actor_sandbox, Some(rig.scope.sandbox));
    assert!(rig.gone(&pid).await, "the sheet is dismissed");
    assert_eq!(rig.closed().await[0].reason, "sandbox_closed");
    assert!(
        rig.rows()
            .await
            .iter()
            .all(|r| r.reason != "approval_withdrawn"),
        "no request row for a stop mid-ask (the documented gap)"
    );
    assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
}

/// 6.4b's call G, EOF JUST AFTER an `ok`: the helper's answer line is the
/// point of no return (Q03), so a caller that leaves after it gets an
/// APPROVAL on the chain — `grant.allowed`, the human's — while delivery
/// fails, and the close row reads `eof`, never `io` (the actor is the
/// caller). Deterministic: the approval's row is held while the door's watch
/// reads the EOF (the test sees the read), then released.
#[tokio::test]
async fn eof_just_after_an_ok_is_an_approval_and_closes_eof() {
    let mut rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    rig.install(1, &[allowance("allowance-1", &[1], USERAUTH)]);
    let held = Arc::new(PausedAudit {
        kind: "grant.allowed",
        inner: rig.broker.audit.clone(),
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
    });
    Arc::get_mut(&mut rig.broker).unwrap().audit = held.clone();
    let (mut client, eof, _stop, task) = rig.connect_watched();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    rig.approve(&pid);
    tokio::time::timeout(std::time::Duration::from_secs(10), held.entered.notified())
        .await
        .expect("the approval's row is being written");
    drop(client);
    tokio::time::timeout(std::time::Duration::from_secs(10), eof.notified())
        .await
        .expect("the door's watch reads the EOF while the verdict is pending");
    held.release.notify_one();
    task.await.unwrap();
    let allowed = rig.allowed().await;
    assert_eq!(allowed.len(), 1, "a human approved: the chain says so");
    assert_eq!(allowed[0].human_in_loop, Some(true));
    assert!(
        rig.denied().await.is_empty(),
        "never rewritten as withdrawn"
    );
    let closed = rig.closed().await;
    assert_eq!(closed[0].reason, "eof", "the caller left: not `io`");
}

/// An ask nobody answers ends `approval_timeout` inside its bound, and its
/// notice — on disk when the refusal is read (Q07) — carries the effective
/// timeout its row records (6.2's slot: `timeout_secs=<n>`, never `-`, for
/// an ask). Scaled: 15 "seconds" of 400 ms; the rows keep the config value.
/// The 6 s bound covers the helper's start as well as the sheet: a freshly
/// written puppet's first exec takes up to about 2 s on the self-hosted macOS
/// runner, and at 100 ms "seconds" (a 1.5 s bound) the ask killed the helper
/// before it wrote `started` in 2 of 20 measured runs (future/0212's
/// measurement).
#[tokio::test]
async fn an_unanswered_ask_times_out_and_its_notice_carries_the_timeout() {
    let mut rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    Arc::get_mut(&mut rig.broker).unwrap().approvals = approvals(
        15,
        std::time::Duration::from_millis(400),
        Some(rig.dir.path().join("proxenos-approval")),
        rig.dir.path().join("factors"),
    );
    rig.install(1, &[allowance("allowance-1", &[1], USERAUTH)]);
    let (mut client, stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    assert_eq!(reply(&mut client).await.kind(), 5, "refused at its bound");
    let line = rig.notice_file().expect("on disk when the refusal is read");
    assert_eq!(notice_field(&line, "reason"), "approval_timeout");
    assert_eq!(notice_field(&line, "timeout_secs"), "15");
    let denied = rig.denied().await;
    assert_eq!(denied[0].reason, "approval_timeout");
    assert_eq!(denied[0].approval_timeout_secs, Some(15));
    assert!(rig.gone(&pid).await, "the sheet is dismissed");
    stop.cancel();
    task.await.unwrap();
}

/// `future/0214`, at the door: the operator's decline stays readable, word for
/// word, after later refusals of keys no grant covers, however many
/// keys the sandbox names — those share one line per reason. A request that is
/// served afterwards, with the declined key itself, changes no line: the
/// notice records refusals, and each has its time. Splice: every key given
/// lines of its own turns this red (a second flood line stays).
#[tokio::test]
async fn a_decline_stays_in_the_notice_through_a_flood_and_a_served_request() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    rig.install(1, &table_records());
    let (mut client, stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(2)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    rig.answer(&pid, "declined");
    assert_eq!(reply(&mut client).await.kind(), 5, "declined");
    let decline = rig.notice_file().expect("on disk when the refusal is read");
    let at = notice_field(&decline, "at");
    let key = rig.fp(2);
    assert_eq!(
        decline,
        format!(
            "proxenos-agent-refusal/1 at={at} reason=approval_declined key={key} \
             timeout_secs=30 meaning=\"the operator declined this request; do not retry it or use \
             this key for the same destination again, in any command, without asking your user\"\n"
        )
    );

    stop.cancel();
    task.await.unwrap();

    // Keys no grant covers: the upstream's fourth, then ones it has
    // never seen. One shared line, the newest key's, above the decline. (A new
    // connection: one bound to a host for a login signs no commit.)
    let (mut client, stop, task) = rig.connect();
    for seed in [4u8, 50, 51, 52] {
        let stranger = TestKey::from_seed(KeyAlgorithm::Ed25519, [seed; 32]);
        let answer = exchange(&mut client, &Rig::commit_with(&stranger)).await;
        assert_eq!(answer.kind(), 5, "seed {seed}");
        let both = rig.notice_file().unwrap();
        let newest = both
            .strip_suffix(decline.as_str())
            .unwrap_or_else(|| panic!("seed {seed}: the decline is gone from {both:?}"));
        assert_eq!(newest.matches('\n').count(), 1, "seed {seed}: {newest:?}");
        assert_eq!(notice_field(newest, "reason"), "key_not_covered");
        assert_eq!(
            notice_field(newest, "key"),
            Fingerprint::of_blob(&stranger.public_blob()).as_str()
        );
    }

    // The declined key signs a commit under its standing record: served.
    let before = rig.notice_file();
    assert_eq!(exchange(&mut client, &rig.commit(2)).await.kind(), 14);
    assert_eq!(rig.rows().await.last().unwrap().outcome, "served");
    assert_eq!(
        rig.notice_file(),
        before,
        "a served request changes no line"
    );
    stop.cancel();
    task.await.unwrap();
}

/// A caller that leaves with HALF a frame behind a pending ask: the ask is
/// withdrawn, its refusal answered, the half frame replayed into the driver
/// — and the connection closes `framing`, the driver's own rule for a partial
/// tail at EOF (the arbiter's call F).
#[tokio::test]
async fn a_partial_frame_behind_a_gone_client_closes_framing() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    rig.install(1, &[allowance("allowance-1", &[1], USERAUTH)]);
    let (mut client, _stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    rig.sheet_up(1).await;
    client.write_all(&[0, 0, 0, 9, 13, 0]).await.unwrap();
    client.shutdown().await.unwrap();
    assert_eq!(reply(&mut client).await.kind(), 5, "withdrawn");
    tokio::time::timeout(std::time::Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rig.denied().await[0].reason, "approval_withdrawn");
    assert_eq!(rig.closed().await[0].reason, "framing");
}

/// The pipelined replay (6.4b's obligation, Q3): a request the client
/// sends WHILE an ask waits is read into the door's side buffer (the watch
/// reads the socket during the verdict), and served IN ORDER after the ask —
/// the sign's reply first, then the identities answer. Splice: the buffer
/// dropped turns this red (the second reply never comes).
#[tokio::test]
async fn a_request_pipelined_behind_an_ask_is_served_after_it() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    rig.install(1, &[allowance("allowance-1", &[1], USERAUTH)]);
    let (mut client, stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    let pid = rig.sheet_up(1).await;
    // Sent after the door took the sign: only the watch can read it now.
    client.write_all(&[0, 0, 0, 1, 11]).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    rig.approve(&pid);
    assert_eq!(reply(&mut client).await.kind(), 14, "the ask's reply first");
    assert_eq!(
        reply(&mut client).await.kind(),
        12,
        "then the pipelined request's"
    );
    stop.cancel();
    task.await.unwrap();
}

/// A sign sent behind a pending ask by a caller that then LEFT: the first
/// ask is withdrawn by the EOF (its sheet was up, so its use is spent); the
/// second sign, read into the side buffer, is still judged — in order — but
/// with its withdrawal already cancelled, so it ends as a QUEUED withdrawal
/// (O1: its own row, nothing spent, no second sheet), and the door never
/// reads the socket again: it closes `eof`.
#[tokio::test]
async fn a_sign_pipelined_behind_a_gone_client_is_withdrawn_without_a_sheet() {
    let rig = Rig::new(EnforcePosture::On, AgentApproval::Prompt, Factor::Enrolled).await;
    let mut finite = allowance("allowance-1", &[1], USERAUTH);
    finite.uses = Some(5);
    rig.install(1, &[finite]);
    let (mut client, _stop, task) = rig.connect();
    rig.bind(&mut client).await;
    client.write_all(&rig.login(1)).await.unwrap();
    rig.sheet_up(1).await;
    client.write_all(&rig.login(1)).await.unwrap();
    client.shutdown().await.unwrap();
    assert_eq!(reply(&mut client).await.kind(), 5, "the first: withdrawn");
    assert_eq!(
        reply(&mut client).await.kind(),
        5,
        "the second: withdrawn, unasked"
    );
    tokio::time::timeout(std::time::Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rig.started().len(), 1, "one helper: the second never asked");
    let denied = rig.denied().await;
    let shape: Vec<_> = denied
        .iter()
        .map(|d| (d.reason.as_str(), d.counted))
        .collect();
    assert_eq!(
        shape,
        [
            ("approval_withdrawn", Some(true)),
            ("approval_withdrawn", Some(false))
        ]
    );
    assert_eq!(rig.closed().await[0].reason, "eof");
}
