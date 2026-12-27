// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use super::*;
use prost::Message as _;
use proxenos_audit::{AuditQuery, SqliteAuditLog};
use proxenos_grants::{Binding, SshSigningBindingV1, encode_binding};
use proxenos_mesh_cert::{
    AuthorizedSet, CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_SIGNING_PROFILE_V1,
    GrantRecordPayload, MeshRoot, VerifierPolicy, verify_grant_set,
};
use proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, TestKey, encode_session_bind, encode_sign_request,
};
use proxenos_ssh_agent_broker::hostkey::HostKey;
use proxenos_ssh_agent_broker::identities::{
    Identity, encode_identities_answer, parse_identities_answer,
};
use proxenos_ssh_agent_broker::tbs::parse_sign_request;
use proxenos_ssh_agent_broker::wire::{Reader, Writer};
use std::sync::{Mutex, RwLock};
use std::time::Duration;
use tokio::net::{UnixListener, UnixStream};

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";

struct Rig {
    broker: Arc<AgentBroker>,
    root: MeshRoot,
    scope: AgentScope,
    /// gortyn/6.2: the sandbox's refusal notice, the container tier's shape
    /// — a file in [`Self::notice_dir`], this rig's stand-in for the
    /// sandbox's control directory.
    notice: RefusalNotice,
    notice_dir: std::path::PathBuf,
    key: TestKey,
    other: TestKey,
    host: TestKey,
    seen: Arc<Mutex<Vec<u8>>>,
    upstream_task: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
    _store: proxenos_store::Store,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.upstream_task.abort();
    }
}

impl Rig {
    async fn new(posture: EnforcePosture, grant: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = proxenos_store::Store::open(dir.path()).await.unwrap();
        let audit = Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let scope = seed_sandbox(store.pool()).await;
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
        let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
        let other = TestKey::from_seed(KeyAlgorithm::Ed25519, [2; 32]);
        let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]);
        let listener = UnixListener::bind(dir.path().join("upstream.sock")).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fake_seen = seen.clone();
        let upstream_task = tokio::spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (mut socket, _) = accepted.unwrap();
                        let seen = fake_seen.clone();
                        clients.spawn(async move {
                            let a = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
                            let b = TestKey::from_seed(KeyAlgorithm::Ed25519, [2; 32]);
                            while let Ok(frame) = read_frame(&mut socket).await {
                                seen.lock().unwrap().push(frame.kind());
                                let response = match frame.kind() {
                                    11 => encode_identities_answer(&[
                                        Identity { blob: &a.public_blob(), comment: b"private operator label" },
                                        Identity { blob: &b.public_blob(), comment: b"another private label" },
                                    ]).unwrap(),
                                    13 => {
                                        let request = parse_sign_request(frame.payload()).unwrap();
                                        let key = if request.key_blob == a.public_blob() { &a } else { &b };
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
        let notice_dir = dir.path().join("control");
        std::fs::create_dir(&notice_dir).unwrap();
        let rig = Self {
            notice: RefusalNotice::control_dir(notice_dir.clone()),
            notice_dir,
            broker: Arc::new(AgentBroker {
                pins: Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
                shutdown: CancellationToken::new(),
                work: TaskTracker::new(),
                capabilities: Arc::new(proxenos_capabilities::CapabilityEngineImpl::new(
                    store.pool().clone(),
                    audit.clone(),
                )),
                upstream: Some(dir.path().join("upstream.sock")),
                // gortyn/4.3: these are the LOCAL door's tests; they never
                // build a forwarding mount, so the flag is never consulted.
                mesh_configured: false,
                plane,
                // gortyn/6.4c: no helper, so no factor — this door never asks.
                approvals: Arc::new(crate::grants::signing::ask::Approvals::new(
                    &crate::approval::Settings {
                        timeout_secs: 30,
                        prefer_factor: None,
                    },
                    crate::approval::Helpers::default(),
                    dir.path(),
                    0,
                )),
                sheets: Arc::new(crate::approval::sheet::SheetSources::new(
                    proxenos_sandbox::SandboxStore::new(store.pool().clone()),
                    Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                        store.pool().clone(),
                        audit.clone(),
                    )),
                    Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path())),
                    Vec::new(),
                )),
                audit,
            }),
            root,
            scope,
            key,
            other,
            host,
            seen,
            upstream_task,
            _dir: dir,
            _store: store,
        };
        if grant {
            rig.install(1, true);
        }
        rig
    }

    fn install(&self, seq: u64, grant: bool) {
        self.install_budget(seq, grant, None);
    }

    fn install_budget(&self, seq: u64, grant: bool, use_count: Option<u32>) {
        let binding = Binding::SshSigningV1(SshSigningBindingV1 {
            allow_self_requester: true,
            key_fingerprints: vec![Fingerprint::of_blob(&self.key.public_blob()).to_string()],
            kinds: vec!["sshsig".into(), "userauth".into()],
            users: vec!["git".into()],
            dest_hostkey_fingerprints: vec![
                Fingerprint::of_blob(&self.host.public_blob()).to_string(),
            ],
            sshsig_namespaces: vec!["git".into()],
            ..Default::default()
        });
        self.install_binding(seq, grant.then_some(binding), use_count);
    }

    fn install_binding(&self, seq: u64, binding: Option<Binding>, use_count: Option<u32>) {
        let now = now_unix();
        let records = if let Some(binding) = binding {
            vec![
                self.root
                    .mint_grant_record(
                        GRANT_SSH_SIGNING_PROFILE_V1,
                        GrantRecordPayload {
                            format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                            grant_id: "agent-test".into(),
                            subject_user: USER.into(),
                            seat_device_uuid: SEAT.into(),
                            class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                            binding: encode_binding(&binding).unwrap(),
                            not_before_unix: now - 60,
                            expires_at_unix: now + 3600,
                            use_count,
                            human_in_loop: false,
                        },
                    )
                    .unwrap(),
            ]
        } else {
            vec![]
        };
        let set = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, records)
            .unwrap();
        self.broker.plane.install_if_greater(
            verify_grant_set(&set, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
    }

    fn connect(&self) -> (UnixStream, CancellationToken, tokio::task::JoinHandle<()>) {
        let (client, socket) = UnixStream::pair().unwrap();
        let stop = CancellationToken::new();
        let child = stop.clone();
        let broker = self.broker.clone();
        let scope = self.scope;
        let notice = self.notice.clone();
        let task = tokio::spawn(async move {
            broker
                .serve(scope, notice, Arc::new(SandboxLine::new()), socket, child)
                .await;
        });
        (client, stop, task)
    }

    /// The notice file as the guest would read it; `None` while absent.
    fn notice_file(&self) -> Option<String> {
        std::fs::read_to_string(self.notice_dir.join(AGENT_REFUSAL_FILENAME)).ok()
    }

    /// Every row in chain order, all kinds — for the pins that need the
    /// ORDER of a door row against its verdict row, not one kind's rows.
    async fn entries(&self) -> Vec<proxenos_audit::AuditEntry> {
        self.broker
            .audit
            .query(AuditQuery::default())
            .await
            .unwrap()
    }

    async fn rows(&self) -> Vec<AgentRequestPayload> {
        self.broker
            .audit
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
}

// Socket tests use the real SQLite audit log, whose sandbox attribution is a
// foreign key. Seed the same identity/session/capability parents a launch owns.
async fn seed_sandbox(pool: &sqlx::SqlitePool) -> AgentScope {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    let auth = uuid::Uuid::new_v4().to_string();
    let session = uuid::Uuid::new_v4().to_string();
    let capability = uuid::Uuid::new_v4().to_string();
    let sandbox = SandboxId(uuid::Uuid::new_v4());
    sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'agent-test', 'Agent test', ?, ?)")
        .bind(USER).bind(&now).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{}', ?)")
        .bind(&auth).bind(USER).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'agent-test', '0', 'localhost', ?, ?)")
        .bind(&session).bind(USER).bind(&auth).bind(&now).bind(&later).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'sandbox_lifecycle', ?, ?, ?, ?, ?, 'agent-test')")
        .bind(&capability).bind(proxenos_capabilities::encode_grant(&proxenos_capabilities::CapabilityGrant::sandbox_lifecycle_any()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', 'agent-test', ?, ?, ?, X'', X'', 1000, ?, 'agent-test')")
        .bind(sandbox.0.to_string()).bind(USER).bind(&session).bind(&capability).bind(&now).execute(pool).await.unwrap();
    let agent = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'agent_brokering', ?, ?, ?, ?, ?, 'agent-test')")
        .bind(agent.to_string()).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::agent_brokering_presence()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    AgentScope {
        sandbox,
        session: proxenos_types::SessionId(session.parse().unwrap()),
        capability: proxenos_types::CapabilityId(agent),
    }
}

async fn exchange(socket: &mut UnixStream, request: &[u8]) -> Frame {
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        socket.write_all(request).await.unwrap();
        read_frame(socket).await.unwrap()
    })
    .await
    .expect("broker must answer")
}

fn sshsig(namespace: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_raw(b"SSHSIG")
        .put_string(namespace.as_bytes())
        .put_string(b"")
        .put_string(b"sha256")
        .put_string(&[7; 32]);
    w.into_bytes()
}

fn userauth(key: &TestKey, host: Option<&TestKey>, user: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_string(&[8; 32])
        .put_u8(50)
        .put_string(user.as_bytes())
        .put_string(b"ssh-connection")
        .put_string(if host.is_some() {
            b"publickey-hostbound-v00@openssh.com"
        } else {
            b"publickey"
        })
        .put_u8(1)
        .put_string(b"ssh-ed25519")
        .put_string(&key.public_blob());
    if let Some(host) = host {
        w.put_string(&host.public_blob());
    }
    w.into_bytes()
}

fn sign_request(key: &TestKey, data: &[u8]) -> Vec<u8> {
    encode_frame(13, &encode_sign_request(&key.public_blob(), data, 0).bytes).unwrap()
}

#[tokio::test]
async fn real_socket_signatures_obey_posture_and_rewrite_identity_comments() {
    for (posture, grant, allowed) in [
        (EnforcePosture::Off, false, true),
        (EnforcePosture::Audit, false, true),
        (EnforcePosture::On, false, false),
        (EnforcePosture::On, true, true),
    ] {
        let rig = Rig::new(posture, grant).await;
        let (mut client, stop, task) = rig.connect();
        let answer = exchange(&mut client, &[0, 0, 0, 1, 11]).await;
        let identities = parse_identities_answer(answer.payload()).unwrap();
        assert_eq!(
            identities.len(),
            if posture != EnforcePosture::On {
                2
            } else {
                usize::from(grant)
            }
        );
        // The local door's keys all point at the notice, at every posture
        // (`future/0214`, the operator's Q5 ruling, 2026-11-04); no grant
        // here is human-in-loop, so every pointer is `Unavailable`'s.
        for identity in identities {
            assert_eq!(
                identity.comment,
                format!(
                    "{} {}",
                    Fingerprint::of_blob(identity.blob),
                    ApprovalPointer::Unavailable.text()
                )
                .as_bytes()
            );
        }
        for data in [sshsig("git"), userauth(&rig.key, Some(&rig.host), "git")] {
            let answer = exchange(&mut client, &sign_request(&rig.key, &data)).await;
            assert_eq!(answer.kind(), if allowed { 14 } else { 5 });
            if allowed {
                let mut r = Reader::new(answer.payload());
                HostKey::parse(&rig.key.public_blob())
                    .unwrap()
                    .verify(r.read_string().unwrap(), &data)
                    .unwrap();
                r.finish().unwrap();
            }
        }
        assert_eq!(
            rig.seen
                .lock()
                .unwrap()
                .iter()
                .filter(|&&k| k == 13)
                .count(),
            if allowed { 2 } else { 0 }
        );
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0].identities_answered,
            Some(if posture != EnforcePosture::On {
                2
            } else {
                u32::from(grant)
            })
        );
        assert!(rows[0].key_covered.is_none());
        assert!(rows[..2].iter().all(|row| row.client_capability.is_empty()));
        assert!(
            rows.iter()
                .all(|row| { row.presence_capability == rig.scope.capability.0.to_string() })
        );
        assert!(
            rows[1..]
                .iter()
                .all(|row| row.identities_answered.is_none())
        );
        assert!(
            rows[1..]
                .iter()
                .all(|row| row.key_covered == posture.evaluates().then_some(grant))
        );
        assert!(rows.iter().all(|r| r.posture == posture.as_str()));
        if posture == EnforcePosture::Audit {
            assert!(
                rows[1..]
                    .iter()
                    .all(|r| r.advisory_denial == "no_grant_set")
            );
        }
        if grant {
            assert!(rows[1..].iter().all(|r| r.grant_id == "agent-test"));
        }
        stop.cancel();
        task.await.unwrap();
    }
}

#[tokio::test]
async fn userauth_audit_reports_observed_binding_capability() {
    for (bound, hostbound, expected) in [
        (false, false, "destination_unbound"),
        (false, true, "destination_bound"),
        (true, false, "destination_bound"),
        (true, true, "destination_bound"),
    ] {
        let rig = Rig::new(EnforcePosture::Off, false).await;
        let (mut client, stop, task) = rig.connect();
        if bound {
            let bind = encode_session_bind(
                &rig.host.public_blob(),
                &[8; 32],
                &rig.host.sign(&[8; 32]),
                0,
            );
            assert_eq!(
                exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
                    .await
                    .kind(),
                6
            );
        }
        let data = userauth(&rig.key, hostbound.then_some(&rig.host), "git");
        assert_eq!(
            exchange(&mut client, &sign_request(&rig.key, &data))
                .await
                .kind(),
            14
        );
        let rows = rig.rows().await;
        assert_eq!(rows.last().unwrap().client_capability, expected);
        assert_eq!(
            rows.last().unwrap().presence_capability,
            rig.scope.capability.0.to_string()
        );
        stop.cancel();
        task.await.unwrap();
    }
}

#[tokio::test]
async fn destination_namespace_key_and_revocation_are_checked_on_existing_sockets() {
    let rig = Rig::new(EnforcePosture::On, true).await;
    let (mut client, stop, task) = rig.connect();
    for request in [
        sign_request(&rig.key, &sshsig("other")),
        sign_request(&rig.other, &sshsig("git")),
        sign_request(&rig.key, &userauth(&rig.key, Some(&rig.other), "git")),
        sign_request(&rig.key, &userauth(&rig.key, None, "git")),
    ] {
        assert_eq!(exchange(&mut client, &request).await.kind(), 5);
    }
    assert!(rig.seen.lock().unwrap().is_empty());
    let bind = encode_session_bind(
        &rig.host.public_blob(),
        &[8; 32],
        &rig.host.sign(&[8; 32]),
        0,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6
    );
    assert_eq!(
        exchange(
            &mut client,
            &sign_request(&rig.key, &userauth(&rig.key, None, "git"))
        )
        .await
        .kind(),
        14
    );
    rig.install(2, false);
    assert_eq!(
        exchange(&mut client, &sign_request(&rig.key, &sshsig("git")))
            .await
            .kind(),
        5
    );
    let answer = exchange(&mut client, &[0, 0, 0, 1, 11]).await;
    assert!(
        parse_identities_answer(answer.payload())
            .unwrap()
            .is_empty()
    );
    assert_eq!(*rig.seen.lock().unwrap(), [13, 11]);
    stop.cancel();
    task.await.unwrap();
}

/// gortyn/5.3 P5-4, `future/0150`'s signing half: a sandbox's signing verdict
/// rows carry the sandbox whose listener accepted the connection in
/// `actor_sandbox` — the served sign's `grant.allowed` and the verdict-refused
/// sign's `grant.denied` alike. Before this, both were all-`None`, so a
/// seat's grant rows could not say WHICH sandbox spent its signing authority.
#[tokio::test]
async fn a_sandboxs_signing_verdict_rows_carry_its_sandbox() {
    let rig = Rig::new(EnforcePosture::On, true).await;
    let (mut client, stop, task) = rig.connect();
    let bind = encode_session_bind(
        &rig.host.public_blob(),
        &[8; 32],
        &rig.host.sign(&[8; 32]),
        0,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6
    );
    assert_eq!(
        exchange(
            &mut client,
            &sign_request(&rig.key, &userauth(&rig.key, None, "git"))
        )
        .await
        .kind(),
        14,
        "the covered sign is served"
    );
    stop.cancel();
    task.await.unwrap();
    // The verdict-refused shape (see the next-but-one test's doc): K covered,
    // the proved destination H outside the grant, on a fresh connection.
    let (mut client, stop, task) = rig.connect();
    let bind = encode_session_bind(
        &rig.other.public_blob(),
        &[8; 32],
        &rig.other.sign(&[8; 32]),
        0,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6
    );
    assert_eq!(
        exchange(
            &mut client,
            &sign_request(&rig.key, &userauth(&rig.key, Some(&rig.other), "git"))
        )
        .await
        .kind(),
        5,
        "the uncovered destination is refused by the verdict"
    );
    let grant_rows: Vec<_> = rig
        .entries()
        .await
        .into_iter()
        .filter(|e| e.event_kind.starts_with("grant."))
        .collect();
    assert_eq!(
        grant_rows
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect::<Vec<_>>(),
        ["grant.allowed", "grant.denied"]
    );
    for row in &grant_rows {
        assert_eq!(
            row.actor_sandbox,
            Some(rig.scope.sandbox),
            "{} names the sandbox that asked",
            row.event_kind
        );
        assert!(
            row.actor_user.is_none() && row.actor_session.is_none(),
            "{}: only the sandbox column changes",
            row.event_kind
        );
    }
    stop.cancel();
    task.await.unwrap();
}

/// gortyn/6.4a (P6-15, wired end to end): the local door's verdict is the
/// approval entry with NO enrolled factor. One key, two records: a STANDING
/// record for `sshsig` (so the key is listed) and an ALLOWANCE for `userauth`.
/// The standing use is served; the allowance-only use is refused
/// `prompt_unavailable` exactly as before 6.4a — never sent upstream — and its
/// `grant.denied` row is the pre-phase-6 row, every approval field absent.
#[tokio::test]
async fn an_allowance_only_use_of_a_listed_key_is_prompt_unavailable_at_the_door() {
    let rig = Rig::new(EnforcePosture::On, false).await;
    let now = now_unix();
    let key_fp = Fingerprint::of_blob(&rig.key.public_blob()).to_string();
    let record = |id: &str, binding: SshSigningBindingV1, human_in_loop: bool| {
        rig.root
            .mint_grant_record(
                GRANT_SSH_SIGNING_PROFILE_V1,
                GrantRecordPayload {
                    format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                    grant_id: id.into(),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                    binding: encode_binding(&Binding::SshSigningV1(binding)).unwrap(),
                    not_before_unix: now - 60,
                    expires_at_unix: now + 3600,
                    use_count: None,
                    human_in_loop,
                },
            )
            .unwrap()
    };
    let standing_sshsig = SshSigningBindingV1 {
        allow_self_requester: true,
        key_fingerprints: vec![key_fp.clone()],
        kinds: vec!["sshsig".into()],
        sshsig_namespaces: vec!["git".into()],
        ..Default::default()
    };
    let allowance_userauth = SshSigningBindingV1 {
        allow_self_requester: true,
        key_fingerprints: vec![key_fp],
        kinds: vec!["userauth".into()],
        users: vec!["git".into()],
        dest_hostkey_fingerprints: vec![Fingerprint::of_blob(&rig.host.public_blob()).to_string()],
        ..Default::default()
    };
    let set = rig
        .root
        .sign_grant_set(
            GRANT_SET_PROFILE_V1,
            1,
            now,
            None,
            None,
            vec![
                record("standing-sshsig", standing_sshsig, false),
                record("allowance-userauth", allowance_userauth, true),
            ],
        )
        .unwrap();
    rig.broker
        .plane
        .install_if_greater(verify_grant_set(&set, &rig.root.root_public_sec1(), SEAT).unwrap());

    let (mut client, stop, task) = rig.connect();
    assert_eq!(
        exchange(&mut client, &sign_request(&rig.key, &sshsig("git")))
            .await
            .kind(),
        14,
        "the standing use is served"
    );
    let bind = encode_session_bind(
        &rig.host.public_blob(),
        &[8; 32],
        &rig.host.sign(&[8; 32]),
        0,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6
    );
    rig.seen.lock().unwrap().clear();
    assert_eq!(
        exchange(
            &mut client,
            &sign_request(&rig.key, &userauth(&rig.key, None, "git"))
        )
        .await
        .kind(),
        5,
        "the allowance-only use is refused by the verdict"
    );
    assert!(
        !rig.seen.lock().unwrap().contains(&13),
        "a refused sign never reaches the upstream"
    );
    stop.cancel();
    task.await.unwrap();

    let denied: Vec<_> = rig
        .entries()
        .await
        .into_iter()
        .filter(|e| e.event_kind == "grant.denied")
        .collect();
    assert_eq!(denied.len(), 1);
    assert_eq!(
        proxenos_proto::audit::GrantDeniedPayload::decode(denied[0].payload.as_slice()).unwrap(),
        proxenos_proto::audit::GrantDeniedPayload {
            reason: "prompt_unavailable".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            ..Default::default()
        },
        "the pre-phase-6 row: no approval field while no factor is enrolled"
    );
    assert_eq!(
        rig.rows().await.last().unwrap().reason,
        "prompt_unavailable",
        "the door's own row says why"
    );
}

#[tokio::test]
async fn forwarding_and_non_renderable_context_are_refused_even_with_grants_off() {
    let rig = Rig::new(EnforcePosture::Off, false).await;
    let (mut client, stop, task) = rig.connect();
    for bad in ["git\nforged row", "git\u{202e}", "git\u{1b}[0m"] {
        for data in [sshsig(bad), userauth(&rig.key, Some(&rig.host), bad)] {
            assert_eq!(
                exchange(&mut client, &sign_request(&rig.key, &data))
                    .await
                    .kind(),
                5
            );
        }
    }
    let bind = encode_session_bind(
        &rig.host.public_blob(),
        &[8; 32],
        &rig.host.sign(&[8; 32]),
        1,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        28
    );
    for request in [
        vec![0, 0, 0, 1, 11],
        sign_request(&rig.key, &sshsig("git")),
        vec![0, 0, 0, 1, 17],
    ] {
        assert_eq!(exchange(&mut client, &request).await.kind(), 5);
    }
    assert!(rig.seen.lock().unwrap().is_empty());
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 10);
    assert!(rows[6..].iter().all(|row| row.tainted));
    assert_eq!(rows[6].is_forwarding, Some(true));
    assert!(rows[7..].iter().all(|row| row.is_forwarding.is_none()));
    assert!(
        rows.iter()
            .all(|r| r.user.is_empty() && r.namespace.is_empty())
    );
    stop.cancel();
    task.await.unwrap();
    let (mut fresh, stop, task) = rig.connect();
    assert_eq!(
        exchange(&mut fresh, &sign_request(&rig.key, &sshsig("git")))
            .await
            .kind(),
        14
    );
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn cancellation_closes_an_idle_client_and_records_its_sandbox() {
    let rig = Rig::new(EnforcePosture::Off, false).await;
    let (mut client, stop, task) = rig.connect();
    stop.cancel();
    task.await.unwrap();
    assert_eq!(client.read(&mut [0u8; 1]).await.unwrap(), 0);
    let rows = rig
        .broker
        .audit
        .query(AuditQuery {
            event_kind: Some("agent.connection_closed".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    let row = AgentConnectionClosedPayload::decode(rows[0].payload.as_slice()).unwrap();
    assert_eq!(row.reason, "sandbox_closed");
    assert_eq!(row.sandbox_id, rows[0].actor_sandbox.unwrap().0.to_string());
    assert_eq!(row.requests, 0);
}

/// `duration_us` of the close row for a connection that started then.
async fn local_micros(started_at: SystemTime) -> u64 {
    let rig = Rig::new(EnforcePosture::Off, false).await;
    let (client, socket) = UnixStream::pair().unwrap();
    drop(client);
    rig.broker
        .serve_since(
            started_at,
            rig.scope,
            rig.notice.clone(),
            Arc::new(SandboxLine::new()),
            socket,
            CancellationToken::new(),
        )
        .await;
    let rows = rig.entries().await;
    let closed: Vec<_> = rows
        .iter()
        .filter(|e| e.event_kind == "agent.connection_closed")
        .collect();
    assert_eq!(closed.len(), 1);
    AgentConnectionClosedPayload::decode(closed[0].payload.as_slice())
        .unwrap()
        .duration_us
}

/// A start an hour back that this process did not live through stands for an
/// hour of host sleep (owed/release-readiness/t13/207).
#[tokio::test]
async fn a_local_close_counts_wall_time_the_process_did_not_see() {
    let hour = Duration::from_secs(3600);
    let recorded = Duration::from_micros(local_micros(SystemTime::now() - hour).await);
    assert!(
        (hour..hour + Duration::from_secs(60)).contains(&recorded),
        "{recorded:?}"
    );
    // The clock was set back while the connection was open.
    assert_eq!(local_micros(SystemTime::now() + hour).await, 0);
}

/// Pause the real append after authorization has spent its counted use. The
/// socket task must be cancellable without cancelling this append.
struct PausedAudit {
    kind: &'static str,
    inner: Arc<dyn AuditLog>,
    entered: tokio::sync::Notify,
    release: tokio::sync::Notify,
    written: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl AuditLog for PausedAudit {
    async fn append(
        &self,
        event: proxenos_audit::AuditEvent,
    ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
        let signing = event.kind == self.kind;
        if signing {
            self.entered.notify_one();
            self.release.notified().await;
        }
        let result = self.inner.append(event).await;
        if signing {
            self.written.notify_one();
        }
        result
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

#[tokio::test]
async fn cancellation_after_a_counted_spend_keeps_its_audit_without_signing() {
    let mut rig = Rig::new(EnforcePosture::On, true).await;
    rig.install_budget(2, true, Some(1));
    let audit = Arc::new(PausedAudit {
        kind: "grant.allowed",
        inner: rig.broker.audit.clone(),
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
        written: tokio::sync::Notify::new(),
    });
    Arc::get_mut(&mut rig.broker).unwrap().audit = audit.clone();
    let (mut client, stop, task) = rig.connect();
    client
        .write_all(&sign_request(&rig.key, &sshsig("git")))
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), audit.entered.notified())
        .await
        .unwrap();
    stop.cancel();
    task.await.unwrap();
    assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
    assert!(rig.seen.lock().unwrap().is_empty());
    audit.release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(3), audit.written.notified())
        .await
        .expect("spent use must retain its audit after cancellation");
    let rows = audit
        .query(AuditQuery {
            event_kind: Some("grant.allowed".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    let row =
        proxenos_proto::audit::GrantAllowedPayload::decode(rows[0].payload.as_slice()).unwrap();
    assert_eq!(row.grant_id, "agent-test");
    assert!(row.counted);
    // The cancelled operation spent the one use; a fresh connection cannot
    // acquire another signature using it.
    let (mut fresh, stop, task) = rig.connect();
    assert_eq!(
        exchange(&mut fresh, &sign_request(&rig.key, &sshsig("git")))
            .await
            .kind(),
        5
    );
    assert!(rig.seen.lock().unwrap().is_empty());
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn dropping_the_last_channel_handle_closes_accepted_connections() {
    let rig = Rig::new(EnforcePosture::Off, false).await;
    let handle = rig.broker.open(rig.scope, rig.notice.clone());
    let other_handle = handle.clone();
    let (mut client, socket) = UnixStream::pair().unwrap();
    assert!(handle.push(Box::new(socket)));
    assert_eq!(exchange(&mut client, &[0, 0, 0, 1, 11]).await.kind(), 12);
    drop(handle);
    assert_eq!(exchange(&mut client, &[0, 0, 0, 1, 11]).await.kind(), 12);
    drop(other_handle);
    let n = tokio::time::timeout(std::time::Duration::from_secs(3), client.read(&mut [0; 1]))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn revoked_presence_capability_refuses_existing_sockets_before_upstream() {
    let rig = Rig::new(EnforcePosture::Off, false).await;
    let (mut client, _, task) = rig.connect();
    assert_eq!(exchange(&mut client, &[0, 0, 0, 1, 11]).await.kind(), 12);
    sqlx::query(
        "UPDATE capabilities SET revoked_at = issued_at, revoke_reason = 'test' WHERE id = ?",
    )
    .bind(rig.scope.capability.0.to_string())
    .execute(rig._store.pool())
    .await
    .unwrap();
    assert_eq!(
        exchange(&mut client, &sign_request(&rig.key, &sshsig("git")))
            .await
            .kind(),
        5
    );
    task.await.unwrap();
    assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
    assert_eq!(*rig.seen.lock().unwrap(), [11]);
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].reason, "capability_denied");
    assert_eq!(
        rows[1].presence_capability,
        rig.scope.capability.0.to_string()
    );
}

async fn agent_client_command(
    program: &str,
    args: &[&str],
    cwd: &std::path::Path,
    socket: &std::path::Path,
) -> std::process::Output {
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env("SSH_AUTH_SOCK", socket)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(15), command.output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// Opt-in because CI images need not have OpenSSH/Git executables. This drives
/// the real client and real upstream; the other tables pin grant policy.
#[tokio::test]
async fn real_git_sshsig_uses_the_broker_and_openssh_upstream() {
    if std::env::var_os("PROXENOS_TEST_AGENT_CLIENTS").is_none() {
        eprintln!("skip: set PROXENOS_TEST_AGENT_CLIENTS=1 for real Git/OpenSSH clients");
        return;
    }
    use base64::Engine as _;
    let mut rig = Rig::new(EnforcePosture::On, false).await;
    let dir = tempfile::tempdir().unwrap();
    let upstream = dir.path().join("real-agent.sock");
    let client_socket = dir.path().join("broker.sock");
    agent_client_command(
        "ssh-keygen",
        &["-q", "-t", "ed25519", "-N", "", "-f", "key"],
        dir.path(),
        &upstream,
    )
    .await;
    let mut agent = tokio::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&upstream)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !upstream.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    agent_client_command("ssh-add", &["key"], dir.path(), &upstream).await;
    // The client can read only the public key after loading. Removing the
    // private file proves Git cannot silently bypass the agent socket.
    std::fs::remove_file(dir.path().join("key")).unwrap();
    let public = std::fs::read_to_string(dir.path().join("key.pub")).unwrap();
    let blob = base64::engine::general_purpose::STANDARD
        .decode(public.split_whitespace().nth(1).unwrap())
        .unwrap();
    let fp = Fingerprint::of_blob(&blob);
    rig.install_binding(
        1,
        Some(Binding::SshSigningV1(SshSigningBindingV1 {
            allow_self_requester: true,
            key_fingerprints: vec![fp.to_string()],
            kinds: vec!["sshsig".into()],
            sshsig_namespaces: vec!["git".into()],
            ..Default::default()
        })),
        None,
    );
    Arc::get_mut(&mut rig.broker).unwrap().upstream = Some(upstream);
    let listener = UnixListener::bind(&client_socket).unwrap();
    let broker = rig.broker.clone();
    let scope = rig.scope;
    let handle = broker.open(scope, rig.notice.clone());
    let accept = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            handle.push(Box::new(socket));
        }
    });
    agent_client_command(
        "git",
        &["-c", "init.templateDir=", "init", "-q"],
        dir.path(),
        &client_socket,
    )
    .await;
    for (key, value) in [
        ("user.name", "Agent test"),
        ("user.email", "agent@example.invalid"),
        ("gpg.format", "ssh"),
        ("user.signingkey", "key.pub"),
        ("gpg.ssh.allowedSignersFile", "allowed_signers"),
    ] {
        agent_client_command("git", &["config", key, value], dir.path(), &client_socket).await;
    }
    std::fs::write(
        dir.path().join("allowed_signers"),
        format!("agent@example.invalid {public}"),
    )
    .unwrap();
    agent_client_command(
        "git",
        &["commit", "--allow-empty", "-S", "-m", "broker signature"],
        dir.path(),
        &client_socket,
    )
    .await;
    agent_client_command(
        "git",
        &["verify-commit", "HEAD"],
        dir.path(),
        &client_socket,
    )
    .await;
    let rows = rig.rows().await;
    let signed: Vec<_> = rows.iter().filter(|row| row.message_type == 13).collect();
    assert_eq!(signed.len(), 1);
    assert_eq!(signed[0].namespace, "git");
    assert_eq!(signed[0].key_fingerprint, fp.as_str());
    assert_eq!(signed[0].grant_id, "agent-test");
    assert_eq!(signed[0].outcome, "served");
    accept.abort();
    let _ = accept.await;
    agent.kill().await.unwrap();
    agent.wait().await.unwrap();
}

#[tokio::test]
async fn verified_bind_records_its_destination_before_any_signature_and_query_does_not() {
    use base64::Engine as _;
    let rig = Rig::new(EnforcePosture::On, true).await;
    let host_fp = Fingerprint::of_blob(&rig.host.public_blob());
    let pin = format!(
        "ssh-ed25519 {}",
        base64::engine::general_purpose::STANDARD.encode(rig.host.public_blob())
    );
    rig.broker.pins.pin_or_verify(SEAT, &[pin]).unwrap();
    let (mut client, stop, task) = rig.connect();
    let bind = encode_session_bind(
        &rig.host.public_blob(),
        &[8; 32],
        &rig.host.sign(&[8; 32]),
        0,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6
    );
    let mut query = Writer::new();
    query.put_string(b"query");
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &query.into_bytes()).unwrap())
            .await
            .kind(),
        29
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].destination_fingerprint, host_fp.as_str());
    assert_eq!(rows[0].derived_device_uuid, SEAT);
    assert_eq!(rows[0].bound_by, "session_bind");
    assert_eq!(rows[0].is_forwarding, Some(false));
    assert_eq!(rows[1].bind_attempt, "verified");
    assert!(rows[1].destination_fingerprint.is_empty());
    assert!(rows[1].derived_device_uuid.is_empty());
    assert!(rows[1].is_forwarding.is_none());
    assert!(rig.seen.lock().unwrap().is_empty());
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn teardown_preserves_the_audit_of_an_already_judged_protocol_refusal() {
    let mut rig = Rig::new(EnforcePosture::Off, false).await;
    let audit = Arc::new(PausedAudit {
        kind: "agent.request",
        inner: rig.broker.audit.clone(),
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
        written: tokio::sync::Notify::new(),
    });
    Arc::get_mut(&mut rig.broker).unwrap().audit = audit.clone();
    let (mut client, stop, task) = rig.connect();
    client.write_all(&[0, 0, 0, 1, 17]).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), audit.entered.notified())
        .await
        .unwrap();
    stop.cancel();
    task.await.unwrap();
    assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
    audit.release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(3), audit.written.notified())
        .await
        .expect("teardown must not discard a judged request's audit");
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].message_type, 17);
    assert_eq!(rows[0].reason, "forbidden_type");
    assert!(rig.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn upstream_framing_fault_closes_before_a_pipelined_request_or_reconnect() {
    for signing in [false, true] {
        for broken in [
            vec![],
            vec![0, 0],
            vec![0, 0, 0, 0],
            vec![0, 4, 0, 1],
            vec![0, 0, 0, 5, if signing { 14 } else { 12 }, 0],
        ] {
            let mut rig = Rig::new(EnforcePosture::Off, false).await;
            let path = rig._dir.path().join("broken.sock");
            let listener = UnixListener::bind(&path).unwrap();
            Arc::get_mut(&mut rig.broker).unwrap().upstream = Some(path);
            let accepts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let accepted = accepts.clone();
            let fault = broken.clone();
            let upstream = tokio::spawn(async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let index = accepted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    read_frame(&mut socket).await.unwrap();
                    if index == 0 {
                        socket.write_all(&fault).await.unwrap();
                    } else {
                        // A reconnect is deliberately usable: the old driver
                        // otherwise could hide its retry behind a second error.
                        let reply = if signing {
                            encode_frame(14, &[]).unwrap()
                        } else {
                            encode_identities_answer(&[]).unwrap()
                        };
                        socket.write_all(&reply).await.unwrap();
                    }
                }
            });
            let (mut client, stop, task) = rig.connect();
            let request = if signing {
                sign_request(&rig.key, &sshsig("git"))
            } else {
                vec![0, 0, 0, 1, 11]
            };
            // Both frames are queued before the broken response. The second
            // must never enter the drain loop after the terminal failure.
            client.write_all(&request.repeat(2)).await.unwrap();
            assert_eq!(read_frame(&mut client).await.unwrap().kind(), 5);
            let eof =
                tokio::time::timeout(std::time::Duration::from_secs(3), client.read(&mut [0; 1]))
                    .await
                    .expect("a failed upstream exchange must close the client")
                    .unwrap();
            // Stop the probe even when the old behavior supplies another reply.
            stop.cancel();
            task.await.unwrap();
            upstream.abort();
            assert_eq!(eof, 0, "signing={signing}, broken={broken:?}");
            assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
            let rows = rig.rows().await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].reason, "upstream_failed");
            assert_eq!(rows[0].detail, "reply_not_framed");
            let closed = rig
                .broker
                .audit
                .query(AuditQuery {
                    event_kind: Some("agent.connection_closed".into()),
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(closed.len(), 1);
            let closed =
                AgentConnectionClosedPayload::decode(closed[0].payload.as_slice()).unwrap();
            assert_eq!(closed.reason, "framing");
            assert_eq!(closed.requests, 1);
            assert_eq!(closed.connection_id, rows[0].connection_id);
        }
    }
}

/// A client with deterministic read boundaries and an optional terminal I/O
/// fault. Socket writes cannot prescribe how the daemon's reads split frames.
struct ScriptedClient {
    input: std::io::Cursor<Vec<u8>>,
    chunk: usize,
    fail_at_end: bool,
    output: Arc<Mutex<Vec<u8>>>,
}

impl AsyncRead for ScriptedClient {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let position = self.input.position() as usize;
        if self.fail_at_end && position == self.input.get_ref().len() {
            return std::task::Poll::Ready(Err(std::io::ErrorKind::ConnectionReset.into()));
        }
        let n = self
            .chunk
            .min(buf.remaining())
            .min(self.input.get_ref().len() - position);
        buf.put_slice(&self.input.get_ref()[position..position + n]);
        self.input.set_position((position + n) as u64);
        std::task::Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for ScriptedClient {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        self.output.lock().unwrap().extend_from_slice(bytes);
        std::task::Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.poll_flush(cx)
    }
}

#[tokio::test]
async fn client_framing_and_io_close_reasons_follow_the_drained_bytes() {
    let frame = vec![0, 0, 0, 1, 200];
    let mut tail = frame.repeat(2);
    tail.extend_from_slice(&[0, 0]);
    for (name, bytes, chunk, fail, expected, count) in [
        ("empty", vec![], 8192, false, "eof", 0),
        ("complete", frame.clone(), 8192, false, "eof", 1),
        ("partial header", vec![0, 0], 8192, false, "framing", 0),
        ("zero header", vec![0; 4], 8192, false, "framing", 0),
        ("over ceiling", vec![0, 4, 0, 1], 8192, false, "framing", 0),
        (
            "partial body",
            vec![0, 0, 0, 2, 200],
            8192,
            false,
            "framing",
            0,
        ),
        ("partial after pipeline", tail, 8192, false, "framing", 2),
        ("split every byte", frame.repeat(2), 1, false, "eof", 2),
        (
            "at ceiling",
            encode_frame(200, &vec![0; proxenos_ssh_agent_broker::MAX_FRAME_LEN - 1]).unwrap(),
            8192,
            false,
            "eof",
            1,
        ),
        ("read I/O", frame, 8192, true, "io", 1),
    ] {
        let rig = Rig::new(EnforcePosture::Off, false).await;
        let output = Arc::new(Mutex::new(Vec::new()));
        let socket = ScriptedClient {
            input: std::io::Cursor::new(bytes),
            chunk,
            fail_at_end: fail,
            output: output.clone(),
        };
        rig.broker
            .serve(
                rig.scope,
                rig.notice.clone(),
                Arc::new(SandboxLine::new()),
                socket,
                CancellationToken::new(),
            )
            .await;
        assert_eq!(
            *output.lock().unwrap(),
            [0, 0, 0, 1, 5].repeat(count),
            "{name}"
        );
        let rows = rig.rows().await;
        assert_eq!(rows.len(), count, "{name}");
        assert!(
            rows.iter()
                .all(|r| r.message_type == 200 && r.reason == "unknown_type")
        );
        let closed = rig
            .broker
            .audit
            .query(AuditQuery {
                event_kind: Some("agent.connection_closed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(closed.len(), 1);
        let closed = AgentConnectionClosedPayload::decode(closed[0].payload.as_slice()).unwrap();
        assert_eq!(closed.reason, expected, "{name}");
        assert_eq!(closed.requests, count as u64, "{name}");
        assert_eq!(closed.sandbox_id, rig.scope.sandbox.0.to_string());
        assert!(rig.seen.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn closed_upstream_write_is_terminal_for_the_client() {
    for signing in [false, true] {
        let mut rig = Rig::new(EnforcePosture::Off, false).await;
        let path = rig._dir.path().join("closed-after-reply.sock");
        let listener = UnixListener::bind(&path).unwrap();
        Arc::get_mut(&mut rig.broker).unwrap().upstream = Some(path);
        let accepts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let accepted = accepts.clone();
        let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
        let upstream = tokio::spawn(async move {
            let mut closed_tx = Some(closed_tx);
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                accepted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                read_frame(&mut socket).await.unwrap();
                let reply = if signing {
                    encode_frame(14, &[]).unwrap()
                } else {
                    encode_identities_answer(&[]).unwrap()
                };
                socket.write_all(&reply).await.unwrap();
                // Consume the request and send a complete reply before closing.
                // Dropping an unread request can instead look like ordinary EOF
                // on macOS, which would exercise framing rather than write I/O.
                drop(socket);
                if let Some(closed_tx) = closed_tx.take() {
                    closed_tx.send(()).unwrap();
                }
            }
        });
        let (mut client, stop, task) = rig.connect();
        let request = if signing {
            sign_request(&rig.key, &sshsig("git"))
        } else {
            vec![0, 0, 0, 1, 11]
        };
        assert_eq!(
            exchange(&mut client, &request).await.kind(),
            if signing { 14 } else { 12 }
        );
        tokio::time::timeout(std::time::Duration::from_secs(3), closed_rx)
            .await
            .unwrap()
            .unwrap();
        // Request two must write to the now-closed established upstream.
        // Request three is already queued, and must never be judged or retried.
        client.write_all(&request.repeat(2)).await.unwrap();
        let failure =
            tokio::time::timeout(std::time::Duration::from_secs(3), read_frame(&mut client))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(failure.kind(), 5);
        let eof = tokio::time::timeout(std::time::Duration::from_secs(3), client.read(&mut [0; 1]))
            .await
            .unwrap()
            .unwrap();
        stop.cancel();
        task.await.unwrap();
        upstream.abort();
        assert_eq!(eof, 0, "signing={signing}");
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].outcome, "served");
        assert_eq!(rows[1].outcome, "refused");
        assert_eq!(rows[1].reason, "upstream_unavailable");
        assert_eq!(rows[1].detail, "");
        assert_eq!(rows[0].connection_id, rows[1].connection_id);
        let closed = rig
            .broker
            .audit
            .query(AuditQuery {
                event_kind: Some("agent.connection_closed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(closed.len(), 1);
        let closed = AgentConnectionClosedPayload::decode(closed[0].payload.as_slice()).unwrap();
        assert_eq!(closed.reason, "io");
        assert_eq!(closed.requests, 2);
        assert_eq!(closed.connection_id, rows[0].connection_id);
    }
}

#[tokio::test]
async fn initial_upstream_dial_failure_allows_the_first_connection_to_recover() {
    for signing in [false, true] {
        let mut rig = Rig::new(EnforcePosture::Off, false).await;
        let path = rig._dir.path().join("initially-unavailable.sock");
        Arc::get_mut(&mut rig.broker).unwrap().upstream = Some(path.clone());
        let (mut client, _stop, task) = rig.connect();
        let request = if signing {
            sign_request(&rig.key, &sshsig("git"))
        } else {
            vec![0, 0, 0, 1, 11]
        };
        assert_eq!(exchange(&mut client, &request).await.kind(), 5);
        let listener = UnixListener::bind(path).unwrap();
        let accepts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let accepted = accepts.clone();
        let upstream = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                accepted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                while read_frame(&mut socket).await.is_ok() {
                    let reply = if signing {
                        encode_frame(14, &[]).unwrap()
                    } else {
                        encode_identities_answer(&[]).unwrap()
                    };
                    if socket.write_all(&reply).await.is_err() {
                        break;
                    }
                }
            }
        });
        for _ in 0..2 {
            assert_eq!(
                exchange(&mut client, &request).await.kind(),
                if signing { 14 } else { 12 }
            );
        }
        drop(client);
        task.await.unwrap();
        upstream.abort();
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
        let rows = rig.rows().await;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].reason, "upstream_unavailable");
        assert!(rows[1..].iter().all(|row| row.outcome == "served"));
        assert!(
            rows.iter()
                .all(|row| row.connection_id == rows[0].connection_id)
        );
        let closed = rig
            .broker
            .audit
            .query(AuditQuery {
                event_kind: Some("agent.connection_closed".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(closed.len(), 1);
        let closed = AgentConnectionClosedPayload::decode(closed[0].payload.as_slice()).unwrap();
        assert_eq!(closed.reason, "eof");
        assert_eq!(closed.requests, 3);
        assert_eq!(closed.connection_id, rows[0].connection_id);
    }
}

/// The fleet-shaped G4 refusal, pinned hermetically (gortyn/3.4 plan D4,
/// lens 1): a VERDICT-refused sign — the key IS covered, the proved
/// destination is not — must leave the row an evaluator can join on and a
/// `grant.denied` beside it, and must never reach the upstream. No other
/// door test looked at a refused sign's row fields: the pre-check refuses
/// an UNCOVERED key with no `grant.denied` at all (`connection.rs`), so
/// bind(H) + hostbound(H) with K covered and H outside the grant is the one
/// shape that reaches the plane. Not bind(A) + hostbound(B): that fails
/// earlier at `destination_disagreement` and would mask the splice.
///
/// Also the D2 decoration pair for a refusal: H pinned in the store under a
/// seat uuid ⇒ `derived_device_uuid` names that seat on the refused row.
/// Splice: `b.any_destination ||` → `true ||` in `verify.rs`'s proved-
/// destination branch (the narrow one; unbound stays denied) serves the
/// sign and turns every assertion below red.
#[tokio::test]
async fn verdict_refused_sign_records_destination_binding_and_denial_without_reaching_upstream() {
    use base64::Engine as _;
    use proxenos_proto::audit::GrantDeniedPayload;
    const PINNED_SEAT: &str = "00000000-0000-4000-8000-00000000d0e5";
    // The grant covers `rig.key` for destination `rig.host` only; `rig.other`
    // is the uncovered host H.
    let rig = Rig::new(EnforcePosture::On, true).await;
    let host_fp = Fingerprint::of_blob(&rig.other.public_blob());
    let pin = format!(
        "ssh-ed25519 {}",
        base64::engine::general_purpose::STANDARD.encode(rig.other.public_blob())
    );
    rig.broker.pins.pin_or_verify(PINNED_SEAT, &[pin]).unwrap();
    let (mut client, stop, task) = rig.connect();
    let bind = encode_session_bind(
        &rig.other.public_blob(),
        &[8; 32],
        &rig.other.sign(&[8; 32]),
        0,
    );
    assert_eq!(
        exchange(&mut client, &encode_frame(27, &bind.bytes).unwrap())
            .await
            .kind(),
        6
    );
    assert_eq!(
        exchange(
            &mut client,
            &sign_request(&rig.key, &userauth(&rig.key, Some(&rig.other), "git"))
        )
        .await
        .kind(),
        5
    );
    assert!(
        rig.seen.lock().unwrap().is_empty(),
        "a verdict-refused sign never reaches the upstream"
    );

    let rows = rig.rows().await;
    assert_eq!(
        rows.len(),
        2,
        "the served bind row and the refused sign row"
    );
    let refused = &rows[1];
    assert_eq!(refused.outcome, "refused");
    assert_eq!(refused.reason, "no_matching_grant");
    assert_eq!(refused.sign_kind, "userauth");
    assert_eq!(refused.user, "git");
    assert_eq!(refused.destination_fingerprint, host_fp.as_str());
    assert_eq!(refused.bound_by, "both");
    assert_eq!(refused.bind_attempt, "verified");
    assert_eq!(refused.key_covered, Some(true));
    assert_eq!(refused.posture, "on");
    assert!(refused.grant_id.is_empty());
    assert!(refused.advisory_denial.is_empty());
    assert_eq!(refused.derived_device_uuid, PINNED_SEAT);

    // Chain order: the served bind row, then the verdict's own row, then
    // the refused sign's row — `signing_verdict` awaits its audit write
    // before the door records the request, so adjacency is deterministic
    // and an evaluator may pair the grant row to the sign by SEQUENCE.
    let entries = rig.entries().await;
    let seq_of = |predicate: &dyn Fn(&proxenos_audit::AuditEntry) -> bool| {
        entries
            .iter()
            .filter(|e| predicate(e))
            .map(|e| e.sequence)
            .collect::<Vec<_>>()
    };
    let agent_rows = seq_of(&|e| e.event_kind == "agent.request");
    let grant_rows: Vec<_> = entries
        .iter()
        .filter(|e| e.event_kind.starts_with("grant."))
        .collect();
    assert_eq!(agent_rows.len(), 2);
    assert_eq!(
        grant_rows
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect::<Vec<_>>(),
        ["grant.denied"],
        "exactly one grant-plane row, and it is a denial (the rig installs \
         its set directly, so no `set_installed` row precedes it)"
    );
    let denied_entry = grant_rows[0];
    assert!(
        agent_rows[0] < denied_entry.sequence && denied_entry.sequence < agent_rows[1],
        "the denial sits strictly between the bind row ({}) and the sign row ({}): {}",
        agent_rows[0],
        agent_rows[1],
        denied_entry.sequence
    );
    let denied = GrantDeniedPayload::decode(denied_entry.payload.as_slice()).unwrap();
    assert_eq!(denied.reason, "no_matching_grant");
    assert!(!denied.advisory, "posture `on` refuses for real");
    assert_eq!(denied.class, "ssh-signing");
    assert_eq!(denied.enforcement_point, "ssh_signing");
    assert!(
        denied.peer_device_uuid.is_empty(),
        "the seat signing for itself"
    );
    stop.cancel();
    task.await.unwrap();
}

/// The P3-10 startup probe tells a live listener from the two launcher-side
/// faults the startup line exists to surface: a socket file whose agent has
/// gone (bound then dropped — the "agent not running" shape) and a path that
/// was never there. Each is a distinct `io::ErrorKind`, so a restart log can
/// name which one the operator is looking at.
#[tokio::test]
async fn probe_upstream_distinguishes_listener_refused_and_absent() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.sock");
    let _listener = UnixListener::bind(&live).unwrap();
    probe_upstream(&live)
        .await
        .expect("a bound listener answers");

    let stale = dir.path().join("stale.sock");
    drop(UnixListener::bind(&stale).unwrap());
    assert!(stale.exists(), "the socket file outlives its listener");
    assert_eq!(
        probe_upstream(&stale).await.unwrap_err().kind(),
        std::io::ErrorKind::ConnectionRefused
    );

    assert_eq!(
        probe_upstream(&dir.path().join("absent.sock"))
            .await
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
}

/// Exercise the actual tracing formatter on both the success and failure arms.
#[tokio::test]
async fn upstream_probe_logs_one_bounded_line_and_closes_without_io() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(log.reopen().unwrap())
        .finish();
    let _subscriber = tracing::subscriber::set_default(subscriber);
    // A short path can contain a newline and still name a real Unix socket.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent\nFORGED\x1b.sock");
    let listener = UnixListener::bind(&path).unwrap();
    report_upstream_probe(Some(&path), "from SSH_AUTH_SOCK").await;
    let (mut peer, _) = listener.accept().await.unwrap();
    let mut byte = [0];
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), peer.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0,
        "the probe must send nothing and close even if the peer never reads"
    );
    let output = std::fs::read_to_string(log.path()).unwrap();
    assert_eq!(
        output.lines().count(),
        1,
        "path forged a second log line: {output:?}"
    );
    assert!(
        !output.contains('\x1b'),
        "path injected a terminal control byte"
    );
    assert!(output.contains("probe=\"ok\""));

    let huge = std::path::PathBuf::from(format!("/{}", "\n".repeat(10_000)));
    report_upstream_probe(Some(&huge), "configured").await;
    let output = std::fs::read_to_string(log.path()).unwrap();
    assert_eq!(output.lines().count(), 2);
    let failure = output.lines().last().unwrap();
    assert!(
        failure.len() < 1500,
        "path diagnostic is unbounded: {} bytes",
        failure.len()
    );
    assert!(failure.contains("truncated"));
    assert!(failure.contains("probe=\"failed\""));
}

#[tokio::test]
async fn shutdown_tracks_a_door_until_its_connections_finish() {
    let shutdown = CancellationToken::new();
    let work = TaskTracker::new();
    let entered = Arc::new(tokio::sync::Notify::new());
    let released = Arc::new(tokio::sync::Notify::new());
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (accepted_tx, accepted_rx) = tokio::sync::oneshot::channel();
    let accepted_tx = Arc::new(Mutex::new(Some(accepted_tx)));
    let handle = open_door(&shutdown, &work, {
        let entered = entered.clone();
        let released = released.clone();
        let finished = finished.clone();
        move |_socket, stop| {
            let entered = entered.clone();
            let released = released.clone();
            let finished = finished.clone();
            let accepted_tx = accepted_tx.clone();
            async move {
                accepted_tx
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .send(())
                    .unwrap();
                stop.cancelled().await;
                entered.notify_one();
                released.notified().await;
                finished.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
    });
    let (_client, socket) = tokio::io::duplex(16);
    assert!(handle.push(Box::new(socket)));
    tokio::time::timeout(std::time::Duration::from_secs(2), accepted_rx)
        .await
        .unwrap()
        .unwrap();
    shutdown.cancel();
    tokio::time::timeout(std::time::Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    work.close();
    let drain = work.wait();
    tokio::pin!(drain);
    let state = std::future::poll_fn(|cx| {
        std::task::Poll::Ready(std::future::Future::poll(drain.as_mut(), cx))
    })
    .await;
    assert!(
        state.is_pending(),
        "an accepted connection can still write its last row"
    );
    released.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(2), drain)
        .await
        .unwrap();
    assert!(finished.load(std::sync::atomic::Ordering::SeqCst));
}

// `main_drains_agent_producers_and_writers_before_closing_the_store` moved to
// main.rs's `main_rs_code_tests` (gortyn/8.2) as
// `…_on_every_platform`: this module is `cfg(unix)`, and since 8.2 the drain
// it pins guards Windows writers too.

// ============================================================
// gortyn/6.2 (P6-8, P6-9): the refusal notice at the local door. The rig's
// notice is the container tier's shape (a file in a directory standing in
// for the sandbox's control directory); the RO bind itself is pinned on the
// real Linux gate (`native_linux` integration tests).
// ============================================================

/// One field of a notice line, by name (`reason`, `key`, …); `meaning` is
/// the quoted rest.
fn notice_field<'a>(line: &'a str, name: &str) -> &'a str {
    if name == "meaning" {
        return line
            .split_once(" meaning=\"")
            .and_then(|(_, rest)| rest.strip_suffix("\"\n"))
            .unwrap_or_else(|| panic!("no meaning in {line:?}"));
    }
    line.split(' ')
        .find_map(|field| field.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_else(|| panic!("no {name} in {line:?}"))
}

/// The host clock, floored to the second (the flagship's T0, R2-Q06).
fn host_second() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .unwrap()
}

fn at_of(line: &str) -> time::OffsetDateTime {
    time::OffsetDateTime::parse(
        notice_field(line, "at"),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap()
}

/// Assert `line` is this refusal's notice: the reason, the key, `-` for
/// the timeout, the reason's own gloss, and an `at=` no earlier than `t0`
/// (the host clock taken before the request) and no later than now.
fn assert_notice(line: &str, reason: &str, key: Option<&TestKey>, t0: time::OffsetDateTime) {
    assert!(line.starts_with("proxenos-agent-refusal/1 at="), "{line:?}");
    assert_eq!(notice_field(line, "reason"), reason, "{line:?}");
    let want_key = key.map_or_else(
        || "-".to_owned(),
        |key| Fingerprint::of_blob(&key.public_blob()).to_string(),
    );
    assert_eq!(notice_field(line, "key"), want_key, "{line:?}");
    assert_eq!(notice_field(line, "timeout_secs"), "-", "{line:?}");
    assert_eq!(
        Some(notice_field(line, "meaning")),
        proxenos_audit::agent_refusal_gloss(reason),
        "{line:?}"
    );
    let at = at_of(line);
    assert!(at >= t0 && at <= host_second(), "{line:?} vs T0 {t0}");
}

/// P6-8 / P6-9 at the door, across postures: a SERVED request writes
/// nothing (the file stays absent); a refusal's notice is already on disk
/// when the client reads the refusal (the door publishes BEFORE it answers
/// — the flow's step 9); an `audit` advisory collapse is served and writes
/// nothing; and an `off`-posture STRUCTURAL refusal writes too, with `key=-`
/// (the notice holds refusals of ANY reason).
#[tokio::test]
async fn a_refusals_notice_is_on_disk_when_it_is_answered_and_only_a_refusal_writes() {
    // `on`, no grant: identities served, then a sign refused at the pre-check.
    let rig = Rig::new(EnforcePosture::On, false).await;
    let (mut client, stop, task) = rig.connect();
    assert_eq!(exchange(&mut client, &[0, 0, 0, 1, 11]).await.kind(), 12);
    assert_eq!(rig.notice_file(), None, "a served request writes no notice");
    let t0 = host_second();
    let answer = exchange(&mut client, &sign_request(&rig.key, &sshsig("git"))).await;
    assert_eq!(answer.kind(), 5);
    let line = rig.notice_file().expect("on disk when the refusal is read");
    assert_notice(&line, "key_not_covered", Some(&rig.key), t0);
    stop.cancel();
    task.await.unwrap();

    // `audit`: the verdict's denial is advisory, the sign is SERVED — no
    // notice (the trigger is the row's outcome, never its advisory field).
    let rig = Rig::new(EnforcePosture::Audit, false).await;
    let (mut client, stop, task) = rig.connect();
    let answer = exchange(&mut client, &sign_request(&rig.key, &sshsig("git"))).await;
    assert_eq!(answer.kind(), 14);
    assert_eq!(rig.rows().await[0].advisory_denial, "no_grant_set");
    assert_eq!(
        rig.notice_file(),
        None,
        "an advisory collapse is not a refusal"
    );
    stop.cancel();
    task.await.unwrap();

    // `off`: no verdict runs, but a structural refusal is still a refusal.
    let rig = Rig::new(EnforcePosture::Off, false).await;
    let (mut client, stop, task) = rig.connect();
    let t0 = host_second();
    let add_identity = encode_frame(17, b"").unwrap();
    assert_eq!(exchange(&mut client, &add_identity).await.kind(), 5);
    let line = rig.notice_file().expect("a structural refusal's notice");
    assert_notice(&line, "forbidden_type", None, t0);
    stop.cancel();
    task.await.unwrap();
}

/// P6-9's stalled-writer pin, at both refusal sites: with the sandbox's
/// notice writer HELD (before its staging file even exists), the refusal is
/// NOT answered; released, the answer arrives with the line already on
/// disk. Once for a pre-check refusal (`key_not_covered`, the drive loop's
/// site) and once for the capability site (`capability_denied`, answered
/// with the FAILURE byte and a close). Splice: answering before publishing
/// turns this red (the reply arrives while the writer is held).
#[tokio::test]
async fn a_held_notice_writer_holds_the_refusal_until_the_notice_lands() {
    for revoke in [false, true] {
        let rig = Rig::new(EnforcePosture::On, false).await;
        let (mut client, _stop, task) = rig.connect();
        if revoke {
            sqlx::query(
                "UPDATE capabilities SET revoked_at = issued_at, revoke_reason = 'test' \
                 WHERE id = ?",
            )
            .bind(rig.scope.capability.0.to_string())
            .execute(rig._store.pool())
            .await
            .unwrap();
        }
        let hold = rig.notice.hold_writer().expect("a container notice");
        let t0 = host_second();
        client
            .write_all(&sign_request(&rig.key, &sshsig("git")))
            .await
            .unwrap();
        let mut first = [0u8; 1];
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(400),
                client.read_exact(&mut first)
            )
            .await
            .is_err(),
            "revoke {revoke}: the refusal was answered while its notice was being written"
        );
        assert_eq!(rig.notice_file(), None);
        drop(hold);
        let answer =
            tokio::time::timeout(std::time::Duration::from_secs(5), read_frame(&mut client))
                .await
                .expect("released, the refusal is answered")
                .unwrap();
        assert_eq!(answer.kind(), 5);
        let line = rig.notice_file().expect("the notice landed first");
        if revoke {
            assert_notice(&line, "capability_denied", None, t0);
            task.await.unwrap();
            assert_eq!(
                client.read(&mut [0; 1]).await.unwrap(),
                0,
                "and the door closed"
            );
        } else {
            assert_notice(&line, "key_not_covered", Some(&rig.key), t0);
        }
    }
}

/// A second sandbox on the SAME door, for the no-crossing pin: its own
/// session-bound presence capability, parented like the rig's first.
async fn seed_second_sandbox(
    pool: &sqlx::SqlitePool,
    session: proxenos_types::SessionId,
) -> AgentScope {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let session = session.0.to_string();
    let lifecycle = uuid::Uuid::new_v4().to_string();
    let sandbox = SandboxId(uuid::Uuid::new_v4());
    let agent = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'sandbox_lifecycle', ?, ?, ?, ?, ?, 'agent-test-2')")
        .bind(&lifecycle).bind(proxenos_capabilities::encode_grant(&proxenos_capabilities::CapabilityGrant::sandbox_lifecycle_any()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', 'agent-test-2', ?, ?, ?, X'', X'', 1000, ?, 'agent-test-2')")
        .bind(sandbox.0.to_string()).bind(USER).bind(&session).bind(&lifecycle).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'agent_brokering', ?, ?, ?, ?, ?, 'agent-test-2')")
        .bind(agent.to_string()).bind(proxenos_capabilities::encode_grant(&CapabilityGrant::agent_brokering_presence()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    AgentScope {
        sandbox,
        session: proxenos_types::SessionId(session.parse().unwrap()),
        capability: proxenos_types::CapabilityId(agent),
    }
}

/// P6-9's "two sandboxes, two notices, no crossing", on ONE door: each
/// sandbox's refusals land only in its own notice, interleaved, and a later
/// refusal in one never disturbs the other's.
#[tokio::test]
async fn two_sandboxes_on_one_door_keep_their_own_notices() {
    let rig = Rig::new(EnforcePosture::On, false).await;
    let other_scope = seed_second_sandbox(rig._store.pool(), rig.scope.session).await;
    let other_dir = rig._dir.path().join("control-2");
    std::fs::create_dir(&other_dir).unwrap();
    let other_notice = RefusalNotice::control_dir(other_dir.clone());
    let other_file = || std::fs::read_to_string(other_dir.join(AGENT_REFUSAL_FILENAME)).ok();
    let (mut other_client, socket) = UnixStream::pair().unwrap();
    let other_stop = CancellationToken::new();
    let other_task = tokio::spawn({
        let broker = rig.broker.clone();
        let notice = other_notice.clone();
        let stop = other_stop.clone();
        async move {
            broker
                .serve(
                    other_scope,
                    notice,
                    Arc::new(SandboxLine::new()),
                    socket,
                    stop,
                )
                .await
        }
    });
    let (mut client, stop, task) = rig.connect();

    let t0 = host_second();
    let refused = exchange(&mut client, &sign_request(&rig.key, &sshsig("git"))).await;
    assert_eq!(refused.kind(), 5);
    assert_eq!(
        other_file(),
        None,
        "the first sandbox's refusal crossed over"
    );
    let refused = exchange(&mut other_client, &encode_frame(17, b"").unwrap()).await;
    assert_eq!(refused.kind(), 5);
    assert_notice(
        &rig.notice_file().unwrap(),
        "key_not_covered",
        Some(&rig.key),
        t0,
    );
    assert_notice(&other_file().unwrap(), "forbidden_type", None, t0);

    // A later refusal in the second sandbox leaves the first's notice alone,
    // and goes above the second's own older line (`future/0214`).
    let first = rig.notice_file().unwrap();
    let older = other_file().unwrap();
    let refused = exchange(&mut other_client, &sign_request(&rig.other, &sshsig("git"))).await;
    assert_eq!(refused.kind(), 5);
    assert_eq!(rig.notice_file().unwrap(), first);
    let both = other_file().unwrap();
    let newest = both
        .strip_suffix(older.as_str())
        .expect("the older line stays, below the new one");
    assert_notice(newest, "key_not_covered", Some(&rig.other), t0);

    stop.cancel();
    other_stop.cancel();
    task.await.unwrap();
    other_task.await.unwrap();
}

/// P6-8's coalescing at the door: the same refusal twice within one host
/// second is ONE line, not rewritten (the inode survives); the same refusal
/// in a later second is a new line (`at=` moved) and is rewritten. The pair
/// is retried if it straddled a second boundary.
#[tokio::test]
async fn the_same_refusal_within_a_second_is_coalesced_and_a_second_later_rewritten() {
    use std::os::unix::fs::MetadataExt as _;
    let rig = Rig::new(EnforcePosture::On, false).await;
    let (mut client, stop, task) = rig.connect();
    let file = rig.notice_dir.join(AGENT_REFUSAL_FILENAME);
    let inode = || std::fs::metadata(&file).unwrap().ino();
    let request = sign_request(&rig.key, &sshsig("git"));
    let mut coalesced = false;
    for _ in 0..5 {
        assert_eq!(exchange(&mut client, &request).await.kind(), 5);
        let (line, before) = (rig.notice_file().unwrap(), inode());
        assert_eq!(exchange(&mut client, &request).await.kind(), 5);
        if rig.notice_file().unwrap() == line {
            assert_eq!(
                inode(),
                before,
                "a byte-identical line was rewritten: {line}"
            );
            coalesced = true;
            break;
        }
    }
    assert!(coalesced, "five pairs all straddled a second boundary");

    let line = rig.notice_file().unwrap();
    let before = inode();
    while host_second() <= at_of(&line) {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(exchange(&mut client, &request).await.kind(), 5);
    let later = rig.notice_file().unwrap();
    assert!(at_of(&later) > at_of(&line), "{line:?} then {later:?}");
    assert_ne!(inode(), before, "a new line must be rewritten");
    stop.cancel();
    task.await.unwrap();
}
