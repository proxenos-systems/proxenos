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
use proxenos_ipc::MeshId;
use proxenos_kernel::{GrantPlane, GrantSetDisposition};
use proxenos_mesh::GrantSweepClient;
use proxenos_mesh::keryx::{HandedSet, SetToGive};
use proxenos_mesh_cert::{
    GRANT_SET_MAX_SEQ, GrantError, GrantSet, GrantSetPayload, GrantSetRootSignature,
    verify_grant_set,
};
use proxenos_proto::audit as audit_proto;
use proxenos_types::hex;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::kept::{HeldBack, KeptSet, SetKeeper, SetRecord, root_signature};
use super::refusal_budget::{RefusalBudget, RowVerdict};
use crate::keryx_task::Asked;

/// Where a delivered grant set came from.
///
/// The three delivery arms registered from birth, on `SnapshotSource`'s shape: the two
/// distribution paths the phase-1 PRD sequences after the file land as a new
/// VALUE here — and as a new value in the `grant.set_installed` payload's
/// append-only `source` vocabulary — rather than as a second installer with its
/// own gate. The alternative was to add each arm with its path, which is how a
/// vocabulary that must stay append-only acquires a rename.
///
/// **Before wiring `Coordinator` or `Publish`, build R27's emission bound at
/// [`install_grant_set`].** The mesh supervisor's `RejectionThrottle` bounds
/// `mesh.snapshot_rejected` per source, and it does NOT extend here: that gate
/// lives in `proxenos-mesh` and shares no code with this one. [`Self::Peer`] is
/// remote-driven too and has a bound of its own, for each member
/// (`audit_rejection`). `Coordinator` and `Publish` are
/// remote-driven, the three `grant.*` kinds are append-only, and the audit chain
/// has no retention, prune or vacuum path — so an unbounded refusal row is a
/// permanent disk fill plus a growing `verify_chain` cost. Today the other
/// production caller offers `File`, deduped on a `last_bytes` memo, and
/// `Kept`, once in a run, which is the whole reason this is latent.
/// `docs/future/0077`. A file it
/// could not read rows on `on_read`'s budget instead, which is keyed on the
/// file's version and so is no bound against a writer that keeps changing
/// it: an account that can touch or append to a refused file, a holder that
/// keeps writing under its hold, or any writer of a file proxd's account
/// cannot read, rows every poll (`future/0313`).
#[derive(Clone, Copy)]
pub(crate) enum GrantSetSource<'a> {
    /// The on-disk artifact at `[grants].set_path`, polled by
    /// [`grant_set_file_task`].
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
    /// The set this seat kept of its own (`grants::kept`), offered at a
    /// start by [`GrantSetPoller::first_offer`].
    Kept,
    /// Another member handed it over on `proxenos/keryx/1` ([`PeerSets`]).
    Peer(&'a Giver<'a>),
}

/// The member that handed a set over, and the bound on the rows of its refused ones.
pub(crate) struct Giver<'a> {
    endpoint_id: MeshId,
    device_uuid: &'a str,
    refusals: &'a RefusalBudget,
}

/// Rows for one member's refused sets in [`PEER_REFUSAL_WINDOW_SECS`], as for its proofs.
const PEER_REFUSAL_ROWS: u32 = 3;
const PEER_REFUSAL_WINDOW_SECS: u64 = 600;

/// The budget's one key here: the bound is on the member, whatever the reasons.
const ONE_BUDGET: &str = "grant_set";

impl GrantSetSource<'_> {
    /// The append-only discriminant string.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Coordinator => "coordinator",
            Self::Publish => "publish",
            Self::Kept => "kept",
            Self::Peer(_) => "peer",
        }
    }

    /// The device UUID of the member that handed the set over.
    fn peer(&self) -> Option<&str> {
        match self {
            Self::Peer(giver) => Some(giver.device_uuid),
            Self::File | Self::Coordinator | Self::Publish | Self::Kept => None,
        }
    }
}

impl std::fmt::Display for GrantSetSource<'_> {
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

/// The reason for another set at the installed one's sequence.
const REJECT_REASON_CONFLICT: &str = "same_seq_other_content";

/// The reason for a polled grant-set file the custody check refused (Windows:
/// it, or the directory holding it, grants another principal). Its bytes were
/// never read, so it never reached the decoder or the gate. It is a row and
/// not only a WARN because the seat keeps running on the set it has, and a
/// revocation delivered in a refused file silently takes no effect.
const REJECT_REASON_CUSTODY: &str = "custody_refused";

/// The reason for a polled grant-set file that is there but could not be read
/// for any other cause (Mac/Linux: its permissions; anywhere: an I/O fault).
/// The same row as [`REJECT_REASON_CUSTODY`], for the same reason: the boot
/// read refuses startup on it, and a running seat would otherwise keep its
/// set without a word (operator ruling 2026-10-16).
const REJECT_REASON_READ_FAILED: &str = "read_failed";

/// What an unread file's WARN adds while this run's first offer still waits
/// on that file and the seat holds a kept set. Until proxd has read the file
/// or found it gone the start makes no choice ([`GrantSetPoller::tick_for`]),
/// so no set is in force, whichever the kept set turns out to be.
const NO_SET_YET: &str = ". In this run no grant set is in force yet, not even proxd's own copy, \
                          and none will be until proxd has read this file or found it gone";

/// What one delivered grant-set artifact did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GrantSetOutcome {
    /// Verified, strictly newer, installed.
    Installed {
        /// The newly installed sequence.
        seq: u64,
    },
    /// The set in force, by what the root signed. No row and no WARN.
    Same {
        /// The installed sequence.
        seq: u64,
    },
    /// Verified, and another set at the installed sequence: the installed one
    /// stays. Or a member's, at the floor's while no set is installed: none
    /// is then. One WARN and one row for each such set until the next install.
    Conflict {
        /// The sequence of both.
        seq: u64,
    },
    /// Verified, but below the installed sequence, or below the run's floor.
    RollbackRefused {
        /// The sequence still installed, or the floor when no set is.
        current: u64,
        /// The refused candidate's sequence.
        candidate: u64,
    },
    /// Refused before the gate: undecodable, or [`verify_grant_set`] said no.
    /// (A file that was not read, refused custody or a failed read, never
    /// gets this far: no bytes reach the gate, and its row is
    /// [`GrantSetPoller::on_read`]'s.)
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
    /// must retry them rather than remember them. Also a member's set before this
    /// run's first offer has ended.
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
/// Every disposition appends one `grant.*` row, except a park, the installed
/// set again, and a conflict that has its row, FIRE-AND-FORGET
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
/// the file, the kept set, another seat, the coordinator arms if they land —
/// inherits it without remembering to. `None` is the rig posture (and a stopped
/// supervisor's): the every-tick sweep remains the load-bearing backstop.
///
/// `keeper` is where an installed set goes to be saved for the next start
/// (`grants::kept`), also on this gate and for the same reason. The install
/// never waits for the disk: holding it back would keep the older set, which
/// is more authority. A set that came from the kept file is not saved again.
///
/// `seat` is this seat's name as the caller read it from the plane
/// ([`GrantPlane::seat_device_uuid`]), once. The gate does not read it a
/// second time: what the caller judged before the offer (the poller's first
/// offer and its floor) and what the gate judges are then of one reading,
/// whatever member list is installed in between.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn install_grant_set(
    plane: &GrantPlane,
    seat: Option<&str>,
    audit: &dyn AuditLog,
    root_pub_sec1: &[u8],
    bytes: &[u8],
    source: GrantSetSource<'_>,
    sweep: Option<&GrantSweepClient>,
    serve_ssh_agent: bool,
    keeper: Option<&SetKeeper>,
) -> GrantSetOutcome {
    let Some(seat) = seat else {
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
                peer = source.peer(),
                "grant_set_rejected"
            );
            audit_rejection(audit, REJECT_REASON_DECODE, source, 0, 0).await;
            return GrantSetOutcome::Rejected {
                reason: REJECT_REASON_DECODE,
            };
        }
    };
    let verified = match verify_grant_set(&set, root_pub_sec1, seat) {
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
                peer = source.peer(),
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
    let warning_sets = serve_ssh_agent.then(|| (plane.installed(), verified.clone()));
    #[cfg(not(feature = "mesh"))]
    let _ = serve_ssh_agent;
    let disposition = match source {
        GrantSetSource::Peer(_) => plane.install_from_peer(verified),
        _ => Some(plane.install_if_greater(verified)),
    };
    let Some(disposition) = disposition else {
        tracing::debug!(
            target: "grants",
            source = %source,
            "this run's first offer has not ended, so no set from another machine is judged yet"
        );
        return GrantSetOutcome::Parked;
    };
    match disposition {
        GrantSetDisposition::Installed {
            seq,
            revoked_grant_ids,
        } => {
            if let Some(keeper) = keeper
                && !matches!(source, GrantSetSource::Kept)
            {
                keeper.keep(seq, bytes);
            }
            #[cfg(feature = "mesh")]
            if let Some((previous, installed)) = warning_sets {
                crate::mesh_ssh_agent::warn_changed_requester_rows(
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
                peer = source.peer(),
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
                        seat_device_uuid: seat.to_owned(),
                        authority_key_hex: hex(root_pub_sec1),
                        revoked_grant_ids,
                        source: source.as_str().to_owned(),
                        peer_device_uuid: source.peer().unwrap_or_default().to_owned(),
                    },
                    None,
                    None,
                    None,
                    None,
                ))
                .await;
            GrantSetOutcome::Installed { seq }
        }
        GrantSetDisposition::Same { seq } => {
            tracing::debug!(
                target: "grants",
                seq,
                source = %source,
                "the grant set in force was offered again"
            );
            GrantSetOutcome::Same { seq }
        }
        GrantSetDisposition::Conflict { seq, first: false } => GrantSetOutcome::Conflict { seq },
        GrantSetDisposition::Conflict { seq, first: true } => {
            let said = if plane.installed().is_some() {
                "the one in force, which stays. Only a set with a higher number ends this"
            } else {
                "this machine's newest one, which was refused, so no set is in force. A set \
                 with a higher number ends this"
            };
            tracing::warn!(
                target: "grants",
                reason = REJECT_REASON_CONFLICT,
                seq,
                source = %source,
                peer = source.peer(),
                "grant_set_rejected: the root signed another grant set with the number of \
                 {said}: sign a new one"
            );
            // Both sequences are authenticated, as on the rollback arm.
            audit_rejection(audit, REJECT_REASON_CONFLICT, source, seq, seq).await;
            GrantSetOutcome::Conflict { seq }
        }
        GrantSetDisposition::RollbackRefused { current, candidate } => {
            tracing::warn!(
                target: "grants",
                reason = REJECT_REASON_ROLLBACK,
                current,
                candidate,
                source = %source,
                peer = source.peer(),
                "grant_set_rejected"
            );
            // Here both sequences ARE authenticated: the candidate
            // cleared its root signature before the gate saw it.
            audit_rejection(audit, REJECT_REASON_ROLLBACK, source, current, candidate).await;
            GrantSetOutcome::RollbackRefused { current, candidate }
        }
    }
}

/// One `grant.set_rejected` row. Kernel-initiated (all-`None` actors): no
/// session delivers a grant set.
///
/// Returns whether the row landed. A lost row is logged with
/// `append_or_log`'s level, text and fields (under this module's target) and
/// never fails the caller; the install gate's callers ignore the answer, and
/// [`GrantSetPoller::on_read`] re-arms its budget on it, so a row it lost is
/// appended at a later poll that still finds the file unread (or, for a
/// custody refusal, still refuses it) rather than counted as reported.
///
/// A member's refused sets have a budget of rows (`docs/future/0077`); what it withholds
/// is counted in that member's next row.
async fn audit_rejection(
    audit: &dyn AuditLog,
    reason: &str,
    source: GrantSetSource<'_>,
    current_seq: u64,
    candidate_seq: u64,
) -> bool {
    let suppressed = match source {
        GrantSetSource::Peer(giver) => {
            let now = super::now_unix();
            match giver.refusals.admit(giver.endpoint_id, ONE_BUDGET, now) {
                RowVerdict::Write { suppressed } => suppressed,
                RowVerdict::Withhold => return true,
            }
        }
        _ => 0,
    };
    let event = build_event(
        audit_proto::GrantSetRejectedPayload {
            reason: reason.to_owned(),
            source: source.as_str().to_owned(),
            current_seq,
            candidate_seq,
            peer_device_uuid: source.peer().unwrap_or_default().to_owned(),
            suppressed,
        },
        None,
        None,
        None,
        None,
    );
    let kind = event.kind.clone();
    match audit.append(event).await {
        Ok(_) => true,
        Err(e) => {
            tracing::error!(error = %e, kind = %kind, suppressed, "audit append FAILED; record lost");
            false
        }
    }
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
    serve_ssh_agent: bool,
    /// Astra review A8-02: one WARN and one `grant.set_rejected` row per
    /// refused grant-set file, not one per tick.
    refusals: proxenos_ipc::RefusalLatch,
    /// The same budget for a read that failed for any other cause: the
    /// failure last reported, and the file's stamp at that poll.
    read_failure: Option<(String, Option<proxenos_ipc::FileStamp>)>,
    /// Whether the last poll found the file held by another program (a
    /// Windows sharing or lock violation): one held poll is a copy still
    /// writing, two in a row are reported.
    held_at_last_poll: bool,
    /// The set this seat kept, as the start read it, until this run's first
    /// offer ([`Self::first_offer`]).
    kept: Option<KeptSet>,
    /// Whether the read behind this tick found the file there and did not
    /// read it ([`Self::on_read`] says so for the one tick it hands on).
    file_unread: bool,
    /// Where an installed set goes to be saved. `None` on rigs without a
    /// state folder.
    keeper: Option<SetKeeper>,
    /// Whether this run's first offer was made.
    started: bool,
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
            serve_ssh_agent: false,
            refusals: proxenos_ipc::RefusalLatch::default(),
            read_failure: None,
            held_at_last_poll: false,
            kept: None,
            file_unread: false,
            keeper: None,
            started: false,
            clock: super::now_unix,
        }
    }

    /// Wire the set the start read from the seat's own kept file, and where
    /// installs are saved to it (production always does).
    fn with_kept(mut self, kept: Option<KeptSet>, keeper: Option<SetKeeper>) -> Self {
        self.kept = kept;
        self.keeper = keeper;
        self
    }

    /// Wire the supervisor's install-triggered sweep wake (production always
    /// does; rigs without a supervisor stay `None`).
    fn with_sweep(mut self, sweep: Option<GrantSweepClient>) -> Self {
        self.sweep = sweep;
        self
    }

    fn with_serve_ssh_agent(mut self, serve_ssh_agent: bool) -> Self {
        self.serve_ssh_agent = serve_ssh_agent;
        self
    }

    /// Pin the aging band's clock (tests only — production is the wall clock).
    #[cfg(test)]
    fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// One poll tick from the file's custody-checked read, and `stamp`, its
    /// [`proxenos_ipc::file_stamp`] when the read failed other than by
    /// finding no file. An absent file hands the tick nothing, the
    /// not-yet-delivered steady state and not an error to report. A file that
    /// is there but was not read (the custody check refused it, or the read
    /// failed) hands it nothing too, so the installed set stays, and that IS
    /// reported, once per refused file: a WARN, and a `grant.set_rejected`
    /// row (Astra round, operator ruling 2026-10-16), because the seat keeps
    /// running on that set and a revocation in the file takes no effect. Both
    /// sequences stay 0, as on every reason but `rollback_refused` and
    /// `same_seq_other_content`: no bytes were read.
    ///
    /// A custody refusal is budgeted by the latch the other trusted-file
    /// pollers share, and any other failure here, by the same rule: reported
    /// again only when the refusal or failure, or the file's version
    /// (modification time and length), changes from the last reported, and
    /// re-armed by any read that lands or finds no file. A refusal or a
    /// failure never re-arms the other's budget, so a file flapping between
    /// the two is reported once each, not every other tick. A file whose read
    /// keeps failing and recovering rows once per recurrence, and one whose
    /// version keeps changing while it is not read rows every poll: an
    /// account that can touch or append to a refused file, a holder that
    /// keeps writing under its hold, or any writer of a file proxd's account
    /// cannot read (`future/0313`). The budget keys on the version, which
    /// each such writer changes, so it bounds none of them. The operator
    /// ruled noise over silence, because each tighter re-arm tried here let
    /// a new, unread version go unreported (the record's rulings round). Only
    /// a row that lands spends the budget: one whose append fails leaves its
    /// refusal or failure unreported, so a later poll that still refuses the
    /// file, or still finds it unread, WARNs and appends it (#676's narrowed
    /// review; a held first poll in between is quiet).
    ///
    /// A Windows sharing or lock violation at one poll is a copy still
    /// writing the file: it is not reported, and the next poll reads the file
    /// again. A file still held at that next poll is reported as a failed
    /// read keyed like any other, on the file's current version (operator
    /// ruling 2026-10-16), so a version written under the hold rows too. One
    /// poll interval, 5 s by default, is already five times the ~1 s the boot
    /// read retries a sharing violation (it does not retry a lock violation:
    /// a lock at boot refuses startup at once, fail closed), so a hold that
    /// outlasts it is not a copy finishing, and left silent it would hold a
    /// revocation back with no limit.
    pub(crate) async fn on_read(
        &mut self,
        set_path: &Path,
        read: std::io::Result<Vec<u8>>,
        stamp: Option<proxenos_ipc::FileStamp>,
    ) -> Option<GrantSetOutcome> {
        let rearms = match &read {
            Ok(_) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        let no_set_yet = if !self.started && self.kept.is_some() {
            NO_SET_YET
        } else {
            ""
        };
        let held_by = read.as_ref().err().and_then(held_by_another);
        let held_again = held_by.is_some() && self.held_at_last_poll;
        self.held_at_last_poll = held_by.is_some();
        let unfinished = read
            .as_ref()
            .err()
            .and_then(|e| e.get_ref())
            .is_some_and(|inner| inner.is::<BlockingReadFailed>());
        let denied = read
            .as_ref()
            .err()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
        let failed = read
            .as_ref()
            .err()
            .filter(|e| {
                e.kind() != std::io::ErrorKind::NotFound
                    && proxenos_ipc::custody_refusal(e).is_none()
                    && (held_by.is_none() || held_again)
            })
            .map(|e| (e.to_string(), stamp));
        match failed {
            Some(failure) if self.read_failure.as_ref() != Some(&failure) => {
                // The text names who holds the remedy, by the error: another
                // program, proxd's account, or the read itself (the
                // deny-reason rule).
                let (cause, remedy) = match held_by {
                    Some(HeldBy::Open) => (
                        "another program has held it open since the last poll",
                        "that program closes it",
                    ),
                    Some(HeldBy::Lock) => (
                        "another program has held a lock on it since the last poll",
                        "that program releases it",
                    ),
                    None if unfinished => ("its read did not complete", "a read of it completes"),
                    None if denied => ("it could not be read", "proxd's account can read it"),
                    None => ("it could not be read", "the read succeeds"),
                };
                tracing::warn!(
                    target: "grants",
                    set_path = %set_path.display(),
                    reason = REJECT_REASON_READ_FAILED,
                    "grant set file not installed: {cause} ({}). The installed grant set, \
                     if any, stays, so a newer one, a revocation included, takes no effect \
                     until {remedy}{no_set_yet}",
                    failure.0
                );
                let landed = audit_rejection(
                    self.audit.as_ref(),
                    REJECT_REASON_READ_FAILED,
                    GrantSetSource::File,
                    0,
                    0,
                )
                .await;
                self.read_failure = landed.then_some(failure);
            }
            Some(_) => {}
            None if rearms => self.read_failure = None,
            None => {}
        }
        let (bytes, refused) = self.refusals.judge(read, stamp);
        if let Some(refusal) = refused {
            tracing::warn!(
                target: "grants",
                set_path = %set_path.display(),
                reason = REJECT_REASON_CUSTODY,
                "grant set file not installed: {refusal} The installed grant set, if \
                 any, stays, so a newer one, a revocation included, takes no effect \
                 until this file is fixed{no_set_yet}"
            );
            // The latch keyed this refusal when it judged the read; a row
            // that did not land must not leave it keyed.
            if !audit_rejection(
                self.audit.as_ref(),
                REJECT_REASON_CUSTODY,
                GrantSetSource::File,
                0,
                0,
            )
            .await
            {
                self.refusals = proxenos_ipc::RefusalLatch::default();
            }
        }
        self.file_unread = !rearms;
        self.on_tick(bytes).await
    }

    /// One poll tick. `bytes` is the artifact's current content (`None` =
    /// absent or unreadable — keep the installed set and keep polling, the
    /// `on_tick` snapshot contract). Returns the outcome iff the gate ran.
    ///
    /// Byte-identical redelivery is absorbed HERE rather than in the plane's
    /// install gate, which is the same split the snapshot path uses
    /// (`last_snapshot_bytes` at the tick, ahead of the gate): re-verifying an
    /// unchanged file every few seconds is signature work for nothing. It is
    /// also what holds the audit chain to one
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
        let seat = self.plane.seat_device_uuid();
        self.tick_for(seat.as_deref(), bytes).await
    }

    /// A tick with the seat's name as this tick read it, once; the gate gets
    /// that reading and takes no other. Until a member list names the seat
    /// nothing can be judged and the file parks at the gate; the first tick
    /// that finds it named is [`Self::first_offer`]'s. A tick that found it
    /// unnamed parks even if a list names the seat a moment later: a second
    /// look at the gate would let the file's set in ahead of the first offer
    /// and its floor.
    async fn tick_for(
        &mut self,
        seat: Option<&str>,
        bytes: Option<Vec<u8>>,
    ) -> Option<GrantSetOutcome> {
        // A file that is there but was not read is not an absent one. This
        // run's first offer waits for a tick that reads the file or finds
        // none: made now, it would bring the kept set in ahead of a newer
        // set that the file may hold.
        let unread = std::mem::take(&mut self.file_unread);
        if !self.started
            && !unread
            && let Some(seat) = seat
        {
            self.started = true;
            return self.first_offer(seat, bytes).await;
        }
        if !self.started {
            self.tell_waiting(seat, bytes.as_deref());
        }
        self.offer_file(seat, bytes?, true).await
    }

    /// This run's first offer, made once a member list names the seat: the
    /// newest set the pinned root signed for this seat, of the one the seat
    /// kept and the one in the operator's file as this tick read it. That
    /// set's number is the run's floor ([`GrantPlane::set_floor`]) whatever
    /// the gate goes on to say of the set, so at no moment of the run is an
    /// older set in force. Returns that set's outcome.
    ///
    /// A set of another root, or signed for another seat, does not count: a
    /// file copied to the wrong seat must not hold back this seat's own. The
    /// operator's file that does not count still goes to the gate, for the
    /// WARN and the row it has always had.
    ///
    /// It ends by opening the gate to sets from other members, on every way out: from
    /// then on such a set meets the floor, and this seat's own newest one.
    async fn first_offer(&mut self, seat: &str, file: Option<Vec<u8>>) -> Option<GrantSetOutcome> {
        let kept = self.kept.take().filter(|kept| self.kept_counts(kept, seat));
        if let Some(keeper) = &self.keeper {
            keeper.record().hold_back(None);
            keeper
                .record()
                .set_saved(kept.as_ref().map(|kept| kept.signed.payload_sha256));
        }
        let signed = file
            .as_deref()
            .and_then(|bytes| self.counted(bytes, Some(seat)));
        // At one number the kept set is offered first, so it is the one that counts.
        let newest = signed
            .iter()
            .chain(kept.as_ref().map(|kept| &kept.signed))
            .max_by_key(|signed| signed.seq)
            .map(|signed| signed.payload_sha256);
        let file_seq = signed.map(|signed| signed.seq);
        let outcome = self.offer_own(Some(seat), kept, file, file_seq).await;
        self.plane.open_to_peers(newest);
        outcome
    }

    /// The offers of [`Self::first_offer`], after the floor.
    async fn offer_own(
        &mut self,
        seat: Option<&str>,
        kept: Option<KeptSet>,
        file: Option<Vec<u8>>,
        file_seq: Option<u64>,
    ) -> Option<GrantSetOutcome> {
        let Some(kept) = kept else {
            if let Some(seq) = file_seq {
                self.plane.set_floor(seq);
            }
            return self.offer_file(seat, file?, true).await;
        };
        let kept_seq = kept.signed.seq;
        self.plane.set_floor(kept_seq.max(file_seq.unwrap_or(0)));
        if file_seq.is_some_and(|file_seq| file_seq > kept_seq) {
            return self.offer_file(seat, file?, true).await;
        }
        // The file holds the very set that was kept: it installs from the
        // file, as it did before this start, and is not saved a second time.
        if file.as_deref() == Some(kept.bytes.as_slice()) {
            return self.offer_file(seat, file?, false).await;
        }
        let outcome = self
            .offer(seat, &kept.bytes, GrantSetSource::Kept, false)
            .await;
        match (file, file_seq) {
            (Some(file), Some(file_seq)) if file_seq < kept_seq => {
                tracing::info!(
                    target: "grants",
                    file_seq,
                    kept_seq,
                    "the grant set file is older than the grant set this seat had installed \
                     before this start, and is not installed"
                );
                self.last_bytes = Some(file);
            }
            // The kept set's number with other content, or a file that does
            // not count: the gate says what it is, once.
            (Some(file), _) => {
                self.offer_file(seat, file, true).await;
            }
            (None, _) => {}
        }
        Some(outcome)
    }

    /// Whether the kept set is one the pinned root signed for this seat. One
    /// that is not is said once and ignored; the next install replaces it.
    fn kept_counts(&self, kept: &KeptSet, seat: &str) -> bool {
        if kept.signed.authority_key_sec1 != self.root_pub_sec1 {
            tracing::warn!(
                target: "grants",
                "proxd's own copy of the grant set is signed by another root than this \
                 seat's and is ignored; the next grant set this seat installs replaces it"
            );
            return false;
        }
        let other_seat = kept
            .signed
            .scope_device_uuid
            .as_deref()
            .filter(|scope| *scope != seat);
        if let Some(composed_for) = other_seat {
            tracing::warn!(
                target: "grants",
                seat,
                composed_for,
                "proxd's own copy of the grant set was signed for another seat and is \
                 ignored; the next grant set this seat installs replaces it"
            );
            return false;
        }
        true
    }

    /// Whether the pinned root signed this set for this seat, whatever the
    /// gate goes on to say of it: everything [`verify_grant_set`] accepts
    /// counts. A number outside the range the gate accepts does not: as the
    /// run's floor it would be above every set that can install. While the
    /// seat has no name, only a set for every seat counts.
    fn counts(&self, signed: &GrantSetRootSignature, seat: Option<&str>) -> bool {
        counts(&self.root_pub_sec1, signed, seat)
    }

    /// `bytes`' signature, if the set counts ([`Self::counts`]).
    fn counted(&self, bytes: &[u8], seat: Option<&str>) -> Option<GrantSetRootSignature> {
        root_signature(bytes)
            .ok()
            .filter(|signed| self.counts(signed, seat))
    }

    /// Before this run's first offer, for the seat's state: the newest set
    /// that waits for it, as far as this tick knows.
    fn tell_waiting(&self, seat: Option<&str>, file: Option<&[u8]>) {
        let Some(keeper) = &self.keeper else { return };
        let file = file.and_then(|bytes| self.counted(bytes, seat));
        let kept = self.kept.as_ref().map(|kept| &kept.signed);
        let newest = file
            .iter()
            .chain(kept.filter(|signed| self.counts(signed, seat)))
            .max_by_key(|signed| signed.seq);
        keeper.record().hold_back(newest.map(|signed| HeldBack {
            seq: signed.seq,
            payload_sha256: signed.payload_sha256,
            refused: None,
        }));
    }

    /// One set to the gate, with the seat's name as this tick read it.
    async fn offer(
        &self,
        seat: Option<&str>,
        bytes: &[u8],
        source: GrantSetSource<'_>,
        keep: bool,
    ) -> GrantSetOutcome {
        // After the read of the set's file, so that a poll of the list's file that began
        // later sees a list which was copied first; and before the install, whose event
        // has that file polled at once.
        let own = Some(Instant::now());
        let outcome = install_grant_set(
            &self.plane,
            seat,
            self.audit.as_ref(),
            &self.root_pub_sec1,
            bytes,
            source,
            self.sweep.as_ref(),
            self.serve_ssh_agent,
            self.keeper.as_ref().filter(|_| keep),
        )
        .await;
        if let Some(keeper) = &self.keeper {
            tell(
                keeper.record(),
                &outcome,
                &self.root_pub_sec1,
                seat,
                bytes,
                own,
            );
        }
        outcome
    }

    /// The file's set to the gate, unless these bytes were judged before.
    async fn offer_file(
        &mut self,
        seat: Option<&str>,
        bytes: Vec<u8>,
        keep: bool,
    ) -> Option<GrantSetOutcome> {
        if self.last_bytes.as_deref() == Some(bytes.as_slice()) {
            return None;
        }
        let outcome = self.offer(seat, &bytes, GrantSetSource::File, keep).await;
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

/// [`GrantSetPoller::counts`], for the root `root_pub_sec1`.
fn counts(root_pub_sec1: &[u8], signed: &GrantSetRootSignature, seat: Option<&str>) -> bool {
    signed.authority_key_sec1 == root_pub_sec1
        && (1..=GRANT_SET_MAX_SEQ).contains(&signed.seq)
        && signed
            .scope_device_uuid
            .as_deref()
            .is_none_or(|scope| Some(scope) == seat)
}

/// What the gate said of `bytes`, for the seat's state and for other members: an
/// installed set can be given on, and a refused one that counts is shown, if no newer one
/// was refused before it. `installed_at`: [`SetToGive::installed_at`].
fn tell(
    record: &SetRecord,
    outcome: &GrantSetOutcome,
    root_pub_sec1: &[u8],
    seat: Option<&str>,
    bytes: &[u8],
    installed_at: Option<Instant>,
) {
    let counted = || {
        let signed = root_signature(bytes).ok();
        signed.filter(|signed| counts(root_pub_sec1, signed, seat))
    };
    match outcome {
        GrantSetOutcome::Installed { seq } => {
            if let Some(signed) = counted() {
                record.set_in_force(SetToGive {
                    bytes: bytes.into(),
                    seq: *seq,
                    payload_sha256: signed.payload_sha256,
                    installed_at,
                });
            }
        }
        GrantSetOutcome::Rejected { reason } => {
            let newer = |signed: &GrantSetRootSignature| {
                let held = record.held_back();
                held.is_none_or(|held| held.seq < signed.seq)
            };
            if let Some(signed) = counted().filter(newer) {
                record.hold_back(Some(HeldBack {
                    seq: signed.seq,
                    payload_sha256: signed.payload_sha256,
                    refused: Some(reason),
                }));
            }
        }
        GrantSetOutcome::Same { .. }
        | GrantSetOutcome::Conflict { .. }
        | GrantSetOutcome::RollbackRefused { .. }
        | GrantSetOutcome::Parked => {}
    }
}

/// Installs the sets that other members hand over (`future/0102`), through the one gate.
pub(crate) struct PeerSets {
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
    root_pub_sec1: Vec<u8>,
    sweep: Option<GrantSweepClient>,
    serve_ssh_agent: bool,
    keeper: SetKeeper,
    asked: Arc<Asked>,
    refusals: RefusalBudget,
}

impl PeerSets {
    pub(crate) fn new(
        plane: Arc<GrantPlane>,
        audit: Arc<dyn AuditLog>,
        root_pub_sec1: Vec<u8>,
        sweep: Option<GrantSweepClient>,
        serve_ssh_agent: bool,
        keeper: SetKeeper,
        asked: Arc<Asked>,
    ) -> Self {
        Self {
            plane,
            audit,
            root_pub_sec1,
            sweep,
            serve_ssh_agent,
            keeper,
            asked,
            refusals: RefusalBudget::new(PEER_REFUSAL_ROWS, PEER_REFUSAL_WINDOW_SECS),
        }
    }

    /// Install what comes, one after the other, until `shutdown`. An install is a swap, a
    /// sweep and a row: one that has begun is finished, whatever becomes of the exchange
    /// that brought the set, and on a stop too.
    pub(crate) async fn run(
        self,
        mut sets: mpsc::Receiver<HandedSet>,
        shutdown: CancellationToken,
    ) {
        loop {
            let set = tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                set = sets.recv() => set,
            };
            let Some(set) = set else { break };
            self.install(set).await;
        }
        tracing::debug!(target: "grants", "the task for sets from other machines stopped");
    }

    async fn install(&self, mut set: HandedSet) {
        let peer = set.peer();
        let list = self.plane.membership();
        // It may have been removed while its set waited.
        let Some(device_uuid) = list.device_uuid_of(&peer) else {
            return set.not_judged();
        };
        // The root signs what is in the set, not what is around it: anything more that the
        // member put there would be kept, and could make the file too large to give on.
        let came = std::mem::take(&mut set.bytes);
        let decoded = GrantSet::decode(came.as_slice()).ok();
        let bytes = decoded.map_or(came, |decoded| decoded.encode_to_vec());
        let signed = root_signature(&bytes).ok();
        let seat = self.plane.seat_device_uuid();
        // What was said decided whether this seat may take the set at all.
        if let Some(signed) = signed
            .as_ref()
            .filter(|signed| counts(&self.root_pub_sec1, signed, seat.as_deref()))
            .filter(|signed| signed.payload_sha256[..] != set.said_sha256[..])
        {
            tracing::debug!(
                target: "grants",
                peer = device_uuid,
                seq = signed.seq,
                "a member gave another grant set than the one it had said, and it is not judged"
            );
            return if set.said_more_than(signed.seq) {
                set.judged(Some(signed.seq), false)
            } else {
                set.not_what_was_said()
            };
        }
        if let Some(signed) = &signed {
            self.asked.set_handed_over(signed.payload_sha256);
        }
        let giver = Giver {
            endpoint_id: peer,
            device_uuid,
            refusals: &self.refusals,
        };
        let outcome = install_grant_set(
            &self.plane,
            seat.as_deref(),
            self.audit.as_ref(),
            &self.root_pub_sec1,
            &bytes,
            GrantSetSource::Peer(&giver),
            self.sweep.as_ref(),
            self.serve_ssh_agent,
            Some(&self.keeper),
        )
        .await;
        let (record, root) = (self.keeper.record(), &self.root_pub_sec1);
        tell(record, &outcome, root, seat.as_deref(), &bytes, None);
        match outcome {
            GrantSetOutcome::Installed { seq } | GrantSetOutcome::Same { seq } => {
                set.judged(Some(seq), true);
            }
            GrantSetOutcome::Conflict { seq } => set.judged(Some(seq), false),
            GrantSetOutcome::RollbackRefused { candidate, .. } => {
                set.judged(Some(candidate), false);
            }
            // A set that the root signed for this seat is no fault of the member's, whatever
            // this build's gate has against it.
            GrantSetOutcome::Rejected { .. } => {
                let signed = signed.filter(|signed| counts(root, signed, seat.as_deref()));
                set.judged(signed.map(|signed| signed.seq), false);
            }
            GrantSetOutcome::Parked => set.not_judged(),
        }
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
    serve_ssh_agent: bool,
    kept: Option<KeptSet>,
    keeper: SetKeeper,
    shutdown: CancellationToken,
) {
    let mut poller = GrantSetPoller::new(plane, audit, root_pub_sec1)
        .with_sweep(sweep)
        .with_serve_ssh_agent(serve_ssh_agent)
        .with_kept(kept, Some(keeper));
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = ticker.tick() => {
                // Read in custody (Astra review A8-02); `on_read` judges it.
                let path = set_path.clone();
                // The read and, when it failed with the file there, the
                // file's stamp: both blocking, both off the async thread.
                let (read, stamp) = tokio::task::spawn_blocking(move || {
                    let read = proxenos_ipc::read_trusted_file_and_dir(&path);
                    let stamp = read
                        .as_ref()
                        .err()
                        .filter(|e| e.kind() != std::io::ErrorKind::NotFound)
                        .and_then(|_| proxenos_ipc::file_stamp(&path));
                    (read, stamp)
                })
                .await
                .unwrap_or_else(|e| (Err(blocking_read_failed(&e)), None));
                poller.on_read(&set_path, read, stamp).await;
            }
        }
    }
    tracing::debug!(target: "grants", "grant-set file poller stopped");
}

/// A blocking read that never returned, as a failed read with a FIXED text.
/// The `JoinError`'s own text names the task id, which is new every tick, and
/// the read-failure budget keys on the text, so a read that panicked every
/// tick would otherwise append a `read_failed` row every tick (SV-Y).
fn blocking_read_failed(error: &tokio::task::JoinError) -> std::io::Error {
    std::io::Error::other(BlockingReadFailed {
        panicked: error.is_panic(),
    })
}

/// [`blocking_read_failed`]'s error: typed, so the WARN can say the read did
/// not complete rather than that the file could not be read.
#[derive(Debug)]
struct BlockingReadFailed {
    panicked: bool,
}

impl std::fmt::Display for BlockingReadFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.panicked {
            "the blocking read panicked"
        } else {
            "the blocking read was cancelled"
        })
    }
}

impl std::error::Error for BlockingReadFailed {}

/// `ERROR_LOCK_VIOLATION` (winerror.h): another process holds a byte-range
/// lock over the part of the file the read reached. Frozen ABI.
const ERROR_LOCK_VIOLATION: i32 = 33;

/// How another program kept a read from the file (Windows only; elsewhere the
/// same numbers are other errors).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeldBy {
    /// A sharing violation: it has the file open without sharing reads.
    Open,
    /// A lock violation: it holds a byte-range lock the read ran into.
    Lock,
}

/// Whether `error` is another program holding the file, and how.
fn held_by_another(error: &std::io::Error) -> Option<HeldBy> {
    if proxenos_ipc::is_sharing_violation(error) {
        Some(HeldBy::Open)
    } else if cfg!(windows) && error.raw_os_error() == Some(ERROR_LOCK_VIOLATION) {
        Some(HeldBy::Lock)
    } else {
        None
    }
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
    // The longest life a verifier admits at NOW (90 days plus the one-day
    // skew allowance). It must stay OUT of the aging band at
    // NOW + DEFAULT_MAX_SET_STALENESS_SECS / 2 + 1, where 46 days less a
    // second remain, so the aging test isolates the set-age arm.
    const CERT_NOT_AFTER: u64 = NOW
        + proxenos_mesh_cert::MEMBER_CERT_MAX_REMAINING_LIFE_SECS
        + proxenos_mesh_cert::MEMBER_CERT_CLOCK_SKEW_SECS;
    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const OTHER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";

    /// An audit log that keeps what it was handed. The assertions here are
    /// about the ROW, not about a returned struct — an install that computes
    /// the right facts and appends the wrong ones is exactly the defect these
    /// kinds exist to prevent, and only the appended event can catch it. The
    /// second field is how many appends to fail first, keeping nothing, as a
    /// broken chain does: 0, the default, fails none.
    #[derive(Default)]
    struct RecordingAudit(Mutex<Vec<AuditEvent>>, std::sync::atomic::AtomicUsize);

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

        /// Every appended event of `P`'s kind, decoded, oldest first.
        fn all<P: proxenos_audit::AuditPayload + Default>(&self) -> Vec<P> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.kind == P::KIND)
                .map(|event| P::decode(event.payload.as_slice()).expect("decode payload"))
                .collect()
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
            use std::sync::atomic::Ordering::SeqCst;
            let lost = self.1.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1));
            if lost.is_ok() {
                return Err(AuditError::ChainBroken(0));
            }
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
            // Succeeds unless a test asked for a lost row, so the tests
            // exercise the path a healthy seat takes; `append_or_log`'s
            // failure arm is the audit crate's own contract.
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
        crate::mesh_ssh_agent::warn_live_requester_rows(&rig.plane);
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
        let mut poller = rig.poller_at(|| NOW).with_serve_ssh_agent(true);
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
        let _handler = crate::mesh_ssh_agent::KernelSshAgentHandler::new(
            rig.plane.clone(),
            rig.audit.clone(),
            Arc::new(proxenos_kernel::ssh::SshPinStore::new(pins.path())),
            pins.path().join("upstream.sock"),
            endpoint(1),
            tokio_util::task::TaskTracker::new(),
        );
        let mut poller = rig.poller_at(|| NOW).with_serve_ssh_agent(true);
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
        let mut poller = rig.poller_at(|| NOW).with_serve_ssh_agent(true);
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
        /// The live sandbox suites, and the Windows helper's live stop tests,
        /// install an env-filtered diagnostic subscriber for `--nocapture` runs
        /// and for the output nextest prints of a failed test: `try_init`
        /// never panics when one is already installed, and none of them
        /// asserts on log content, so neither failure the rule exists for can occur. One
        /// exception asserts on log content: the macOS suite's opt-in AVF
        /// format probe (`PROXENOS_AVF_FORMAT_PROBE`) reads the guest kernel's
        /// console line, which the backend logs from its drainer thread, out of
        /// a thread-local guard's reach. It fails closed (an `INSTRUMENT:`
        /// panic) when its `try_init` finds another subscriber installed, so
        /// the race can refuse the measurement but never pass it.
        const ALLOWED: &[(&str, usize)] = &[
            ("proxenos-hcs-helper/tests/integration/stop_by_id.rs", 1),
            ("proxenos-sandbox/tests/integration/firecracker.rs", 1),
            ("proxenos-sandbox/tests/integration/native_macos_vm.rs", 2),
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
        /// The seat's state folder, for the tests that stop and start it.
        state: tempfile::TempDir,
        /// The keeper and its writer, once [`Rig::seat_poller`] started them.
        keeping: Mutex<Option<(SetKeeper, tokio::task::JoinHandle<()>)>>,
        /// What the last start read from the kept file, until a poller takes it.
        kept: Mutex<Option<KeptSet>>,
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
            let state = tempfile::tempdir().expect("a state folder");
            crate::custody_dir(state.path());
            Self {
                plane,
                audit: Arc::new(RecordingAudit::default()),
                authorized,
                root: MeshRoot::generate(),
                state,
                keeping: Mutex::new(None),
                kept: Mutex::new(None),
            }
        }

        fn mesh_dir(&self) -> PathBuf {
            self.state.path().join("mesh")
        }

        fn kept_path(&self) -> PathBuf {
            self.mesh_dir().join(super::super::kept::KEPT_SET_FILE)
        }

        /// What the kept file holds, if it is there.
        fn kept_bytes(&self) -> Option<Vec<u8>> {
            std::fs::read(self.kept_path()).ok()
        }

        /// Put `bytes` where the seat's own writer puts a set, by its write.
        fn put_kept(&self, bytes: &[u8]) {
            crate::kept_list::write_kept(
                &self.kept_path(),
                super::super::kept::KEPT_SET_TEMP,
                bytes,
            )
            .expect("write the kept set");
        }

        /// [`Rig::enroll`], and the subject [`Rig::record`]'s grants name.
        fn enroll_subject(&self) {
            self.enroll();
            self.plane
                .observe_subject(proxenos_types::UserId(USER.parse().expect("fixture uuid")));
        }

        /// Whether the plane admits [`OTHER`] to this seat's ssh: the one
        /// thing [`Rig::record`] grants.
        async fn admits(&self) -> bool {
            let admission = proxenos_grants::ClassOperation::SshAdmission {
                dialer: OTHER,
                target_service: "ssh",
            };
            matches!(
                self.plane.verify(&admission, NOW).await,
                proxenos_grants::Verdict::Allow { .. }
            )
        }

        /// A poller wired as main wires it: what it installs is saved in the
        /// state folder, and after [`Rig::restart`] it holds what that start
        /// read back. The clock is [`NOW`].
        fn seat_poller(&self) -> GrantSetPoller {
            let keeper = self
                .keeping
                .lock()
                .unwrap()
                .get_or_insert_with(|| {
                    let (keeper, writer) = super::super::kept::keep_grant_set(&self.mesh_dir());
                    (keeper, tokio::spawn(writer))
                })
                .0
                .clone();
            self.poller_at(|| NOW)
                .with_kept(self.kept.lock().unwrap().take(), Some(keeper))
        }

        /// proxd stops: the writer saves what still waits and ends. Every
        /// poller must be dropped first, as the poller task is when proxd
        /// stops.
        async fn stop(&self) {
            let Some((keeper, writer)) = self.keeping.lock().unwrap().take() else {
                return;
            };
            drop(keeper);
            tokio::time::timeout(Duration::from_secs(15), writer)
                .await
                .expect("INSTRUMENT: a poller still holds the keeper")
                .expect("the writer");
        }

        /// proxd starts again on the same state folder: nothing that was
        /// held in memory is left, the root and the audit log are the same,
        /// and the kept set is read as main reads it. `Err` is a start that
        /// refuses.
        async fn start(&mut self) -> anyhow::Result<()> {
            let kept = super::super::kept::read_kept_grant_set(
                &self.mesh_dir(),
                &self.mesh_dir().join("grant-set.bin"),
            )
            .await?;
            *self.kept.lock().unwrap() = kept;
            self.authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            self.plane = Arc::new(GrantPlane::new(
                Arc::new(NeverSpends),
                self.authorized.clone(),
                endpoint(1),
                None,
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                EnforcePosture::Off,
            ));
            Ok(())
        }

        /// [`Rig::stop`], then a [`Rig::start`] that does not refuse.
        async fn restart(&mut self) {
            self.stop().await;
            self.start().await.expect("the start");
        }

        /// Run the gate the way the poller does, with this rig's audit log.
        async fn install(&self, bytes: &[u8]) -> GrantSetOutcome {
            install_grant_set(
                &self.plane,
                self.plane.seat_device_uuid().as_deref(),
                self.audit.as_ref(),
                &self.root_pub(),
                bytes,
                GrantSetSource::File,
                None,
                false,
                None,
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
                            // would put every one of them in the band. See
                            // CERT_NOT_AFTER for why it is the ceiling's max.
                            not_after_unix: CERT_NOT_AFTER,
                            capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                                .public_bytes()
                                .to_vec(),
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
        // every tick is work for nothing.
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
            row.cert_not_after_unix, CERT_NOT_AFTER,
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
    /// effect until it is fixed; the WARN says so, once, and so does one
    /// `grant.set_rejected{custody_refused}` row (operator ruling 2026-10-16).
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
                assert_eq!(
                    poller.on_read(path, Err(refusal()), None).await,
                    None,
                    "nothing reached the gate"
                );
                assert_eq!(poller.on_read(path, Err(refusal()), None).await, None);
                assert_eq!(
                    rig.audit.kinds(),
                    vec![
                        "grant.set_installed".to_owned(),
                        "grant.set_rejected".to_owned()
                    ],
                    "one row for the refused file, quiet on the next tick"
                );
                assert_eq!(
                    rig.audit.last::<audit_proto::GrantSetRejectedPayload>(),
                    audit_proto::GrantSetRejectedPayload {
                        reason: "custody_refused".into(),
                        source: "file".into(),
                        current_seq: 0,
                        candidate_seq: 0,
                        ..Default::default()
                    },
                    "no bytes were read, so no sequence is recorded"
                );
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

    /// The Astra round's audit rows (operator rulings 2026-10-16), on every
    /// lane: a grant-set file that is there but not read appends one
    /// `grant.set_rejected` row per refused file, not one per tick —
    /// `custody_refused` when the custody check refused it, `read_failed`
    /// when the read failed for any other cause. Each rows again only when
    /// its refusal or failure, or the file's version, changes from the last
    /// reported; any read that lands, or an absent file, re-arms both, so a
    /// recurring failure rows once per recurrence and is never silent (the
    /// record's D1–D3, `future/0313`); a refusal and a failure each keep the
    /// other's budget. A Windows sharing or lock violation (a copy still
    /// writing) rows nothing and keeps the read-failure budget at the first
    /// poll that meets it, and from the next is a failure like any other, on
    /// the file's current version (off Windows 32 and 33 are `EPIPE` and
    /// `EDOM`, failures). Every WARN names the actor holding the remedy. The
    /// installed set stays throughout, and no row records a sequence.
    #[tokio::test]
    async fn a_set_that_is_there_but_not_read_appends_one_row_per_refused_file_table() {
        use std::io::{Error, ErrorKind};
        use std::time::SystemTime;
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global (F-51).
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let path = Path::new("mesh/grant-set.bin");
        let refusal = |found: &str| {
            Error::from(proxenos_ipc::CustodyRefusal {
                path: path.to_path_buf(),
                found: found.to_string(),
                account: "S-1-5-21-1-2-3-1000".to_string(),
            })
        };
        let everyone = "its DACL grants Everyone (S-1-1-0)";
        let admins = "its DACL grants BUILTIN\\Administrators (S-1-5-32-544)";
        let denied = || Error::from(ErrorKind::PermissionDenied);
        let fault = || Error::other("the disk went away");
        let reset = || Error::other("the controller reset");
        let held = || Error::from_raw_os_error(proxenos_ipc::ERROR_SHARING_VIOLATION);
        let locked = || Error::from_raw_os_error(ERROR_LOCK_VIOLATION);
        let stamp = |secs: u64| Some((SystemTime::UNIX_EPOCH + Duration::from_secs(secs), 100));
        let w = cfg!(windows);
        let rig = Rig::new();
        rig.enroll();
        let mut poller = rig.poller_at(|| NOW);
        // (custody_refused rows, read_failed rows), every row checked whole.
        let rows = || {
            let events = rig.audit.0.lock().unwrap();
            let mut counts = (0, 0);
            for event in events.iter().filter(|e| e.kind == "grant.set_rejected") {
                let row =
                    audit_proto::GrantSetRejectedPayload::decode(event.payload.as_slice()).unwrap();
                assert_eq!(
                    (row.source.as_str(), row.current_seq, row.candidate_seq),
                    ("file", 0, 0),
                    "{row:?}"
                );
                match row.reason.as_str() {
                    "custody_refused" => counts.0 += 1,
                    "read_failed" => counts.1 += 1,
                    other => panic!("unexpected reason {other}"),
                }
            }
            counts
        };
        assert_eq!(
            poller.on_read(path, Ok(rig.set_bytes(1, None)), None).await,
            Some(GrantSetOutcome::Installed { seq: 1 }),
            "INSTRUMENT: the base install"
        );
        // (case, the read, its stamp, the rows after it); `w` picks the
        // Windows count where 32 and 33 mean another program holds the file.
        type Step = (
            &'static str,
            std::io::Result<Vec<u8>>,
            Option<proxenos_ipc::FileStamp>,
            (usize, usize),
        );
        let pick = |on_windows: usize, elsewhere: usize| if w { on_windows } else { elsewhere };
        let steps: Vec<Step> = vec![
            ("refused", Err(refusal(everyone)), stamp(10), (1, 0)),
            (
                "the same refusal of the same file: quiet",
                Err(refusal(everyone)),
                stamp(10),
                (1, 0),
            ),
            (
                "the same refusal, the file replaced",
                Err(refusal(everyone)),
                stamp(11),
                (2, 0),
            ),
            (
                "a different refusal of the same file",
                Err(refusal(admins)),
                stamp(11),
                (3, 0),
            ),
            ("a failed read", Err(denied()), stamp(11), (3, 1)),
            (
                "the same failure of the same file: quiet",
                Err(denied()),
                stamp(11),
                (3, 1),
            ),
            (
                "the custody latch kept through it: quiet",
                Err(refusal(admins)),
                stamp(11),
                (3, 1),
            ),
            (
                "the failure budget kept through a refusal: quiet",
                Err(denied()),
                stamp(11),
                (3, 1),
            ),
            (
                "the same failure, the file replaced",
                Err(denied()),
                stamp(12),
                (3, 2),
            ),
            (
                "a different failure of the same file",
                Err(fault()),
                stamp(12),
                (3, 3),
            ),
            (
                "another failure of the same kind",
                Err(reset()),
                stamp(12),
                (3, 4),
            ),
            (
                "absent",
                Err(Error::from(ErrorKind::NotFound)),
                None,
                (3, 4),
            ),
            (
                "the same failure right after an absence",
                Err(reset()),
                stamp(12),
                (3, 5),
            ),
            (
                "held: quiet at its first poll",
                Err(held()),
                stamp(12),
                (3, pick(5, 6)),
            ),
            (
                "the failure before it: quiet where it was kept",
                Err(reset()),
                stamp(12),
                (3, pick(5, 7)),
            ),
            ("held once more", Err(held()), stamp(12), (3, pick(5, 8))),
            (
                "still held at the next poll: reported",
                Err(held()),
                stamp(12),
                (3, pick(6, 8)),
            ),
            (
                "still held, the same version: quiet",
                Err(held()),
                stamp(12),
                (3, pick(6, 8)),
            ),
            (
                "a version written under the hold: reported",
                Err(held()),
                stamp(13),
                (3, pick(7, 9)),
            ),
            (
                "absent again",
                Err(Error::from(ErrorKind::NotFound)),
                None,
                (3, pick(7, 9)),
            ),
            (
                "locked: quiet at its first poll",
                Err(locked()),
                stamp(14),
                (3, pick(7, 10)),
            ),
            (
                "still locked at the next poll: reported",
                Err(locked()),
                stamp(14),
                (3, pick(8, 10)),
            ),
            (
                "a failure after the lock",
                Err(fault()),
                stamp(12),
                (3, pick(9, 11)),
            ),
            (
                "the same refusal after an absence",
                Err(refusal(admins)),
                stamp(11),
                (4, pick(9, 11)),
            ),
        ];
        for (case, read, stamp, expected) in steps {
            assert_eq!(
                poller.on_read(path, read, stamp).await,
                None,
                "{case}: nothing reached the gate"
            );
            assert_eq!(rows(), expected, "{case}: {:?}", rig.audit.kinds());
            assert_eq!(rig.installed_seq(), Some(1), "{case}: the set stays");
        }
        let before = rows();
        assert_eq!(
            poller.on_read(path, Ok(rig.set_bytes(2, None)), None).await,
            Some(GrantSetOutcome::Installed { seq: 2 }),
            "fixed, the newer set installs"
        );
        assert_eq!(poller.on_read(path, Err(fault()), stamp(12)).await, None);
        assert_eq!(
            poller.on_read(path, Err(refusal(admins)), stamp(11)).await,
            None
        );
        assert_eq!(
            rows(),
            (before.0 + 1, before.1 + 1),
            "a read that lands re-arms both"
        );
        // The same bytes again re-arm too: a failure that recurs on an
        // unchanged file rows once per recurrence, never silent (D1–D3:
        // each tighter re-arm let an unread new version go unreported).
        assert_eq!(
            poller.on_read(path, Ok(rig.set_bytes(2, None)), None).await,
            None,
            "INSTRUMENT: the same bytes are not judged again"
        );
        assert_eq!(poller.on_read(path, Err(fault()), stamp(12)).await, None);
        assert_eq!(
            poller.on_read(path, Err(refusal(admins)), stamp(11)).await,
            None
        );
        assert_eq!(
            rows(),
            (before.0 + 2, before.1 + 2),
            "the same bytes re-arm both"
        );
        // D1: a failure with no version (its metadata unreadable too) rows
        // again after any read that lands, so a new set delivered that way is
        // never the failure already reported.
        assert_eq!(poller.on_read(path, Err(denied()), None).await, None);
        assert_eq!(
            poller.on_read(path, Ok(rig.set_bytes(2, None)), None).await,
            None
        );
        assert_eq!(poller.on_read(path, Err(denied()), None).await, None);
        assert_eq!(
            rows(),
            (before.0 + 2, before.1 + 4),
            "no version: rows again after a read"
        );
        // Each WARN names who holds the remedy.
        let logs = std::fs::read_to_string(log.path()).unwrap();
        let count = |text: &str| logs.matches(text).count();
        assert_eq!(
            count("another program has held it open since the last poll"),
            pick(2, 0),
            "{logs}"
        );
        assert_eq!(count("until that program closes it"), pick(2, 0));
        assert_eq!(
            count("another program has held a lock on it since the last poll"),
            pick(1, 0),
            "{logs}"
        );
        assert_eq!(count("until that program releases it"), pick(1, 0));
        assert_eq!(count("until proxd's account can read it"), 4, "{logs}");
        assert_eq!(count("until the read succeeds"), pick(6, 11), "{logs}");
    }

    /// SV-Y's latent per-tick row: a blocking read that panics on every tick
    /// is ONE failure to the read-failure budget, whatever task id each
    /// tick's `JoinError` names, so it appends one `read_failed` row, not one
    /// per tick.
    #[tokio::test]
    async fn a_read_task_that_fails_every_tick_appends_one_row() {
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global (F-51).
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let rig = Rig::new();
        rig.enroll();
        let mut poller = rig.poller_at(|| NOW);
        let path = Path::new("mesh/grant-set.bin");
        for _ in 0..3 {
            let join = tokio::task::spawn_blocking(|| -> Vec<u8> {
                panic!("INSTRUMENT: a read that panics")
            })
            .await
            .expect_err("INSTRUMENT: the read task panicked");
            assert!(join.is_panic(), "INSTRUMENT: {join}");
            assert_eq!(
                poller
                    .on_read(path, Err(blocking_read_failed(&join)), None)
                    .await,
                None
            );
        }
        assert_eq!(
            rig.audit.kinds(),
            vec!["grant.set_rejected".to_owned()],
            "one row for three ticks"
        );
        assert_eq!(
            rig.audit
                .last::<audit_proto::GrantSetRejectedPayload>()
                .reason,
            "read_failed"
        );
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(
            logs.matches("its read did not complete (the blocking read panicked)")
                .count(),
            1,
            "the WARN says the read did not complete, not that the file is unreadable: {logs}"
        );
    }

    /// #676's narrowed review: a `custody_refused` or `read_failed` row whose
    /// append fails is not counted as reported, so a later poll that still
    /// refuses the file, or still finds it unread, appends it, and from then
    /// on the budget holds as before. The loss is logged with `append_or_log`'s level, text and
    /// fields.
    #[tokio::test]
    async fn a_lost_unread_file_row_is_appended_at_the_next_poll_table() {
        use std::io::{Error, ErrorKind};
        use std::sync::atomic::Ordering::SeqCst;
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global (F-51).
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let path = Path::new("mesh/grant-set.bin");
        let stamp = Some((
            std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(10),
            100,
        ));
        type Read = fn() -> std::io::Result<Vec<u8>>;
        // (the row's reason, the read that is there but not read)
        let reads: Vec<(&str, Read)> = vec![
            ("custody_refused", || {
                Err(Error::from(proxenos_ipc::CustodyRefusal {
                    path: Path::new("mesh/grant-set.bin").to_path_buf(),
                    found: "its DACL grants Everyone (S-1-1-0)".to_string(),
                    account: "S-1-5-21-1-2-3-1000".to_string(),
                }))
            }),
            ("read_failed", || {
                Err(Error::from(ErrorKind::PermissionDenied))
            }),
        ];
        for (reason, read) in reads {
            let rig = Rig::new();
            rig.enroll();
            let mut poller = rig.poller_at(|| NOW);
            let rows = || {
                rig.audit
                    .0
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|e| e.kind == "grant.set_rejected")
                    .map(|e| {
                        audit_proto::GrantSetRejectedPayload::decode(e.payload.as_slice())
                            .unwrap()
                            .reason
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                poller.on_read(path, Ok(rig.set_bytes(1, None)), None).await,
                Some(GrantSetOutcome::Installed { seq: 1 }),
                "INSTRUMENT: {reason}: the base install"
            );
            rig.audit.1.store(1, SeqCst);
            assert_eq!(poller.on_read(path, read(), stamp).await, None);
            assert_eq!(
                (rows().len(), rig.audit.1.load(SeqCst)),
                (0, 0),
                "INSTRUMENT: {reason}: the one failing append was spent on the row"
            );
            assert_eq!(poller.on_read(path, read(), stamp).await, None);
            assert_eq!(
                rows(),
                vec![reason.to_owned()],
                "{reason}: the lost row is appended at the next poll"
            );
            assert_eq!(poller.on_read(path, read(), stamp).await, None);
            assert_eq!(rows().len(), 1, "{reason}: once landed, quiet as before");
            assert_eq!(rig.installed_seq(), Some(1), "{reason}: the set stays");
        }
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(
            logs.matches("audit append FAILED; record lost").count(),
            2,
            "one loss logged per reason: {logs}"
        );
    }

    /// SV-Y's O1: a tick that reads nothing (a refused, a failed or an absent
    /// file) still judges the aging band. That is the seat these rows are
    /// about: one whose newer set is not arriving.
    #[tokio::test]
    async fn a_tick_that_reads_nothing_still_judges_the_aging_band_table() {
        use std::io::{Error, ErrorKind};
        use std::sync::atomic::{AtomicU64, Ordering};
        static CLOCK: AtomicU64 = AtomicU64::new(0);
        const HALF_CEILING: u64 = proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS / 2;
        let path = Path::new("mesh/grant-set.bin");
        type Read = fn() -> std::io::Result<Vec<u8>>;
        let reads: Vec<(&str, Read)> = vec![
            ("refused", || {
                Err(Error::from(proxenos_ipc::CustodyRefusal {
                    path: Path::new("mesh/grant-set.bin").to_path_buf(),
                    found: "its DACL grants Everyone (S-1-1-0)".to_string(),
                    account: "S-1-5-21-1-2-3-1000".to_string(),
                }))
            }),
            ("failed", || Err(Error::from(ErrorKind::PermissionDenied))),
            ("absent", || Err(Error::from(ErrorKind::NotFound))),
        ];
        for (case, read) in reads {
            CLOCK.store(NOW, Ordering::SeqCst);
            let rig = Rig::new();
            rig.enroll();
            let mut poller = rig.poller_at(|| CLOCK.load(Ordering::SeqCst));
            let aging = || {
                rig.audit
                    .kinds()
                    .iter()
                    .filter(|k| *k == "grant.set_aging")
                    .count()
            };
            assert_eq!(
                poller.on_read(path, Ok(rig.set_bytes(1, None)), None).await,
                Some(GrantSetOutcome::Installed { seq: 1 }),
                "INSTRUMENT: {case}: the base install"
            );
            assert_eq!(aging(), 0, "INSTRUMENT: {case}: not yet in the band");
            CLOCK.store(NOW + HALF_CEILING + 1, Ordering::SeqCst);
            assert_eq!(poller.on_read(path, read(), None).await, None);
            assert_eq!(aging(), 1, "{case}: {:?}", rig.audit.kinds());
        }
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
    /// through the custody reader off the async thread and hands the read to
    /// `on_read`, which WARNs and appends its row on a failed read, judges the
    /// read with the latch, WARNs and appends its row on a refusal, and hands
    /// the tick the bytes, in that order; the boot check reads through the
    /// same reader.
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
        let blocking = at("tokio::task::spawn_blocking(move || {");
        let read = at(reader);
        let gated = at(".filter(|e| e.kind() != std::io::ErrorKind::NotFound)");
        let stamped = at(concat!("proxenos_ipc::file", "_stamp(&path)"));
        let joined = at("unwrap_or_else(|e| (Err(blocking_read_failed(&e)), None))");
        let judged = at("poller.on_read(&set_path, read, stamp).await;");
        assert!(
            blocking < read && read < gated && gated < stamped && stamped < judged,
            "a stamp only for a file that is there, taken off the async thread"
        );
        assert!(joined < judged, "a failed read task gets the fixed text");
        // Whitespace-blind: rustfmt decides where the calls wrap.
        let on_read = production
            .split_once("pub(crate) async fn on_read(")
            .expect("the poller's read judge")
            .1
            .split_once("\n    }\n")
            .expect("on_read is unclosed")
            .0
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let at = |needle: &str| {
            on_read
                .find(needle)
                .unwrap_or_else(|| panic!("on_read lacks `{needle}`: {on_read}"))
        };
        let failed_warn = at("tracing::warn!(");
        let failed_row = at("REJECT_REASON_READ_FAILED, GrantSetSource::File,");
        let judged = at("let (bytes, refused) = self.refusals.judge(read, stamp);");
        let custody = &on_read[judged..];
        let warn = custody.find("tracing::warn!(").expect("the custody WARN");
        let row = custody
            .find("REJECT_REASON_CUSTODY, GrantSetSource::File,")
            .expect("the custody row");
        let tick = custody.find("self.on_tick(bytes).await").expect("the tick");
        assert!(failed_warn < failed_row && failed_row < judged);
        assert!(warn < row && row < tick);
        assert!(
            !on_read.contains("return"),
            "every read reaches the tick, so the aging band is judged"
        );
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
            GrantSetOutcome::Conflict { seq: 5 }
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

        // These two are the refusals whose sequences are authenticated — the
        // candidate cleared its root signature before the gate ever saw it —
        // so they are the ones that may record them.
        let rows = rig.audit.all::<audit_proto::GrantSetRejectedPayload>();
        let told: Vec<_> = rows
            .iter()
            .map(|row| (row.reason.as_str(), row.current_seq, row.candidate_seq))
            .collect();
        assert_eq!(
            told,
            [
                (REJECT_REASON_CONFLICT, 5, 5),
                (REJECT_REASON_ROLLBACK, 5, 4)
            ]
        );
    }

    /// A grant is revoked by leaving it out of the next set, and the seat
    /// refuses to go back to the set before. A restart must not undo that: the
    /// older set, still lying at the path or put back there, does not install
    /// again, and the grant it holds stays revoked.
    #[tokio::test]
    async fn a_restart_does_not_go_back_behind_the_set_it_had_installed() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let two = rig.set_bytes(2, None);

        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert!(
            rig.admits().await,
            "the control: set 1 grants the admission"
        );
        assert_eq!(
            poller.on_tick(Some(two)).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert!(!rig.admits().await, "set 2 leaves the grant out");
        drop(poller);

        rig.restart().await;
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one)).await;
        assert_ne!(
            rig.installed_seq(),
            Some(1),
            "the set before the one this seat had installed is in force again"
        );
        assert!(
            !rig.admits().await,
            "the grant that set 2 left out is granted again"
        );
    }

    /// A thread-local log sink for one test, and the file it writes.
    fn log_sink() -> (tempfile::NamedTempFile, tracing::subscriber::DefaultGuard) {
        let log = tempfile::NamedTempFile::new().expect("a log file");
        // Thread-local, never global (F-51); the poller runs on this thread.
        let guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().expect("reopen the log"))
                .finish(),
        );
        (log, guard)
    }

    /// After a restart the set the seat had installed is in force again: from
    /// the operator's file when that still holds it, from the seat's own kept
    /// file when the operator's file is gone. A newer set without records is
    /// what ends every grant, and it too stays in force over a restart.
    #[tokio::test]
    async fn the_set_a_seat_had_installed_is_in_force_again_after_a_restart() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        assert_eq!(rig.kept_bytes(), None, "INSTRUMENT: no kept set yet");
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        drop(poller);
        rig.restart().await;
        assert_eq!(
            rig.kept_bytes().as_deref(),
            Some(one.as_slice()),
            "a first install is saved"
        );

        // The operator's file still holds the set: from the file, as before.
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert_eq!(
            rig.audit
                .last::<audit_proto::GrantSetInstalledPayload>()
                .source,
            "file"
        );
        assert!(rig.admits().await);
        drop(poller);
        rig.restart().await;

        // The operator's file is gone: from the kept file.
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(None).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        let row = rig.audit.last::<audit_proto::GrantSetInstalledPayload>();
        assert_eq!((row.source.as_str(), row.seq), ("kept", 1));
        assert!(
            row.revoked_grant_ids.is_empty(),
            "the first install of a run revokes nothing"
        );
        assert!(rig.admits().await);

        let two = rig.set_bytes(2, None);
        assert_eq!(
            poller.on_tick(Some(two)).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert!(!rig.admits().await, "a newer set without records");
        drop(poller);
        rig.restart().await;
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(None).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert!(!rig.admits().await, "and none after a restart");
    }

    /// At a start the operator's file holds the kept set's number with other
    /// content: the kept set is the one in force, and the file's set is
    /// refused by the gate's own WARN and row, once and not at every tick.
    #[tokio::test]
    async fn the_kept_set_stays_when_the_file_holds_its_number_with_other_content() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let kept = rig.set_bytes_with(2, &["g-1"]);
        let other = rig.set_bytes(2, None);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(kept.clone())).await;
        drop(poller);
        rig.restart().await;
        rig.enroll_subject();
        let rows = rig.audit.kinds().len();

        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(other.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert!(rig.admits().await, "the kept set's grant is in force");
        let installed = rig.audit.all::<audit_proto::GrantSetInstalledPayload>();
        assert_eq!(installed.last().expect("an install row").source, "kept");
        let refused = rig.audit.all::<audit_proto::GrantSetRejectedPayload>();
        let [refused] = refused.as_slice() else {
            panic!("one refusal row, got {}", refused.len());
        };
        assert_eq!(
            (
                refused.reason.as_str(),
                refused.source.as_str(),
                refused.current_seq,
                refused.candidate_seq
            ),
            ("same_seq_other_content", "file", 2, 2)
        );
        assert_eq!(poller.on_tick(Some(other)).await, None, "silent after that");
        assert_eq!(rig.audit.kinds().len(), rows + 2);
        drop(poller);
        rig.stop().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(kept.as_slice()));
    }

    /// An older file at a start is passed over with one INFO line and no row,
    /// at the first tick and at every one after it. Another older file is
    /// then the gate's to refuse, as in a run that never stopped.
    #[tokio::test]
    async fn an_older_file_at_a_start_is_passed_over_without_an_alarm() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one.clone())).await;
        poller.on_tick(Some(rig.set_bytes(2, None))).await;
        drop(poller);
        rig.restart().await;
        rig.enroll_subject();
        let rows = rig.audit.kinds().len();

        let (log, _sink) = log_sink();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert_eq!(poller.on_tick(Some(one)).await, None);
        assert_eq!(
            rig.audit.kinds()[rows..],
            ["grant.set_installed"],
            "the kept set's install and nothing of the file"
        );
        let said = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(
            said.matches("is older than the grant set this seat had installed")
                .count(),
            1,
            "{said}"
        );
        assert!(
            said.contains("file_seq=1") && said.contains("kept_seq=2"),
            "{said}"
        );
        assert!(!said.contains("WARN"), "{said}");

        let another = rig.set_bytes_with(1, &["g-2"]);
        assert_eq!(
            poller.on_tick(Some(another)).await,
            Some(GrantSetOutcome::RollbackRefused {
                current: 2,
                candidate: 1
            })
        );
    }

    /// A newer file at a start is the newest set: it installs from the file,
    /// by one row, and is saved. The kept set before it is not installed
    /// first, so its grants are at no moment in force in this run.
    #[tokio::test]
    async fn a_newer_file_at_a_start_installs_alone_and_is_saved() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(rig.set_bytes_with(1, &["g-1"]))).await;
        drop(poller);
        rig.restart().await;
        rig.enroll_subject();
        let rows = rig.audit.kinds().len();
        let two = rig.set_bytes(2, None);

        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(two.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert_eq!(rig.audit.kinds()[rows..], ["grant.set_installed"]);
        let row = rig.audit.last::<audit_proto::GrantSetInstalledPayload>();
        assert_eq!((row.source.as_str(), row.seq), ("file", 2));
        assert_eq!(rig.plane.floor(), 2);
        drop(poller);
        rig.stop().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(two.as_slice()));
    }

    /// A file that does not count beside a kept set (undecodable, of another
    /// root, for another seat): the kept set is in force, and the file gets
    /// the gate's own refusal, at the start and not again.
    #[tokio::test]
    async fn a_file_that_does_not_count_leaves_the_kept_set_in_force_and_is_refused_once() {
        let stranger = MeshRoot::generate();
        for (case, reason) in [
            ("undecodable", REJECT_REASON_DECODE),
            ("another root", GrantError::AuthorityMismatch.reason()),
            ("another seat", GrantError::ScopeMismatch.reason()),
        ] {
            let mut rig = Rig::new();
            rig.enroll_subject();
            let mut poller = rig.seat_poller();
            poller.on_tick(Some(rig.set_bytes_with(1, &["g-1"]))).await;
            drop(poller);
            rig.restart().await;
            rig.enroll_subject();
            let file = match case {
                "undecodable" => b"not a grant set".to_vec(),
                "another root" => rig.set_bytes_from(&stranger, 9, None, vec![]),
                _ => rig.set_bytes(9, Some(OTHER)),
            };

            let mut poller = rig.seat_poller();
            assert_eq!(
                poller.on_tick(Some(file.clone())).await,
                Some(GrantSetOutcome::Installed { seq: 1 }),
                "{case}"
            );
            assert!(rig.admits().await, "{case}");
            assert_eq!(rig.plane.floor(), 1, "{case}");
            assert_eq!(poller.on_tick(Some(file)).await, None, "{case}");
            let refused = rig.audit.all::<audit_proto::GrantSetRejectedPayload>();
            let [refused] = refused.as_slice() else {
                panic!("{case}: one refusal row, got {}", refused.len());
            };
            assert_eq!(
                (refused.reason.as_str(), refused.source.as_str()),
                (reason, "file"),
                "{case}"
            );
        }
    }

    /// A kept set that another root signed is not this seat's: it is said
    /// once and holds back nothing. The seat's own set installs at any number
    /// and takes its place in the file.
    #[tokio::test]
    async fn a_kept_set_of_another_root_is_ignored_and_replaced() {
        let mut rig = Rig::new();
        let stranger = MeshRoot::generate();
        rig.put_kept(&rig.set_bytes_from(&stranger, 9, None, vec![]));
        rig.start()
            .await
            .expect("a set that verifies under the key it names starts");
        rig.enroll_subject();
        let one = rig.set_bytes(1, None);

        let (log, _sink) = log_sink();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert_eq!(rig.plane.floor(), 1, "the stranger's 9 is no floor");
        poller.on_tick(Some(one.clone())).await;
        let said = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(said.matches("signed by another root").count(), 1, "{said}");
        drop(poller);
        rig.stop().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(one.as_slice()));
    }

    /// A set the root signed for another seat does not count here, at the
    /// operator's path (refused by name, as before) or as the kept file (one
    /// WARN): neither holds back this seat's own lower set.
    #[tokio::test]
    async fn a_set_for_another_seat_holds_back_nothing() {
        let mut rig = Rig::new();
        let theirs = rig.set_bytes(9, Some(OTHER));
        let ours = rig.set_bytes(1, Some(SEAT));
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(theirs.clone())).await,
            Some(GrantSetOutcome::Rejected {
                reason: "scope_mismatch"
            })
        );
        assert_eq!(rig.plane.floor(), 0);
        assert_eq!(
            poller.on_tick(Some(ours.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        drop(poller);
        rig.stop().await;

        rig.put_kept(&theirs);
        rig.start().await.expect("the root's own set starts");
        rig.enroll_subject();
        let (log, _sink) = log_sink();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(ours)).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert_eq!(rig.plane.floor(), 1);
        let said = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(said.matches("signed for another seat").count(), 1, "{said}");
        assert!(said.contains(OTHER), "{said}");
    }

    /// Until a member list names the seat nothing is judged: no set installs
    /// and no floor is set. When one does, the newest set is judged first,
    /// and the older one that lay at the path in between is not installed.
    #[tokio::test]
    async fn the_newest_set_waits_until_a_list_names_the_seat() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(rig.set_bytes(2, None))).await;
        drop(poller);
        rig.restart().await;

        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Parked)
        );
        assert_eq!((rig.installed_seq(), rig.plane.floor()), (None, 0));
        rig.enroll_subject();
        assert_eq!(
            poller.on_tick(Some(one)).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert_eq!(
            rig.audit
                .last::<audit_proto::GrantSetInstalledPayload>()
                .source,
            "kept"
        );
        assert!(!rig.admits().await);
    }

    /// A tick judges with one reading of the seat's name. A tick that found
    /// the seat unnamed parks, also when a member list names the seat by the
    /// time the gate is reached: the gate does not look again, so no set gets
    /// in ahead of the first offer and its floor, and the kept file is not
    /// written over.
    #[tokio::test]
    async fn a_tick_that_found_no_seat_parks_though_a_list_names_it_by_then() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let two = rig.set_bytes(2, None);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one.clone())).await;
        poller.on_tick(Some(two.clone())).await;
        drop(poller);
        rig.restart().await;

        // The list is in by now; the tick's own look was before it.
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.tick_for(None, Some(one.clone())).await,
            Some(GrantSetOutcome::Parked)
        );
        assert_eq!((rig.installed_seq(), rig.plane.floor()), (None, 0));
        assert_eq!(
            poller.on_tick(Some(one)).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        assert!(!rig.admits().await);
        drop(poller);
        rig.stop().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(two.as_slice()));
    }

    /// The floor holds at this gate while no set is in force: an older set is
    /// refused, the row names the floor, and a newer set installs.
    #[tokio::test]
    async fn the_floor_holds_at_the_gate_while_no_set_is_in_force() {
        let rig = Rig::new();
        rig.enroll_subject();
        rig.plane.set_floor(2);
        let mut poller = rig.poller_at(|| NOW);
        assert_eq!(
            poller.on_tick(Some(rig.set_bytes_with(1, &["g-1"]))).await,
            Some(GrantSetOutcome::RollbackRefused {
                current: 2,
                candidate: 1
            })
        );
        assert!(!rig.admits().await);
        let row = rig.audit.sole::<audit_proto::GrantSetRejectedPayload>();
        assert_eq!((row.current_seq, row.candidate_seq), (2, 1));
        assert_eq!(
            poller.on_tick(Some(rig.set_bytes(3, None))).await,
            Some(GrantSetOutcome::Installed { seq: 3 })
        );
    }

    /// A grant set under `root`'s signature that the mint would not sign:
    /// `edit` changes the bytes to be signed before the signature is made.
    fn root_signed(
        root: &p256::ecdsa::SigningKey,
        seq: u64,
        issued_at: u64,
        edit: impl FnOnce(&mut Vec<u8>),
    ) -> Vec<u8> {
        use p256::ecdsa::signature::Signer as _;

        let mut message = proxenos_mesh_cert::grant_set_signing_bytes(
            GRANT_SET_PROFILE_V1,
            seq,
            issued_at,
            None,
            None,
            vec![],
            &root.verifying_key().to_sec1_bytes(),
        )
        .expect("signing bytes");
        edit(&mut message);
        let signature: p256::ecdsa::Signature = root.sign(&message);
        proxenos_mesh_cert::assemble_grant_set(
            GRANT_SET_PROFILE_V1,
            message,
            signature.to_bytes().to_vec(),
        )
        .expect("assemble set")
        .encode_to_vec()
    }

    /// The gate can refuse the newest set although the root signed it (here
    /// for a refresh cadence of zero, which the mint does not sign). Then no
    /// set is in force: whichever of the two files holds the older set, it
    /// does not come in, and a newer one does. A file that holds the refused
    /// kept set's own number with other content is not older: it installs.
    #[tokio::test]
    async fn a_newest_set_that_the_gate_refuses_lets_no_older_one_in() {
        let root = p256::ecdsa::SigningKey::from_slice(&[0x42; 32]).expect("fixture key");
        let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
        let signed = |seq: u64, issued_at: u64, zero_cadence: bool| {
            root_signed(&root, seq, issued_at, |message| {
                if zero_cadence {
                    // `refresh_interval_secs`, tag 7 and the payload's last: 0.
                    message.extend_from_slice(&[0x38, 0x00]);
                }
            })
        };
        let refused = Some(GrantSetOutcome::Rejected {
            reason: GrantError::ZeroRefreshInterval.reason(),
        });
        let (older, newest) = (signed(1, NOW, false), signed(2, NOW, true));
        // The refused set's number on a set that the gate takes.
        let twin = signed(2, NOW - 1, false);
        for (case, kept, file, taken) in [
            ("the kept set is the newest", &newest, &older, false),
            ("the file's set is the newest", &older, &newest, false),
            (
                "the file holds the refused kept set's number",
                &newest,
                &twin,
                true,
            ),
        ] {
            let kept_is_newest = kept == &newest;
            let mut rig = Rig::new();
            rig.put_kept(kept);
            rig.start().await.expect("the root's own set starts");
            rig.enroll();
            let kept = rig.kept.lock().unwrap().take();
            let (plane, audit) = (rig.plane.clone(), rig.audit.clone());
            let (keeper, writer) = taken
                .then(|| super::super::kept::keep_grant_set(&rig.mesh_dir()))
                .map(|(keeper, writer)| (keeper, tokio::spawn(writer)))
                .unzip();
            let mut poller = GrantSetPoller::new(plane, audit, root_pub.clone())
                .with_clock(|| NOW)
                .with_kept(kept, keeper);
            assert_eq!(poller.on_tick(Some(file.clone())).await, refused, "{case}");
            assert_eq!(rig.plane.floor(), 2, "{case}");
            // No older set, but the refused set's own number is not below
            // the floor: that file's set installs, and is saved in the
            // refused one's place.
            if let Some(writer) = writer {
                assert_eq!(rig.installed_seq(), Some(2), "{case}");
                drop(poller);
                tokio::time::timeout(Duration::from_secs(15), writer)
                    .await
                    .expect("INSTRUMENT: a poller still holds the keeper")
                    .expect("the writer");
                assert_eq!(rig.kept_bytes().as_deref(), Some(twin.as_slice()), "{case}");
                continue;
            }
            assert_eq!(rig.installed_seq(), None, "{case}");
            // Only a kept set that installed is absorbed at the path: the
            // refused one put there is the gate's to refuse.
            if kept_is_newest {
                assert_eq!(
                    poller.on_tick(Some(newest.clone())).await,
                    refused,
                    "{case}"
                );
            }
            // Another older set: these bytes were not judged before.
            assert_eq!(
                poller.on_tick(Some(signed(1, NOW + 1, false))).await,
                Some(GrantSetOutcome::RollbackRefused {
                    current: 2,
                    candidate: 1
                }),
                "{case}"
            );
            assert_eq!(rig.installed_seq(), None, "{case}");
            assert_eq!(
                poller.on_tick(Some(signed(3, NOW, false))).await,
                Some(GrantSetOutcome::Installed { seq: 3 }),
                "{case}"
            );
        }
    }

    /// A number that the gate can never accept is not the newest set's: a
    /// file that the root signed with a number above the maximum does not
    /// count, so it is no floor for the run. It gets the gate's own refusal,
    /// a kept set stays in force beside it, and the next set installs.
    #[tokio::test]
    async fn a_number_the_gate_can_never_accept_is_no_floor_table() {
        let root = p256::ecdsa::SigningKey::from_slice(&[0x42; 32]).expect("fixture key");
        let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
        let signed = |seq: u64| root_signed(&root, seq, NOW, |_| {});
        let above = root_signed(&root, 1, NOW, |message| {
            // The number is the payload's second field (tag 2, here 1), and
            // the root's key (tag 3) follows it.
            let at = message
                .windows(3)
                .position(|w| w == [0x10, 0x01, 0x1a])
                .expect("INSTRUMENT: the number's field");
            let mut number = Vec::new();
            prost::encoding::encode_varint(GRANT_SET_MAX_SEQ + 1, &mut number);
            message.splice(at + 1..at + 2, number);
        });
        let over_max = GrantError::SeqExceedsMax.reason();
        for (case, kept, in_force) in [
            ("beside a kept set", Some(signed(1)), Some(1)),
            ("with nothing kept", None, None),
        ] {
            let mut rig = Rig::new();
            if let Some(kept) = &kept {
                rig.put_kept(kept);
                rig.start().await.expect("the root's own set starts");
            }
            rig.enroll();
            let kept = rig.kept.lock().unwrap().take();
            let (plane, audit) = (rig.plane.clone(), rig.audit.clone());
            let mut poller = GrantSetPoller::new(plane, audit, root_pub.clone())
                .with_clock(|| NOW)
                .with_kept(kept, None);
            let first = match in_force {
                Some(seq) => GrantSetOutcome::Installed { seq },
                None => GrantSetOutcome::Rejected { reason: over_max },
            };
            assert_eq!(
                poller.on_tick(Some(above.clone())).await,
                Some(first),
                "{case}"
            );
            assert_eq!(rig.installed_seq(), in_force, "{case}");
            assert_eq!(rig.plane.floor(), in_force.unwrap_or(0), "{case}");
            let refused = rig.audit.all::<audit_proto::GrantSetRejectedPayload>();
            let [row] = refused.as_slice() else {
                panic!("{case}: one refusal row, got {}", refused.len());
            };
            assert_eq!(
                (row.reason.as_str(), row.source.as_str()),
                (over_max, "file"),
                "{case}"
            );
            assert_eq!(
                poller.on_tick(Some(signed(2))).await,
                Some(GrantSetOutcome::Installed { seq: 2 }),
                "{case}"
            );
        }
    }

    /// A file at the operator's path that is there but was not read (a
    /// failed read, a custody refusal, another program's hold) is not an
    /// absent one: the start makes no choice at that tick, so the kept set
    /// does not come in ahead of a newer set in that file. When the file is
    /// read, the newer set installs and the kept one never did. Only a file
    /// that is not there lets the kept set in.
    #[tokio::test]
    async fn a_start_makes_no_choice_while_the_file_is_there_but_unread_table() {
        use std::io::{Error, ErrorKind};
        let path = Path::new("mesh/grant-set.bin");
        type Unread = fn(&Path) -> Error;
        let rows: [(&str, Unread); 3] = [
            ("a failed read", |_| Error::other("the disk went away")),
            ("a custody refusal", |path| {
                Error::from(proxenos_ipc::CustodyRefusal {
                    path: path.to_path_buf(),
                    found: "its DACL grants Everyone (S-1-1-0)".to_string(),
                    account: "S-1-5-21-1-2-3-1000".to_string(),
                })
            }),
            ("held by another program", |_| {
                Error::from_raw_os_error(proxenos_ipc::ERROR_SHARING_VIOLATION)
            }),
        ];
        let from_kept = |rig: &Rig| {
            rig.audit
                .all::<audit_proto::GrantSetInstalledPayload>()
                .iter()
                .filter(|row| row.source == "kept")
                .count()
        };
        for (case, unread) in rows {
            let mut rig = Rig::new();
            rig.enroll_subject();
            let mut poller = rig.seat_poller();
            poller.on_tick(Some(rig.set_bytes_with(1, &["g-1"]))).await;
            drop(poller);
            rig.restart().await;
            rig.enroll_subject();

            let mut poller = rig.seat_poller();
            assert_eq!(
                poller.on_read(path, Err(unread(path)), None).await,
                None,
                "{case}: no choice at this tick"
            );
            assert_eq!(
                (rig.installed_seq(), rig.plane.floor()),
                (None, 0),
                "{case}: no set and no floor yet"
            );
            assert!(!rig.admits().await, "{case}: the kept set's grant");
            assert_eq!(
                poller.on_read(path, Ok(rig.set_bytes(2, None)), None).await,
                Some(GrantSetOutcome::Installed { seq: 2 }),
                "{case}: read, the newer set installs"
            );
            assert_eq!(from_kept(&rig), 0, "{case}: the kept set never installed");
            assert!(!rig.admits().await, "{case}");
        }

        let mut rig = Rig::new();
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(rig.set_bytes_with(1, &["g-1"]))).await;
        drop(poller);
        rig.restart().await;
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller
                .on_read(path, Err(Error::from(ErrorKind::NotFound)), None)
                .await,
            Some(GrantSetOutcome::Installed { seq: 1 }),
            "the control: no file, the kept set installs"
        );
        assert_eq!(from_kept(&rig), 1, "the control");
        assert!(rig.admits().await, "the control");
    }

    /// While this run's first offer waits on a file that is there but was
    /// not read, and the seat holds a kept set, the WARN for that file also
    /// says that no set is in force and what ends the wait: proxd reads the
    /// file, or finds it gone. Without a kept set, and after the first offer,
    /// it does not: "if any, stays" is then all there is to say.
    #[tokio::test]
    async fn the_warn_for_an_unread_file_says_that_no_set_is_in_force_yet_table() {
        use std::io::{Error, ErrorKind};
        const SAID: &str = "In this run no grant set is in force yet, not even proxd's own \
                            copy, and none will be until proxd has read this file or found \
                            it gone";
        let path = Path::new("mesh/grant-set.bin");
        let failed = || Error::other("the disk went away");
        let refused = || {
            Error::from(proxenos_ipc::CustodyRefusal {
                path: path.to_path_buf(),
                found: "its DACL grants Everyone (S-1-1-0)".to_string(),
                account: "S-1-5-21-1-2-3-1000".to_string(),
            })
        };
        // A rig after a restart, with the set it installed before as its
        // kept set; `named` is whether a member list names the seat.
        async fn restarted(named: bool) -> Rig {
            let mut rig = Rig::new();
            rig.enroll_subject();
            let mut poller = rig.seat_poller();
            poller.on_tick(Some(rig.set_bytes_with(1, &["g-1"]))).await;
            drop(poller);
            rig.restart().await;
            if named {
                rig.enroll_subject();
            }
            rig
        }
        // One unread file at the rig's first tick: how often the log holds
        // the sentence, and how often the WARN it belongs to.
        async fn said(poller: &mut GrantSetPoller, path: &Path, unread: Error) -> (usize, usize) {
            let (log, _sink) = log_sink();
            assert_eq!(poller.on_read(path, Err(unread), None).await, None);
            let log = std::fs::read_to_string(log.path()).unwrap();
            (
                log.matches(SAID).count(),
                log.matches("grant set file not installed").count(),
            )
        }

        // A kept set that counts: the failed read and the custody refusal.
        let rig = restarted(true).await;
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, failed()).await,
            (1, 1),
            "a failed read"
        );
        // The file is then removed: the kept set installs.
        assert_eq!(
            poller
                .on_read(path, Err(Error::from(ErrorKind::NotFound)), None)
                .await,
            Some(GrantSetOutcome::Installed { seq: 1 }),
            "gone: the kept set installs"
        );
        let rig = restarted(true).await;
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, refused()).await,
            (1, 1),
            "a custody refusal"
        );

        // A kept set that the first offer will ignore is not in force either.
        let mut rig = Rig::new();
        let stranger = MeshRoot::generate();
        rig.put_kept(&rig.set_bytes_from(&stranger, 9, None, vec![]));
        rig.start().await.expect("another root's set starts");
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, failed()).await,
            (1, 1),
            "another root's"
        );
        let mut rig = Rig::new();
        rig.put_kept(&rig.set_bytes(9, Some(OTHER)));
        rig.start().await.expect("another seat's set starts");
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, failed()).await,
            (1, 1),
            "another seat's"
        );

        // No member list names the seat yet.
        let rig = restarted(false).await;
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, failed()).await,
            (1, 1),
            "no name yet"
        );

        // No kept set: the WARN as it was.
        let rig = Rig::new();
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, failed()).await,
            (0, 1),
            "no kept set"
        );
        let rig = Rig::new();
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            said(&mut poller, path, refused()).await,
            (0, 1),
            "no kept set, a custody refusal"
        );

        // After the first offer a set is in force: the WARN as it was.
        let rig = restarted(true).await;
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller
                .on_read(path, Err(Error::from(ErrorKind::NotFound)), None)
                .await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert_eq!(
            said(&mut poller, path, failed()).await,
            (0, 1),
            "after the first offer"
        );
    }

    /// The kept set put at the operator's path while it is the set in force
    /// is not a rollback: no WARN, no row, after a start with no file and
    /// after one with an older file. Once a newer set has installed, the
    /// kept set put back is a rollback like any other.
    #[tokio::test]
    async fn the_kept_set_put_back_at_the_path_is_a_rollback_only_after_a_newer_install() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let two = rig.set_bytes(2, None);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one.clone())).await;
        poller.on_tick(Some(two.clone())).await;
        drop(poller);

        // A start with no file.
        rig.restart().await;
        rig.enroll_subject();
        let rows = rig.audit.kinds().len();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(None).await,
            Some(GrantSetOutcome::Installed { seq: 2 }),
            "INSTRUMENT: the kept set installs"
        );
        let same = Some(GrantSetOutcome::Same { seq: 2 });
        assert_eq!(poller.on_tick(Some(two.clone())).await, same, "no file");
        assert_eq!(poller.on_tick(Some(two.clone())).await, None, "no file");
        assert_eq!(
            rig.audit.kinds()[rows..],
            ["grant.set_installed"],
            "no file"
        );
        drop(poller);

        // A start with an older file.
        rig.restart().await;
        rig.enroll_subject();
        let rows = rig.audit.kinds().len();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one.clone())).await,
            Some(GrantSetOutcome::Installed { seq: 2 }),
            "INSTRUMENT: the kept set installs, the older file is passed over"
        );
        assert_eq!(poller.on_tick(Some(two.clone())).await, same, "older file");
        assert_eq!(
            rig.audit.kinds()[rows..],
            ["grant.set_installed"],
            "older file"
        );
        // The older file again is then a file not judged before.
        assert_eq!(
            poller.on_tick(Some(one)).await,
            Some(GrantSetOutcome::RollbackRefused {
                current: 2,
                candidate: 1
            })
        );
        assert_eq!(poller.on_tick(Some(two.clone())).await, same, "and back");

        // A newer set installs: the kept set is no longer the one in force.
        assert_eq!(
            poller.on_tick(Some(rig.set_bytes(3, None))).await,
            Some(GrantSetOutcome::Installed { seq: 3 })
        );
        assert_eq!(
            poller.on_tick(Some(two)).await,
            Some(GrantSetOutcome::RollbackRefused {
                current: 3,
                candidate: 2
            })
        );
    }

    /// What a person can still do on the seat without the root: with proxd
    /// stopped, both files removed. The start then has no set, and no floor:
    /// the next set it finds at the path installs at any number.
    #[tokio::test]
    async fn with_both_files_removed_a_start_has_no_set_and_no_floor() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one.clone())).await;
        poller.on_tick(Some(rig.set_bytes(2, None))).await;
        drop(poller);
        rig.stop().await;
        std::fs::remove_file(rig.kept_path()).expect("the kept set was there");

        rig.start().await.expect("no kept set starts");
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(poller.on_tick(None).await, None);
        assert_eq!((rig.installed_seq(), rig.plane.floor()), (None, 0));
        assert!(!rig.admits().await);
        assert_eq!(
            poller.on_tick(Some(one)).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
        assert!(rig.admits().await, "an older set, once it lies there");
    }

    /// The kept file's limit: a start knows of a set only once it was saved.
    /// A set that was installed and not yet saved when proxd was killed is
    /// not there at the next start, which is then on the operator's file.
    #[tokio::test]
    async fn a_start_knows_only_of_the_sets_that_were_saved() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one.clone())).await;
        // No keeper: what this poller installs never reaches the file.
        let mut killed = rig.poller_at(|| NOW);
        assert_eq!(
            killed.on_tick(Some(rig.set_bytes(2, None))).await,
            Some(GrantSetOutcome::Installed { seq: 2 })
        );
        drop((poller, killed));
        rig.restart().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(one.as_slice()));
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one)).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
    }

    /// The other limit: a state folder put back as a whole from an older copy
    /// holds an older kept set, and nothing in the folder shows that. The
    /// start is on what the folder holds.
    #[tokio::test]
    async fn a_state_folder_put_back_as_a_whole_starts_on_what_it_holds() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let one = rig.set_bytes_with(1, &["g-1"]);
        let two = rig.set_bytes(2, None);
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(one.clone())).await;
        drop(poller);
        rig.stop().await;
        let older = rig.kept_bytes().expect("the kept set");
        rig.start().await.unwrap();
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(two.clone())).await;
        drop(poller);
        rig.stop().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(two.as_slice()));

        rig.put_kept(&older);
        rig.start().await.unwrap();
        rig.enroll_subject();
        let mut poller = rig.seat_poller();
        assert_eq!(
            poller.on_tick(Some(one)).await,
            Some(GrantSetOutcome::Installed { seq: 1 })
        );
    }

    /// The task's own properties: the first tick is immediate (a seat that
    /// restarts holding a set installs it now, not a cadence later), the
    /// shutdown arm actually exits, and its end releases the keeper, so the
    /// kept set's writer saves what the task installed and ends too.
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
        let bytes = rig.set_bytes(7, None);
        std::fs::write(&path, &bytes).unwrap();

        let (keeper, writer) = super::super::kept::keep_grant_set(&rig.mesh_dir());
        let writer = tokio::spawn(writer);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(grant_set_file_task(
            rig.plane.clone(),
            rig.audit.clone(),
            rig.root_pub(),
            path,
            Duration::from_secs(3600),
            None,
            false,
            None,
            keeper,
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
        tokio::time::timeout(Duration::from_secs(15), writer)
            .await
            .expect("the ended task released the keeper, so the writer ends")
            .expect("the writer does not panic");
        assert_eq!(rig.kept_bytes().as_deref(), Some(bytes.as_slice()));
    }

    /// SV-Y3's G-A, the task's glue on every Unix lane: a grant-set file the
    /// process cannot read rows `read_failed`, and a NEW version put in its
    /// place while it stays unreadable rows again. The task's stamp on a
    /// failed read is what tells the versions apart; without it the new set,
    /// a revocation included, would be the failure already reported. As root
    /// the file reads anyway, so the rig cannot run and says so.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_unreadable_set_replaced_while_unreadable_rows_again_through_the_task() {
        use std::io::Write as _;
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        let rig = Rig::new();
        rig.enroll();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("grant-set.bin");
        // Created unreadable (mode 000) and written through the creating
        // handle, then renamed into place: the poller never sees it readable.
        let put_unreadable = |bytes: &[u8], name: &str| {
            let staged = dir.path().join(name);
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o000)
                .open(&staged)
                .expect("INSTRUMENT: create the unreadable file");
            file.write_all(bytes).unwrap();
            drop(file);
            std::fs::rename(&staged, &path).unwrap();
        };
        put_unreadable(b"v1", "staged-1");
        if std::fs::read(&path).is_ok() {
            eprintln!(
                "DEFERRED[root]: a mode-000 file is readable to this process (root), so \
                 an unreadable grant-set file cannot be made here"
            );
            // Readable again for the tempdir's removal.
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            return;
        }
        let read_failed = || {
            rig.audit
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|e| e.kind == "grant.set_rejected")
                .filter(|e| {
                    audit_proto::GrantSetRejectedPayload::decode(e.payload.as_slice())
                        .unwrap()
                        .reason
                        == "read_failed"
                })
                .count()
        };
        let wait_for = |rows: usize| async move {
            for _ in 0..500 {
                if read_failed() >= rows {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(grant_set_file_task(
            rig.plane.clone(),
            rig.audit.clone(),
            rig.root_pub(),
            path.clone(),
            Duration::from_millis(20),
            None,
            false,
            None,
            SetKeeper::unwritten(),
            shutdown.clone(),
        ));
        wait_for(1).await;
        assert_eq!(read_failed(), 1, "INSTRUMENT: the unreadable file rows");
        // A new version (another length, so another stamp whatever the
        // clock's grain), still unreadable.
        put_unreadable(b"version two, unreadable too", "staged-2");
        wait_for(2).await;
        assert_eq!(read_failed(), 2, "the new version rows again");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(read_failed(), 2, "and only once, not once per poll");
        assert_eq!(rig.installed_seq(), None, "nothing was installed");
        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the poller exits on shutdown")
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
            None,
            SetKeeper::unwritten(),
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
        // The operator ruling of 2026-10-16: one row per WARN, each a custody
        // refusal (a write in flight is no read failure).
        let reasons: Vec<String> = rig
            .audit
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind == "grant.set_rejected")
            .map(|e| {
                audit_proto::GrantSetRejectedPayload::decode(e.payload.as_slice())
                    .unwrap()
                    .reason
            })
            .collect();
        assert_eq!(
            reasons,
            vec!["custody_refused".to_owned(); first],
            "one grant.set_rejected row per WARN"
        );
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

    /// Tries to bring a member's set in whenever a row is written.
    struct Early {
        plane: Arc<GrantPlane>,
        set: proxenos_mesh_cert::VerifiedGrantSet,
        answers: Mutex<Vec<Option<GrantSetDisposition>>>,
        rows: RecordingAudit,
    }

    #[async_trait::async_trait]
    impl AuditLog for Early {
        async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
            let answer = self.plane.install_from_peer(self.set.clone());
            self.answers.lock().unwrap().push(answer);
            self.rows.append(event).await
        }
        async fn query(&self, query: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            self.rows.query(query).await
        }
        async fn verify_chain(&self, full: bool) -> Result<ChainVerification, AuditError> {
            self.rows.verify_chain(full).await
        }
    }

    /// An audit log that notes when a row came, and takes its time.
    #[derive(Default)]
    struct Timed {
        rows: RecordingAudit,
        at: Mutex<Vec<Instant>>,
    }

    #[async_trait::async_trait]
    impl AuditLog for Timed {
        async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
            self.at.lock().unwrap().push(Instant::now());
            tokio::time::sleep(Duration::from_millis(5)).await;
            self.rows.append(event).await
        }
        async fn query(&self, query: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            self.rows.query(query).await
        }
        async fn verify_chain(&self, full: bool) -> Result<ChainVerification, AuditError> {
            self.rows.verify_chain(full).await
        }
    }

    /// A set of this seat's own, from its file or from the copy that it kept, is told with
    /// the time before its install, so that it goes to others only after a later poll of
    /// the list's file, and the poll that the install brings counts.
    #[tokio::test]
    async fn a_set_of_the_seats_own_is_told_with_the_time_before_its_install() {
        for from_kept in [false, true] {
            let rig = Rig::new();
            rig.enroll();
            let bytes = rig.set_bytes(2, None);
            let signed = root_signature(&bytes).unwrap();
            let kept = from_kept.then(|| KeptSet {
                bytes: bytes.clone(),
                signed,
            });
            let (keeper, _writer) = super::super::kept::keep_grant_set(&rig.mesh_dir());
            let record = keeper.record().clone();
            let audit = Arc::new(Timed::default());
            let mut poller = GrantSetPoller::new(rig.plane.clone(), audit.clone(), rig.root_pub())
                .with_clock(|| NOW)
                .with_kept(kept, Some(keeper));
            let read = Instant::now();
            poller.on_tick((!from_kept).then_some(bytes)).await;
            let told = record.in_force().expect("it is in force").installed_at;
            let told = told.unwrap_or_else(|| panic!("no time: kept {from_kept}"));
            assert!(told >= read, "kept {from_kept}: a time before the read");
            let row = audit.at.lock().unwrap()[0];
            assert!(told <= row, "kept {from_kept}: a time after the install");
        }
    }

    /// The rows for the sets that a member's gate refuses are bounded for each member.
    #[tokio::test]
    async fn each_member_has_its_own_rows_for_refused_sets() {
        let rig = Rig::new();
        rig.enroll();
        // One window for the whole test, whatever the clock says.
        let refusals = RefusalBudget::new(PEER_REFUSAL_ROWS, 1 << 40);
        let root_pub = rig.root_pub();
        let mut torn = GrantSet::decode(rig.set_bytes(2, None).as_slice()).unwrap();
        torn.root_sig[40] ^= 1;
        let torn = torn.encode_to_vec();
        for (n, device_uuid, times) in [(7, "one", 5), (8, "two", 1)] {
            let giver = Giver {
                endpoint_id: [n; 32],
                device_uuid,
                refusals: &refusals,
            };
            for _ in 0..times {
                let source = GrantSetSource::Peer(&giver);
                let audit = rig.audit.as_ref();
                let seat = Some(SEAT);
                install_grant_set(
                    &rig.plane, seat, audit, &root_pub, &torn, source, None, false, None,
                )
                .await;
            }
        }
        let rows = rig.audit.all::<audit_proto::GrantSetRejectedPayload>();
        let of = |uuid| {
            rows.iter()
                .filter(|row| row.peer_device_uuid == uuid)
                .count()
        };
        assert_eq!((of("one"), of("two")), (PEER_REFUSAL_ROWS as usize, 1));
    }

    /// Test 13 of `future/0102`, commit 6, at the poller. The gate opens to members' sets
    /// when this run's first offer has ended: not while no list names the seat, not while
    /// the file cannot be read, and not between the floor and the seat's own set.
    #[tokio::test]
    async fn the_first_offer_opens_the_gate_to_members_sets() {
        for (at, kept, file) in [
            ("a file", None, Some(2)),
            ("a kept set", Some(2), None),
            ("a newer file", Some(1), Some(2)),
            ("an older file", Some(2), Some(1)),
            ("nothing", None, None),
        ] {
            let rig = Rig::new();
            let set = |seq| rig.set_bytes_with(seq, &["own"]);
            let newer = GrantSet::decode(rig.set_bytes(3, None).as_slice()).unwrap();
            let newer = verify_grant_set(&newer, &rig.root_pub(), SEAT).unwrap();
            let audit = Arc::new(Early {
                plane: rig.plane.clone(),
                set: newer.clone(),
                answers: Mutex::default(),
                rows: RecordingAudit::default(),
            });
            let kept = kept.map(|seq| {
                let bytes = set(seq);
                let signed = root_signature(&bytes).unwrap();
                KeptSet { bytes, signed }
            });
            let mut poller = GrantSetPoller::new(rig.plane.clone(), audit.clone(), rig.root_pub())
                .with_clock(|| NOW)
                .with_kept(kept, None);
            let path = Path::new("set");
            let file = file.map(set);
            let read = || file.clone().ok_or(std::io::ErrorKind::NotFound.into());
            poller.on_read(path, read(), None).await;
            assert!(
                !rig.plane.is_open_to_peers(),
                "{at}: no list names the seat"
            );
            rig.enroll();
            let denied = std::io::ErrorKind::PermissionDenied.into();
            poller.on_read(path, Err(denied), None).await;
            assert!(!rig.plane.is_open_to_peers(), "{at}: the file was not read");
            assert_eq!(rig.plane.install_from_peer(newer.clone()), None, "{at}");
            poller.on_read(path, read(), None).await;
            assert!(rig.plane.is_open_to_peers(), "{at}");
            let early = audit.answers.lock().unwrap().clone();
            assert!(
                !early.is_empty() && early.iter().all(Option::is_none),
                "{at}: {early:?}"
            );
            let own = (at != "nothing").then_some(2);
            assert_eq!(rig.plane.installed().map(|set| set.seq()), own, "{at}");
            assert!(
                matches!(
                    rig.plane.install_from_peer(newer),
                    Some(GrantSetDisposition::Installed { seq: 3, .. })
                ),
                "{at}"
            );
        }
    }

    /// The same signed set in other bytes: a field added to the file, and the other
    /// signature that ECDSA has for every message. Anybody can make both.
    fn rewrapped(bytes: &[u8]) -> [Vec<u8>; 2] {
        let mut added = bytes.to_vec();
        prost::encoding::string::encode(99, &"added".to_owned(), &mut added);
        let mut set = GrantSet::decode(bytes).unwrap();
        let signature = p256::ecdsa::Signature::from_slice(&set.root_sig).unwrap();
        let (r, s) = signature.split_scalars();
        let other = p256::ecdsa::Signature::from_scalars(r, -s).unwrap();
        assert_ne!(other, signature);
        set.root_sig = other.to_bytes().to_vec();
        [added, set.encode_to_vec()]
    }

    /// What a seat with this plane and this record tells another one of its set.
    async fn told(
        plane: &Arc<GrantPlane>,
        record: &super::super::kept::SetRecord,
    ) -> Option<proxenos_mesh::keryx::Artifact> {
        use proxenos_mesh::KeryxHandler as _;
        let serves = crate::keryx::Serves {
            ssh: false,
            ssh_agent: false,
            signed_state: false,
        };
        let audit = Arc::new(RecordingAudit::default());
        crate::keryx::KernelKeryxHandler::new(
            plane.clone(),
            record.clone(),
            proxenos_mesh::SavedList::default(),
            Arc::new(crate::keryx_task::Asked::new(Arc::default())),
            audit,
            endpoint(1),
            serves,
            mpsc::channel(1).0,
        )
        .with_clock(|| NOW)
        .state(endpoint(2), AuthorizedSet::default())
        .await
        .set
    }

    fn standing(
        standing: proxenos_mesh::keryx::Standing,
        set: &[u8],
        reason: &str,
    ) -> Option<proxenos_mesh::keryx::Artifact> {
        use sha2::Digest as _;
        let set = GrantSet::decode(set).unwrap();
        Some(proxenos_mesh::keryx::Artifact {
            standing: standing.into(),
            seq: Some(GrantSetPayload::decode(set.payload.as_slice()).unwrap().seq),
            payload_sha256: sha2::Sha256::digest(&set.payload).to_vec(),
            reason: reason.to_owned(),
        })
    }

    async fn until_told(
        plane: &Arc<GrantPlane>,
        record: &super::super::kept::SetRecord,
        expected: Option<proxenos_mesh::keryx::Artifact>,
    ) {
        let waited = tokio::time::timeout(Duration::from_secs(150), async {
            while told(plane, record).await != expected {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        if waited.await.is_err() {
            panic!("told {:?}, not {expected:?}", told(plane, record).await);
        }
    }

    /// The set in force offered again in other bytes is no refusal: no row, no WARN,
    /// and the kept file stays as it is. After a start too, where the kept set is in
    /// force and the file holds it in another wrapper.
    #[tokio::test]
    async fn the_set_in_force_in_another_wrapper_is_the_same_set() {
        let mut rig = Rig::new();
        rig.enroll_subject();
        let set = rig.set_bytes_with(2, &["g-1"]);
        let (log, _sink) = log_sink();
        let mut poller = rig.seat_poller();
        poller.on_tick(Some(set.clone())).await;
        for other in rewrapped(&set) {
            assert_eq!(
                poller.on_tick(Some(other)).await,
                Some(GrantSetOutcome::Same { seq: 2 })
            );
        }
        assert_eq!(rig.audit.kinds(), ["grant.set_installed"]);
        drop(poller);
        rig.stop().await;
        assert_eq!(rig.kept_bytes().as_deref(), Some(set.as_slice()));

        for other in rewrapped(&set) {
            rig.restart().await;
            rig.enroll_subject();
            let rows = rig.audit.kinds().len();
            let mut poller = rig.seat_poller();
            assert_eq!(
                poller.on_tick(Some(other)).await,
                Some(GrantSetOutcome::Installed { seq: 2 })
            );
            assert!(rig.admits().await);
            assert_eq!(rig.audit.kinds()[rows..], ["grant.set_installed"]);
        }
        let said = std::fs::read_to_string(log.path()).unwrap();
        assert!(!said.contains("WARN"), "{said}");
    }

    /// Another set at the number of the one in force: that one stays, whichever of the
    /// two grants more. One WARN, which says what ends it, and one row, also when the
    /// file goes back and forth.
    #[tokio::test]
    async fn another_set_at_the_number_in_force_is_a_conflict_and_changes_nothing() {
        for granted in [true, false] {
            let rig = Rig::new();
            rig.enroll_subject();
            let sets = [rig.set_bytes_with(2, &["g-1"]), rig.set_bytes(2, None)];
            let [one, other] = if granted {
                sets
            } else {
                let [with, without] = sets;
                [without, with]
            };
            let (log, _sink) = log_sink();
            let mut poller = rig.poller_at(|| NOW);
            poller.on_tick(Some(one.clone())).await;
            for _ in 0..2 {
                assert_eq!(
                    poller.on_tick(Some(other.clone())).await,
                    Some(GrantSetOutcome::Conflict { seq: 2 })
                );
                assert_eq!(rig.admits().await, granted);
                assert_eq!(
                    poller.on_tick(Some(one.clone())).await,
                    Some(GrantSetOutcome::Same { seq: 2 })
                );
            }
            let rows = rig.audit.all::<audit_proto::GrantSetRejectedPayload>();
            let [row] = rows.as_slice() else {
                panic!("one row, got {}", rows.len());
            };
            assert_eq!(
                (row.reason.as_str(), row.source.as_str()),
                ("same_seq_other_content", "file")
            );
            assert_eq!((row.current_seq, row.candidate_seq), (2, 2));
            let said = std::fs::read_to_string(log.path()).unwrap();
            assert_eq!(said.matches("WARN").count(), 1, "{said}");
            assert!(
                said.contains("Only a set with a higher number ends this"),
                "{said}"
            );
        }
    }

    /// The same from a member while no set is in force, because the gate refused this
    /// seat's own newest one: the line does not say that a set stays in force.
    #[tokio::test]
    async fn a_conflict_while_no_set_is_in_force_says_so() {
        let rig = Rig::new();
        rig.enroll();
        rig.plane.set_floor(2);
        rig.plane.open_to_peers(Some([9; 32]));
        let refusals = RefusalBudget::new(PEER_REFUSAL_ROWS, PEER_REFUSAL_WINDOW_SECS);
        let giver = Giver {
            endpoint_id: [7; 32],
            device_uuid: "the-member",
            refusals: &refusals,
        };
        let (root_pub, set) = (rig.root_pub(), rig.set_bytes(2, None));
        let (log, _sink) = log_sink();
        for _ in 0..2 {
            let outcome = install_grant_set(
                &rig.plane,
                Some(SEAT),
                rig.audit.as_ref(),
                &root_pub,
                &set,
                GrantSetSource::Peer(&giver),
                None,
                false,
                None,
            );
            assert_eq!(outcome.await, GrantSetOutcome::Conflict { seq: 2 });
        }
        assert!(rig.plane.installed().is_none());
        let row = rig.audit.sole::<audit_proto::GrantSetRejectedPayload>();
        assert_eq!(row.peer_device_uuid, "the-member");
        let said = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(said.matches("WARN").count(), 1, "{said}");
        assert!(said.contains("no set is in force"), "{said}");
        assert!(!said.contains("which stays"), "{said}");
    }

    /// A seat says that its set is in force only when its own copy holds that set: not
    /// while the write fails, and not while the copy still holds the set before. What a
    /// start reads back is saved already.
    #[tokio::test(start_paused = true)]
    async fn a_set_is_told_as_not_saved_until_the_kept_file_holds_it() {
        use proxenos_mesh::keryx::Standing;
        let mut rig = Rig::new();
        rig.enroll();
        proxenos_mesh::create_mesh_dir(&rig.mesh_dir()).unwrap();
        // A folder at the temporary file's name: no write gets past it.
        let in_the_way = rig.mesh_dir().join(super::super::kept::KEPT_SET_TEMP);
        let (one, two) = (rig.set_bytes(1, None), rig.set_bytes(2, None));
        let (log, _sink) = log_sink();
        let mut poller = rig.seat_poller();
        let record = poller.keeper.as_ref().unwrap().record().clone();
        for (set, failures) in [(&one, 1), (&two, 2)] {
            std::fs::create_dir(&in_the_way).unwrap();
            poller.on_tick(Some(set.clone())).await;
            let not_saved = standing(Standing::NotSaved, set, "");
            assert_eq!(told(&rig.plane, &record).await, not_saved);
            tokio::time::timeout(Duration::from_secs(30), async {
                let failed = || {
                    let said = std::fs::read_to_string(log.path()).unwrap();
                    said.matches("was not saved").count() == failures
                };
                while !failed() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("INSTRUMENT: the write fails");
            assert_eq!(told(&rig.plane, &record).await, not_saved);
            std::fs::remove_dir(&in_the_way).unwrap();
            until_told(&rig.plane, &record, standing(Standing::InForce, set, "")).await;
            assert_eq!(rig.kept_bytes().as_ref(), Some(set));
        }
        drop(poller);

        rig.restart().await;
        rig.enroll();
        let mut poller = rig.seat_poller();
        let record = poller.keeper.as_ref().unwrap().record().clone();
        poller.on_tick(None).await;
        assert_eq!(
            told(&rig.plane, &record).await,
            standing(Standing::InForce, &two, "")
        );
    }

    /// The newest set the root signed for the seat, refused by the gate, is told with
    /// its own number and the gate's word, from either file, and never the older one,
    /// refused or not. The set that ends it can have the refused one's number: it is
    /// not saved yet although the kept file has a set with that number.
    #[tokio::test]
    async fn a_refused_newest_set_is_told_with_its_number_and_the_gates_word() {
        use proxenos_mesh::keryx::Standing;
        let root = p256::ecdsa::SigningKey::from_slice(&[0x42; 32]).expect("fixture key");
        let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
        // `refresh_interval_secs`, tag 7 and the payload's last: 0, which is refused.
        let zero = |message: &mut Vec<u8>| message.extend_from_slice(&[0x38, 0x00]);
        let newest = root_signed(&root, 2, NOW, zero);
        let older = root_signed(&root, 1, NOW, |_| {});
        let older_refused = root_signed(&root, 1, NOW, zero);
        let twin = root_signed(&root, 2, NOW - 1, |_| {});
        let word = GrantError::ZeroRefreshInterval.reason();
        let refused = standing(Standing::Refused, &newest, word);
        for (kept, file) in [
            (Some(&newest), None),
            (Some(&newest), Some(&older)),
            (Some(&newest), Some(&older_refused)),
            (Some(&older), Some(&newest)),
            (None, Some(&newest)),
        ] {
            let mut rig = Rig::new();
            if let Some(kept) = kept {
                rig.put_kept(kept);
            }
            rig.start().await.expect("the root's own set starts");
            rig.enroll();
            let (keeper, writer) = super::super::kept::keep_grant_set(&rig.mesh_dir());
            let record = keeper.record().clone();
            let mut poller =
                GrantSetPoller::new(rig.plane.clone(), rig.audit.clone(), root_pub.clone())
                    .with_clock(|| NOW)
                    .with_kept(rig.kept.lock().unwrap().take(), Some(keeper));
            for file in [file, Some(&older), Some(&older_refused)] {
                poller.on_tick(file.cloned()).await;
                assert_eq!(told(&rig.plane, &record).await, refused);
            }
            // From a member another set with that number is a conflict: it may permit what
            // the refused one leaves out.
            let from_member = GrantSet::decode(twin.as_slice()).unwrap();
            let from_member = verify_grant_set(&from_member, &root_pub, SEAT).unwrap();
            assert!(matches!(
                rig.plane.install_from_peer(from_member),
                Some(GrantSetDisposition::Conflict { seq: 2, .. })
            ));
            // The writer runs only from here on.
            poller.on_tick(Some(twin.clone())).await;
            assert_eq!(
                told(&rig.plane, &record).await,
                standing(Standing::NotSaved, &twin, "")
            );
            drop(poller);
            tokio::time::timeout(Duration::from_secs(15), writer)
                .await
                .expect("the writer ends although the seat's state is still read");
            assert_eq!(
                told(&rig.plane, &record).await,
                standing(Standing::InForce, &twin, "")
            );
        }
    }

    /// While the operator's file is there and cannot be read the start chooses nothing,
    /// and the seat says that its kept set waits. It says nothing of a set that another
    /// root signed or that is for another seat.
    #[tokio::test]
    async fn a_kept_set_waits_while_the_file_cannot_be_read() {
        use proxenos_mesh::keryx::Standing;
        let path = Path::new("grant-set.bin");
        let unread = || Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        for (case, kept, waits) in [
            ("no kept set", None, false),
            ("this seat's", Some((false, Some(SEAT))), true),
            ("every seat's", Some((false, None)), true),
            ("another seat's", Some((false, Some(OTHER))), false),
            ("another root's", Some((true, None)), false),
        ] {
            let mut rig = Rig::new();
            let kept = kept.map(|(other_root, scope)| {
                let other = MeshRoot::generate();
                let root = if other_root { &other } else { &rig.root };
                rig.set_bytes_from(root, 3, scope, vec![])
            });
            if let Some(kept) = &kept {
                rig.put_kept(kept);
            }
            rig.start().await.expect("the start");
            let mut poller = rig.seat_poller();
            let record = poller.keeper.as_ref().unwrap().record().clone();
            rig.enroll();
            for _ in 0..2 {
                poller.on_read(path, unread(), None).await;
                let waiting = kept.as_ref().filter(|_| waits);
                assert_eq!(
                    told(&rig.plane, &record).await,
                    waiting.and_then(|kept| standing(Standing::Waiting, kept, "")),
                    "{case}"
                );
            }
            // The file is gone: the start chooses, and what waited is in force.
            poller
                .on_read(path, Err(std::io::ErrorKind::NotFound.into()), None)
                .await;
            assert_eq!(
                told(&rig.plane, &record).await,
                kept.as_ref().filter(|_| waits).and_then(|kept| standing(
                    Standing::InForce,
                    kept,
                    ""
                )),
                "{case}"
            );
        }
    }

    /// Before a list names the seat, a file's set for every seat waits; whether one for
    /// a named seat is this one's cannot be told yet.
    #[tokio::test]
    async fn before_a_list_names_the_seat_only_a_set_for_every_seat_waits() {
        use proxenos_mesh::keryx::Standing;
        let rig = Rig::new();
        let mut poller = rig.seat_poller();
        let record = poller.keeper.as_ref().unwrap().record().clone();
        for (set, waits) in [
            (rig.set_bytes(1, None), true),
            (rig.set_bytes(1, Some(SEAT)), false),
        ] {
            poller.on_tick(Some(set.clone())).await;
            assert_eq!(
                told(&rig.plane, &record).await,
                waits
                    .then(|| standing(Standing::Waiting, &set, ""))
                    .flatten()
            );
        }
    }
}
