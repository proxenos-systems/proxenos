// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P6-20, P6-21 and P6-23's tables: the ask's lifecycle driven end to end
//! through [`signing_verdict_asking`] against a FAKE helper — a `/bin/sh`
//! puppet the test drives through files (6.1's runner-table shape). Nothing
//! here starts an installed `proxenos-approval` or shows a real sheet.
//!
//! The puppet: records its pid on start; prints the version; waits for
//! `go.<pid>` while `hold-ready` exists; prints `ready` (or the line in
//! `ready-line`, or in `ready-line.<the factor file's name>` for that file's
//! try alone); reads the request and the sheet; appends the sheet to
//! `sheets` and publishes the request as `req.<pid>`; then prints whatever
//! the test writes to `answer.<pid>` (or, in `answer-early` mode, writes
//! `ready` and its answer at once and waits). Every wait is a file the test controls,
//! so an ordering is set by the test, never by a sleep. A puppet whose rig is
//! gone exits: a helper the code under test failed to kill (a splice of
//! `kill_on_drop`, a leaked pending ask) must not spin on after its test. So
//! does one whose test process is gone, or that has waited `PUPPET_DEADLINE`
//! seconds (600 unset), in either wait: a test killed outright never drops its
//! TempDir (t13/161). Its parent is read fresh against the pid the runner
//! passes, never a first `$PPID` (taken after the parent died, that is the
//! reaper) nor a `kill -0` (pid reuse), and only every 25th turn, so a waiting
//! puppet forks `ps` twice a second.

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification};
use proxenos_grants::binding::{SIGN_KIND_USERAUTH, SshSigningBindingV1};
use proxenos_grants::{Binding, GrantLedger, LedgerError, Requester, SignKind, encode_binding};
use proxenos_kernel::EnforcePosture;
use proxenos_mesh_cert::{
    AuthorizedSet, CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_SIGNING_PROFILE_V1, GrantRecord,
    GrantRecordPayload, MeshRoot, VerifierPolicy, verify_grant_set,
};
use proxenos_proto::audit as audit_proto;
use tokio::sync::oneshot;
use tokio_util::task::TaskTracker;

use super::*;
use crate::approval::{Helpers, encode_lower_hex};
use crate::grants::signing::{
    SigningDecision, SigningRequest, SigningVerdict, signing_verdict_asking,
};

const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
const OTHER_SEAT: &str = "00000000-0000-4000-8000-00000000beef";
const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
const KEY_FP: &str = "SHA256:kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkA";
const HOST_FP: &str = "SHA256:hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhA";
const OTHER_HOST_FP: &str = "SHA256:ooooooooooooooooooooooooooooooooooooooooooA";
const KEY_BLOB: &[u8] = b"\0\0\0\x0bssh-ed25519\0\0\0\x20kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk";
const TBS: &[u8] = b"the to-be-signed blob";

/// The `grants::egress` double, restated (the repo's
/// duplicate-over-cross-module-test-deps convention).
#[derive(Default)]
struct RecordingAudit(Mutex<Vec<AuditEvent>>);

#[async_trait::async_trait]
impl proxenos_audit::AuditLog for RecordingAudit {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        self.0.lock().unwrap().push(event);
        Err(AuditError::ChainBroken(0)) // never read; `append_or_log` discards it
    }
    async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        Ok(vec![])
    }
    async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
        unreachable!("the verdict never verifies the chain")
    }
}

/// One `grant.*` row.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Allowed(audit_proto::GrantAllowedPayload),
    Denied(audit_proto::GrantDeniedPayload),
}

/// A ledger the table drives: budgets that count, grant ids whose spend
/// errs, and at most one HELD spend — which commits first (as SQLite does),
/// reports that it was entered, and returns only when released.
#[derive(Default)]
struct Ledger {
    spent: Mutex<HashMap<String, u32>>,
    failing: Mutex<HashSet<String>>,
    hold: Mutex<Option<Hold>>,
    calls: Mutex<Vec<String>>,
}

struct Hold {
    grant: String,
    result: Result<bool, ()>,
    entered: oneshot::Sender<()>,
    release: oneshot::Receiver<()>,
}

#[async_trait::async_trait]
impl GrantLedger for Ledger {
    async fn try_spend(
        &self,
        grant_id: &str,
        limit: u32,
        _: u64,
        _: u64,
    ) -> Result<bool, LedgerError> {
        self.calls.lock().unwrap().push(grant_id.to_owned());
        let held = {
            let mut hold = self.hold.lock().unwrap();
            match hold.as_ref() {
                Some(h) if h.grant == grant_id => hold.take(),
                _ => None,
            }
        };
        if let Some(Hold {
            result,
            entered,
            release,
            ..
        }) = held
        {
            if result == Ok(true) {
                *self
                    .spent
                    .lock()
                    .unwrap()
                    .entry(grant_id.to_owned())
                    .or_insert(0) += 1;
            }
            let _ = entered.send(());
            let _ = release.await;
            return result.map_err(|()| LedgerError::Backend("held ledger fault".into()));
        }
        if self.failing.lock().unwrap().contains(grant_id) {
            return Err(LedgerError::Backend("injected ledger fault".into()));
        }
        let mut spent = self.spent.lock().unwrap();
        let used = spent.entry(grant_id.to_owned()).or_insert(0);
        if *used >= limit {
            return Ok(false);
        }
        *used += 1;
        Ok(true)
    }
}

impl Ledger {
    fn uses(&self, grant: &str) -> u32 {
        self.spent.lock().unwrap().get(grant).copied().unwrap_or(0)
    }

    fn exhaust(&self, grant: &str, limit: u32) {
        self.spent.lock().unwrap().insert(grant.to_owned(), limit);
    }

    fn fail(&self, grant: &str) {
        self.failing.lock().unwrap().insert(grant.to_owned());
    }

    /// Hold the next spend of `grant`; returns (entered, release).
    fn hold(
        &self,
        grant: &str,
        result: Result<bool, ()>,
    ) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered_tx, entered_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        *self.hold.lock().unwrap() = Some(Hold {
            grant: grant.to_owned(),
            result,
            entered: entered_tx,
            release: release_rx,
        });
        (entered_rx, release_tx)
    }
}

/// One grant record, as the table names it.
#[derive(Clone)]
struct Rec {
    id: &'static str,
    human_in_loop: bool,
    uses: Option<u32>,
    dest: &'static str,
    any_user: bool,
    expires_in: u64,
}

fn standing(id: &'static str) -> Rec {
    Rec {
        id,
        human_in_loop: false,
        uses: None,
        dest: HOST_FP,
        any_user: true,
        expires_in: 3600,
    }
}

fn allowance(id: &'static str) -> Rec {
    Rec {
        human_in_loop: true,
        ..standing(id)
    }
}

impl Rec {
    fn uses(self, n: u32) -> Self {
        Self {
            uses: Some(n),
            ..self
        }
    }
    fn dest(self, dest: &'static str) -> Self {
        Self { dest, ..self }
    }
    fn expires_in(self, secs: u64) -> Self {
        Self {
            expires_in: secs,
            ..self
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Helper {
    /// The puppet.
    Puppet,
    /// A path with nothing there (a missing helper on a Mac).
    Missing,
    /// No helper at all (the non-Mac stub): no factor, never a read.
    None,
}

struct Rig {
    plane: Arc<GrantPlane>,
    audit: Arc<RecordingAudit>,
    ledger: Arc<Ledger>,
    root: MeshRoot,
    membership: Arc<RwLock<AuthorizedSet>>,
    seq: AtomicU64,
    approvals: Arc<Approvals>,
    key: SigningKey,
    dir: tempfile::TempDir,
    shutdown: CancellationToken,
    work: TaskTracker,
}

fn now_s() -> u64 {
    super::now_unix()
}

fn endpoint(n: u8) -> [u8; 32] {
    let mut id = [0u8; 32];
    id[0] = n;
    id
}

/// How long any rig wait runs before it panics (future/0212). Every wait is on
/// a step the ask must take before its own deadline (enqueue + the rig's
/// `timeout_secs` × `second`), and past that deadline the ask has ended and
/// killed its helper, so nothing waited on can still happen. `Rig::with`
/// asserts that every rig's ask ends `WAIT_SLACK` before its waits do, so a
/// wait that runs out means the ask ENDED without the step, never that the
/// step was merely slow; the panic lists the rows the ask wrote. 15 s is the
/// longest rig ask (12 s) plus the slack, and 7x the fake helper's worst
/// start-to-request measured on the self-hosted macOS runner under the CI
/// step's load (2.02 s to `started`, 48 ms more to the request; n = 1560,
/// docs/future/0212).
const WAIT: Duration = Duration::from_secs(15);
const WAIT_SLACK: Duration = Duration::from_secs(3);

/// The whole seconds a lapse case gives its ask between the install and the
/// lapse (future/0212). The ask's spend runs AFTER its helper answers
/// `ready`, and a fresh puppet's first exec takes up to 2.02 s on the
/// self-hosted macOS runner under the CI step's load; a spend that lands
/// after the lapse refuses before any request, so the window must cover that
/// path: 5 s is about twice the worst measured, and the smallest margin left
/// across 40 measured lapse cases was 3.2 s. The install lands on a whole
/// second (`next_second`), so the window is exact.
const LAPSE_SECS: u64 = 5;

/// Wait for `now_s()` to tick over, so a window counted in whole seconds from
/// the next install is exact rather than one to two seconds long.
async fn next_second() {
    let start = now_s();
    while now_s() == start {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

impl Rig {
    fn new(posture: EnforcePosture) -> Arc<Self> {
        Self::with(posture, 30, Duration::from_millis(200), Helper::Puppet)
    }

    fn with(
        posture: EnforcePosture,
        timeout_secs: u32,
        second: Duration,
        helper: Helper,
    ) -> Arc<Self> {
        Arc::new(Self::build(posture, timeout_secs, second, helper))
    }

    /// [`Self::with`], unshared: a table that swaps the approvals in first.
    fn build(posture: EnforcePosture, timeout_secs: u32, second: Duration, helper: Helper) -> Self {
        assert!(
            second * timeout_secs + WAIT_SLACK <= WAIT,
            "a rig's ask ({timeout_secs} x {second:?}) must end WAIT_SLACK before its waits do"
        );
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let now = now_s();
        let cert = |n: u8, device: &str| {
            root.mint(CertPayload {
                endpoint_id: endpoint(n).to_vec(),
                device_uuid: device.to_owned(),
                chain_depth: 1,
                not_before_unix: now - 60,
                not_after_unix: now + 86_400,
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                ..Default::default()
            })
            .unwrap()
        };
        let membership = AuthorizedSet::from_snapshot(
            &root
                .sign_snapshot(1, &[cert(1, SEAT), cert(2, OTHER_SEAT)], &[])
                .unwrap(),
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let membership = Arc::new(RwLock::new(membership));
        let ledger = Arc::new(Ledger::default());
        let plane = Arc::new(GrantPlane::new(
            ledger.clone(),
            membership.clone(),
            endpoint(1),
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            posture,
        ));
        let mut scalar = [0u8; 32];
        scalar[0] = 0x21;
        scalar[31] = 0x07;
        let touch_id_key = SigningKey::from_slice(&scalar).unwrap();
        let factors = dir.path().join("factors");
        std::fs::create_dir(&factors).unwrap();
        std::fs::set_permissions(&factors, std::fs::Permissions::from_mode(0o700)).unwrap();
        let enrollment = factors.join("macos_secure_enclave.json");
        std::fs::write(
            &enrollment,
            serde_json::json!({
                "format": 1,
                "factor_kind": "macos_secure_enclave",
                "policy": "biometry_current_set",
                "public_key_sec1_hex": encode_lower_hex(
                    touch_id_key.verifying_key().to_sec1_point(false).as_bytes()
                ),
                "blob_hex": "ab".repeat(569),
                "domain_state_hash_hex": "59".repeat(32),
                "created_at": "2026-09-30T01:02:03Z",
            })
            .to_string(),
        )
        .unwrap();
        std::fs::set_permissions(&enrollment, std::fs::Permissions::from_mode(0o600)).unwrap();
        // P7-19: the second factor (RIG_FACTORS = 2) is a YubiKey's, served by
        // its own copy of the puppet reading the SAME control files.
        let kinds: &[(FactorKind, &str)] = match RIG_FACTORS {
            1 => &[(FactorKind::MacosSecureEnclave, "proxenos-approval")],
            2 => {
                enroll_token_key(&factors, &token_key());
                &[
                    (FactorKind::MacosSecureEnclave, "proxenos-approval"),
                    (FactorKind::YubikeyPiv, "proxenos-factor"),
                ]
            }
            n => panic!("the rig enrolls one or two factors, not {n}"),
        };
        let read = crate::approval::enrollment::read_enrolled(
            &factors,
            rustix::process::geteuid().as_raw(),
        );
        assert!(read.rejected.is_empty(), "{:?}", read.rejected);
        assert_eq!(
            read.factors
                .iter()
                .map(|e| e.factor.kind)
                .collect::<Vec<_>>(),
            kinds.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            "the rig's factors are each a usable enrollment to the read"
        );
        let helpers = Helpers::of(kinds.iter().filter_map(|(kind, name)| {
            let path = match helper {
                Helper::Puppet => {
                    let path = dir.path().join(name);
                    std::fs::write(&path, puppet(dir.path())).unwrap();
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                        .unwrap();
                    path
                }
                Helper::Missing => dir.path().join("absent").join(name),
                Helper::None => return None,
            };
            Some((*kind, path))
        }));
        let approvals = Arc::new(
            Approvals::scaled(
                timeout_secs,
                None,
                factors,
                rustix::process::geteuid().as_raw(),
                second,
            )
            .with_factors(helpers, RIG_PREFER)
            .with_selection(RIG_SELECTION),
        );
        // The tables' "human" signs with the key of the factor that answers.
        let key = match ANSWERING {
            FactorKind::MacosSecureEnclave => touch_id_key,
            FactorKind::YubikeyPiv => token_key(),
        };
        Self {
            plane,
            audit: Arc::new(RecordingAudit::default()),
            ledger,
            root,
            membership,
            seq: AtomicU64::new(0),
            approvals,
            key,
            dir,
            shutdown: CancellationToken::new(),
            work: TaskTracker::new(),
        }
    }

    /// Install `records`; the `now` their windows were minted against.
    fn install(&self, records: &[Rec]) -> u64 {
        self.install_issued(records, now_s())
    }

    /// [`Self::install`], the set signed as issued at `issued_at`: it goes
    /// stale `DEFAULT_MAX_SET_STALENESS_SECS` after that.
    fn install_issued(&self, records: &[Rec], issued_at: u64) -> u64 {
        let now = now_s();
        let records: Vec<GrantRecord> = records
            .iter()
            .map(|rec| {
                let binding = SshSigningBindingV1 {
                    allow_self_requester: true,
                    requester_device_uuids: vec![],
                    key_fingerprints: vec![KEY_FP.into()],
                    kinds: vec![SIGN_KIND_USERAUTH.into()],
                    any_user: rec.any_user,
                    users: if rec.any_user {
                        vec![]
                    } else {
                        vec!["git".into()]
                    },
                    any_destination: false,
                    dest_hostkey_fingerprints: vec![rec.dest.into()],
                    allow_unbound_destination: false,
                    sshsig_namespaces: vec![],
                };
                self.root
                    .mint_grant_record(
                        GRANT_SSH_SIGNING_PROFILE_V1,
                        GrantRecordPayload {
                            format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                            grant_id: rec.id.to_owned(),
                            subject_user: USER.into(),
                            seat_device_uuid: SEAT.into(),
                            class: proxenos_grants::GrantClass::SshSigning.discriminant(),
                            binding: encode_binding(&Binding::SshSigningV1(binding)).unwrap(),
                            not_before_unix: now - 60,
                            expires_at_unix: now + rec.expires_in,
                            use_count: rec.uses,
                            human_in_loop: rec.human_in_loop,
                        },
                    )
                    .unwrap()
            })
            .collect();
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let signed = self
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, issued_at, None, None, records)
            .unwrap();
        self.plane.install_if_greater(
            verify_grant_set(&signed, &self.root.root_public_sec1(), SEAT).unwrap(),
        );
        now
    }

    /// The enforcing seat leaves the membership snapshot.
    fn drop_seat(&self) {
        let now = now_s();
        let other = self
            .root
            .mint(CertPayload {
                endpoint_id: endpoint(2).to_vec(),
                device_uuid: OTHER_SEAT.to_owned(),
                chain_depth: 1,
                not_before_unix: now - 60,
                not_after_unix: now + 86_400,
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                ..Default::default()
            })
            .unwrap();
        *self.membership.write().unwrap() = AuthorizedSet::from_snapshot(
            &self.root.sign_snapshot(2, &[other], &[]).unwrap(),
            &self.root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
    }

    fn line() -> Arc<SandboxLine> {
        Arc::new(SandboxLine::new())
    }

    fn withdrawal(&self) -> CancellationToken {
        self.shutdown.child_token()
    }

    fn inputs(
        &self,
        line: &Arc<SandboxLine>,
        sheet: &str,
        withdraw: CancellationToken,
    ) -> AskInputs {
        self.inputs_axis(line, sheet, withdraw, AgentApproval::Prompt)
    }

    fn inputs_axis(
        &self,
        line: &Arc<SandboxLine>,
        sheet: &str,
        withdraw: CancellationToken,
        axis: AgentApproval,
    ) -> AskInputs {
        self.inputs_from(
            line,
            SheetSource::Fixed(SheetText::new(sheet).unwrap()),
            withdraw,
            axis,
        )
    }

    fn inputs_from(
        &self,
        line: &Arc<SandboxLine>,
        sheet: SheetSource,
        withdraw: CancellationToken,
        axis: AgentApproval,
    ) -> AskInputs {
        AskInputs::new(
            self.approvals.clone(),
            line.clone(),
            axis,
            sheet,
            withdraw,
            ForwardedRequest {
                key_blob: KEY_BLOB.to_vec(),
                data: Zeroizing::new(TBS.to_vec()),
                flags: 0,
            },
        )
    }

    /// One sign through the entry the door will call, as sandbox `sandbox`.
    async fn sign(&self, sandbox: SandboxId, inputs: AskInputs) -> SigningDecision {
        let audit: Arc<dyn proxenos_audit::AuditLog> = self.audit.clone();
        signing_verdict_asking(
            &self.plane,
            &audit,
            &self.work,
            SigningRequest {
                key_fp: KEY_FP,
                requester: Requester::SelfSeat,
                kind: SignKind::Userauth {
                    user: "git",
                    dest_hostkey_fp: Some(HOST_FP),
                },
                now: now_s(),
                set: None,
                presenting_endpoint_id: String::new(),
                budget: None,
                denial_request: None,
                sandbox: Some(sandbox),
            },
            inputs,
        )
        .await
    }

    /// [`Self::sign`] as a task, the way the door's connections run.
    fn spawn(
        self: &Arc<Self>,
        sandbox: SandboxId,
        inputs: AskInputs,
    ) -> tokio::task::JoinHandle<SigningDecision> {
        let rig = self.clone();
        tokio::spawn(async move { rig.sign(sandbox, inputs).await })
    }

    /// Every `grant.*` row, in append order, with the sandbox it names.
    fn rows(&self) -> Vec<(Option<SandboxId>, Row)> {
        use prost::Message as _;
        self.audit
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| {
                let row = match event.kind.as_str() {
                    "grant.allowed" => Row::Allowed(
                        audit_proto::GrantAllowedPayload::decode(event.payload.as_slice()).unwrap(),
                    ),
                    "grant.denied" => Row::Denied(
                        audit_proto::GrantDeniedPayload::decode(event.payload.as_slice()).unwrap(),
                    ),
                    _ => return None,
                };
                Some((event.actor_sandbox, row))
            })
            .collect()
    }

    /// The one row `sandbox`'s ask wrote.
    fn row(&self, sandbox: SandboxId) -> Row {
        let rows: Vec<Row> = self
            .rows()
            .into_iter()
            .filter(|(s, _)| *s == Some(sandbox))
            .map(|(_, row)| row)
            .collect();
        let [row] = rows.as_slice() else {
            panic!("expected one grant row for {sandbox}, got {rows:?}");
        };
        row.clone()
    }

    // ---- the puppet ----

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn lines(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.file(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The helpers started so far, in start order (their pids).
    fn started(&self) -> Vec<String> {
        self.lines("started")
    }

    /// The sheets shown so far, in order.
    fn sheets(&self) -> Vec<String> {
        self.lines("sheets")
    }

    /// Make every helper wait before `ready` until [`Self::go`].
    fn hold_ready(&self) {
        std::fs::write(self.file("hold-ready"), "").unwrap();
    }

    fn go(&self, pid: &str) {
        std::fs::write(self.file(&format!("go.{pid}")), "").unwrap();
    }

    /// What every helper answers instead of `ready`.
    fn ready_line(&self, line: &str) {
        std::fs::write(self.file("ready-line"), line).unwrap();
    }

    /// Every helper writes `ready` and this answer in ONE write, then waits
    /// with its stdin open: the runner's reader holds the answer before the
    /// sheet begins, so the sheet's first poll finds it ready.
    fn answer_early(&self, line: &str) {
        std::fs::write(self.file("answer-early"), line).unwrap();
    }

    /// Every helper dies (SIGKILL) right after its version line.
    fn crash_before_ready(&self) {
        std::fs::write(self.file("crash-before-ready"), "").unwrap();
    }

    /// Poll `done` until it holds, or panic at [`WAIT`] naming the wait, the
    /// time it ran and what the ask had done by then.
    async fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        // Wall clock: `Instant` here is tokio's, and the panic reports real time.
        let start = std::time::Instant::now();
        loop {
            // Checked before the deadline: a step landing at the deadline counts.
            if done() {
                return;
            }
            let waited = start.elapsed();
            if waited >= WAIT {
                let rows: Vec<String> = self
                    .rows()
                    .into_iter()
                    .map(|(sandbox, row)| match row {
                        Row::Allowed(r) => format!("{sandbox:?}: allowed {}", r.grant_id),
                        Row::Denied(r) => format!(
                            "{sandbox:?}: denied {} (approved {:?}, counted {:?}, factor {:?}, \
                             waited {} ms)",
                            r.reason,
                            r.approved,
                            r.counted,
                            r.factor_kind,
                            r.approval_wait_ms
                                .map_or("-".to_owned(), |ms| ms.to_string())
                        ),
                    })
                    .collect();
                panic!(
                    "timed out waiting for {what} after {:.2} s (deadline {} s); helpers \
                     started: {:?}; grant rows so far: {rows:?}",
                    waited.as_secs_f64(),
                    WAIT.as_secs(),
                    self.started()
                );
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Wait for the `n`-th helper to start; its pid.
    async fn nth_started(&self, n: usize) -> String {
        self.until(&format!("helper {n} to start"), || {
            self.started().len() >= n
        })
        .await;
        self.started()[n - 1].clone()
    }

    /// Wait for helper `pid`'s request (it is showing its sheet).
    async fn request(&self, pid: &str) -> Vec<u8> {
        let path = self.file(&format!("req.{pid}"));
        self.until(&format!("a request from helper {pid}"), || path.exists())
            .await;
        crate::approval::decode_lower_hex(&std::fs::read_to_string(&path).unwrap()).unwrap()
    }

    fn answer(&self, pid: &str, line: &str) {
        let tmp = self.file(&format!(".answer.{pid}"));
        std::fs::write(&tmp, format!("{line}\n")).unwrap();
        std::fs::rename(tmp, self.file(&format!("answer.{pid}"))).unwrap();
    }

    fn signature_over(&self, bytes: &[u8]) -> String {
        let signature: Signature = self.key.sign(bytes);
        encode_lower_hex(&signature.to_bytes())
    }

    /// A human's touch: sign exactly what helper `pid` was asked.
    async fn approve(&self, pid: &str) {
        let request = self.request(pid).await;
        self.answer(pid, &format!("ok {}", self.signature_over(&request)));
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
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }
}

/// The factor that answers `ready` in this build: the preferred kind, else
/// Touch ID (native first).
const ANSWERING: FactorKind = match RIG_PREFER {
    Some(kind) => kind,
    None => FactorKind::MacosSecureEnclave,
};

/// The YubiKey factor's key (P7-19), distinct from Touch ID's, so a row's
/// fingerprint and the verify say which factor answered.
fn token_key() -> SigningKey {
    let mut scalar = [0u8; 32];
    scalar[0] = 0x21;
    scalar[31] = 0x0b;
    SigningKey::from_slice(&scalar).unwrap()
}

/// Enroll gortyn/7.0's recorded 5.8.0 token with its attested key SPLICED to
/// `key`'s: a format-2 file the read accepts (nothing verifies the leaf's
/// signature, `docs/future/0242` — the enrollment tables' own technique) whose
/// public key is one the rig can sign with.
fn enroll_token_key(factors: &Path, key: &SigningKey) {
    use crate::approval::enrollment::tests::{splice_hex, token_580, v2_name, v2_value};
    let mut token = token_580();
    let key_hex = encode_lower_hex(key.verifying_key().to_sec1_point(false).as_bytes());
    token.leaf_hex = splice_hex(&token.leaf_hex, &token.key_hex, &key_hex);
    token.key_hex = key_hex;
    let path = factors.join(v2_name(token.serial, "9c"));
    std::fs::write(&path, v2_value(&token).to_string()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

fn puppet(dir: &Path) -> String {
    format!(
        r#"#!/bin/sh
D='{dir}'
P="$PROXENOS_APPROVAL_PARENT_PID"; T=$(( $(date +%s) + ${{PUPPET_DEADLINE:-600}} )); n=0
gone() {{ n=$((n + 1)); [ $((n % 25)) -eq 0 ] || return 1; [ $(ps -o ppid= -p $$) -ne "$P" ] || [ $(date +%s) -ge $T ]; }}
echo $$ >> "$D/started"
echo proxenos-approval/1
[ -f "$D/crash-before-ready" ] && kill -9 $$
while [ -f "$D/hold-ready" ] && [ ! -f "$D/go.$$" ]; do gone && exit 0; sleep 0.02; done
if [ -f "$D/answer-early" ]; then printf 'ready\n%s\n' "$(cat "$D/answer-early")"; exec sleep 30; fi
if [ -f "$D/ready-line" ]; then line=$(cat "$D/ready-line"); else line=ready; fi
f="$D/ready-line.$(basename "$2")"; [ -f "$f" ] && line=$(cat "$f")
echo "$line"
[ "$line" = ready ] || exit 0
IFS= read -r req || exit 0
IFS= read -r sheet || exit 0
printf '%s\n' "$sheet" >> "$D/sheets"
printf '%s' "$req" > "$D/.req.$$"
mv "$D/.req.$$" "$D/req.$$"
while [ ! -f "$D/answer.$$" ]; do [ -d "$D" ] || exit 0; gone && exit 0; sleep 0.02; done
cat "$D/answer.$$"
if [ -f "$D/hold-after-answer" ]; then exec sleep 30; fi
"#,
        dir = dir.display()
    )
}

// t13/161's table fixes its own puppet, so it runs once.
one_factor_only! {
    /// Spawns `helper` the way the runner does, but under a stand-in parent
    /// shell (`PROXENOS_APPROVAL_PARENT_PID` = the stand-in's pid), waits until
    /// a file named `marker…` shows it is at its wait, then SIGKILLs the
    /// stand-in (a test killed outright) or, with `kill_parent` false, leaves
    /// it alive with a 1 s deadline. The puppet and its `sleep`s inherit the
    /// stand-in's stdout pipe, so EOF there within `bound` means none of them
    /// is left: no pid probe, and no reliance on whatever reaps orphans on the
    /// box. (`agent/approval_tests.rs` keeps its own copy, as it keeps its own
    /// puppet.)
    fn puppet_gone_within(
        helper: &Path,
        dir: &Path,
        marker: &str,
        kill_parent: bool,
        bound: Duration,
    ) -> bool {
        use std::io::Read as _;
        let mut parent = std::process::Command::new("/bin/sh")
            .args(["-c", r#"PROXENOS_APPROVAL_PARENT_PID=$$ "$0" sign f < "$1" & wait"#])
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
                std::thread::sleep(Duration::from_millis(20));
            }
            seen
        });
        if kill_parent {
            parent.kill().unwrap();
        }
        let gone = waiting && rx.recv_timeout(bound).is_ok();
        let _ = parent.kill();
        let _ = parent.wait();
        assert!(waiting, "the puppet never reached its wait (no `{marker}…`)");
        gone
    }

    /// t13/161: the puppet exits within 5 s of its test process's death, and
    /// with the process alive once its deadline passes, from each of its two
    /// waits: `hold` (held before `ready`, its pid in `started`) and `answer`
    /// (its request published as `req.<pid>`).
    #[test]
    fn a_puppet_exits_when_its_test_process_dies_or_its_deadline_passes() {
        for (label, hold, kill_parent) in [
            ("hold/parent-killed", true, true),
            ("hold/deadline", true, false),
            ("answer/parent-killed", false, true),
            ("answer/deadline", false, false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let helper = dir.path().join("puppet");
            std::fs::write(&helper, puppet(dir.path())).unwrap();
            std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
            std::fs::write(dir.path().join("in"), "req\nsheet\n").unwrap();
            if hold {
                std::fs::write(dir.path().join("hold-ready"), "").unwrap();
            }
            let marker = if hold { "started" } else { "req." };
            let gone = puppet_gone_within(
                &helper,
                dir.path(),
                marker,
                kill_parent,
                Duration::from_secs(5),
            );
            assert!(gone, "{label}: the puppet was still running after 5 s");
        }
    }
}

fn sandbox(n: u8) -> SandboxId {
    SandboxId(uuid::Uuid::from_bytes([n; 16]))
}

// ============================================================================
// P6-20 — the backoff schedule (H2), pure
// ============================================================================

/// `timeout × 2^(k−1)`, capped at 16 × the timeout, for every timeout in the
/// set — the schedule behind "10 sheets in the first unattended hour, then
/// about 7 an hour" at 30 s (decision 5).
#[test]
fn the_backoff_doubles_from_the_timeout_and_caps_at_sixteen_times_it() {
    for timeout in crate::approval::TIMEOUT_SECS_SET {
        let got: Vec<u32> = (1..=8).map(|k| backoff_secs(timeout, k)).collect();
        let want: Vec<u32> = [1, 2, 4, 8, 16, 16, 16, 16]
            .iter()
            .map(|m| m * timeout)
            .collect();
        assert_eq!(got, want, "timeout {timeout}");
    }
    // Decision 5's arithmetic at the default: 30 s sheets, each ending
    // without an approval, then the line closed for the backoff.
    let (mut clock, mut sheets, mut k) = (0u32, 0u32, 0u32);
    while clock < 3600 {
        sheets += 1;
        clock += 30;
        k += 1;
        clock += backoff_secs(30, k);
    }
    assert_eq!(sheets, 10, "the first unattended hour admits 10 sheets");
}

/// The production constructor: ONE real second per unit — never scaled by a
/// flag, a variable or a parameter (the arbiter's condition on call I) — the
/// effective timeout from `[approval]`, and the factors under the state dir.
#[test]
fn the_production_approvals_run_on_real_seconds() {
    let settings = crate::approval::Settings {
        timeout_secs: 60,
        prefer_factor: None,
    };
    let approvals = Approvals::new(
        &settings,
        crate::approval::Helpers::default(),
        Path::new("/state"),
        501,
    );
    assert_eq!(approvals.timeout(), Duration::from_secs(60));
    assert_eq!(approvals.timeout_secs, 60);
    assert_eq!(approvals.factors_dir, Path::new("/state/approval/factors"));
    assert_eq!(approvals.sheet.available_permits(), 1, "one sheet");
}

/// The streak's state machine against an independent oracle: `k` is the
/// number of ADVANCE steps since the last RESET, whatever KEEP steps
/// interleave (a queued exit, a standing allow).
#[test]
fn the_streak_counts_the_advances_since_the_last_reset() {
    use proptest::prelude::*;
    let step = prop_oneof![
        Just(StreakStep::Advance),
        Just(StreakStep::Reset),
        Just(StreakStep::Keep),
    ];
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: 512,
        ..ProptestConfig::default()
    });
    runner
        .run(&proptest::collection::vec(step, 0..64), |steps| {
            let k = steps.iter().fold(0, |k, s| next_streak(k, *s));
            let oracle = steps
                .iter()
                .rev()
                .take_while(|s| **s != StreakStep::Reset)
                .filter(|s| **s == StreakStep::Advance)
                .count() as u32;
            prop_assert_eq!(k, oracle);
            Ok(())
        })
        .unwrap();
}

// ============================================================================
// P6-20 — the order (H1): the line, the one sheet, standing never queues
// ============================================================================

/// Standing signs never touch the permit: while a sheet is up, a standing
/// record's sign answers at once (decision 5, "only asks queue").
#[tokio::test]
async fn a_standing_sign_never_waits_behind_an_open_sheet() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let (a, line_a) = (sandbox(1), Rig::line());
    let held = rig.spawn(a, rig.inputs(&line_a, "A1", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await; // A1's sheet is up.

    rig.install(&[allowance("allow"), standing("standing")]);
    let b = sandbox(2);
    let decision = tokio::time::timeout(
        Duration::from_secs(5),
        rig.sign(b, rig.inputs(&Rig::line(), "B1", rig.withdrawal())),
    )
    .await
    .expect("a standing sign does not wait for the sheet");
    assert_eq!(decision.verdict, SigningVerdict::Sign);
    assert_eq!(decision.grant_id.as_deref(), Some("standing"));
    assert_eq!(rig.started().len(), 1, "no helper for a standing sign");

    rig.approve(&pid).await;
    assert_eq!(held.await.unwrap().verdict, SigningVerdict::Sign);
}

/// Two asks from one sandbox are served FIFO, one sheet at a time.
#[tokio::test]
async fn one_sandboxs_asks_are_served_in_order() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let (a, line) = (sandbox(1), Rig::line());
    let first = rig.spawn(a, rig.inputs(&line, "A1", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    let second = rig.spawn(a, rig.inputs(&line, "A2", rig.withdrawal()));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.started().len(), 1, "A2 waits in A's line");
    rig.approve(&pid).await;
    let pid2 = rig.nth_started(2).await;
    rig.approve(&pid2).await;
    assert_eq!(first.await.unwrap().verdict, SigningVerdict::Sign);
    assert_eq!(second.await.unwrap().verdict, SigningVerdict::Sign);
    assert_eq!(rig.sheets(), ["A1", "A2"]);
}

/// H1: a sandbox holding 32 asks yields the next sheet to another sandbox's
/// ONE eligible ask — only the head of each sandbox's line waits for the
/// daemon-wide permit, so that line is round-robin across sandboxes. The
/// first sheet is APPROVED, so no backoff can hide a broken line.
#[tokio::test]
async fn a_sandbox_holding_32_asks_yields_the_next_sheet_to_another_sandbox() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let (a, line_a) = (sandbox(1), Rig::line());
    let withdraw_a = rig.withdrawal();
    let first = rig.spawn(a, rig.inputs(&line_a, "A1", withdraw_a.child_token()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    let rest: Vec<_> = (2..=32)
        .map(|n| {
            rig.spawn(
                a,
                rig.inputs(&line_a, &format!("A{n}"), withdraw_a.child_token()),
            )
        })
        .collect();
    // Every one of A's asks is queued before B's arrives.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (b, line_b) = (sandbox(2), Rig::line());
    let other = rig.spawn(b, rig.inputs(&line_b, "B1", rig.withdrawal()));
    // B1 reaches the daemon-wide wait: a time margin, never a probe of the
    // line itself — a splice that removes the line must fail the ORDER below.
    tokio::time::sleep(Duration::from_millis(300)).await;

    rig.approve(&pid).await;
    assert_eq!(first.await.unwrap().verdict, SigningVerdict::Sign);
    let pid_b = rig.nth_started(2).await;
    rig.request(&pid_b).await;
    assert_eq!(rig.sheets(), ["A1", "B1"], "B's one ask is next, not A2");
    rig.approve(&pid_b).await;
    assert_eq!(other.await.unwrap().verdict, SigningVerdict::Sign);
    withdraw_a.cancel();
    for ask in rest {
        assert_eq!(
            ask.await.unwrap().verdict,
            SigningVerdict::Refuse {
                reason: DenyReason::ApprovalWithdrawn
            }
        );
    }
}

/// An ask whose enqueue deadline passes while it waits still times out,
/// with no sheet and nothing spent.
#[tokio::test]
async fn an_ask_whose_deadline_passes_in_the_queue_times_out_without_a_sheet() {
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(40),
        Helper::Puppet,
    );
    rig.install(&[allowance("allow").uses(3)]);
    let permit = rig.approvals.hold_sheet().await;
    let a = sandbox(1);
    let decision = rig
        .sign(a, rig.inputs(&Rig::line(), "A1", rig.withdrawal()))
        .await;
    drop(permit);
    assert_eq!(
        decision.verdict,
        SigningVerdict::Refuse {
            reason: DenyReason::ApprovalTimeout
        }
    );
    assert!(rig.started().is_empty(), "no helper, no sheet");
    assert_eq!(rig.ledger.uses("allow"), 0, "nothing spent");
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.counted, Some(false));
    assert_eq!(row.approval_backoff_secs, None, "no backoff was in force");
    assert_eq!(row.approval_timeout_secs, Some(15));
    assert!(row.approval_wait_ms.is_some());
}

/// One sheet daemon-wide: a second sandbox's ask starts no helper while the
/// first sheet is up.
#[tokio::test]
async fn one_sheet_at_a_time_daemon_wide() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let first = rig.spawn(sandbox(1), rig.inputs(&Rig::line(), "A1", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    let line_b = Rig::line();
    let second = rig.spawn(sandbox(2), rig.inputs(&line_b, "B1", rig.withdrawal()));
    rig.until("B1 at the head of B's line", || line_b.held())
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.started().len(), 1, "B1 waits for the one permit");
    rig.approve(&pid).await;
    let pid_b = rig.nth_started(2).await;
    rig.approve(&pid_b).await;
    assert_eq!(first.await.unwrap().verdict, SigningVerdict::Sign);
    assert_eq!(second.await.unwrap().verdict, SigningVerdict::Sign);
}

/// SC-Q02: helper destruction precedes release of BOTH permits. The observer
/// is dropped after the child field itself, and records the permits without
/// awaiting. A puppet that answers stays alive until the runner drops it.
/// Splice: deferring PendingAsk's drop past its answer turns this red, even
/// though the earlier eventual-kill and one-sheet tests still passed.
#[tokio::test]
async fn the_helper_drops_while_the_sheet_and_line_permits_are_held() {
    for ending in ["declined", "failed", "timeout", "withdrawn", "approved"] {
        let rig = Rig::with(
            EnforcePosture::On,
            30,
            Duration::from_millis(100),
            Helper::Puppet,
        );
        rig.install(&[allowance("allow").uses(3)]);
        std::fs::write(rig.file("hold-after-answer"), "").unwrap();
        let line = Rig::line();
        let observed = Arc::new(Mutex::new(Vec::new()));
        let token = rig.withdrawal();
        let inputs = rig.inputs(&line, "A", token.clone()).on_helper_drop({
            let (observed, approvals, line) =
                (observed.clone(), rig.approvals.clone(), line.clone());
            move || {
                observed
                    .lock()
                    .unwrap()
                    .push((approvals.sheet.available_permits(), line.held()));
            }
        });
        let ask = rig.spawn(sandbox(1), inputs);
        let pid = rig.nth_started(1).await;
        rig.request(&pid).await;
        let reason = match ending {
            "declined" => {
                rig.answer(&pid, "declined");
                Some(DenyReason::ApprovalDeclined)
            }
            "failed" => {
                rig.answer(&pid, "failed not_matched");
                Some(DenyReason::ApprovalFailed)
            }
            "timeout" => Some(DenyReason::ApprovalTimeout),
            "withdrawn" => {
                token.cancel();
                Some(DenyReason::ApprovalWithdrawn)
            }
            "approved" => {
                rig.approve(&pid).await;
                None
            }
            _ => unreachable!(),
        };
        let decision = ask.await.unwrap();
        assert_eq!(
            *observed.lock().unwrap(),
            [(0, true)],
            "{ending}: the child must drop once, while both permits are held"
        );
        assert_eq!(rig.approvals.sheet.available_permits(), 1, "{ending}");
        assert!(!line.held(), "{ending}");
        if let Some(reason) = reason {
            assert_eq!(denied(&decision), reason, "{ending}");
        } else {
            assert_eq!(decision.verdict, SigningVerdict::Sign, "{ending}");
        }
        assert!(rig.gone(&pid).await, "{ending}: the helper is killed");
    }
}

/// Q1: the permit stays FIFO across a cancelled waiter. X holds the sheet; A,
/// B and C (three sandboxes) queue in that order; B is withdrawn; X, then A,
/// then C are served.
#[tokio::test]
async fn a_withdrawn_waiter_leaves_the_queue_in_order() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let x = rig.spawn(sandbox(9), rig.inputs(&Rig::line(), "X", rig.withdrawal()));
    let pid_x = rig.nth_started(1).await;
    rig.request(&pid_x).await;
    let mut asks = Vec::new();
    let mut tokens = Vec::new();
    for (n, name) in [(1, "A"), (2, "B"), (3, "C")] {
        let line = Rig::line();
        let token = rig.withdrawal();
        asks.push(rig.spawn(sandbox(n), rig.inputs(&line, name, token.clone())));
        rig.until("the ask at its line's head", || line.held())
            .await;
        tokens.push(token);
    }
    tokens[1].cancel();
    let b = asks.remove(1).await.unwrap();
    assert_eq!(
        b.verdict,
        SigningVerdict::Refuse {
            reason: DenyReason::ApprovalWithdrawn
        }
    );
    rig.approve(&pid_x).await;
    let pid_a = rig.nth_started(2).await;
    rig.approve(&pid_a).await;
    let pid_c = rig.nth_started(3).await;
    rig.approve(&pid_c).await;
    assert_eq!(x.await.unwrap().verdict, SigningVerdict::Sign);
    for ask in asks {
        assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    }
    assert_eq!(rig.sheets(), ["X", "A", "C"]);
}

// ============================================================================
// P6-20 — the backoff (H2, Q01, Q02, Q10)
// ============================================================================

fn denied(decision: &SigningDecision) -> DenyReason {
    match decision.verdict {
        SigningVerdict::Refuse { reason } => reason,
        SigningVerdict::Sign => panic!("expected a refusal, got {decision:?}"),
    }
}

/// Q10: a loop on an EXHAUSTED allowance backs off. Readiness starts a helper
/// before the spend reveals the exhaustion, so without the streak each ask
/// would start one process with nothing spent and nothing slowing it.
#[tokio::test]
async fn an_exhausted_allowance_loop_backs_off() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(1)]);
    rig.ledger.exhaust("allow", 1);
    let (a, line) = (sandbox(1), Rig::line());
    for k in 1..=3 {
        let decision = rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
        assert_eq!(denied(&decision), DenyReason::BudgetExhausted);
        assert_eq!(
            line.streak(),
            (k, Some(backoff_secs(30, k))),
            "k = {k}: closed for timeout × 2^(k−1)"
        );
        // The state once that backoff has elapsed, without the wall-clock
        // wait (the wait itself is the closed-line timeout test's).
        line.preload(k);
    }
    assert_eq!(
        rig.started().len(),
        3,
        "each exhausted ask started a helper: readiness comes before the spend"
    );
    assert!(rig.sheets().is_empty(), "exhausted: no sheet");
}

/// Q10: a loop with the helper MISSING backs off, and spends nothing.
#[tokio::test]
async fn a_missing_helper_loop_backs_off_and_spends_nothing() {
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(200),
        Helper::Missing,
    );
    rig.install(&[allowance("allow").uses(5)]);
    let (a, line) = (sandbox(1), Rig::line());
    for k in 1..=3 {
        let decision = rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
        assert_eq!(denied(&decision), DenyReason::ApprovalFailed);
        let Row::Denied(row) = rig.rows().last().unwrap().1.clone() else {
            panic!()
        };
        assert_eq!(row.factor_failure.as_deref(), Some("helper_unavailable"));
        assert_eq!(
            row.counted,
            Some(false),
            "a fault before readiness spends nothing"
        );
        assert_eq!(row.factor_kind, "", "it never read `ready`");
        assert_eq!(line.streak(), (k, Some(backoff_secs(15, k))));
        // The state once that backoff has elapsed, without the wait.
        line.preload(k);
    }
    assert_eq!(rig.ledger.uses("allow"), 0);
}

/// Q02: an UNLIMITED allowance's unanswered asks back off on the same
/// schedule — the streak counts asks, not spends.
#[tokio::test]
async fn an_unlimited_allowances_declined_asks_back_off() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A1", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    rig.answer(&pid, "declined");
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalDeclined);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.counted, Some(false), "unlimited: never counted");
    assert_eq!(line.streak(), (1, Some(30)));
}

/// Q10: a loop of QUEUED withdrawals never backs off — they never held the
/// permit — and neither does a queued timeout.
#[tokio::test]
async fn queued_exits_never_back_off() {
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(20),
        Helper::Puppet,
    );
    rig.install(&[allowance("allow").uses(3)]);
    let permit = rig.approvals.hold_sheet().await;
    let (a, line) = (sandbox(1), Rig::line());
    for _ in 0..5 {
        let token = rig.withdrawal();
        let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
        rig.until("the ask at its line's head", || line.held())
            .await;
        token.cancel();
        assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalWithdrawn);
    }
    let decision = rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
    assert_eq!(denied(&decision), DenyReason::ApprovalTimeout);
    drop(permit);
    assert_eq!(
        line.streak(),
        (0, None),
        "no queued exit advances the streak"
    );
    assert!(rig.started().is_empty());
    assert_eq!(rig.ledger.uses("allow"), 0);
}

/// H2: an ask that times out in a CLOSED line records the backoff in force,
/// spends nothing, and does not advance the streak.
#[tokio::test]
async fn a_queued_timeout_in_a_closed_line_records_the_backoff() {
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(100),
        Helper::Missing,
    );
    rig.install(&[allowance("allow").uses(3)]);
    let (a, line) = (sandbox(1), Rig::line());
    // Two faults, the first backoff elapsed between them: k = 2, the line
    // closed for 30 "seconds" (3 s at this scale).
    rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
    line.preload(1);
    rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
    assert_eq!(line.streak(), (2, Some(30)));
    // A 15-second ask cannot outlast a 30-second backoff: it waits in the
    // closed line and times out there.
    let decision = rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
    assert_eq!(denied(&decision), DenyReason::ApprovalTimeout);
    let Row::Denied(row) = rig.rows().last().unwrap().1.clone() else {
        panic!()
    };
    assert_eq!(row.approval_backoff_secs, Some(30));
    assert_eq!(row.counted, Some(false));
    assert_eq!(line.streak().0, 2, "a queued timeout does not count");
}

/// H2: any approval resets the streak.
#[tokio::test]
async fn an_approval_resets_the_streak() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let (a, line) = (sandbox(1), Rig::line());
    for n in 1..=2 {
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        let pid = rig.nth_started(n).await;
        rig.request(&pid).await;
        rig.answer(&pid, "declined");
        ask.await.unwrap();
        let k = u32::try_from(n).unwrap();
        assert_eq!(line.streak().0, k);
        // The state once that backoff has elapsed, without the wait.
        line.preload(k);
    }
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(3).await;
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    assert_eq!(line.streak(), (0, None));
}

/// H2: one sandbox's backoff never delays another's ask.
#[tokio::test]
async fn one_sandboxs_backoff_never_delays_anothers_ask() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let (a, line_a) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line_a, "A1", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    rig.answer(&pid, "declined");
    ask.await.unwrap();
    assert_eq!(
        line_a.streak(),
        (1, Some(30)),
        "A's line is closed for 30 (6 s at this scale)"
    );
    let b = sandbox(2);
    let ask = rig.spawn(b, rig.inputs(&Rig::line(), "B1", rig.withdrawal()));
    let pid = tokio::time::timeout(Duration::from_secs(3), rig.nth_started(2))
        .await
        .expect("B's ask reaches its sheet while A's line is closed");
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
}

/// Q01: a ledger error at the spend is `ledger_unavailable`, naming the
/// allowance with `counted` ABSENT (possibly spent), no sheet, and the
/// streak advanced (fail-closed: a failing ledger must not loop unthrottled).
#[tokio::test]
async fn a_ledger_error_at_the_spend_names_the_grant_and_advances_the_streak() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    rig.ledger.fail("allow");
    let (a, line) = (sandbox(1), Rig::line());
    let decision = rig.sign(a, rig.inputs(&line, "A1", rig.withdrawal())).await;
    assert_eq!(denied(&decision), DenyReason::LedgerUnavailable);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.grant_id, "allow");
    assert_eq!(row.counted, None, "no claim about a spend");
    assert_eq!(row.factor_kind, ANSWERING.as_str(), "readiness was reached");
    assert_eq!(row.approved, None);
    assert!(rig.sheets().is_empty(), "no sheet");
    assert_eq!(line.streak().0, 1);
}

// ============================================================================
// P6-20 — the row table, over finite AND unlimited allowances (6.1's
// deferred table: `counted`, `approved` and the factor fields on both sides
// of the `ready` read)
// ============================================================================

/// What one row of the table expects.
struct Expect {
    reason: Option<DenyReason>,
    counted_finite: Option<bool>,
    counted_unlimited: Option<bool>,
    factor: bool,
    failure: Option<&'static str>,
    grant_id: bool,
    streak: u32,
}

#[derive(Clone, Copy)]
enum Behaviour {
    /// Before `ready`: this line instead.
    NotReady(&'static str),
    /// A crash before `ready`.
    CrashBeforeReady,
    /// After the request, this answer line.
    Answer(&'static str),
    /// A valid signature over the request.
    Approve,
    /// A signature over other bytes.
    ApproveOther,
    /// No answer until the deadline.
    Silence,
}

#[tokio::test]
async fn the_row_table_over_finite_and_unlimited_allowances() {
    use Behaviour::*;
    let failed = |kind| Expect {
        reason: Some(DenyReason::ApprovalFailed),
        counted_finite: Some(true),
        counted_unlimited: Some(false),
        factor: true,
        failure: Some(kind),
        grant_id: true,
        streak: 1,
    };
    let before = |kind| Expect {
        reason: Some(DenyReason::ApprovalFailed),
        counted_finite: Some(false),
        counted_unlimited: Some(false),
        factor: false,
        failure: Some(kind),
        grant_id: false,
        streak: 1,
    };
    let mut table: Vec<(&str, Behaviour, Expect)> = vec![
        (
            "approved",
            Approve,
            Expect {
                reason: None,
                counted_finite: Some(true),
                counted_unlimited: Some(false),
                factor: true,
                failure: None,
                grant_id: true,
                streak: 0,
            },
        ),
        (
            "a signature over other bytes",
            ApproveOther,
            failed("signature_invalid"),
        ),
        (
            "declined",
            Answer("declined"),
            Expect {
                reason: Some(DenyReason::ApprovalDeclined),
                failure: None,
                ..failed("")
            },
        ),
        (
            "garbage after ready",
            Answer("maybe"),
            failed("helper_unavailable"),
        ),
        (
            "crash before ready",
            CrashBeforeReady,
            before("helper_unavailable"),
        ),
        (
            "silence past the deadline",
            Silence,
            Expect {
                reason: Some(DenyReason::ApprovalTimeout),
                failure: None,
                ..failed("")
            },
        ),
    ];
    for failure in proxenos_grants::approval::FACTOR_FAILURES
        .iter()
        .filter(|f| f.helper_may_report())
    {
        let line: &'static str = Box::leak(format!("failed {}", failure.as_str()).into_boxed_str());
        table.push((
            "failed before ready",
            NotReady(line),
            before(failure.as_str()),
        ));
        table.push(("failed after ready", Answer(line), failed(failure.as_str())));
    }
    for (what, behaviour, expect) in table {
        for finite in [true, false] {
            // An 800 ms rig second — the ceiling `Rig::build` allows (15 x
            // 800 ms + WAIT_SLACK = WAIT) — so the ask's 12 s deadline outlasts
            // a puppet a loaded runner is slow to start: at 200 ms (a 3 s
            // deadline) a macOS runner timed the "failed before ready" row out
            // before the helper's line arrived (CI run 38862113736, 32 s).
            let rig = Rig::with(
                EnforcePosture::On,
                15,
                Duration::from_millis(800),
                Helper::Puppet,
            );
            let record = if finite {
                allowance("allow").uses(5)
            } else {
                allowance("allow")
            };
            rig.install(&[record]);
            match behaviour {
                NotReady(line) => rig.ready_line(line),
                CrashBeforeReady => rig.crash_before_ready(),
                _ => {}
            }
            let (a, line) = (sandbox(1), Rig::line());
            let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
            match behaviour {
                Answer(text) => {
                    let pid = rig.nth_started(1).await;
                    rig.request(&pid).await;
                    rig.answer(&pid, text);
                }
                Approve => {
                    let pid = rig.nth_started(1).await;
                    rig.approve(&pid).await;
                }
                ApproveOther => {
                    let pid = rig.nth_started(1).await;
                    rig.request(&pid).await;
                    rig.answer(&pid, &format!("ok {}", rig.signature_over(b"other bytes")));
                }
                NotReady(_) | CrashBeforeReady | Silence => {}
            }
            let decision = ask.await.unwrap();
            let label = format!("{what} ({}) finite={finite}", behaviour_name(behaviour));
            let counted = if finite {
                expect.counted_finite
            } else {
                expect.counted_unlimited
            };
            match (rig.row(a), expect.reason) {
                (Row::Allowed(row), None) => {
                    assert_eq!(decision.verdict, SigningVerdict::Sign, "{label}");
                    assert_eq!(Some(row.counted), counted, "{label}");
                    assert_eq!(row.grant_id, "allow", "{label}");
                    assert_eq!(row.human_in_loop, Some(true), "{label}");
                    assert_eq!(!row.factor_kind.is_empty(), expect.factor, "{label}");
                    assert!(
                        row.approval_wait_ms.is_some() && row.approval_timeout_secs == Some(15),
                        "{label}"
                    );
                }
                (Row::Denied(row), Some(reason)) => {
                    assert_eq!(
                        decision.verdict,
                        SigningVerdict::Refuse { reason },
                        "{label}"
                    );
                    assert_eq!(row.reason, reason.as_str(), "{label}");
                    assert_eq!(row.counted, counted, "{label}");
                    assert_eq!(row.approved, None, "{label}: nobody approved");
                    assert_eq!(!row.factor_kind.is_empty(), expect.factor, "{label}");
                    assert_eq!(row.factor_failure.as_deref(), expect.failure, "{label}");
                    assert_eq!(row.grant_id == "allow", expect.grant_id, "{label}");
                    assert_eq!(row.human_in_loop, Some(true), "{label}");
                    assert!(
                        row.approval_wait_ms.is_some() && row.approval_timeout_secs == Some(15),
                        "{label}"
                    );
                }
                (row, _) => panic!("{label}: unexpected {row:?}"),
            }
            assert_eq!(line.streak().0, expect.streak, "{label}");
            let uses = rig.ledger.uses("allow");
            assert_eq!(
                uses,
                u32::from(finite && expect.counted_finite == Some(true)),
                "{label}"
            );
        }
    }
}

fn behaviour_name(behaviour: Behaviour) -> &'static str {
    match behaviour {
        Behaviour::NotReady(_) => "not ready",
        Behaviour::CrashBeforeReady => "crash",
        Behaviour::Answer(_) => "answer",
        Behaviour::Approve => "approve",
        Behaviour::ApproveOther => "approve other",
        Behaviour::Silence => "silence",
    }
}

/// Each ask draws a FRESH nonce, and the challenge names the allowance the
/// spend-last call spent (P6-2's request, bound to the forwarded sign).
#[tokio::test]
async fn each_ask_draws_a_fresh_nonce_and_names_the_spent_allowance() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let mut nonces = Vec::new();
    for n in 1..=2 {
        let a = sandbox(n);
        let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
        let pid = rig.nth_started(usize::from(n)).await;
        let request = rig.request(&pid).await;
        let nonce: [u8; APPROVAL_NONCE_LEN] = request[37..69].try_into().unwrap();
        let want = ApprovalRequest::ssh_sign(
            &nonce,
            &SshSignApproval {
                key_blob: KEY_BLOB,
                data: TBS,
                flags: 0,
                grant_id: "allow",
                sandbox_id: &a.0.to_string(),
            },
        );
        assert_eq!(
            request,
            want.as_bytes(),
            "the challenge binds the spent grant and the sandbox"
        );
        nonces.push(nonce);
        rig.approve(&pid).await;
        assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    }
    assert_ne!(nonces[0], nonces[1], "a fresh nonce per ask");
}

// ============================================================================
// P6-21 — withdrawal: EOF, the door's drop, shutdown — at every stage
// ============================================================================

/// How the caller goes away in the tables: its own token (EOF, a dropped
/// door future), or the seat's shutdown (the parent of every withdrawal).
#[derive(Clone, Copy, Debug)]
enum Gone {
    Eof,
    Shutdown,
}

impl Gone {
    fn fire(self, rig: &Rig, token: &CancellationToken) {
        match self {
            Gone::Eof => token.cancel(),
            Gone::Shutdown => rig.shutdown.cancel(),
        }
    }
}

/// A caller that goes away while QUEUED — in its sandbox's line, waiting out
/// a backoff, or waiting for the sheet permit — is withdrawn at once: nothing
/// spent, no helper, `counted = false`, the streak untouched (O1, Q10).
#[tokio::test]
async fn a_withdrawal_in_any_queue_ends_the_ask_unspent() {
    for gone in [Gone::Eof, Gone::Shutdown] {
        for stage in ["the line", "the backoff", "the permit"] {
            let rig = Rig::with(
                EnforcePosture::On,
                30,
                Duration::from_millis(100),
                Helper::Puppet,
            );
            rig.install(&[allowance("allow").uses(3)]);
            let (a, line) = (sandbox(1), Rig::line());
            let mut _hold = None;
            let head_token = CancellationToken::new();
            let mut head = None;
            match stage {
                "the line" => {
                    // Another ask of A holds the line (it waits on the permit).
                    _hold = Some(rig.approvals.hold_sheet().await);
                    head = Some(rig.spawn(a, rig.inputs(&line, "head", head_token.clone())));
                    rig.until("the head", || line.held()).await;
                }
                "the backoff" => line.settle(StreakStep::Advance, &rig.approvals),
                _ => _hold = Some(rig.approvals.hold_sheet().await),
            }
            let streak = line.streak().0;
            let token = rig.withdrawal();
            let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
            tokio::time::sleep(Duration::from_millis(100)).await;
            gone.fire(&rig, &token);
            let decision = ask.await.unwrap();
            let label = format!("{gone:?} in {stage}");
            assert_eq!(denied(&decision), DenyReason::ApprovalWithdrawn, "{label}");
            let rows: Vec<_> = rig
                .rows()
                .into_iter()
                .filter(|(_, r)| matches!(r, Row::Denied(d) if d.reason == "approval_withdrawn"))
                .collect();
            let Some((_, Row::Denied(row))) = rows.last().cloned() else {
                panic!("{label}")
            };
            assert_eq!(row.counted, Some(false), "{label}");
            assert_eq!(row.factor_kind, "", "{label}");
            assert_eq!(row.grant_id, "", "{label}");
            assert!(rig.started().is_empty(), "{label}: no helper");
            assert_eq!(rig.ledger.uses("allow"), 0, "{label}");
            assert_eq!(
                line.streak().0,
                streak,
                "{label}: a queued withdrawal never counts"
            );
            head_token.cancel();
            if let Some(head) = head {
                head.await.unwrap();
            }
        }
    }
}

/// A caller that goes away at READINESS: the helper is killed, nothing was
/// spent, no factor field (it never said `ready`), and the ask held the
/// permit, so the streak advances.
#[tokio::test]
async fn a_withdrawal_at_readiness_kills_the_helper_unspent() {
    for gone in [Gone::Eof, Gone::Shutdown] {
        let rig = Rig::new(EnforcePosture::On);
        rig.install(&[allowance("allow").uses(3)]);
        rig.hold_ready();
        let (a, line) = (sandbox(1), Rig::line());
        let token = rig.withdrawal();
        let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
        let pid = rig.nth_started(1).await;
        gone.fire(&rig, &token);
        assert_eq!(
            denied(&ask.await.unwrap()),
            DenyReason::ApprovalWithdrawn,
            "{gone:?}"
        );
        assert!(rig.gone(&pid).await, "{gone:?}: the helper is killed");
        let Row::Denied(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.counted, Some(false));
        assert_eq!(row.factor_kind, "");
        assert_eq!(rig.ledger.uses("allow"), 0);
        assert_eq!(line.streak().0, 1, "{gone:?}: it held the permit");
    }
}

/// P6-20/P6-21: the enrollment reread under the permit is a cancellable
/// read, before the standing-first classification's uncancellable spend.
/// Saturate the REAL blocking pool after classification and before admission,
/// so the reread cannot finish until after the ask has written its row.
#[test]
fn an_exit_while_enrollment_is_reread_releases_the_permit_unspent() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        for gone in [Some(Gone::Eof), Some(Gone::Shutdown), None] {
            let rig = Rig::with(
                EnforcePosture::On,
                30,
                Duration::from_millis(100),
                Helper::Puppet,
            );
            rig.install(&[allowance("allow").uses(3)]);
            let held = rig.approvals.hold_sheet().await;
            let (a, line) = (sandbox(1), Rig::line());
            let token = rig.withdrawal();
            let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
            rig.until("classification completed, waiting for the sheet", || {
                line.held()
            })
            .await;

            let (entered, started) = oneshot::channel();
            let (release, blocked) = std::sync::mpsc::channel::<()>();
            // Dropping `release` also unblocks the worker on a test panic,
            // so runtime shutdown cannot hang waiting for this fixture.
            let worker = tokio::task::spawn_blocking(move || {
                entered.send(()).unwrap();
                let _ = blocked.recv();
            });
            started.await.unwrap();
            drop(held);
            // A released semaphore can reserve its permit for a waiter
            // before that task is polled. Let the woken ask run into the
            // blocked read before withdrawing; the streak assertion below
            // rejects a withdrawal caught at the queued-exit boundary.
            tokio::task::yield_now().await;
            rig.until("the ask holds the sheet for its enrollment reread", || {
                rig.approvals.sheet.available_permits() == 0
            })
            .await;
            let want = if let Some(gone) = gone {
                gone.fire(&rig, &token);
                DenyReason::ApprovalWithdrawn
            } else {
                DenyReason::ApprovalTimeout
            };
            let decision = tokio::time::timeout(Duration::from_secs(5), ask)
                .await
                .expect("the ask must finish while the blocking pool remains saturated")
                .unwrap();
            assert_eq!(denied(&decision), want);
            let Row::Denied(row) = rig.row(a) else {
                panic!()
            };
            assert_eq!(row.reason, want.as_str());
            assert_eq!(row.counted, Some(false));
            assert_eq!(row.human_in_loop, Some(true));
            assert_eq!(row.factor_kind, "");
            assert_eq!(row.grant_id, "");
            assert_eq!(row.approved, None);
            assert!(row.approval_wait_ms.is_some());
            assert_eq!(row.approval_timeout_secs, Some(30));
            assert_eq!(rig.ledger.uses("allow"), 0);
            assert!(rig.started().is_empty());
            assert_eq!(line.streak().0, 1, "an admitted non-approval advances");
            assert!(!line.held(), "the completed ask releases the line");
            assert_eq!(rig.approvals.sheet.available_permits(), 1);
            drop(release);
            worker.await.unwrap();
        }
    });
}

/// gortyn/6.4c (P6-24; the arbiter's call C): the sheet's names are read
/// under the permit, AFTER the fresh classification and BEFORE the helper,
/// with the withdrawal and then the deadline above the read. An exit while
/// they are read is an ask that held the permit and ended without an
/// approval: nothing spent (`counted = false`), no factor fields (readiness
/// never reached), no helper started, and the streak advanced (Q10). The
/// read is held open through the tables' seam, so each exit lands INSIDE it.
#[tokio::test]
async fn an_exit_while_the_sheet_is_read_spends_nothing_and_starts_no_helper() {
    for (withdraw, want) in [
        (true, DenyReason::ApprovalWithdrawn),
        (false, DenyReason::ApprovalTimeout),
    ] {
        let rig = Rig::with(
            EnforcePosture::On,
            30,
            Duration::from_millis(100),
            Helper::Puppet,
        );
        rig.install(&[allowance("allow").uses(3)]);
        let (a, line) = (sandbox(1), Rig::line());
        let (entered, release) = (
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(tokio::sync::Notify::new()),
        );
        let token = rig.withdrawal();
        let inputs = rig.inputs_from(
            &line,
            SheetSource::Held {
                text: SheetText::new("A").unwrap(),
                entered: entered.clone(),
                release,
            },
            token.clone(),
            AgentApproval::Prompt,
        );
        let ask = rig.spawn(a, inputs);
        tokio::time::timeout(Duration::from_secs(10), entered.notified())
            .await
            .expect("the ask reaches the sheet's read");
        if withdraw {
            token.cancel();
        }
        assert_eq!(denied(&ask.await.unwrap()), want);
        let Row::Denied(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.reason, want.as_str());
        assert_eq!(row.counted, Some(false), "{want:?}: nothing spent");
        assert_eq!(row.factor_kind, "", "{want:?}: readiness never reached");
        assert_eq!(row.human_in_loop, Some(true));
        assert!(rig.started().is_empty(), "{want:?}: no helper");
        assert_eq!(rig.ledger.uses("allow"), 0);
        assert_eq!(line.streak().0, 1, "{want:?}: it held the permit");
    }
}

/// P6-24 through the ask, with the door's own source: the sheet is resolved
/// from the daemon's records under the permit and names the allowance the
/// SPEND chose (Q04) — here the unlimited one, which the spend-last call takes
/// before the counted one although the counted one sorts first by id, and
/// which the ask therefore draws on rather than using one use of (X1: the
/// spend's own `counted` bit). With no sandbox row (none seeded) the sheet
/// names the sandbox by its id prefix and says the recipe is unknown; with no
/// store naming the host key, the host key itself. Splice: finishing the
/// sheet with any id but the spent one, or with a spend bit but the spent
/// one, turns this red.
#[tokio::test]
async fn the_sheet_names_the_allowance_the_spend_chose() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("a-counted").uses(3), allowance("b-unlimited")]);
    let records = rig.dir.path().join("records");
    std::fs::create_dir(&records).unwrap();
    let store = proxenos_store::Store::open(&records).await.unwrap();
    let audit: Arc<dyn proxenos_audit::AuditLog> = rig.audit.clone();
    let sources = Arc::new(crate::approval::sheet::SheetSources::new(
        proxenos_sandbox::SandboxStore::new(store.pool().clone()),
        Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
            store.pool().clone(),
            audit,
        )),
        Arc::new(proxenos_kernel::ssh::SshPinStore::new(&records)),
        Vec::new(),
    ));
    let a = sandbox(1);
    let token = rig.withdrawal();
    let inputs = rig.inputs_from(
        &Rig::line(),
        SheetSource::Records(sources),
        token,
        AgentApproval::Prompt,
    );
    let ask = rig.spawn(a, inputs);
    let pid = rig.nth_started(1).await;
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    let short = |fp: &str| {
        let digest = fp.strip_prefix("SHA256:").unwrap();
        format!("SHA256:{}…{}", &digest[..4], &digest[digest.len() - 2..])
    };
    assert_eq!(
        rig.sheets(),
        [format!(
            "sign in to a host with host key {} as \"git\" (any user permitted) for sandbox \
             01010101… (recipe unknown) with key {} — one signature; this ask draws on \
             unlimited allowance \"b-unlimited\"",
            short(HOST_FP),
            short(KEY_FP)
        )]
    );
    assert_eq!(rig.ledger.uses("a-counted"), 0, "the counted one untouched");
}

/// SC-Q05: display the binding that supplied the use, even if the live set
/// narrows, widens or omits it while the ledger is finishing. Current authority
/// still decides the post-answer recheck; display metadata never authorizes.
#[tokio::test]
async fn the_sheets_any_user_mark_belongs_to_the_spent_binding() {
    for (spent_any_user, replacement) in [(true, Some(false)), (false, Some(true)), (false, None)] {
        let rig = Rig::new(EnforcePosture::On);
        let original = Rec {
            any_user: spent_any_user,
            ..allowance("allow").uses(3)
        };
        rig.install(std::slice::from_ref(&original));
        let records = rig.dir.path().join("records");
        std::fs::create_dir(&records).unwrap();
        let store = proxenos_store::Store::open(&records).await.unwrap();
        let audit: Arc<dyn proxenos_audit::AuditLog> = rig.audit.clone();
        let sources = Arc::new(crate::approval::sheet::SheetSources::new(
            proxenos_sandbox::SandboxStore::new(store.pool().clone()),
            Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                store.pool().clone(),
                audit,
            )),
            Arc::new(proxenos_kernel::ssh::SshPinStore::new(&records)),
            Vec::new(),
        ));
        let (entered, release) = rig.ledger.hold("allow", Ok(true));
        let a = sandbox(1);
        let inputs = rig.inputs_from(
            &Rig::line(),
            SheetSource::Records(sources),
            rig.withdrawal(),
            AgentApproval::Prompt,
        );
        let ask = rig.spawn(a, inputs);
        tokio::time::timeout(Duration::from_secs(5), entered)
            .await
            .unwrap()
            .unwrap();
        match replacement {
            Some(any_user) => rig.install(&[Rec {
                any_user,
                ..original
            }]),
            None => rig.install(&[]),
        };
        release.send(()).unwrap();
        let pid = rig.nth_started(1).await;
        rig.approve(&pid).await;
        let decision = ask.await.unwrap();
        let sheets = rig.sheets();
        assert_eq!(sheets.len(), 1);
        assert_eq!(
            sheets[0].contains("(any user permitted)"),
            spent_any_user,
            "spent={spent_any_user}, replacement={replacement:?}: {}",
            sheets[0]
        );
        assert!(sheets[0].contains("as \"git\""));
        // A finite allowance: its spend took one use, and the sheet says so (X1).
        assert!(
            sheets[0].ends_with("— one signature; this ask uses one use of allowance \"allow\""),
            "{}",
            sheets[0]
        );
        assert_eq!(rig.ledger.uses("allow"), 1);
        if replacement.is_some() {
            assert_eq!(decision.verdict, SigningVerdict::Sign);
            let Row::Allowed(row) = rig.row(a) else {
                panic!("approval row")
            };
            assert!(row.counted);
            assert_eq!(row.human_in_loop, Some(true));
        } else {
            assert_eq!(denied(&decision), DenyReason::NoMatchingGrant);
            let Row::Denied(row) = rig.row(a) else {
                panic!("lapsed approval row")
            };
            assert_eq!(row.counted, Some(true));
            assert_eq!(row.approved, Some(true));
        }
    }
}

/// gortyn/6.4c (6.2's slot; the arbiter's call H): the decision the door
/// reads carries the effective timeout EXACTLY when, and exactly as, the
/// ask's grant row records it — one source, so the notice can never say what
/// the row does not. Every ask-path refusal carries it (a declined sheet, an
/// exhausted allowance and a ledger error under the permit, a queued
/// timeout); a standing sign and an axis-`deny` refusal were no ask: `None`.
#[tokio::test]
async fn the_decision_carries_the_timeout_its_row_records() {
    fn recorded(row: &Row) -> Option<u32> {
        match row {
            Row::Allowed(row) => row.approval_timeout_secs,
            Row::Denied(row) => row.approval_timeout_secs,
        }
    }
    // Under the permit: a declined sheet, an exhausted allowance, a ledger
    // error — each on a fresh rig, a multi-second timeout (slow runners).
    for case in ["declined", "exhausted", "ledger"] {
        let rig = Rig::new(EnforcePosture::On);
        rig.install(&[allowance("allow").uses(3)]);
        match case {
            "exhausted" => rig.ledger.exhaust("allow", 3),
            "ledger" => rig.ledger.fail("allow"),
            _ => {}
        }
        let a = sandbox(1);
        let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
        if case == "declined" {
            let pid = rig.nth_started(1).await;
            rig.request(&pid).await;
            rig.answer(&pid, "declined");
        }
        let decision = ask.await.unwrap();
        assert_eq!(decision.approval_timeout_secs, Some(30), "{case}");
        assert_eq!(
            recorded(&rig.row(a)),
            decision.approval_timeout_secs,
            "{case}"
        );
    }
    // Queued: the one sheet permit held elsewhere, so the ask times out in
    // the line.
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(20),
        Helper::Puppet,
    );
    rig.install(&[allowance("allow")]);
    let held = rig.approvals.hold_sheet().await;
    let a = sandbox(1);
    let decision = rig
        .sign(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()))
        .await;
    drop(held);
    assert_eq!(denied(&decision), DenyReason::ApprovalTimeout);
    assert_eq!(decision.approval_timeout_secs, Some(15));
    assert_eq!(recorded(&rig.row(a)), Some(15));
    // No ask: a standing sign, and an axis-`deny` refusal.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[standing("standing")]);
    let s = sandbox(2);
    let decision = rig
        .sign(s, rig.inputs(&Rig::line(), "S", rig.withdrawal()))
        .await;
    assert_eq!(decision.verdict, SigningVerdict::Sign);
    assert_eq!(decision.approval_timeout_secs, None);
    assert_eq!(recorded(&rig.row(s)), None);
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow")]);
    let d = sandbox(3);
    let decision = rig
        .sign(
            d,
            rig.inputs_axis(&Rig::line(), "D", rig.withdrawal(), AgentApproval::Deny),
        )
        .await;
    assert_eq!(denied(&decision), DenyReason::PromptUnavailable);
    assert_eq!(decision.approval_timeout_secs, None);
    assert_eq!(recorded(&rig.row(d)), None);
}

/// A caller that goes away MID-SHEET: the sheet is dismissed (the helper
/// killed) and the row is `approval_withdrawn` with the spend it made —
/// counted for a finite allowance, never for an unlimited one.
#[tokio::test]
async fn a_withdrawal_mid_sheet_dismisses_it_and_keeps_the_spend() {
    for gone in [Gone::Eof, Gone::Shutdown] {
        for finite in [true, false] {
            let rig = Rig::new(EnforcePosture::On);
            rig.install(&[if finite {
                allowance("allow").uses(3)
            } else {
                allowance("allow")
            }]);
            let (a, line) = (sandbox(1), Rig::line());
            let token = rig.withdrawal();
            let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
            let pid = rig.nth_started(1).await;
            rig.request(&pid).await;
            gone.fire(&rig, &token);
            let label = format!("{gone:?} finite={finite}");
            assert_eq!(
                denied(&ask.await.unwrap()),
                DenyReason::ApprovalWithdrawn,
                "{label}"
            );
            assert!(rig.gone(&pid).await, "{label}: the sheet is dismissed");
            let Row::Denied(row) = rig.row(a) else {
                panic!()
            };
            assert_eq!(row.counted, Some(finite), "{label}");
            assert_eq!(row.grant_id, "allow", "{label}");
            assert_eq!(row.factor_kind, ANSWERING.as_str(), "{label}");
            assert_eq!(rig.ledger.uses("allow"), u32::from(finite), "{label}");
        }
    }
}

/// A withdrawal DURING a successful finite spend is held until the spend
/// returns: the use stays counted, and no sheet follows (review F6, O1). The
/// spend is never inside a `select!` — the splice that puts it there loses
/// this row's `counted`.
#[tokio::test]
async fn a_withdrawal_during_a_successful_spend_keeps_it_counted_with_no_sheet() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    let (entered, release) = rig.ledger.hold("allow", Ok(true));
    let (a, line) = (sandbox(1), Rig::line());
    let token = rig.withdrawal();
    let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
    entered.await.unwrap();
    token.cancel();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = release.send(()); // ignored: an abandoned spend dropped its hold
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalWithdrawn);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(
        row.counted,
        Some(true),
        "the spend committed, and its row says so"
    );
    assert_eq!(row.grant_id, "allow");
    assert_eq!(rig.ledger.uses("allow"), 1);
    assert!(rig.sheets().is_empty(), "no sheet after a withdrawn spend");
    assert_eq!(line.streak().0, 1);
}

/// R2-Q03: a spend's OWN result is recorded first. A withdrawal noticed during
/// a spend that errs leaves `ledger_unavailable` (`counted` absent); during a
/// spend that finds the allowance exhausted, `budget_exhausted`.
#[tokio::test]
async fn a_withdrawal_during_an_erring_or_exhausted_spend_keeps_the_spends_reason() {
    for (result, reason, counted) in [
        (Err(()), DenyReason::LedgerUnavailable, None),
        (Ok(false), DenyReason::BudgetExhausted, Some(false)),
    ] {
        let rig = Rig::new(EnforcePosture::On);
        rig.install(&[allowance("allow").uses(3)]);
        let (entered, release) = rig.ledger.hold("allow", result);
        let (a, line) = (sandbox(1), Rig::line());
        let token = rig.withdrawal();
        let ask = rig.spawn(a, rig.inputs(&line, "A", token.clone()));
        entered.await.unwrap();
        token.cancel();
        let _ = release.send(());
        assert_eq!(denied(&ask.await.unwrap()), reason);
        let Row::Denied(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.counted, counted, "{reason:?}");
        assert_eq!(row.grant_id, "allow", "{reason:?}");
        assert!(rig.sheets().is_empty());
        assert_eq!(line.streak().0, 1, "{reason:?}");
    }
}

/// Review F6: a deadline that passes DURING a successful finite spend leaves
/// the use spent, with no sheet: `approval_timeout`, `counted = true`.
#[tokio::test]
async fn a_deadline_during_a_successful_spend_is_a_counted_timeout() {
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(200),
        Helper::Puppet,
    );
    rig.install(&[allowance("allow").uses(3)]);
    let (entered, release) = rig.ledger.hold("allow", Ok(true));
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    entered.await.unwrap();
    // Past the deadline (15 "seconds" = 3 s from enqueue) while the spend
    // is still in flight.
    tokio::time::sleep(Duration::from_millis(15 * 200 + 300)).await;
    let _ = release.send(()); // ignored: an abandoned spend dropped its hold
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalTimeout);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.counted, Some(true));
    assert!(rig.sheets().is_empty());
}

/// Block this (current-thread) runtime so every event that lands meanwhile
/// is ready at the SAME next poll — how a race's two orders are made
/// deterministic without a seam in the code under test.
fn hold_the_runtime(for_: Duration) {
    std::thread::sleep(for_);
}

/// Q03, both orders at each boundary of the answer line. Before it, the
/// biased order is withdrawal, then the deadline, then the answer; the line
/// itself is the point of no return, and nothing after it looks at a
/// withdrawal.
#[tokio::test]
async fn the_answer_line_is_the_point_of_no_return() {
    let a = sandbox(1);

    // A withdrawal and an answer at ONE poll: the answer is already in the
    // runner's buffer when the sheet starts (the helper wrote it with its
    // `ready`), and the withdrawal lands the instant before the sheet's
    // `select!` — the biased order alone decides, and withdrawal wins.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    rig.answer_early("declined");
    let token = rig.withdrawal();
    let inputs = rig.inputs(&Rig::line(), "A", token.clone()).on_sheet({
        let token = token.clone();
        move || token.cancel()
    });
    assert_eq!(
        denied(&rig.sign(a, inputs).await),
        DenyReason::ApprovalWithdrawn,
        "a touch that lands with a disconnect is withdrawn (fail-closed)"
    );
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.counted, Some(true), "withdrawn after its spend");

    // The same answer at that poll with no withdrawal is the answer's.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    rig.answer_early("declined");
    let inputs = rig.inputs(&Rig::line(), "A", rig.withdrawal());
    assert_eq!(
        denied(&rig.sign(a, inputs).await),
        DenyReason::ApprovalDeclined
    );

    // A withdrawal, then the touch: withdrawn.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    let token = rig.withdrawal();
    let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", token.clone()));
    let pid = rig.nth_started(1).await;
    rig.approve(&pid).await;
    token.cancel();
    hold_the_runtime(Duration::from_millis(400)); // the helper answers meanwhile
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalWithdrawn);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(
        row.counted,
        Some(true),
        "withdrawn after its spend: still counted"
    );

    // The deadline and a touch at the same poll: the deadline wins.
    let rig = Rig::with(
        EnforcePosture::On,
        15,
        Duration::from_millis(200),
        Helper::Puppet,
    );
    rig.install(&[allowance("allow").uses(3)]);
    let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.approve(&pid).await;
    hold_the_runtime(Duration::from_millis(15 * 200 + 400)); // past the deadline
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalTimeout);

    // A valid touch, THEN the caller goes: the approval stands — a later EOF
    // affects delivery only.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    let token = rig.withdrawal();
    let inputs = rig.inputs(&Rig::line(), "A", token.clone()).on_answer({
        let token = token.clone();
        move || token.cancel()
    });
    let ask = rig.spawn(a, inputs);
    let pid = rig.nth_started(1).await;
    rig.approve(&pid).await;
    let decision = ask.await.unwrap();
    assert!(
        token.is_cancelled(),
        "the withdrawal fired after the answer line"
    );
    assert_eq!(
        decision.verdict,
        SigningVerdict::Sign,
        "an approval is never rewritten"
    );
    let Row::Allowed(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.human_in_loop, Some(true));
    assert!(row.counted);

    // A signature that does not verify, THEN the caller goes: still the
    // answer's own outcome.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    let token = rig.withdrawal();
    let inputs = rig.inputs(&Rig::line(), "A", token.clone()).on_answer({
        let token = token.clone();
        move || token.cancel()
    });
    let ask = rig.spawn(a, inputs);
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    rig.answer(
        &pid,
        &format!("ok {}", rig.signature_over(b"not the request")),
    );
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalFailed);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_failure.as_deref(), Some("signature_invalid"));
}

/// The drop guard: the door holds a guard on the ask's token, so a door
/// future dropped mid-ask (sandbox teardown, a cancelled connection) reaches
/// the DETACHED verdict task, which still writes the ask's row.
#[tokio::test]
async fn a_dropped_caller_withdraws_the_detached_ask_and_its_row_lands() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    let permit = rig.approvals.hold_sheet().await;
    let (a, line) = (sandbox(1), Rig::line());
    let door = {
        let rig = rig.clone();
        let line = line.clone();
        tokio::spawn(async move {
            let token = rig.withdrawal();
            let _guard = token.clone().drop_guard();
            rig.sign(a, rig.inputs(&line, "A", token)).await
        })
    };
    rig.until("the ask queued", || line.held()).await;
    door.abort();
    assert!(door.await.unwrap_err().is_cancelled());
    rig.work.close();
    tokio::time::timeout(Duration::from_secs(5), rig.work.wait())
        .await
        .expect("the detached ask ends promptly once withdrawn");
    drop(permit);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.reason, "approval_withdrawn");
    assert_eq!(row.counted, Some(false));
}

// ============================================================================
// P6-21 — the authority after the wait (Q04, R2-Q01 to R2-Q04, R3-Q01)
// ============================================================================

/// An allowance revoked, or expired, while its ask is queued: the fresh
/// classification's own reason, nothing spent, no helper — and the streak
/// ADVANCES (it held the permit, R2-Q04).
#[tokio::test]
async fn an_allowance_revoked_or_expired_while_queued_refuses_unspent() {
    for (what, reason) in [
        ("revoked", DenyReason::NoMatchingGrant),
        ("expired", DenyReason::GrantExpired),
    ] {
        let rig = Rig::new(EnforcePosture::On);
        // Exactly 2 s from a whole second (future/0212's shape): no helper
        // starts before the queue, so the ask classifies within milliseconds
        // of the install (the `queued` wait measured at most 13 ms, n=60, on
        // the self-hosted macOS runner under the CI step's load), and the
        // lapse is waited for, not slept past. Both kinds align: the revoked
        // case's allowance must also still be live when it classifies.
        let window = 2;
        next_second().await;
        let anchor = rig.install(&[allowance("allow").uses(3).expires_in(window)]);
        let permit = rig.approvals.hold_sheet().await;
        let (a, line) = (sandbox(1), Rig::line());
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        rig.until("queued", || line.held()).await;
        match what {
            "revoked" => {
                rig.install(&[standing("unrelated").dest(OTHER_HOST_FP)]);
            }
            _ => {
                rig.until("the allowance to lapse", || now_s() >= anchor + window)
                    .await;
            }
        }
        drop(permit);
        assert_eq!(denied(&ask.await.unwrap()), reason, "{what}");
        assert!(rig.started().is_empty(), "{what}: no helper");
        assert_eq!(rig.ledger.uses("allow"), 0, "{what}");
        assert_eq!(
            line.streak().0,
            1,
            "{what}: coverage lost under the permit advances"
        );
        let Row::Denied(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.counted, Some(false), "{what}");
        assert_eq!(row.factor_kind, "", "{what}");
    }
}

/// R2-Q01, R3-Q01: a STANDING record installed while the ask is queued signs
/// under the permit with NO helper started — even with the helper missing —
/// the streak unchanged; a counted one spends its use.
#[tokio::test]
async fn a_standing_record_installed_while_queued_signs_with_no_helper() {
    for uses in [None, Some(2)] {
        let rig = Rig::with(
            EnforcePosture::On,
            30,
            Duration::from_millis(100),
            Helper::Missing,
        );
        rig.install(&[allowance("allow").uses(3)]);
        let permit = rig.approvals.hold_sheet().await;
        let (a, line) = (sandbox(1), Rig::line());
        // R2-Q04: preserve an existing streak; resetting zero is invisible.
        line.preload(3);
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        rig.until("queued", || line.held()).await;
        let mut standing = standing("standing");
        standing.uses = uses;
        rig.install(&[allowance("allow").uses(3), standing]);
        drop(permit);
        let decision = ask.await.unwrap();
        assert_eq!(decision.verdict, SigningVerdict::Sign, "{uses:?}");
        assert_eq!(decision.grant_id.as_deref(), Some("standing"));
        let Row::Allowed(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.counted, uses.is_some(), "{uses:?}");
        assert_eq!(row.human_in_loop, Some(false), "a standing record decided");
        assert_eq!(row.factor_kind, "");
        assert!(row.approval_wait_ms.is_some());
        assert_eq!(rig.ledger.uses("standing"), u32::from(uses.is_some()));
        assert_eq!(rig.ledger.uses("allow"), 0);
        assert_eq!(
            line.streak(),
            (3, None),
            "a standing allow neither advances nor resets"
        );
    }
}

/// R3-Q01: an EXHAUSTED or ERRING counted standing record falls through to a
/// covering allowance — at classification and again under the permit — and
/// the ask reaches its sheet.
#[tokio::test]
async fn an_exhausted_or_erring_standing_record_falls_through_to_the_allowance() {
    for fault in ["exhausted", "erring"] {
        let rig = Rig::new(EnforcePosture::On);
        rig.install(&[standing("standing").uses(1), allowance("allow").uses(3)]);
        match fault {
            "exhausted" => rig.ledger.exhaust("standing", 1),
            _ => rig.ledger.fail("standing"),
        }
        let a = sandbox(1);
        let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
        let pid = rig.nth_started(1).await;
        rig.approve(&pid).await;
        let decision = ask.await.unwrap();
        assert_eq!(decision.grant_id.as_deref(), Some("allow"), "{fault}");
        assert_eq!(rig.ledger.uses("allow"), 1, "{fault}");
    }
}

/// With no allowance left under the permit, a standing record's exhaustion or
/// ledger error is the refusal: `budget_exhausted` with `counted = false`, or
/// `ledger_unavailable` with `counted` absent — no helper, no factor field,
/// no `approved`, the streak advanced, and the permit and line released.
#[tokio::test]
async fn with_no_allowance_left_a_standing_fault_refuses_under_the_permit() {
    for (fault, reason, counted) in [
        ("exhausted", DenyReason::BudgetExhausted, Some(false)),
        ("erring", DenyReason::LedgerUnavailable, None),
    ] {
        let rig = Rig::new(EnforcePosture::On);
        rig.install(&[standing("standing").uses(1), allowance("allow").uses(3)]);
        match fault {
            "exhausted" => rig.ledger.exhaust("standing", 1),
            _ => rig.ledger.fail("standing"),
        }
        let permit = rig.approvals.hold_sheet().await;
        let (a, line) = (sandbox(1), Rig::line());
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        rig.until("queued", || line.held()).await;
        rig.install(&[standing("standing").uses(1)]);
        drop(permit);
        assert_eq!(denied(&ask.await.unwrap()), reason, "{fault}");
        let Row::Denied(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.counted, counted, "{fault}");
        assert_eq!(row.grant_id, "standing", "{fault}");
        assert_eq!(row.approved, None);
        assert_eq!(row.factor_kind, "");
        assert!(rig.started().is_empty(), "{fault}: no helper");
        assert_eq!(line.streak().0, 1, "{fault}");
        assert!(!line.held(), "{fault}: the line is released");
        let _permit = tokio::time::timeout(Duration::from_secs(1), rig.approvals.hold_sheet())
            .await
            .expect("the permit is released");
    }
}

/// A STANDING allow from the fresh spend-last pass AFTER readiness: the ready
/// helper is dismissed, the sign proceeds on the standing record (uncounted,
/// or its use spent), and the streak is unchanged.
#[tokio::test]
async fn a_standing_allow_after_readiness_dismisses_the_helper() {
    for uses in [None, Some(2)] {
        let rig = Rig::new(EnforcePosture::On);
        rig.install(&[allowance("allow").uses(3)]);
        rig.hold_ready();
        let (a, line) = (sandbox(1), Rig::line());
        // R2-Q04: preserve an existing streak; resetting zero is invisible.
        line.preload(3);
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        let pid = rig.nth_started(1).await;
        let mut standing = standing("standing");
        standing.uses = uses;
        rig.install(&[allowance("allow").uses(3), standing]);
        rig.go(&pid);
        let decision = ask.await.unwrap();
        assert_eq!(decision.grant_id.as_deref(), Some("standing"), "{uses:?}");
        assert!(
            rig.gone(&pid).await,
            "{uses:?}: the ready helper is dismissed"
        );
        assert!(rig.sheets().is_empty(), "{uses:?}: no sheet");
        let Row::Allowed(row) = rig.row(a) else {
            panic!()
        };
        assert_eq!(row.factor_kind, "", "no factor field on a standing allow");
        assert_eq!(row.counted, uses.is_some());
        assert_eq!(rig.ledger.uses("allow"), 0);
        assert_eq!(line.streak(), (3, None));
    }
}

/// A NEWLY covering but exhausted counted standing record still falls through
/// after readiness — coverage alone never authorizes.
#[tokio::test]
async fn a_newly_covering_exhausted_standing_record_still_falls_through() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    rig.hold_ready();
    let a = sandbox(1);
    let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.ledger.exhaust("standing", 1);
    rig.install(&[allowance("allow").uses(3), standing("standing").uses(1)]);
    rig.go(&pid);
    rig.approve(&pid).await;
    let decision = ask.await.unwrap();
    assert_eq!(decision.grant_id.as_deref(), Some("allow"));
    assert_eq!(rig.ledger.uses("allow"), 1);
}

/// R2-Q02: after an approval, the verifier's FULL non-spending check of THIS
/// operation against the SPENT record — in the live context — decides. A
/// same-id narrowing that drops this destination, a lost seat membership, a
/// revocation or an expiry during the sheet each refuse the approval with the
/// verifier's reason, marked `approved`, the use still counted (finite), and
/// the streak RESET: a human did approve.
///
/// The expiry lapses on the clock, the set unchanged, so the recheck must read
/// the LIVE clock. Its window is `LAPSE_SECS` from a whole-second install: the
/// spend must land inside it, after the helper's start, or the ask refuses
/// `grant_expired` before any request and the case never reaches its sheet
/// (future/0212: a 1-2 s window missed 19 of 54 first tries on the
/// self-hosted macOS runner).
#[tokio::test]
async fn a_lapse_during_the_sheet_refuses_the_approval_marked_approved() {
    for (what, reason) in [
        ("narrowed", DenyReason::NoMatchingGrant),
        ("membership lost", DenyReason::SubjectSeatNotMember),
        ("revoked", DenyReason::NoMatchingGrant),
        ("expired", DenyReason::GrantExpired),
    ] {
        for finite in [true, false] {
            let label = format!("{what} finite={finite}");
            eprintln!("case: {label}");
            let expires = what == "expired";
            let rig = if expires {
                // A 12 s ask: the lapse window, then the approval, inside it.
                Rig::with(
                    EnforcePosture::On,
                    60,
                    Duration::from_millis(200),
                    Helper::Puppet,
                )
            } else {
                Rig::new(EnforcePosture::On)
            };
            let record = |r: Rec| if finite { r.uses(3) } else { r };
            if expires {
                next_second().await;
            }
            let expiring = if expires { LAPSE_SECS } else { 3600 };
            let anchor = rig.install(&[record(allowance("allow")).expires_in(expiring)]);
            let (a, line) = (sandbox(1), Rig::line());
            // A streak to reset: earlier non-approvals, the line open again.
            line.preload(3);
            let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
            let pid = rig.nth_started(1).await;
            rig.request(&pid).await;
            match what {
                "narrowed" => {
                    rig.install(&[record(allowance("allow")).dest(OTHER_HOST_FP)]);
                }
                "membership lost" => rig.drop_seat(),
                "revoked" => {
                    rig.install(&[standing("unrelated").dest(OTHER_HOST_FP)]);
                }
                // Lapsed iff `now >= expires_at`, the record's own window rule.
                _ => {
                    rig.until("the allowance to lapse", || now_s() >= anchor + LAPSE_SECS)
                        .await;
                }
            }
            rig.approve(&pid).await;
            assert_eq!(denied(&ask.await.unwrap()), reason, "{label}");
            let Row::Denied(row) = rig.row(a) else {
                panic!()
            };
            assert_eq!(row.approved, Some(true), "{label}");
            assert_eq!(row.counted, Some(finite), "{label}");
            assert_eq!(row.grant_id, "allow", "{label}");
            assert_eq!(row.factor_kind, ANSWERING.as_str(), "{label}");
            assert_eq!(line.streak(), (0, None), "{label}: an approval resets");
        }
    }
}

/// 6.4b's call E, pinned (the security review's S5): the `grant_set_stale`
/// window — one row per class, per requesting sandbox, per window — never
/// withholds a row that records a SPEND or a human's APPROVAL, including an unlimited allowance.
/// The set goes stale while the sheet
/// is up, AFTER this window's stale row was already written: the human
/// approves, the recheck refuses `grant_set_stale` marked `approved` with the
/// use counted, and that row IS on the chain. An unspent stale ask in the
/// same window keeps the one window: no row. Splice: dropping `records_spend`
/// from the window's condition turns this red (the approved row withheld).
#[tokio::test]
async fn a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval() {
    // SC-F05: approval alone must bypass the stale window, even uncounted.
    for finite in [true, false] {
        let ceiling = proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS;
        let rig = Rig::with(
            EnforcePosture::On,
            60,
            Duration::from_millis(200),
            Helper::Puppet,
        );
        eprintln!("case: finite={finite}");
        // Fresh for exactly LAPSE_SECS from a whole-second install, then stale
        // (`age > ceiling`): the spend, after the helper's start, must land
        // inside that window (future/0212's shape, as in the lapse table).
        let record = if finite {
            allowance("allow").uses(3)
        } else {
            allowance("allow")
        };
        next_second().await;
        let issued_at = now_s() + LAPSE_SECS - 1 - ceiling;
        rig.install_issued(&[record], issued_at);
        // This window's `grant_set_stale` row is already written for both
        // sandboxes: the one suppression rule answers yes once per class, per
        // requesting sandbox, per window.
        let window = now_s() / ceiling;
        let a = sandbox(1);
        let b = sandbox(2);
        for requester in [a, b] {
            assert!(
                rig.plane.should_audit_stale_denial(
                    proxenos_grants::GrantClass::SshSigning,
                    Some(requester),
                    now_s()
                ),
                "a fresh rig has not written this window's stale row"
            );
        }

        let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
        let pid = rig.nth_started(1).await;
        rig.request(&pid).await;
        rig.until("the set to go stale", || now_s() > issued_at + ceiling)
            .await;
        rig.approve(&pid).await;
        assert_eq!(denied(&ask.await.unwrap()), DenyReason::GrantSetStale);
        let Row::Denied(row) = rig.row(a) else {
            panic!("the approved-then-stale ask's row is a denial")
        };
        assert_eq!(row.reason, "grant_set_stale");
        assert_eq!(row.approved, Some(true), "the human's approval is recorded");
        assert_eq!(
            row.counted,
            Some(finite),
            "the spend accounting is recorded"
        );
        assert_eq!(rig.ledger.uses("allow"), u32::from(finite));

        // The same window, an ask the stale set refuses before it spends: the one
        // window holds, and nothing is written.
        if now_s() / ceiling != window {
            eprintln!("the stale window rolled over mid-test; the unspent half is not judged");
            continue;
        }
        let decision = rig
            .sign(b, rig.inputs(&Rig::line(), "B", rig.withdrawal()))
            .await;
        assert_eq!(denied(&decision), DenyReason::GrantSetStale);
        assert!(
            rig.rows().iter().all(|(sandbox, _)| *sandbox != Some(b)),
            "an unspent stale refusal keeps the one window: {:?}",
            rig.rows()
        );
        assert_eq!(rig.ledger.uses("allow"), u32::from(finite), "nothing spent");
    }
}

/// The signing point's half of future/0150's stale window: the row names its
/// sandbox, so each sandbox's first stale refusal has its own row, and the
/// same sandbox's next one in the window does not.
#[tokio::test]
async fn a_stale_set_records_one_signing_row_per_requesting_sandbox() {
    let ceiling = proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS;
    let rig = Rig::with(
        EnforcePosture::On,
        60,
        Duration::from_millis(200),
        Helper::Puppet,
    );
    rig.install_issued(&[allowance("allow")], now_s() - ceiling - 1);
    let (a, b) = (sandbox(1), sandbox(2));
    let window = now_s() / ceiling;

    for (requester, label) in [(a, "A"), (a, "A2"), (b, "B")] {
        let decision = rig
            .sign(requester, rig.inputs(&Rig::line(), label, rig.withdrawal()))
            .await;
        assert_eq!(denied(&decision), DenyReason::GrantSetStale);
    }
    if now_s() / ceiling != window {
        eprintln!("the stale window rolled over mid-test; the row count is not judged");
        return;
    }
    let actors: Vec<_> = rig.rows().iter().map(|(sandbox, _)| *sandbox).collect();
    assert_eq!(actors, vec![Some(a), Some(b)], "{:?}", rig.rows());
}

/// A second allowance that covers after the first is revoked BEFORE the fresh
/// spend is the one spent — and named in the challenge and the row. After an
/// approval, no other allowance is ever substituted for the spent id.
#[tokio::test]
async fn the_spent_allowance_is_the_one_named_and_never_substituted() {
    // Revoked before the spend: the second is spent and named.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("first").uses(3)]);
    rig.hold_ready();
    let a = sandbox(1);
    let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.install(&[allowance("second").uses(3)]);
    rig.go(&pid);
    let request = rig.request(&pid).await;
    let nonce: [u8; APPROVAL_NONCE_LEN] = request[37..69].try_into().unwrap();
    let named = |grant_id| {
        ApprovalRequest::ssh_sign(
            &nonce,
            &SshSignApproval {
                key_blob: KEY_BLOB,
                data: TBS,
                flags: 0,
                grant_id,
                sandbox_id: &a.0.to_string(),
            },
        )
    };
    assert_eq!(
        request,
        named("second").as_bytes(),
        "the challenge names the spent allowance"
    );
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().grant_id.as_deref(), Some("second"));
    assert_eq!(
        (rig.ledger.uses("first"), rig.ledger.uses("second")),
        (0, 1)
    );

    // Revoked DURING the sheet, another covering: refused, never swapped.
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("first").uses(3)]);
    let ask = rig.spawn(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    rig.install(&[allowance("second").uses(3)]);
    rig.approve(&pid).await;
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::NoMatchingGrant);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!((row.grant_id.as_str(), row.approved), ("first", Some(true)));
    assert_eq!(
        rig.ledger.uses("second"),
        0,
        "the second allowance is untouched"
    );
}

// ============================================================================
// P6-21 — the door's EOF watch (Q3): pipelined bytes kept, EOF withdraws
// ============================================================================

#[tokio::test]
async fn the_eof_watch_keeps_pipelined_bytes_and_withdraws_on_eof() {
    let (mut client, mut door) = tokio::io::duplex(1024);
    let token = CancellationToken::new();
    let (tx, rx) = oneshot::channel::<&'static str>();
    let watching = {
        let token = token.clone();
        tokio::spawn(async move {
            let (out, pipelined, client) =
                watch_client(&mut door, &token, async { rx.await.unwrap() }).await;
            (out, pipelined.to_vec(), client)
        })
    };
    use tokio::io::AsyncWriteExt as _;
    client.write_all(b"\0\0\0\x01\x0b").await.unwrap();
    client.write_all(b"\0\0\0\x01\x0b").await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !token.is_cancelled(),
        "a client that keeps writing is still there"
    );
    drop(client);
    tokio::time::timeout(Duration::from_secs(2), token.cancelled())
        .await
        .expect("EOF withdraws the ask");
    tx.send("verdict").unwrap();
    let (out, pipelined, state) = watching.await.unwrap();
    assert_eq!(out, "verdict", "the verdict still answers");
    assert_eq!(
        pipelined, b"\0\0\0\x01\x0b\0\0\0\x01\x0b",
        "every pipelined byte, in order"
    );
    assert_eq!(state, Client::Gone);
}

#[tokio::test]
async fn the_eof_watch_stops_reading_at_the_cap() {
    let (mut client, mut door) = tokio::io::duplex(SIDE_BUFFER_CAP * 2);
    let token = CancellationToken::new();
    use tokio::io::AsyncWriteExt as _;
    client
        .write_all(&vec![7u8; SIDE_BUFFER_CAP + 100])
        .await
        .unwrap();
    drop(client);
    let (_, pipelined, state) = watch_client(&mut door, &token, async {
        tokio::time::sleep(Duration::from_millis(200)).await;
    })
    .await;
    assert_eq!(pipelined.len(), SIDE_BUFFER_CAP, "bounded");
    assert_eq!(
        state,
        Client::Open,
        "past the cap nothing more is read, EOF included"
    );
    assert!(!token.is_cancelled());
}

// ============================================================================
// P6-23 — posture: `off` unchanged, `audit` never shows a sheet, `on` asks
// ============================================================================

/// The posture table (O5, Q06): `off` signs unevaluated; `audit` judges the
/// would-be ask exactly as `on` would — axis and factor included — then skips
/// only the sheet: a `prompt` sandbox with a factor spends one use as an ask
/// would (an advisory allow with `human_in_loop` and nothing else), while
/// `deny` or no factor is today's advisory `prompt_unavailable`, nothing
/// spent. No helper, line or backoff at `audit`. `on` with `deny` or no
/// factor refuses `prompt_unavailable` with today's row.
#[tokio::test]
async fn the_posture_table() {
    use AgentApproval::{Deny, Prompt};
    struct Case {
        posture: EnforcePosture,
        axis: AgentApproval,
        helper: Helper,
        uses: Option<u32>,
        fault: Option<&'static str>,
        verdict: SigningVerdict,
        row: Option<Row>,
        /// The allowance's uses after the sign.
        uses_after: u32,
    }
    let advisory_allow = |counted| {
        Some(Row::Allowed(audit_proto::GrantAllowedPayload {
            grant_id: "allow".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            counted,
            advisory: true,
            human_in_loop: Some(true),
            ..Default::default()
        }))
    };
    let today_prompt_unavailable = |advisory| {
        Some(Row::Denied(audit_proto::GrantDeniedPayload {
            reason: "prompt_unavailable".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            advisory,
            ..Default::default()
        }))
    };
    let advisory_denial = |reason: &str, counted| {
        Some(Row::Denied(audit_proto::GrantDeniedPayload {
            reason: reason.into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            advisory: true,
            human_in_loop: Some(true),
            grant_id: "allow".into(),
            counted,
            ..Default::default()
        }))
    };
    let refuse = |reason| SigningVerdict::Refuse { reason };
    let cases = [
        Case {
            posture: EnforcePosture::Off,
            axis: Prompt,
            helper: Helper::Puppet,
            uses: Some(3),
            fault: None,
            verdict: SigningVerdict::Sign,
            row: None,
            uses_after: 0,
        },
        Case {
            posture: EnforcePosture::Audit,
            axis: Prompt,
            helper: Helper::Puppet,
            uses: Some(3),
            fault: None,
            verdict: SigningVerdict::Sign,
            row: advisory_allow(true),
            uses_after: 1,
        },
        Case {
            posture: EnforcePosture::Audit,
            axis: Prompt,
            helper: Helper::Puppet,
            uses: None,
            fault: None,
            verdict: SigningVerdict::Sign,
            row: advisory_allow(false),
            uses_after: 0,
        },
        Case {
            posture: EnforcePosture::Audit,
            axis: Prompt,
            helper: Helper::Puppet,
            uses: Some(3),
            fault: Some("exhausted"),
            verdict: SigningVerdict::Sign,
            row: advisory_denial("budget_exhausted", Some(false)),
            uses_after: 3,
        },
        Case {
            posture: EnforcePosture::Audit,
            axis: Prompt,
            helper: Helper::Puppet,
            uses: Some(3),
            fault: Some("erring"),
            verdict: SigningVerdict::Sign,
            row: advisory_denial("ledger_unavailable", None),
            uses_after: 0,
        },
        Case {
            posture: EnforcePosture::Audit,
            axis: Deny,
            helper: Helper::Puppet,
            uses: Some(3),
            fault: None,
            verdict: SigningVerdict::Sign,
            row: today_prompt_unavailable(true),
            uses_after: 0,
        },
        Case {
            posture: EnforcePosture::Audit,
            axis: Prompt,
            helper: Helper::None,
            uses: Some(3),
            fault: None,
            verdict: SigningVerdict::Sign,
            row: today_prompt_unavailable(true),
            uses_after: 0,
        },
        Case {
            posture: EnforcePosture::On,
            axis: Deny,
            helper: Helper::Puppet,
            uses: Some(3),
            fault: None,
            verdict: refuse(DenyReason::PromptUnavailable),
            row: today_prompt_unavailable(false),
            uses_after: 0,
        },
        Case {
            posture: EnforcePosture::On,
            axis: Prompt,
            helper: Helper::None,
            uses: Some(3),
            fault: None,
            verdict: refuse(DenyReason::PromptUnavailable),
            row: today_prompt_unavailable(false),
            uses_after: 0,
        },
    ];
    for case in cases {
        let rig = Rig::with(case.posture, 30, Duration::from_millis(100), case.helper);
        let mut record = allowance("allow");
        record.uses = case.uses;
        rig.install(&[record]);
        match case.fault {
            Some("exhausted") => rig.ledger.exhaust("allow", 3),
            Some(_) => rig.ledger.fail("allow"),
            None => {}
        }
        // At `audit` the line is held and closed: a would-be ask waits for
        // neither.
        let line = Rig::line();
        line.settle(StreakStep::Advance, &rig.approvals);
        let _held = line.line.clone().try_acquire_owned().unwrap();
        let a = sandbox(1);
        let label = format!(
            "{} axis={} helper={} uses={:?} fault={:?}",
            case.posture.as_str(),
            case.axis.as_str(),
            matches!(case.helper, Helper::Puppet),
            case.uses,
            case.fault
        );
        let decision = tokio::time::timeout(
            Duration::from_secs(2),
            rig.sign(a, rig.inputs_axis(&line, "A", rig.withdrawal(), case.axis)),
        )
        .await
        .unwrap_or_else(|_| panic!("{label}: never waits"));
        assert_eq!(decision.verdict, case.verdict, "{label}");
        let rows: Vec<Row> = rig.rows().into_iter().map(|(_, row)| row).collect();
        assert_eq!(
            rows,
            case.row.clone().into_iter().collect::<Vec<_>>(),
            "{label}"
        );
        assert!(rig.started().is_empty(), "{label}: no helper");
        assert_eq!(line.streak().0, 1, "{label}: the backoff is untouched");
        assert_eq!(rig.ledger.uses("allow"), case.uses_after, "{label}");
    }
}

// ============================================================================
// P6-19, kept: a peer — or a request with its own snapshot — never asks
// ============================================================================

/// The asking entry routes on the requester TYPE like every verdict: a
/// `Peer`, with or without a snapshot, is judged by `verify`, and the seat's
/// own request that brings a snapshot keeps `verify_against` — each drops its
/// ask inputs unread: no helper, no line, no permit, today's row (P6-19, the
/// arbiter's condition on call A).
#[tokio::test]
async fn a_peer_or_a_snapshot_never_reaches_the_ask() {
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[allowance("allow").uses(3)]);
    let audit: Arc<dyn proxenos_audit::AuditLog> = rig.audit.clone();
    let snapshot = rig.membership.read().unwrap().clone();
    let cases = [
        (
            Requester::Peer(OTHER_SEAT),
            None,
            DenyReason::NoMatchingGrant,
        ),
        (
            Requester::Peer(OTHER_SEAT),
            Some(snapshot.clone()),
            DenyReason::NoMatchingGrant,
        ),
        (
            Requester::SelfSeat,
            Some(snapshot),
            DenyReason::PromptUnavailable,
        ),
    ];
    for (requester, set, reason) in cases {
        let line = Rig::line();
        let decision = signing_verdict_asking(
            &rig.plane,
            &audit,
            &rig.work,
            SigningRequest {
                key_fp: KEY_FP,
                requester,
                kind: SignKind::Userauth {
                    user: "git",
                    dest_hostkey_fp: Some(HOST_FP),
                },
                now: now_s(),
                set,
                presenting_endpoint_id: String::new(),
                budget: None,
                denial_request: None,
                sandbox: Some(sandbox(1)),
            },
            rig.inputs(&line, "never", rig.withdrawal()),
        )
        .await;
        assert_eq!(denied(&decision), reason, "{requester:?}");
        assert!(
            !line.held() && line.streak() == (0, None),
            "{requester:?}: no line"
        );
    }
    assert!(rig.started().is_empty(), "no helper ever starts");
    assert_eq!(rig.ledger.uses("allow"), 0);
    for (_, row) in rig.rows() {
        let Row::Denied(row) = row else { panic!() };
        assert_eq!(row.human_in_loop, None, "today's row: no ask field");
        assert_eq!(row.approval_timeout_secs, None);
    }
}

// ============================================================================
// P6-21 (Q11, R2-Q07) — the drain: every outstanding ask's row lands before
// the store closes
// ============================================================================

/// R2-Q07's saturated workload — one active sheet, 31 asks queued in the same
/// sandbox, standing signs in flight from another — against the real SQLite
/// store, drained in `main`'s order (shutdown, then the door work's tracker,
/// then the store). Every ask and every standing sign writes its row first.
#[tokio::test]
async fn the_drain_writes_every_asks_row_before_the_store_closes() {
    let drained = saturated_drain(None).await;
    assert_eq!(
        drained.withdrawn, 32,
        "the sheet's ask and the 31 queued each wrote a row"
    );
    assert_eq!(
        drained.standing, 32,
        "every standing sign in flight wrote its row"
    );
}

/// Q11 / R2-Q07's MEASUREMENT for the `M6.4b` record — not a gate (it holds a
/// spend for 10 s). One JSON line per run: `cargo nextest run -p
/// proxenos-daemon --run-ignored only -E 'test(drain_measurement)'
/// --no-capture`. An IN-PROCESS re-enactment of `main`'s drain, not a
/// SIGTERM of proxd: it omits `main`'s bounded 30 s connection drain and the
/// kernel's drop, and the live SIGTERM with a real sheet up is owed by
/// gortyn/6.4c's smoke or 6.5 (the arbiter's ruling on call F).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement for the M6.4b record, not a gate"]
async fn drain_measurement() {
    let mut sheet = Vec::new();
    for run in 0..5 {
        let d = saturated_drain(None).await;
        println!(
            "{{\"variant\":\"saturated\",\"run\":{run},\"drain_ms\":{:.1},\"withdrawn_rows\":{},\"standing_rows\":{}}}",
            d.elapsed.as_secs_f64() * 1000.0,
            d.withdrawn,
            d.standing
        );
        sheet.push(d.elapsed.as_secs_f64() * 1000.0);
    }
    sheet.sort_by(f64::total_cmp);
    println!(
        "{{\"variant\":\"saturated\",\"drain_ms_p50\":{:.1},\"drain_ms_max\":{:.1}}}",
        sheet[2], sheet[4]
    );
    let d = saturated_drain(Some(Duration::from_secs(10))).await;
    // JSON: the held ask's `counted` — `null` if absent, `"no row"` if lost.
    let held = match d.held_counted {
        Some(Some(counted)) => counted.to_string(),
        Some(None) => "null".to_owned(),
        None => "\"no row\"".to_owned(),
    };
    println!(
        "{{\"variant\":\"spend_held_10s\",\"drain_ms\":{:.1},\"withdrawn_rows\":{},\"standing_rows\":{},\"held_ask_counted\":{held}}}",
        d.elapsed.as_secs_f64() * 1000.0,
        d.withdrawn,
        d.standing,
    );
}

struct Drained {
    elapsed: Duration,
    /// `approval_withdrawn` rows.
    withdrawn: usize,
    /// Standing-sign `grant.allowed` rows.
    standing: usize,
    /// The held ask's `counted`, in the held-spend variant.
    held_counted: Option<Option<bool>>,
}

fn self_seat_request(sandbox: SandboxId, dest: &'static str) -> SigningRequest<'static> {
    SigningRequest {
        key_fp: KEY_FP,
        requester: Requester::SelfSeat,
        kind: SignKind::Userauth {
            user: "git",
            dest_hostkey_fp: Some(dest),
        },
        now: now_s(),
        set: None,
        presenting_endpoint_id: String::new(),
        budget: None,
        denial_request: None,
        sandbox: Some(sandbox),
    }
}

/// One saturated drain. `held`: instead of a sheet, the first ask's spend is
/// in flight at the shutdown and returns only after `held` — the worst single
/// step (`SPEND_TIMEOUT`, 10 s), which no withdrawal may cut short.
async fn saturated_drain(held: Option<Duration>) -> Drained {
    use proxenos_audit::{AuditLog as _, SqliteAuditLog};
    let dir = tempfile::tempdir().unwrap();
    let store = proxenos_store::Store::open(dir.path()).await.unwrap();
    // A row's actor sandbox is a foreign key: the two sandboxes exist.
    seed_sandboxes(store.pool(), &[sandbox(1), sandbox(2)]).await;
    let audit: Arc<dyn proxenos_audit::AuditLog> =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
    let rig = Rig::new(EnforcePosture::On);
    rig.install(&[
        allowance("allow").uses(100),
        standing("standing").dest(OTHER_HOST_FP),
    ]);
    let mut hold = held.map(|_| rig.ledger.hold("allow", Ok(true)));
    let (a, line) = (sandbox(1), Rig::line());
    let mut tasks = Vec::new();
    let mut release = None;
    for n in 0..32 {
        let (rig2, audit) = (rig.clone(), audit.clone());
        let inputs = rig.inputs(&line, &format!("A{n}"), rig.withdrawal());
        tasks.push(tokio::spawn(async move {
            signing_verdict_asking(
                &rig2.plane,
                &audit,
                &rig2.work,
                self_seat_request(a, HOST_FP),
                inputs,
            )
            .await
        }));
        if n == 0 {
            match hold.take() {
                None => {
                    let pid = rig.nth_started(1).await;
                    rig.request(&pid).await; // one active sheet
                }
                Some((entered, go)) => {
                    entered.await.unwrap(); // one spend in flight
                    release = Some(go);
                }
            }
        }
    }
    rig.until("the 31 queued behind the head", || line.held())
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let b = sandbox(2);
    for _ in 0..32 {
        let (rig2, audit) = (rig.clone(), audit.clone());
        tasks.push(tokio::spawn(async move {
            let inputs = rig2.inputs(&Rig::line(), "B", rig2.withdrawal());
            signing_verdict_asking(
                &rig2.plane,
                &audit,
                &rig2.work,
                self_seat_request(b, OTHER_HOST_FP),
                inputs,
            )
            .await
        }));
    }
    // SIGTERM, as `main` handles it: the seat stops, the door work drains,
    // then the store closes.
    let started = std::time::Instant::now();
    rig.shutdown.cancel();
    if let (Some(go), Some(after)) = (release, held) {
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let _ = go.send(());
        });
    }
    rig.work.close();
    rig.work.wait().await;
    store.close().await;
    let elapsed = started.elapsed();
    for task in tasks {
        let _ = task.await;
    }
    let reopened = proxenos_store::Store::open(dir.path()).await.unwrap();
    let log = SqliteAuditLog::open(reopened.pool().clone()).await.unwrap();
    let mut drained = Drained {
        elapsed,
        withdrawn: 0,
        standing: 0,
        held_counted: None,
    };
    for entry in log.query(AuditQuery::default()).await.unwrap() {
        use prost::Message as _;
        match entry.event_kind.as_str() {
            "grant.denied" => {
                let row =
                    audit_proto::GrantDeniedPayload::decode(entry.payload.as_slice()).unwrap();
                if row.reason == "approval_withdrawn" {
                    drained.withdrawn += 1;
                    if held.is_some() && row.grant_id == "allow" {
                        drained.held_counted = Some(row.counted);
                    }
                }
            }
            "grant.allowed" => {
                let row =
                    audit_proto::GrantAllowedPayload::decode(entry.payload.as_slice()).unwrap();
                if row.grant_id == "standing" {
                    drained.standing += 1;
                }
            }
            _ => {}
        }
    }
    reopened.close().await;
    drained
}

/// The rows `audit_entries.actor_sandbox` references (the door rig's
/// `seed_sandbox`, restated for two sandboxes).
async fn seed_sandboxes(pool: &sqlx::SqlitePool, sandboxes: &[SandboxId]) {
    use time::format_description::well_known::Rfc3339;
    let now = time::OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (time::OffsetDateTime::now_utc() + time::Duration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    let (auth, session, capability) = (
        uuid::Uuid::new_v4().to_string(),
        uuid::Uuid::new_v4().to_string(),
        uuid::Uuid::new_v4().to_string(),
    );
    sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'ask-test', 'Ask test', ?, ?)")
        .bind(USER).bind(&now).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{}', ?)")
        .bind(&auth).bind(USER).bind(&now).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'ask-test', '0', 'localhost', ?, ?)")
        .bind(&session).bind(USER).bind(&auth).bind(&now).bind(&later).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'sandbox_lifecycle', ?, ?, ?, ?, ?, 'ask-test')")
        .bind(&capability)
        .bind(proxenos_capabilities::encode_grant(&proxenos_capabilities::CapabilityGrant::sandbox_lifecycle_any()))
        .bind(USER).bind(&session).bind(&session).bind(&now).execute(pool).await.unwrap();
    for sandbox in sandboxes {
        sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', 'ask-test', ?, ?, ?, X'', X'', 1000, ?, 'ask-test')")
            .bind(sandbox.0.to_string()).bind(USER).bind(&session).bind(&capability).bind(&now)
            .execute(pool).await.unwrap();
    }
}

/// SC-F02: the denial's mark belongs to the candidate the held spend judged,
/// even if a replacement changes its kind or removes it before the row.
#[tokio::test]
async fn a_denial_keeps_the_deciding_records_mark_across_replacement() {
    for (posture, human) in [
        (EnforcePosture::On, true),
        (EnforcePosture::Audit, true),
        (EnforcePosture::On, false),
    ] {
        for result in [Err(()), Ok(false)] {
            for removed in [false, true] {
                let rig = Rig::new(posture);
                rig.install(&[allowance("allow").uses(3)]);
                let permit = if human {
                    None
                } else {
                    Some(rig.approvals.hold_sheet().await)
                };
                let (a, line) = (sandbox(1), Rig::line());
                let (entered, release) = rig.ledger.hold("allow", result);
                let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
                if !human {
                    // The ask classified against an allowance. Its fresh
                    // under-permit pass will instead try this standing record.
                    rig.until("the ask queued", || line.held()).await;
                    rig.install(&[standing("allow").uses(3)]);
                    drop(permit);
                }
                entered.await.unwrap();
                if removed {
                    rig.install(&[]);
                } else if human {
                    rig.install(&[standing("allow").uses(3)]);
                } else {
                    rig.install(&[allowance("allow").uses(3)]);
                }
                release.send(()).unwrap();
                ask.await.unwrap();
                let Row::Denied(row) = rig.row(a) else {
                    panic!("expected denial")
                };
                let label =
                    format!("{posture:?}, human={human}, removed={removed}, result={result:?}");
                assert_eq!(
                    row.human_in_loop,
                    Some(human),
                    "{label}: the deciding record's mark"
                );
                assert_eq!(row.grant_id, "allow", "{label}");
                assert_eq!(
                    row.reason,
                    if result.is_err() {
                        "ledger_unavailable"
                    } else {
                        "budget_exhausted"
                    },
                    "{label}"
                );
                assert_eq!(row.counted, result.ok().map(|_| false), "{label}");
                assert!(rig.sheets().is_empty(), "{label}");
            }
        }
    }
}

// The tables that fix their own enrolled set — gortyn/7.1's inertness and
// gortyn/7.3's selection and fallback — run once, in the one-factor build.
one_factor_only! {
    #[path = "ask_factor_tests.rs"]
    mod factor_sets;
}
