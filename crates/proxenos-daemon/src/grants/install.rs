// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Grant-set install (gortyn/1.1 Chunk C, ADR 0029): decode, verify, the
//! decision-4 install-iff-greater gate, and the poller that feeds it from the
//! on-disk artifact.
//!
//! **Why install is here rather than beside `install_snapshot` in the mesh
//! supervisor**, which is the closer-looking home — the poll loop, the install
//! gate and its monotonicity harness are all right there. A mesh-off daemon has
//! no supervisor at all, so a supervisor-hosted installer would silently make
//! the whole grant plane mesh-gated and the installed-grants read could never
//! answer honestly. Install must also audit and kick the ledger sweep, two
//! edges `proxenos-mesh` structurally cannot hold: it shares its machinery with
//! `proxenos-agora`, which must never write a seat's chain. Coordinator parity
//! is preserved by SHAPE instead — when publish lands, the supervisor emits a
//! `MeshEvent` and the daemon's existing pump calls this same
//! [`install_grant_set`] with a different [`GrantSetSource`].

//!
//! **Why the module is nonetheless `mesh`-gated.** The PLANE is unconditional
//! and so is the read: a mesh-less seat honestly answers "not enrolled, nothing
//! installed". The INSTALLER is not, because it needs two artifacts only a mesh
//! seat has — the pinned root anchor to verify against, and a snapshot-bound
//! `device_uuid` to scope-verify with. Without them every tick would park, so
//! the gate costs no behaviour and keeps the mesh-off build's wiring honest
//! (the daemon's `mesh` feature is wiring only, by its own definition).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prost::Message as _;
use proxenos_audit::{AuditLog, AuditLogExt as _, build_event};
use proxenos_kernel::{GrantPlane, GrantSetDisposition};
use proxenos_mesh::GrantSweepClient;
use proxenos_mesh_cert::{GrantError, GrantSet, GrantSetPayload, verify_grant_set};
use proxenos_proto::audit as audit_proto;
use proxenos_types::hex;
use tokio_util::sync::CancellationToken;

/// Where a delivered grant set came from.
///
/// All three arms registered from birth, on `SnapshotSource`'s shape: the two
/// distribution paths the phase-1 PRD sequences after the file land as a new
/// VALUE here — and as a new value in the `grant.set_installed` payload's
/// append-only `source` vocabulary — rather than as a second installer with its
/// own gate. The alternative was to add each arm with its path, which is how a
/// vocabulary that must stay append-only acquires a rename.
///
/// **Before wiring `Coordinator` or `Publish`, build R27's emission bound at
/// [`install_grant_set`].** The mesh supervisor's `RejectionThrottle` bounds
/// `mesh.snapshot_rejected` per source, and it does NOT extend here: that gate
/// lives in `proxenos-mesh` and shares no code with this one. Both variants are
/// remote-driven, the three `grant.*` kinds are append-only, and the audit chain
/// has no retention, prune or vacuum path — so an unbounded refusal row is a
/// permanent disk fill plus a growing `verify_chain` cost. Today the only
/// production caller is pinned to `File` and dedups on a `last_bytes` memo,
/// which is the whole reason this is latent. `docs/future/0077`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GrantSetSource {
    /// The on-disk artifact at `[grants].set_path`, polled by
    /// [`grant_set_file_task`]. The only source that exists today.
    File,
    /// Fetched from a coordinator.
    #[allow(
        dead_code,
        reason = "the distribution path lands as a value on this frozen vocabulary"
    )]
    Coordinator,
    /// Pushed by a coordinator over the mesh.
    #[allow(
        dead_code,
        reason = "the distribution path lands as a value on this frozen vocabulary"
    )]
    Publish,
}

impl GrantSetSource {
    /// The append-only discriminant string.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Coordinator => "coordinator",
            Self::Publish => "publish",
        }
    }
}

impl std::fmt::Display for GrantSetSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The reason for bytes that never reached the install gate because they did
/// not decode. The decoder's own message is unbounded third-party text and goes
/// to the log line only — the reason vocabulary stays finite and append-only,
/// the [`GrantError::reason`] discipline extended to the one failure that
/// happens before a `GrantError` can exist.
const REJECT_REASON_DECODE: &str = "decode";

/// The reason for a candidate the install gate refused as a rollback.
const REJECT_REASON_ROLLBACK: &str = "rollback_refused";

/// What one delivered grant-set artifact did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GrantSetOutcome {
    /// Verified, strictly newer, installed.
    Installed {
        /// The newly installed sequence.
        seq: u64,
    },
    /// Verified, but at or below the installed sequence.
    RollbackRefused {
        /// The sequence still installed.
        current: u64,
        /// The refused candidate's sequence.
        candidate: u64,
    },
    /// Refused before the gate: undecodable, or [`verify_grant_set`] said no.
    Rejected {
        /// The append-only reason: [`GrantError::reason`] or
        /// [`REJECT_REASON_DECODE`].
        reason: &'static str,
    },
    /// The seat cannot name itself yet, so scope verification is impossible.
    ///
    /// **Not a rejection**: no snapshot binds this process's `EndpointId` — the
    /// ordinary state of a seat in the seconds between startup and the mesh
    /// supervisor's first snapshot install, and the permanent state of one that
    /// was never enrolled. The bytes are untouched and unjudged, so the caller
    /// must retry them rather than remember them.
    Parked,
}

/// Decode, verify and install one delivered grant set — the ONE install gate,
/// the shape `install_snapshot` uses for the membership plane.
///
/// Order is load-bearing and matches the snapshot gate: the seat must name
/// itself BEFORE anything is decoded, because `verify_grant_set`'s scope check
/// is against that name and a seat that cannot supply one would otherwise have
/// to pass a placeholder — and a placeholder that happened to equal a real
/// `scope_device_uuid` would install another seat's set. Verification then
/// happens before the sequence gate, so an unsigned artifact can never learn
/// this seat's installed sequence by watching which refusal it gets.
///
/// Runs in EVERY posture, `off` included. That is the point: an operator
/// delivers a set, watches it install, reads the whole thing back through the
/// installed-grants surface, and only then arms. Arming against a set nobody
/// has inspected is how a rollout becomes an outage.
///
/// Every disposition except a park appends one `grant.*` row, FIRE-AND-FORGET
/// (`append_or_log`) and AFTER the swap. Fail-closed would be the wrong
/// direction here, unlike `mesh.inference_served`: the consequential act has
/// already happened, and refusing an install because the audit write failed
/// would keep the OLDER set — which, revocation being by omission, means
/// keeping strictly MORE authority, including the grants the operator was
/// revoking.
///
/// `sweep` is the mesh supervisor's install-triggered sweep wake (gortyn/1.1
/// Chunk D, ADR 0029 decision 4): fired on the `Installed` arm ONLY, after
/// the swap and before the audit append, so a revocation-by-omission tears
/// down its live streams without waiting out a poll tick. It sits HERE, on
/// the one gate, rather than on the file poller, so every delivery source —
/// file today, the coordinator arms when they land — inherits it without
/// remembering to. `None` is the rig posture (and a stopped supervisor's):
/// the every-tick sweep remains the load-bearing backstop.
pub(crate) async fn install_grant_set(
    plane: &GrantPlane,
    audit: &dyn AuditLog,
    root_pub_sec1: &[u8],
    bytes: &[u8],
    source: GrantSetSource,
    sweep: Option<&GrantSweepClient>,
    serve_agent: bool,
) -> GrantSetOutcome {
    let Some(seat) = plane.seat_device_uuid() else {
        // DEBUG, not WARN: on a seat that is simply not enrolled this is the
        // steady state and every tick would repeat it. Named all the same —
        // "the grant set is right there and nothing installed it" is otherwise
        // debugged against the wrong artifact entirely.
        tracing::debug!(
            target: "grants",
            source = %source,
            "no installed snapshot binds this seat's endpoint id, so no grant set can be \
             scope-verified yet; parked"
        );
        return GrantSetOutcome::Parked;
    };
    let set = match GrantSet::decode(bytes) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                target: "grants",
                reason = REJECT_REASON_DECODE,
                error = %e,
                source = %source,
                "grant_set_rejected"
            );
            audit_rejection(audit, REJECT_REASON_DECODE, source, 0, 0).await;
            return GrantSetOutcome::Rejected {
                reason: REJECT_REASON_DECODE,
            };
        }
    };
    let verified = match verify_grant_set(&set, root_pub_sec1, &seat) {
        Ok(v) => v,
        Err(e) => {
            // A set composed for another seat is the refusal an operator is
            // likeliest to misread as "no set at all" — so name both seats.
            // Re-decoding the payload for the log is sound precisely here: the
            // scope gate sits AFTER the signature check, so by the time this
            // arm can be `ScopeMismatch` the payload is the root's own signed
            // statement, not an attacker's free text.
            let scope = matches!(e, GrantError::ScopeMismatch)
                .then(|| GrantSetPayload::decode(set.payload.as_slice()).ok())
                .flatten()
                .and_then(|p| p.scope_device_uuid);
            tracing::warn!(
                target: "grants",
                reason = e.reason(),
                seat,
                composed_for = scope.as_deref().unwrap_or("-"),
                source = %source,
                "grant_set_rejected"
            );
            // Both sequences stay 0: the candidate's payload is unauthenticated
            // on every arm that reaches here (the signature check is what
            // separates this from the rollback arm below), and copying a `seq`
            // out of it would put an attacker-chosen number on the hash chain.
            audit_rejection(audit, e.reason(), source, 0, 0).await;
            return GrantSetOutcome::Rejected { reason: e.reason() };
        }
    };
    // Read off before the move: the gate consumes the set, and the disposition
    // carries only the sequence and the revocation diff.
    let issued_at_unix = verified.issued_at_unix();
    let records_verified = u32::try_from(verified.records().len()).unwrap_or(u32::MAX);
    let dropped_unverifiable = u32::try_from(verified.dropped_unverifiable()).unwrap_or(u32::MAX);
    let dropped_duplicate_ids = verified.dropped_duplicate_ids().to_vec();
    let refresh_interval_secs = verified.refresh_interval_secs().unwrap_or(0);
    let scope_device_uuid = verified.scope_device_uuid().unwrap_or_default().to_owned();

    // Capture the exact candidate before moving it into the install gate. The
    // warning describes this installation even if another source races it.
    #[cfg(feature = "mesh")]
    let warning_sets = serve_agent.then(|| (plane.installed(), verified.clone()));
    #[cfg(not(feature = "mesh"))]
    let _ = serve_agent;
    match plane.install_if_greater(verified) {
        GrantSetDisposition::Installed {
            seq,
            revoked_grant_ids,
        } => {
            #[cfg(feature = "mesh")]
            if let Some((previous, installed)) = warning_sets {
                crate::mesh_agent::warn_changed_requester_rows(
                    plane,
                    &installed,
                    previous.as_deref(),
                );
            }
            tracing::info!(
                target: "grants",
                seq,
                issued_at = issued_at_unix,
                records = records_verified,
                // Surfaced rather than swallowed: a dropped record is a grant
                // the operator believes they issued and the seat will never
                // honour, and duplicates mean two records claimed one ledger
                // key. Both are signer bugs that otherwise present as "the
                // grant just doesn't work".
                dropped_unverifiable,
                dropped_duplicate_ids = dropped_duplicate_ids.len(),
                revoked = revoked_grant_ids.len(),
                seat,
                source = %source,
                "grant_set_installed"
            );
            // Enforcement before bookkeeping: the wake goes out ahead of the
            // audit await so a slow chain write never delays a teardown the
            // operator just signed for.
            if let Some(sweep) = sweep {
                sweep.grant_set_installed().await;
            }
            audit
                .append_or_log(build_event(
                    audit_proto::GrantSetInstalledPayload {
                        seq,
                        issued_at_unix,
                        records_verified,
                        dropped_unverifiable,
                        dropped_duplicate_ids,
                        refresh_interval_secs,
                        scope_device_uuid,
                        seat_device_uuid: seat,
                        authority_key_hex: hex(root_pub_sec1),
                        revoked_grant_ids,
                        source: source.as_str().to_owned(),
                    },
                    None,
                    None,
                    None,
                    None,
                ))
                .await;
            GrantSetOutcome::Installed { seq }
        }
        GrantSetDisposition::RollbackRefused { current, candidate } => {
            tracing::warn!(
                target: "grants",
                reason = REJECT_REASON_ROLLBACK,
                current,
                candidate,
                source = %source,
                "grant_set_rejected"
            );
            // The one arm where both sequences ARE authenticated: the candidate
            // cleared its root signature before the gate saw it.
            audit_rejection(audit, REJECT_REASON_ROLLBACK, source, current, candidate).await;
            GrantSetOutcome::RollbackRefused { current, candidate }
        }
    }
}

/// One `grant.set_rejected` row. Kernel-initiated (all-`None` actors): no
/// session delivers a grant set.
async fn audit_rejection(
    audit: &dyn AuditLog,
    reason: &str,
    source: GrantSetSource,
    current_seq: u64,
    candidate_seq: u64,
) {
    audit
        .append_or_log(build_event(
            audit_proto::GrantSetRejectedPayload {
                reason: reason.to_owned(),
                source: source.as_str().to_owned(),
                current_seq,
                candidate_seq,
            },
            None,
            None,
            None,
            None,
        ))
        .await;
}

/// The file source's per-tick state: the last bytes read, so a steady state —
/// and a steadily-BAD file — is silent.
pub(crate) struct GrantSetPoller {
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
    root_pub_sec1: Vec<u8>,
    last_bytes: Option<Vec<u8>>,
    /// The supervisor's install-triggered sweep wake, handed through to the
    /// gate on every install attempt. `None` on rigs without a supervisor.
    sweep: Option<GrantSweepClient>,
    serve_agent: bool,
    /// The clock the aging band is judged against.
    ///
    /// A field rather than a direct `now_unix()` call, because the band is the
    /// one thing this type computes from the clock instead of from its input
    /// bytes. A fixture dates its sets and certs from a fixed constant, so a
    /// hard-wired wall clock would make "is this set in the band" depend on the
    /// date the suite happens to run — a test that passes today and starts
    /// failing on a Tuesday months from now. Everything else here is judged
    /// from the artifact.
    clock: fn() -> u64,
}

impl GrantSetPoller {
    pub(crate) fn new(
        plane: Arc<GrantPlane>,
        audit: Arc<dyn AuditLog>,
        root_pub_sec1: Vec<u8>,
    ) -> Self {
        Self {
            plane,
            audit,
            root_pub_sec1,
            last_bytes: None,
            sweep: None,
            serve_agent: false,
            clock: super::now_unix,
        }
    }

    /// Wire the supervisor's install-triggered sweep wake (production always
    /// does; rigs without a supervisor stay `None`).
    fn with_sweep(mut self, sweep: Option<GrantSweepClient>) -> Self {
        self.sweep = sweep;
        self
    }

    fn with_serve_agent(mut self, serve_agent: bool) -> Self {
        self.serve_agent = serve_agent;
        self
    }

    /// Pin the aging band's clock (tests only — production is the wall clock).
    #[cfg(test)]
    fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// One poll tick. `bytes` is the artifact's current content (`None` =
    /// absent or unreadable — keep the installed set and keep polling, the
    /// `on_tick` snapshot contract). Returns the outcome iff the gate ran.
    ///
    /// Byte-identical redelivery is absorbed HERE rather than in the plane's
    /// install gate, which is the same split the snapshot path uses
    /// (`last_snapshot_bytes` at the tick, ahead of the gate): re-verifying an
    /// unchanged file every few seconds is signature work for nothing, and its
    /// disposition would be `RollbackRefused` — an alarm about the operator's
    /// own current set. It is also what holds the audit chain to one
    /// `grant.set_*` row per DELIVERED ARTIFACT rather than one per tick.
    pub(crate) async fn on_tick(&mut self, bytes: Option<Vec<u8>>) -> Option<GrantSetOutcome> {
        let outcome = self.install_tick(bytes).await;
        // AFTER the install attempt, so the tick that lands a fresher set
        // judges the set it just installed rather than the one it replaced —
        // and, since that arm re-arms the latch, stays correctly quiet about
        // it. Outside the early returns above, because the band's whole point
        // is the seat where nothing is arriving.
        self.check_aging().await;
        outcome
    }

    /// The install half of a tick — the artifact's own early returns.
    async fn install_tick(&mut self, bytes: Option<Vec<u8>>) -> Option<GrantSetOutcome> {
        let bytes = bytes?;
        if self.last_bytes.as_deref() == Some(bytes.as_slice()) {
            return None;
        }
        let outcome = install_grant_set(
            &self.plane,
            self.audit.as_ref(),
            &self.root_pub_sec1,
            &bytes,
            GrantSetSource::File,
            self.sweep.as_ref(),
            self.serve_agent,
        )
        .await;
        // Remember the bytes on every verdict EXCEPT a park. A rejected file
        // must not re-log every tick — but a park is not a verdict about these
        // bytes at all: the seat could not name itself, and the tick after the
        // supervisor installs the snapshot must judge the very same file.
        if outcome != GrantSetOutcome::Parked {
            self.last_bytes = Some(bytes);
        }
        Some(outcome)
    }

    /// One `grant.set_aging` row on entering the advisory band, in EVERY
    /// posture including `off` (gortyn/1.1 Rider 2).
    ///
    /// An unarmed seat is precisely the one whose stale set has never denied
    /// anything, so no verdict row exists to notice — and an operator about to
    /// arm needs the warning most. The plane's latch makes this once per
    /// installed set rather than once per tick; `append_or_log` because a lost
    /// advisory row must never take the poller down.
    async fn check_aging(&self) {
        let Some(report) = self
            .plane
            .aging_check((self.clock)(), self.plane.seat_cert_not_after())
        else {
            return;
        };
        tracing::warn!(
            target: "grants",
            seq = report.seq,
            age_secs = report.age_secs,
            effective_ceiling_secs = report.effective_ceiling_secs,
            ceiling_source = report.ceiling_source,
            cert_not_after_unix = report.cert_not_after_unix,
            "the installed grant set is over halfway to its staleness ceiling; \
             re-run the ceremony before it starts denying"
        );
        self.audit
            .append_or_log(build_event(
                audit_proto::GrantSetAgingPayload {
                    seq: report.seq,
                    issued_at_unix: report.issued_at_unix,
                    age_secs: report.age_secs,
                    effective_ceiling_secs: report.effective_ceiling_secs,
                    ceiling_source: report.ceiling_source.to_owned(),
                    cert_not_after_unix: report.cert_not_after_unix,
                },
                None,
                None,
                None,
                None,
            ))
            .await;
    }
}

/// Poll the grant-set artifact on the snapshot cadence (gortyn/1.1).
///
/// The first tick fires immediately (tokio's interval contract, the
/// `reconcile_pools` idiom) so a seat that restarts with a set installs it now
/// rather than a cadence later. It will usually PARK: the mesh supervisor's own
/// first tick has not necessarily landed the snapshot yet, so the seat cannot
/// name itself — which is exactly why a park does not consume the bytes.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn grant_set_file_task(
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
    root_pub_sec1: Vec<u8>,
    set_path: PathBuf,
    interval: Duration,
    sweep: Option<GrantSweepClient>,
    serve_agent: bool,
    shutdown: CancellationToken,
) {
    let mut poller = GrantSetPoller::new(plane, audit, root_pub_sec1)
        .with_sweep(sweep)
        .with_serve_agent(serve_agent);
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Astra review A8-02: one WARN per refused grant-set file, not one per tick.
    let mut refusals = proxenos_ipc::RefusalLatch::default();
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = ticker.tick() => {
                // An absent or unreadable file is `None` — the not-yet-delivered
                // steady state, not an error to report. A file that fails
                // custody (Windows: it, or the directory holding it, grants
                // another principal) is `None` too, so the installed set stays,
                // and that IS reported, once per refused file.
                let path = set_path.clone();
                // The read and, when it failed, the file's stamp: both
                // blocking, both off the async thread.
                let (read, stamp) = tokio::task::spawn_blocking(move || {
                    let read = proxenos_ipc::read_trusted_file_and_dir(&path);
                    let stamp = read
                        .as_ref()
                        .err()
                        .filter(|e| proxenos_ipc::custody_refusal(e).is_some())
                        .and_then(|_| proxenos_ipc::file_stamp(&path));
                    (read, stamp)
                })
                .await
                .unwrap_or_else(|e| (Err(std::io::Error::other(e)), None));
                let (bytes, refused) = refusals.judge(read, stamp);
                if let Some(refusal) = refused {
                    tracing::warn!(
                        target: "grants",
                        set_path = %set_path.display(),
                        "grant set file not installed: {refusal} The installed grant set, if \
                         any, stays, so a newer one, a revocation included, takes no effect \
                         until this file is fixed"
                    );
                }
                poller.on_tick(bytes).await;
            }
        }
    }
    tracing::debug!(target: "grants", "grant-set file poller stopped");
}

/// The grant set's boot read (Astra review A8-02), before any task starts:
/// a set that is there but cannot be read refuses startup, like the root and
/// snapshot reads in `MeshSupervisor::start` — one the custody check refuses
/// (Windows: the file, or the directory holding it, grants another
/// principal; an absent set beside a directory out of custody included), and
/// any other failed read (the Astra pre-check), one another process still
/// holds after the bounded retry included (the Astra delta). Only an ABSENT
/// set is no error (saga's): the poller's first tick, at once, reads it again
/// through the same check. These bytes are not kept.
pub(crate) async fn refuse_grant_set_out_of_custody(set_path: &Path) -> anyhow::Result<()> {
    boot_grant_set_verdict(
        set_path,
        proxenos_ipc::read_trusted_file_and_dir_at_boot(set_path).await,
    )
}

/// [`refuse_grant_set_out_of_custody`]'s judgment, platform-neutral so its
/// table runs on every lane: a set read, or one absent, starts; every other
/// failure refuses.
fn boot_grant_set_verdict(set_path: &Path, read: std::io::Result<Vec<u8>>) -> anyhow::Result<()> {
    match read {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => {
            Err(anyhow::Error::new(e)
                .context(format!("read the grant set at {}", set_path.display())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification};
    use proxenos_grants::binding::SshAdmissionBindingV1;
    use proxenos_grants::{Binding, GrantClass, GrantLedger, LedgerError, encode_binding};
    use proxenos_kernel::EnforcePosture;
    use proxenos_mesh_cert::{
        AuthorizedSet, CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
        GrantRecord, GrantRecordPayload, MeshRoot, VerifierPolicy,
    };
    use std::sync::{Mutex, RwLock};

    const NOW: u64 = 1_800_000_000;
    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const OTHER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";

    /// An audit log that keeps what it was handed. The assertions here are
    /// about the ROW, not about a returned struct — an install that computes
    /// the right facts and appends the wrong ones is exactly the defect these
    /// kinds exist to prevent, and only the appended event can catch it.
    #[derive(Default)]
    struct RecordingAudit(Mutex<Vec<AuditEvent>>);

    impl RecordingAudit {
        fn kinds(&self) -> Vec<String> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .map(|e| e.kind.clone())
                .collect()
        }

        /// The single appended event, decoded as `P`. Panics unless exactly one
        /// row was appended — "which of the three did it write" is half the
        /// assertion.
        fn sole<P: proxenos_audit::AuditPayload + Default>(&self) -> P {
            let events = self.0.lock().unwrap();
            let [event] = events.as_slice() else {
                panic!("expected exactly one audit row, got {:?}", self.kinds());
            };
            assert_eq!(event.kind, P::KIND);
            P::decode(event.payload.as_slice()).expect("decode payload")
        }

        /// The most recent appended event, decoded as `P` — for the one tick
        /// that legitimately appends two rows (an install that also enters the
        /// aging band).
        fn last<P: proxenos_audit::AuditPayload + Default>(&self) -> P {
            let events = self.0.lock().unwrap();
            let event = events.last().expect("no audit row was appended");
            assert_eq!(event.kind, P::KIND, "wrong kind appended last");
            P::decode(event.payload.as_slice()).expect("decode payload")
        }
    }

    #[async_trait::async_trait]
    impl AuditLog for RecordingAudit {
        async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
            let entry = AuditEntry {
                id: uuid::Uuid::now_v7(),
                sequence: self.0.lock().unwrap().len() as u64,
                timestamp: time::OffsetDateTime::now_utc(),
                event_kind: event.kind.clone(),
                actor_user: event.actor_user,
                actor_session: event.actor_session,
                actor_task: event.actor_task,
                actor_sandbox: event.actor_sandbox,
                payload: event.payload.clone(),
            };
            self.0.lock().unwrap().push(event);
            // Succeeds, so the tests exercise the path a healthy seat takes;
            // `append_or_log`'s failure arm is the audit crate's own contract.
            Ok(entry)
        }
        // The installer only ever appends. Panicking rather than returning an
        // empty result keeps a future reader from mistaking this double for a
        // queryable log.
        async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            panic!("the grant-set installer never queries the audit log")
        }
        async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
            panic!("the grant-set installer never verifies the chain")
        }
    }

    #[cfg(feature = "mesh")]
    #[tokio::test]
    async fn serving_warns_when_peer_grants_first_land_and_change() {
        use proxenos_grants::SshSigningBindingV1;
        use proxenos_mesh_cert::GRANT_SSH_SIGNING_PROFILE_V1;
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global: a second global install panics under a
        // shared-process runner (plain `cargo test`, `gate.sh`'s fallback), and a
        // global sink would count other tests' lines (gortyn/4.6 review F-51).
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let mut rig = Rig::new();
        rig.enroll();
        rig.plane = Arc::new(GrantPlane::new(
            Arc::new(NeverSpends),
            rig.authorized.clone(),
            endpoint(1),
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            3600,
            EnforcePosture::Off,
        ));
        crate::mesh_agent::warn_live_requester_rows(&rig.plane);
        let now = super::super::now_unix();
        let record = |namespace: &str, not_before_unix: u64| {
            rig.root
                .mint_grant_record(
                    GRANT_SSH_SIGNING_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                        grant_id: "peer-signing".into(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::SshSigning.discriminant(),
                        binding: encode_binding(&Binding::SshSigningV1(SshSigningBindingV1 {
                            requester_device_uuids: vec![OTHER.into()],
                            key_fingerprints: vec![
                                "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
                            ],
                            kinds: vec!["sshsig".into()],
                            sshsig_namespaces: vec![namespace.into()],
                            ..Default::default()
                        }))
                        .unwrap(),
                        not_before_unix,
                        expires_at_unix: now + 3600,
                        use_count: None,
                        human_in_loop: false,
                    },
                )
                .unwrap()
        };
        let first = record("git", now - 60);
        let changed = record("file", now - 60);
        let mut poller = rig.poller_at(|| NOW).with_serve_agent(true);
        let future = record("scheduled", now + 600);
        for (seq, record) in [
            (1, first.clone()),
            (2, first),
            (3, changed),
            (4, future.clone()),
            (5, future),
        ] {
            let bytes = rig
                .root
                .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![record])
                .unwrap()
                .encode_to_vec();
            assert_eq!(
                poller.on_tick(Some(bytes.clone())).await,
                Some(GrantSetOutcome::Installed { seq })
            );
            assert!(poller.on_tick(Some(bytes)).await.is_none());
        }
        // A seat that is not serving installs the same authority silently.
        let bytes = rig
            .root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                6,
                now,
                None,
                None,
                vec![record("off", now - 60)],
            )
            .unwrap()
            .encode_to_vec();
        let mut not_serving = rig.poller_at(|| NOW);
        assert_eq!(
            not_serving.on_tick(Some(bytes)).await,
            Some(GrantSetOutcome::Installed { seq: 6 })
        );
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(logs.matches("NO grant set is installed").count(), 1);
        assert_eq!(
            logs.matches("record names a PEER requester").count(),
            3,
            "initial, changed and future peer records must WARN; unchanged delivery must not repeat them"
        );
        assert!(logs.contains(OTHER));
        assert!(logs.contains("peer-signing"));
        assert!(logs.contains("namespaces=file"));
        assert!(logs.contains("namespaces=scheduled"));
        assert!(logs.contains("valid_now=false"));
        assert!(logs.contains(&format!("not_before_unix={}", now + 600)));
        assert!(logs.contains("any_destination=false"));
    }

    /// One `ssh-signing` record naming `requesters`, as a signed set's bytes.
    #[cfg(feature = "mesh")]
    fn signing_set_bytes(rig: &Rig, seq: u64, requesters: &[&str]) -> Vec<u8> {
        use proxenos_grants::SshSigningBindingV1;
        use proxenos_mesh_cert::GRANT_SSH_SIGNING_PROFILE_V1;
        let now = super::super::now_unix();
        let record = rig
            .root
            .mint_grant_record(
                GRANT_SSH_SIGNING_PROFILE_V1,
                GrantRecordPayload {
                    format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                    grant_id: format!("signing-{seq}"),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GrantClass::SshSigning.discriminant(),
                    binding: encode_binding(&Binding::SshSigningV1(SshSigningBindingV1 {
                        allow_self_requester: requesters.contains(&SEAT),
                        requester_device_uuids: requesters.iter().map(|r| (*r).into()).collect(),
                        key_fingerprints: vec![
                            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
                        ],
                        kinds: vec!["sshsig".into()],
                        sshsig_namespaces: vec!["git".into()],
                        ..Default::default()
                    }))
                    .unwrap(),
                    not_before_unix: now - 60,
                    expires_at_unix: now + 3600,
                    use_count: None,
                    human_in_loop: false,
                },
            )
            .unwrap();
        rig.root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, now, None, None, vec![record])
            .unwrap()
            .encode_to_vec()
    }

    /// **gortyn/4.6 review F-30.** On a fresh seat the first grant install can
    /// land before the first local client, when the plane has no subject: the
    /// install-time P4-28 WARN then says only "no subject user". The subject's
    /// LATCH must restate the peer rows, or that authority goes live silently.
    /// The hook is registered by the key-holding handler itself, so the pin
    /// builds one.
    #[cfg(feature = "mesh")]
    #[tokio::test]
    async fn serving_warns_the_peer_rows_once_the_subject_latches_after_the_install() {
        let log = tempfile::NamedTempFile::new().unwrap();
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let rig = Rig::new();
        rig.enroll();
        assert_eq!(rig.plane.subject_user(), None, "a seat nobody has used yet");
        let pins = tempfile::tempdir().unwrap();
        let _handler = crate::mesh_agent::KernelAgentHandler::new(
            rig.plane.clone(),
            rig.audit.clone(),
            Arc::new(proxenos_kernel::ssh::SshPinStore::new(pins.path())),
            pins.path().join("upstream.sock"),
            endpoint(1),
            tokio_util::task::TaskTracker::new(),
        );
        let mut poller = rig.poller_at(|| NOW).with_serve_agent(true);
        assert_eq!(
            poller
                .on_tick(Some(signing_set_bytes(&rig, 1, &[OTHER])))
                .await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        let before = std::fs::read_to_string(log.path()).unwrap();
        assert!(before.contains("has no subject user"), "{before}");
        assert_eq!(before.matches("record names a PEER requester").count(), 0);

        rig.plane
            .observe_subject(proxenos_types::UserId(USER.parse().unwrap()));
        // A re-observation is not a second latch.
        rig.plane
            .observe_subject(proxenos_types::UserId(USER.parse().unwrap()));
        let after = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(
            after.matches("record names a PEER requester").count(),
            1,
            "the first latch restates the installed peer authority, once: {after}"
        );
        assert!(after.contains(&format!("requesters={OTHER}")));
    }

    /// **gortyn/4.6 review F-31.** This seat's OWN uuid in a record's
    /// requester list is not a PEER requester: a record naming only this seat
    /// is not WARNed as peer authority (and leaves "no peer can be served"
    /// standing), and a mixed list names only its peers.
    #[cfg(feature = "mesh")]
    #[tokio::test]
    async fn serving_does_not_warn_a_self_only_requester_row_as_a_peer() {
        let log = tempfile::NamedTempFile::new().unwrap();
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let mut rig = Rig::new();
        rig.enroll();
        rig.plane = Arc::new(GrantPlane::new(
            Arc::new(NeverSpends),
            rig.authorized.clone(),
            endpoint(1),
            Some(proxenos_types::UserId(USER.parse().unwrap())),
            3600,
            EnforcePosture::Off,
        ));
        let mut poller = rig.poller_at(|| NOW).with_serve_agent(true);
        assert_eq!(
            poller
                .on_tick(Some(signing_set_bytes(&rig, 1, &[SEAT])))
                .await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(
            logs.matches("record names a PEER requester").count(),
            0,
            "a self-only requester row names no peer: {logs}"
        );
        assert!(
            logs.contains("no peer can be served yet"),
            "and the seat still says no peer can be served: {logs}"
        );

        assert_eq!(
            poller
                .on_tick(Some(signing_set_bytes(&rig, 2, &[SEAT, OTHER])))
                .await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(logs.matches("record names a PEER requester").count(), 1);
        assert!(
            logs.contains(&format!("requesters={OTHER} ")),
            "only the peer is named: {logs}"
        );
    }

    /// **gortyn/4.6 review F-51.** No code under `crates/*/src` or
    /// `crates/*/tests` installs a GLOBAL tracing subscriber — neither by hand
    /// (`set_global_default`) nor through a builder's `.init()` /
    /// `.try_init()`, which install one too. Every such builder terminal is
    /// checked, even when its `tracing_subscriber` creation is more than 12
    /// lines away. Test code takes the thread-local
    /// `set_default` guard: a global install panics the second time in one
    /// process — plain `cargo test`, and `gate.sh`'s fallback when nextest is
    /// missing — and makes every log-counting assertion racy. Nextest's
    /// process-per-test hid both.
    ///
    /// Allowed: a binary's `src/main.rs` (production installs once, at
    /// startup), and the explicit [`ALLOWED`] sites below, each with its
    /// reason and its exact count, so a new install in those files still
    /// fails.
    #[test]
    fn no_source_installs_a_global_tracing_subscriber() {
        /// Files allowed a fixed number of builder `.try_init()` installs.
        /// The live sandbox suites install an env-filtered diagnostic
        /// subscriber for `--nocapture` runs: `try_init` never panics when
        /// one is already installed, and none of them asserts on log
        /// content, so neither failure the rule exists for can occur.
        const ALLOWED: &[(&str, usize)] = &[
            ("proxenos-sandbox/tests/integration/firecracker.rs", 4),
            ("proxenos-sandbox/tests/integration/native_macos_vm.rs", 1),
            ("proxenos-sandbox/tests/integration/native_windows_vm.rs", 1),
        ];
        fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    rs_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        /// The global installs in one source, by line (comments skipped).
        /// Every `.init()` / `.try_init()` outside a binary main needs review:
        /// a builder can be passed through a helper or configured far from
        /// its creation, so a nearby `subscriber` word is not a guard.
        fn installs(src: &str) -> usize {
            // Split so this test's own source is not a match.
            let by_hand = concat!("set_global", "_default(");
            let init = concat!(".in", "it()");
            let try_init = concat!(".try_in", "it()");
            src.lines()
                .map(str::trim_start)
                .filter(|line| !line.starts_with("//"))
                .filter(|line| {
                    line.contains(by_hand) || line.contains(init) || line.contains(try_init)
                })
                .count()
        }
        let crates = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
        let mut files = Vec::new();
        for krate in std::fs::read_dir(crates).expect("read crates/") {
            let krate = krate.expect("crate entry").path();
            rs_files(&krate.join("src"), &mut files);
            rs_files(&krate.join("tests"), &mut files);
        }
        for must in ["grants/install.rs", "tests/integration/firecracker.rs"] {
            assert!(
                files.iter().any(|f| f.ends_with(must)),
                "the scan must reach {must}, or it scanned the wrong tree"
            );
        }
        let mut offenders = Vec::new();
        for path in &files {
            let found = installs(&std::fs::read_to_string(path).expect("read source"));
            if found == 0 || path.ends_with("src/main.rs") {
                continue;
            }
            let allowed = ALLOWED
                .iter()
                .find(|(suffix, _)| path.ends_with(suffix))
                .map_or(0, |(_, count)| *count);
            if found != allowed {
                offenders.push(format!("{} ({found}, allowed {allowed})", path.display()));
            }
        }
        assert!(
            offenders.is_empty(),
            "a global tracing subscriber is installed in {offenders:?}; use \
             `tracing::subscriber::set_default` (a thread-local guard), or allow-list \
             the site with its reason"
        );
        // The needle must see the forms it exists for (the probes are split
        // with `concat!` so this file is not its own match).
        assert_eq!(
            installs(concat!("tracing_subscriber::fmt()\n    .in", "it();")),
            1
        );
        assert_eq!(
            installs(concat!("let _ = tracing_subscriber::fmt().try_in", "it();")),
            1
        );
        assert_eq!(
            installs(concat!("tracing::subscriber::set_global", "_default(x)")),
            1
        );
        assert_eq!(
            installs(concat!("builder.in", "it();")),
            1,
            "a builder can be initialized far from its tracing_subscriber creation"
        );
        assert_eq!(
            installs(concat!("// tracing_subscriber::fmt().in", "it();")),
            0
        );
    }

    /// A ledger that refuses every spend. Install never reaches the ledger —
    /// the verdict path lands with the enforcement points — but `GrantPlane`
    /// requires one, and refusing is the fail-closed choice for a seam under
    /// test by accident rather than by design.
    struct NeverSpends;

    #[async_trait::async_trait]
    impl GrantLedger for NeverSpends {
        async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
            Ok(false)
        }
    }

    /// The endpoint id [`Rig::enroll`] binds to the nth member.
    fn endpoint(n: u8) -> [u8; 32] {
        let mut id = [0u8; 32];
        id[0] = n;
        id
    }

    /// The plane plus the two handles the production wiring owns separately:
    /// the membership set the mesh supervisor writes (so a test can enrol the
    /// seat mid-run, which is the ordering every real seat goes through) and
    /// the root that stands in for the phone. The ~30 lines of fixture are
    /// DUPLICATED from `proxenos-grants`' rather than shared, per the repo's
    /// duplicate-over-cross-crate-test-deps convention — `src/inference.rs`
    /// does exactly this for `member_payload`/`snapshot_bytes`.
    struct Rig {
        plane: Arc<GrantPlane>,
        audit: Arc<RecordingAudit>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        root: MeshRoot,
    }

    impl Rig {
        /// A seat that is NOT yet enrolled — the state every daemon boots into.
        fn new() -> Self {
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let plane = Arc::new(GrantPlane::new(
                Arc::new(NeverSpends),
                authorized.clone(),
                endpoint(1),
                None,
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                EnforcePosture::Off,
            ));
            Self {
                plane,
                audit: Arc::new(RecordingAudit::default()),
                authorized,
                root: MeshRoot::generate(),
            }
        }

        /// Run the gate the way the poller does, with this rig's audit log.
        async fn install(&self, bytes: &[u8]) -> GrantSetOutcome {
            install_grant_set(
                &self.plane,
                self.audit.as_ref(),
                &self.root_pub(),
                bytes,
                GrantSetSource::File,
                None,
                false,
            )
            .await
        }

        /// Land a snapshot binding [`SEAT`] to this process's endpoint id —
        /// what the mesh supervisor's install gate does on its first tick.
        fn enroll(&self) {
            let certs: Vec<_> = [SEAT, OTHER]
                .iter()
                .enumerate()
                .map(|(i, dev)| {
                    self.root
                        .mint(CertPayload {
                            format_version: 0,
                            endpoint_id: endpoint((i + 1) as u8).to_vec(),
                            device_uuid: (*dev).to_owned(),
                            role: String::new(),
                            allowed_routes: vec![],
                            chain_depth: 1,
                            // Long-lived deliberately. A cert lapsing tomorrow
                            // is a real aging-band trigger, and these tests are
                            // about the install gate — a one-day fixture cert
                            // would put every one of them in the band.
                            not_after_unix: NOW + 180 * 86_400,
                            capability_pubkey: vec![],
                            transport_key_kind: 0,
                            not_before_unix: NOW - 86_400,
                            key_provenance: 0,
                            issuer_key_sec1: vec![],
                            user_id: String::new(),
                        })
                        .expect("mint cert")
                })
                .collect();
            let snapshot = self
                .root
                .sign_snapshot(1, &certs, &[])
                .expect("sign snapshot");
            *self
                .authorized
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = AuthorizedSet::from_snapshot(
                &snapshot,
                &self.root.root_public_sec1(),
                NOW,
                VerifierPolicy::AllowDevSoftware,
            )
            .expect("snapshot");
        }

        fn root_pub(&self) -> Vec<u8> {
            self.root.root_public_sec1()
        }

        /// A poller over this rig, with the aging band's clock PINNED to `at`.
        /// Every fixture set and cert is dated from [`NOW`], so a wall-clock
        /// poller would judge their band against whatever date the suite runs
        /// on — `NOW` itself is the "nothing has aged yet" reading.
        fn poller_at(&self, at: fn() -> u64) -> GrantSetPoller {
            GrantSetPoller::new(self.plane.clone(), self.audit.clone(), self.root_pub())
                .with_clock(at)
        }

        /// A record-free set at `seq`, as it arrives on the wire. Records would
        /// only be noise wherever the install gate keys on the sequence alone.
        fn set_bytes(&self, seq: u64, scope: Option<&str>) -> Vec<u8> {
            self.set_bytes_from(&self.root, seq, scope, vec![])
        }

        /// A set at `seq` carrying one minimal admission record per id.
        fn set_bytes_with(&self, seq: u64, ids: &[&str]) -> Vec<u8> {
            let records = ids.iter().map(|id| self.record(id)).collect();
            self.set_bytes_from(&self.root, seq, None, records)
        }

        fn record(&self, grant_id: &str) -> GrantRecord {
            let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                dialer_device_uuids: vec![OTHER.into()],
                target_services: vec!["ssh".into()],
            }))
            .expect("fixture binding");
            self.root
                .mint_grant_record(
                    GRANT_SSH_ADMISSION_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                        grant_id: grant_id.to_owned(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::SshAdmission.discriminant(),
                        binding,
                        not_before_unix: NOW - 60,
                        expires_at_unix: NOW + 3600,
                        use_count: None,
                        human_in_loop: false,
                    },
                )
                .expect("mint record")
        }

        fn set_bytes_from(
            &self,
            root: &MeshRoot,
            seq: u64,
            scope: Option<&str>,
            records: Vec<GrantRecord>,
        ) -> Vec<u8> {
            root.sign_grant_set(GRANT_SET_PROFILE_V1, seq, NOW, scope, None, records)
                .expect("sign set")
                .encode_to_vec()
        }

        fn installed_seq(&self) -> Option<u64> {
            self.plane.installed().map(|s| s.seq())
        }
    }

    /// The park is the ordering EVERY seat goes through: the grant poller's
    /// first tick is immediate and the mesh supervisor's snapshot install has
    /// not necessarily landed, so the seat cannot yet name itself. Consuming
    /// the bytes there would strand a perfectly good set until the operator
    /// touched the file.
    #[tokio::test]
    async fn a_park_retries_the_same_bytes_and_an_installed_set_is_never_reverified() {
        let rig = Rig::new();
        let mut poller = rig.poller_at(|| NOW);
        let bytes = rig.set_bytes(2, None);

        assert_eq!(
            poller.on_tick(Some(bytes.clone())).await,
            Some(GrantSetOutcome::Parked),
            "an unenrolled seat cannot scope-verify anything"
        );
        assert_eq!(rig.installed_seq(), None);
        assert!(
            rig.audit.kinds().is_empty(),
            "a park has judged nothing, so it records nothing — auditing it would \
             put a row on every unenrolled seat's every tick"
        );

        rig.enroll();
        assert_eq!(
            poller.on_tick(Some(bytes.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 2 }),
            "the SAME bytes must be judged once the seat has a name"
        );

        // Unchanged bytes never reach the gate again: re-verifying a signature
        // every tick is work for nothing, and the disposition would be
        // RollbackRefused — an alarm about the operator's own current set.
        assert_eq!(poller.on_tick(Some(bytes.clone())).await, None);
        assert_eq!(rig.installed_seq(), Some(2));

        // An absent/unreadable file keeps the installed set AND the memo.
        assert_eq!(poller.on_tick(None).await, None);
        assert_eq!(poller.on_tick(Some(bytes)).await, None);
        assert_eq!(rig.installed_seq(), Some(2));
        assert_eq!(
            rig.audit.kinds(),
            vec!["grant.set_installed".to_owned()],
            "one row per delivered artifact, not one per tick"
        );
    }

    /// The band's WIRING: a tick past half the ceiling appends one
    /// `grant.set_aging` carrying the plane's numbers, and later ticks are
    /// silent. Runs on an `off` seat — the posture where no verdict row would
    /// ever have surfaced the problem.
    #[tokio::test]
    async fn an_aging_set_records_one_advisory_row_and_then_goes_quiet() {
        const HALF_CEILING: u64 = proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS / 2;
        let rig = Rig::new();
        rig.enroll();
        let mut poller = rig.poller_at(|| NOW + HALF_CEILING + 1);

        assert_eq!(
            poller.on_tick(Some(rig.set_bytes(1, None))).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert_eq!(
            rig.audit.kinds(),
            vec![
                "grant.set_installed".to_owned(),
                "grant.set_aging".to_owned()
            ],
            "the aging row lands AFTER the install row: the tick judges the set \
             it just installed"
        );
        let row: audit_proto::GrantSetAgingPayload = rig.audit.last();
        assert_eq!(row.seq, 1);
        assert_eq!(row.issued_at_unix, NOW);
        assert_eq!(row.age_secs, HALF_CEILING + 1);
        assert_eq!(
            row.effective_ceiling_secs,
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS
        );
        assert_eq!(row.ceiling_source, "local", "the set declared no cadence");
        assert_eq!(
            row.cert_not_after_unix,
            NOW + 180 * 86_400,
            "the seat's OWN deadline, resolved from the installed snapshot"
        );

        poller.on_tick(None).await;
        poller.on_tick(None).await;
        assert_eq!(
            rig.audit
                .kinds()
                .iter()
                .filter(|k| *k == "grant.set_aging")
                .count(),
            1,
            "latched: once per installed set, not once per tick — the band's \
             triggers only ever grow"
        );
    }

    /// The install row is the seat's record of an authorization-state change,
    /// so every fact a later incident needs has to be ON it — including the
    /// pinned anchor it verified against, without which a swapped
    /// `root-pub.sec1` is indistinguishable from a legitimate install.
    #[tokio::test]
    async fn the_install_row_carries_the_anchor_the_scope_and_the_signer_cadence() {
        let rig = Rig::new();
        rig.enroll();
        let signed = rig
            .root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                4,
                NOW,
                Some(SEAT),
                Some(3600),
                vec![rig.record("g-alpha")],
            )
            .expect("sign set");
        assert_eq!(
            rig.install(&signed.encode_to_vec()).await,
            GrantSetOutcome::Installed { seq: 4 }
        );

        let row: audit_proto::GrantSetInstalledPayload = rig.audit.sole();
        assert_eq!(row.seq, 4);
        assert_eq!(row.issued_at_unix, NOW);
        assert_eq!(row.records_verified, 1);
        assert_eq!(row.dropped_unverifiable, 0);
        assert!(row.dropped_duplicate_ids.is_empty());
        assert_eq!(row.refresh_interval_secs, 3600, "the signer's own cadence");
        assert_eq!(row.scope_device_uuid, SEAT);
        assert_eq!(row.seat_device_uuid, SEAT);
        assert_eq!(
            row.authority_key_hex,
            hex(&rig.root_pub()),
            "the anchor it verified against, not the anchor the set claimed"
        );
        assert!(
            row.revoked_grant_ids.is_empty(),
            "a first install has no previous set to diff"
        );
        assert_eq!(row.source, "file");
    }

    /// Revocation is by omission, so without this the chain says a count went
    /// down and nothing else. This is the `mesh.peer_removed` obligation,
    /// discharged as a field: one signed statement stays one row.
    #[tokio::test]
    async fn the_install_row_names_the_grants_the_new_set_revoked() {
        let rig = Rig::new();
        rig.enroll();
        assert_eq!(
            rig.install(&rig.set_bytes_with(1, &["g-alpha", "g-beta"]))
                .await,
            GrantSetOutcome::Installed { seq: 1 }
        );
        assert_eq!(
            rig.install(&rig.set_bytes_with(2, &["g-alpha"])).await,
            GrantSetOutcome::Installed { seq: 2 }
        );

        let rows = rig.audit.0.lock().unwrap();
        let latest = audit_proto::GrantSetInstalledPayload::decode(rows[1].payload.as_slice())
            .expect("decode");
        assert_eq!(latest.records_verified, 1);
        assert_eq!(
            latest.revoked_grant_ids,
            vec!["g-beta".to_owned()],
            "the chain names WHICH grant the operator revoked, not just that one fewer remains"
        );
    }

    /// A steadily-bad artifact is judged once, not once per tick — the log has
    /// to stay readable while the operator fixes it.
    #[tokio::test]
    async fn an_undecodable_artifact_is_rejected_once_and_leaves_the_installed_set() {
        let rig = Rig::new();
        rig.enroll();
        let mut poller = rig.poller_at(|| NOW);
        assert_eq!(
            poller.on_tick(Some(rig.set_bytes(1, None))).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );

        let junk = b"not a grant set".to_vec();
        assert_eq!(
            poller.on_tick(Some(junk.clone())).await,
            Some(GrantSetOutcome::Rejected {
                reason: REJECT_REASON_DECODE
            })
        );
        assert_eq!(poller.on_tick(Some(junk)).await, None, "judged once");
        assert_eq!(
            rig.installed_seq(),
            Some(1),
            "a rejection never disturbs the installed set"
        );
        assert_eq!(
            rig.audit.kinds(),
            vec![
                "grant.set_installed".to_owned(),
                "grant.set_rejected".to_owned()
            ],
            "and the bad file is recorded once, not once per tick"
        );
    }

    /// Astra review A8-02 and the operational review: a grant-set file the
    /// custody check refuses at a tick leaves the installed set exactly as an
    /// undecodable one does (keep last-good). The refused bytes never reach
    /// the gate, so a newer set in that file, a revocation included, takes no
    /// effect until it is fixed; the WARN says so, once. Unlike the decode
    /// rejection it appends no `grant.set_rejected` row (no reason names it).
    #[tokio::test]
    async fn a_refused_set_at_a_tick_keeps_the_installed_set_as_an_undecodable_one_does() {
        let path = Path::new("mesh/grant-set.bin");
        let refusal = || {
            std::io::Error::from(proxenos_ipc::CustodyRefusal {
                path: path.to_path_buf(),
                found: "its DACL grants BUILTIN\\Administrators (S-1-5-32-544)".to_string(),
                account: "S-1-5-21-1-2-3-1000".to_string(),
            })
        };
        let mut kept = Vec::new();
        for refused in [false, true] {
            let rig = Rig::new();
            rig.enroll();
            let mut poller = rig.poller_at(|| NOW);
            assert_eq!(
                poller.on_tick(Some(rig.set_bytes(1, None))).await,
                Some(GrantSetOutcome::Installed { seq: 1 }),
                "INSTRUMENT: the base install"
            );
            if refused {
                let mut latch = proxenos_ipc::RefusalLatch::default();
                let (bytes, warn) = latch.judge(Err(refusal()), None);
                assert!(warn.is_some() && bytes.is_none());
                assert_eq!(
                    poller.on_tick(bytes).await,
                    None,
                    "nothing reached the gate"
                );
                let (bytes, warn) = latch.judge(Err(refusal()), None);
                assert!(warn.is_none() && bytes.is_none(), "quiet on the next tick");
                assert_eq!(poller.on_tick(bytes).await, None);
                assert_eq!(rig.audit.kinds(), vec!["grant.set_installed".to_owned()]);
            } else {
                assert!(matches!(
                    poller.on_tick(Some(b"not a grant set".to_vec())).await,
                    Some(GrantSetOutcome::Rejected { .. })
                ));
            }
            kept.push(rig.installed_seq());
        }
        assert_eq!(
            kept,
            vec![Some(1), Some(1)],
            "the same outcome: last-good kept"
        );
    }

    /// Astra review A8-02 and the pre-check, the grant set's boot read: a set
    /// in custody and an absent one start (the poller's); a custody refusal
    /// and every other failed read refuse startup, naming the file.
    #[test]
    fn only_an_absent_or_readable_grant_set_starts_table() {
        use std::io::{Error, ErrorKind};
        let path = Path::new("/state/mesh/grant-set.bin");
        let refusal = Error::from(proxenos_ipc::CustodyRefusal {
            path: path.to_path_buf(),
            found: "its DACL grants Everyone (S-1-1-0)".to_string(),
            account: "S-1-5-21-1-2-3-1000".to_string(),
        });
        // (case, the read, refuses)
        let rows: Vec<(&str, std::io::Result<Vec<u8>>, bool)> = vec![
            ("in custody", Ok(b"set".to_vec()), false),
            ("absent", Err(Error::from(ErrorKind::NotFound)), false),
            (
                "a sharing violation (a live writer)",
                Err(Error::from_raw_os_error(32)),
                true,
            ),
            (
                "a failed read",
                Err(Error::other("the disk went away")),
                true,
            ),
            (
                "denied by the OS",
                Err(Error::from(ErrorKind::PermissionDenied)),
                true,
            ),
            ("refused custody", Err(refusal), true),
        ];
        for (case, read, refuses) in rows {
            let custody = read
                .as_ref()
                .err()
                .is_some_and(|e| proxenos_ipc::custody_refusal(e).is_some());
            match boot_grant_set_verdict(path, read) {
                Ok(()) => assert!(!refuses, "{case}"),
                Err(e) => {
                    assert!(refuses, "{case}: {e:#}");
                    let text = format!("{e:#}");
                    assert!(
                        text.contains("read the grant set at /state/mesh/grant-set.bin"),
                        "{case}: {text}"
                    );
                    assert!(
                        !custody || text.contains("is not in this daemon's custody"),
                        "{case}: {text}"
                    );
                }
            }
        }
    }

    /// Astra review A8-02, the call sites, on every lane: the poller reads
    /// through the custody reader off the async thread, judges the read with
    /// the latch, WARNs on a refusal and hands the tick the bytes, in that
    /// order; the boot check reads through the same reader.
    #[test]
    fn the_grant_set_is_read_through_the_custody_reader_at_boot_and_each_tick() {
        let code: String = include_str!("install.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let production = code
            .split_once(concat!("#[cfg(test)]\n", "mod tests {\n"))
            .expect("the test module")
            .0;
        assert!(!production.contains("fs::read("), "no plain read remains");
        let reader = concat!("proxenos_ipc::read_trusted_file", "_and_dir(");
        assert_eq!(production.matches(reader).count(), 1, "the tick");
        let task = production
            .split_once("pub(crate) async fn grant_set_file_task(")
            .expect("the poller")
            .1
            .split_once("\n}\n")
            .expect("the poller is unclosed")
            .0;
        let at = |needle: &str| {
            task.find(needle)
                .unwrap_or_else(|| panic!("the poller lacks `{needle}`: {task}"))
        };
        let latch = at("let mut refusals = proxenos_ipc::RefusalLatch::default();");
        let read = at(reader);
        let gated = at(".filter(|e| proxenos_ipc::custody_refusal(e).is_some())");
        let stamped = at(concat!("proxenos_ipc::file", "_stamp(&path)"));
        let judged = at("let (bytes, refused) = refusals.judge(read, stamp);");
        assert!(
            read < gated && gated < stamped && stamped < judged,
            "a stamp only for a refusal, taken off the async thread"
        );
        let warn = at("tracing::warn!(");
        let tick = at("poller.on_tick(bytes).await;");
        assert!(latch < read && read < judged && judged < warn && warn < tick);
        let boot = production
            .split_once("pub(crate) async fn refuse_grant_set_out_of_custody(")
            .expect("the boot check")
            .1
            .split_once("\n}\n")
            .unwrap()
            .0;
        // Whitespace-blind: rustfmt decides where the call wraps.
        let boot = boot.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            boot.contains(concat!(
                "boot_grant_set_verdict( set_path, proxenos_ipc::read_trusted_file",
                "_and_dir_at_boot(set_path).await, )"
            )) || boot.contains(concat!(
                "boot_grant_set_verdict(set_path, proxenos_ipc::read_trusted_file",
                "_and_dir_at_boot(set_path).await)"
            )),
            "the boot check reads through the retried reader: {boot}"
        );
    }

    /// Astra delta, the boot check's outcomes on every lane: reads another
    /// process held (a sharing violation, scripted) are retried, so a hold
    /// that lifts within the bound starts; one that does not refuses; an
    /// absent set starts (none yet); any other failure refuses.
    #[tokio::test]
    async fn a_held_grant_set_is_retried_then_starts_or_refuses_table() {
        use std::collections::VecDeque;
        use std::io::{Error, ErrorKind};
        let held = || Error::from_raw_os_error(proxenos_ipc::ERROR_SHARING_VIOLATION);
        let bound = proxenos_ipc::BOOT_READ_ATTEMPTS as usize;
        let path = Path::new("/state/mesh/grant-set.bin");
        // (case, the reads in order, starts)
        type Row = (&'static str, Vec<std::io::Result<Vec<u8>>>, bool);
        let rows: Vec<Row> = vec![
            (
                "held three times, then read",
                vec![Err(held()), Err(held()), Err(held()), Ok(b"set".to_vec())],
                true,
            ),
            (
                "held past the bound",
                (0..bound + 2).map(|_| Err(held())).collect(),
                false,
            ),
            ("absent", vec![Err(Error::from(ErrorKind::NotFound))], true),
            (
                "another failure",
                vec![Err(Error::from(ErrorKind::PermissionDenied))],
                false,
            ),
        ];
        for (case, reads, starts) in rows {
            let mut reads: VecDeque<std::io::Result<Vec<u8>>> = reads.into();
            let read = proxenos_ipc::retry_boot_read(
                || {
                    let read = reads.pop_front().expect("the script ran out");
                    async move { read }
                },
                |e| e.raw_os_error() == Some(proxenos_ipc::ERROR_SHARING_VIOLATION),
                Duration::ZERO,
            )
            .await;
            assert_eq!(boot_grant_set_verdict(path, read).is_ok(), starts, "{case}");
        }
    }

    /// Astra delta, the Windows glue of the retry: a grant set another
    /// process holds open without sharing it refuses startup once the bound
    /// runs out, naming the sharing violation; released within the bound, the
    /// same check starts.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_grant_set_held_by_another_handle_is_retried_then_refused() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        crate::custody_dir(tmp.path());
        let set = tmp.path().join("grant-set.bin");
        std::fs::write(&set, b"a set").unwrap();
        let exclusive = || {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&set)
                .unwrap()
        };
        let holder = exclusive();
        let refused = format!(
            "{:#}",
            refuse_grant_set_out_of_custody(&set).await.unwrap_err()
        );
        assert!(refused.contains("os error 32"), "{refused}");
        drop(holder);
        let holder = exclusive();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            drop(holder);
        });
        refuse_grant_set_out_of_custody(&set)
            .await
            .expect("released within the bound, it starts");
        release.join().unwrap();
    }

    /// Astra review A8-02, the Windows glue: a grant set granting another
    /// principal refuses startup at the boot read; in custody, or absent, it
    /// does not.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_grant_set_granting_another_principal_refuses_startup() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        proxenos_ipc::create_owner_only_dir(&state, &account).unwrap();
        let mesh = state.join("mesh");
        std::fs::create_dir(&mesh).unwrap();
        let set = mesh.join("grant-set.bin");
        refuse_grant_set_out_of_custody(&set)
            .await
            .expect("absent: the poller's");
        std::fs::write(&set, b"a set").unwrap();
        refuse_grant_set_out_of_custody(&set)
            .await
            .expect("in custody");
        let status = std::process::Command::new("icacls")
            .arg(&set)
            .args(["/grant", "*S-1-1-0:(R)"])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let refused = format!(
            "{:#}",
            refuse_grant_set_out_of_custody(&set).await.unwrap_err()
        );
        assert!(
            refused.contains("is not in this daemon's custody") && refused.contains("(S-1-1-0)"),
            "{refused}"
        );
    }

    /// Scope is what makes per-seat distribution sound: a set is root-signed
    /// but not secret, so handing this seat the higher-`seq` set composed for
    /// another one would otherwise install cleanly and read as "every grant I
    /// had was revoked".
    #[tokio::test]
    async fn a_set_composed_for_another_seat_is_refused_by_name() {
        let rig = Rig::new();
        rig.enroll();
        assert_eq!(
            rig.install(&rig.set_bytes(3, Some(SEAT))).await,
            GrantSetOutcome::Installed { seq: 3 },
            "a set scoped to THIS seat installs"
        );
        assert_eq!(
            rig.install(&rig.set_bytes(4, Some(OTHER))).await,
            GrantSetOutcome::Rejected {
                reason: GrantError::ScopeMismatch.reason()
            },
        );
        assert_eq!(rig.installed_seq(), Some(3), "and 3 still stands");
    }

    /// The pinned anchor is the seat's, never the artifact's own claim — a set
    /// from a different mesh is a valid, self-consistent artifact.
    #[tokio::test]
    async fn a_set_signed_by_another_root_is_refused() {
        let rig = Rig::new();
        rig.enroll();
        let stranger = MeshRoot::generate();
        let bytes = rig.set_bytes_from(&stranger, 9, None, vec![]);
        assert_eq!(
            rig.install(&bytes).await,
            GrantSetOutcome::Rejected {
                reason: GrantError::AuthorityMismatch.reason()
            },
        );
        assert_eq!(rig.installed_seq(), None);

        // Both sequences stay 0 on an unauthenticated refusal: the stranger's
        // set really does carry seq 9, and copying it onto the hash chain would
        // record a number nobody trusted signed.
        let row: audit_proto::GrantSetRejectedPayload = rig.audit.sole();
        assert_eq!(row.reason, "authority_mismatch");
        assert_eq!((row.current_seq, row.candidate_seq), (0, 0));
    }

    /// Install-iff-STRICTLY-greater (ADR 0029 decision 4). Equal refuses too:
    /// revocation is omission, so two different sets at one sequence are two
    /// different answers to "what is authorized here", and honouring the second
    /// would undo a revocation without ever going backwards.
    #[tokio::test]
    async fn the_installer_refuses_an_equal_or_lower_sequence() {
        let rig = Rig::new();
        rig.enroll();
        assert_eq!(
            rig.install(&rig.set_bytes(5, None)).await,
            GrantSetOutcome::Installed { seq: 5 }
        );
        // Same sequence, DIFFERENT bytes (a scope claim distinguishes them):
        // not the poller's byte-identical case, a genuine fork.
        assert_eq!(
            rig.install(&rig.set_bytes(5, Some(SEAT))).await,
            GrantSetOutcome::RollbackRefused {
                current: 5,
                candidate: 5
            }
        );
        assert_eq!(
            rig.install(&rig.set_bytes(4, None)).await,
            GrantSetOutcome::RollbackRefused {
                current: 5,
                candidate: 4
            }
        );
        assert_eq!(rig.installed_seq(), Some(5));
        assert_eq!(
            rig.install(&rig.set_bytes(6, None)).await,
            GrantSetOutcome::Installed { seq: 6 }
        );

        // The rollback arm is the ONE refusal whose sequences are
        // authenticated — the candidate cleared its root signature before the
        // gate ever saw it — so it is the one that may record them.
        let rows = rig.audit.0.lock().unwrap();
        let rollback = audit_proto::GrantSetRejectedPayload::decode(rows[1].payload.as_slice())
            .expect("decode");
        assert_eq!(rollback.reason, REJECT_REASON_ROLLBACK);
        assert_eq!((rollback.current_seq, rollback.candidate_seq), (5, 5));
    }

    /// The task's own two properties: the first tick is immediate (a seat that
    /// restarts holding a set installs it now, not a cadence later) and the
    /// shutdown arm actually exits.
    ///
    /// Deliberately NOT `start_paused`: the only wait here is a `spawn_blocking`
    /// file read, which is not a timer and which a paused clock cannot make
    /// deterministic. The cadence is set past any plausible test runtime
    /// instead, so exactly one tick can fire and the assertion is about that
    /// tick rather than about a race.
    #[tokio::test]
    async fn the_task_installs_on_its_immediate_first_tick_and_exits_on_shutdown() {
        let rig = Rig::new();
        rig.enroll();
        let dir = tempfile::tempdir().unwrap();
        // The poller reads in custody (Astra review A8-02).
        crate::custody_dir(dir.path());
        let path = dir.path().join("grant-set.bin");
        std::fs::write(&path, rig.set_bytes(7, None)).unwrap();

        let shutdown = CancellationToken::new();
        let task = tokio::spawn(grant_set_file_task(
            rig.plane.clone(),
            rig.audit.clone(),
            rig.root_pub(),
            path,
            Duration::from_secs(3600),
            None,
            false,
            shutdown.clone(),
        ));
        for _ in 0..1000 {
            if rig.installed_seq().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(rig.installed_seq(), Some(7), "the first tick is immediate");

        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the poller exits on shutdown rather than outliving the daemon")
            .expect("the poller does not panic");
    }

    /// Astra review A8-02, the poller's glue on Windows, through the real
    /// task: a grant-set file that comes to grant another principal keeps the
    /// installed set at every later poll, a newer set written into it
    /// included, and WARNs once per refused file rather than once per poll;
    /// once the entry is removed, the newer set installs at the next poll.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_refused_set_at_a_poll_keeps_the_installed_set_and_warns() {
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global (F-51); the task runs on this thread.
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let warned = || {
            std::fs::read_to_string(log.path())
                .unwrap()
                .matches("grant set file not installed")
                .count()
        };
        let rig = Rig::new();
        rig.enroll();
        let dir = tempfile::tempdir().unwrap();
        crate::custody_dir(dir.path());
        let path = dir.path().join("grant-set.bin");
        let icacls = |args: &[&str]| {
            let status = std::process::Command::new("icacls")
                .arg(&path)
                .args(args)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("INSTRUMENT: icacls runs");
            assert!(status.success(), "INSTRUMENT: icacls {args:?}");
        };
        std::fs::write(&path, rig.set_bytes(1, None)).unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(grant_set_file_task(
            rig.plane.clone(),
            rig.audit.clone(),
            rig.root_pub(),
            path.clone(),
            Duration::from_millis(20),
            None,
            false,
            shutdown.clone(),
        ));
        for _ in 0..500 {
            if rig.installed_seq() == Some(1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            rig.installed_seq(),
            Some(1),
            "INSTRUMENT: in custody it installs"
        );
        assert_eq!(warned(), 0);

        icacls(&["/grant", "*S-1-1-0:(R)"]);
        // A newer set into the same file: it keeps the entry just added.
        std::fs::write(&path, rig.set_bytes(2, None)).unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(rig.installed_seq(), Some(1), "the refused set stays out");
        let first = warned();
        assert!(
            (1..=2).contains(&first),
            "one WARN per refused file: {first}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(warned(), first, "not one per poll");
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert!(
            logs.contains("(S-1-1-0)") && logs.contains("/reset"),
            "{logs}"
        );

        icacls(&["/remove:g", "*S-1-1-0"]);
        for _ in 0..500 {
            if rig.installed_seq() == Some(2) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            rig.installed_seq(),
            Some(2),
            "fixed, the newer set installs"
        );
        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the poller exits on shutdown")
            .expect("the poller does not panic");
    }
}
