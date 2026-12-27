// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The seat's factor-grant plane state (ADR 0029; gortyn/1.1 Chunk C).
//!
//! `proxenos_grants::verify` is the anti-fork control for the *verdict* — one
//! shared path so three enforcement points cannot disagree about what a grant
//! means. This type is the anti-fork control for the *context*. A
//! `proxenos_grants::VerifyCtx` has seven fields, and three of them are policy
//! rather than data: which `device_uuid` this seat may claim, which human it
//! acts for, and how stale an installed set may be. Assembled per-consumer,
//! those three would drift; assembled here, they cannot.
//!
//! The plane holds no I/O of its own. The ledger arrives as the `dyn` seam,
//! membership arrives as a handle the daemon owns and the mesh supervisor
//! writes, and time arrives per call.
//!
//! **Why the kernel and not the daemon.** Three of the four consumers are
//! daemon-side, but the installed-grants IPC read is a dispatch arm, and a
//! daemon-resident plane would need a trait seam purely to be reachable from
//! it. That seam would be ceremony: `stoa::MeshStatusSource` exists because the
//! mesh-status report is assembled *inside the supervisor loop* over iroh-laden
//! state the kernel must not name, and nothing here is like that —
//! `proxenos-grants` has been a kernel runtime dep since Chunk B, and
//! `proxenos-mesh-cert` is the pure offline trust crate.
//!
//! **Membership is shared, never owned.** [`GrantPlane`] holds the same
//! `Arc<RwLock<AuthorizedSet>>` the mesh supervisor installs into, and reads it
//! only. That the daemon can hand the same handle to both rests on one fact:
//! `AuthorizedSet` lives in `proxenos-mesh-cert`, which is iroh-free — so
//! sharing the live set creates no mesh edge anywhere, and ADR 0029 decision
//! 3's "membership context is passed into the enforcement seam" is satisfied by
//! construction rather than by a wrapper.
//!
//! An empty set is the honest state of a seat that is not enrolled, and it
//! denies: a seat absent from the installed snapshot authorizes nothing, which
//! is what makes removing a seat revoke its own local spending as well as its
//! inbound access.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use proxenos_grants::approval::EnrolledFactor;
use proxenos_grants::{
    ApprovalSpend, ClassOperation, DenyReason, GrantClass, GrantLedger, SelfSeatDenial,
    SelfSeatSign, SelfSeatVerdict, Verdict, VerifyCtx,
};
use proxenos_mesh_cert::{AuthorizedSet, VerifiedGrantSet};
use proxenos_types::{SandboxId, UserId};

/// What a seat does with a grant verdict.
///
/// `Off` is the default and the meaning of an absent `[grants]` table: the
/// plane still installs sets, audits their lifecycle, and answers the read,
/// but computes no verdict at all — request handling is byte-identical to a
/// daemon built before the plane existed.
///
/// `Audit` is not a nicety, and the reason is specific enough to record. An
/// `inference-egress` binding is matched on four strings the phone signs and
/// the seat derives independently — the backend-kind discriminant, the
/// endpoint host, the model id, and the pool's derived capability class. Of
/// those, the endpoint host is an equality match between operator-typed text
/// and a host the daemon parses out of a URL, and nothing in this tree has ever
/// evaluated that binding against a live pool registry. A one-character
/// mismatch denies every hosted request while the grant renders as perfectly
/// correct on the phone. `Audit` computes the whole verdict, records it, and
/// serves anyway — it is how that class of defect is found on a live seat
/// without an outage, and the arming runbook makes it a required step rather
/// than an optional one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnforcePosture {
    /// Compute nothing, refuse nothing.
    #[default]
    Off,
    /// Compute and record the verdict; serve regardless.
    Audit,
    /// Honour the verdict.
    On,
}

impl EnforcePosture {
    /// The append-only discriminant string, for config parsing, the resolved
    /// startup line, and the `grant.posture_resolved` audit payload.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Audit => "audit",
            Self::On => "on",
        }
    }

    /// Whether a verdict is computed at all. `Audit` and `On` differ in what
    /// they DO with it, never in whether they reach it — an audit posture that
    /// skipped the ledger could not report `budget_exhausted`, which is one of
    /// the two outcomes most worth seeing before arming.
    pub fn evaluates(&self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// What an install-iff-greater attempt did — the `InstallDisposition`
/// vocabulary of the snapshot gate, at the grant set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantSetDisposition {
    /// Strictly newer than the installed set; now installed.
    Installed {
        /// The newly installed sequence.
        seq: u64,
        /// Grant ids the PREVIOUS installed set carried and this one does not
        /// — the revocations this install performed.
        ///
        /// Revocation is by omission (ADR 0029 decision 4), so a caller that
        /// only sees a record count is told that something was revoked and
        /// never what. The diff is computed here because this is the one place
        /// both sets exist, and it is taken across the swap itself so it can
        /// never describe a pair of sets that were never adjacent — the
        /// `install_snapshot` `removed` computation, at the grant plane.
        ///
        /// Empty on the first install of a daemon run: there is no previous
        /// set to diff against, which is NOT the same fact as "nothing was
        /// revoked", and the consumer's audit comment says so.
        revoked_grant_ids: Vec<String>,
    },
    /// The installed set itself, by what the root signed: its wrapper may
    /// differ. Nothing happened.
    Same {
        /// The installed sequence.
        seq: u64,
    },
    /// Another set at the installed sequence — refused, and the installed set
    /// stands. A peer's at the floor's sequence, while no set is installed, is
    /// refused too ([`GrantPlane::install_from_peer`]).
    ///
    /// Revocation is omission, so two different sets sharing a sequence are
    /// two different answers to "what is authorized here", and honouring the
    /// second would let a replayed or forked set undo a revocation without
    /// ever going backwards. The signer owns the counter and advances it by
    /// exactly one; a collision is its bug, and refusing to the set already
    /// held is the safe direction. Only a set with a higher sequence ends it.
    Conflict {
        /// The sequence of both.
        seq: u64,
        /// Whether this content is offered for the first time since the last
        /// install.
        first: bool,
    },
    /// Lower sequence — refused, and the installed set stands.
    RollbackRefused {
        /// The sequence still installed, or the floor when no set is.
        current: u64,
        /// The refused candidate's sequence.
        candidate: u64,
    },
}

/// What the advisory aging band observed about the installed set — the
/// operator-facing half of ADR 0029 decision 4 (gortyn/1.1 Rider 2).
///
/// A set that is still authorizing everything today but is over halfway to its
/// ceiling is the ONE state an operator can still fix cheaply: they re-run the
/// ceremony and the seat never notices. Past the ceiling it is an outage across
/// every class at once. The band is therefore reported in EVERY posture,
/// including `off` — a seat about to be armed is exactly the one whose stale
/// set has never denied anything, so nothing else would have told anyone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantSetAgingReport {
    /// The installed sequence.
    pub seq: u64,
    /// When the authority composed it.
    pub issued_at_unix: u64,
    /// `now - issued_at`, saturating — the `SetFreshness` rule.
    pub age_secs: u64,
    /// `min(signer-declared, locally-configured)` — the value the staleness
    /// gate actually uses.
    pub effective_ceiling_secs: u64,
    /// Which half of that `min()` is binding: `"signer"` or `"local"`
    /// (append-only). An exact tie reports `"signer"`, because "the authority
    /// declared this cadence" is the fact an operator is least likely to
    /// already know.
    pub ceiling_source: &'static str,
    /// This seat's own cert expiry, or `0` when the installed snapshot binds
    /// none. The second trigger: a set fresh against its own cadence still
    /// stops authorizing when the seat's cert lapses, and that deadline is
    /// invisible from the set alone.
    pub cert_not_after_unix: u64,
}

/// [`GrantPlane::on_first_subject`]'s hook.
type SubjectHook = Box<dyn Fn(&GrantPlane) + Send + Sync>;

/// [`GrantPlane::should_audit_stale_denial`]'s state for one class: the current
/// window's index, and who has had its `grant_set_stale` row in that window.
#[derive(Default)]
struct StaleDenialWindow {
    index: u64,
    keys: HashSet<Option<SandboxId>>,
}

/// What the gate does with a set from another seat (`future/0102`).
#[derive(Clone, Copy, Default)]
enum Peers {
    /// This run's first offer has not ended: no such set is judged.
    #[default]
    Closed,
    /// It has ended.
    Open {
        /// The payload hash of the newest set it found, whose number is the floor.
        newest: Option<[u8; 32]>,
    },
}

/// The seat's grant-plane state: the installed set, the ledger, and the
/// identity a grant is checked against. One instance per daemon run.
pub struct GrantPlane {
    /// The seat-local use-count ledger. `dyn` because `proxenos_grants::verify`
    /// consumes it that way — the plane adds no second dispatch of its own.
    ///
    /// Read by the verdict entries ([`Self::verify`] and its siblings, and the
    /// local door's approval entry, [`Self::self_seat_verify`] and
    /// [`Self::self_seat_spend`]) and by nothing else — a spend is the last
    /// step of a verdict, never an operation the plane offers on its own.
    ledger: Arc<dyn GrantLedger>,
    /// The LIVE installed membership set — the same `Arc` the mesh supervisor's
    /// install gate writes. Read-only here; the supervisor stays the one writer.
    authorized: Arc<RwLock<AuthorizedSet>>,
    /// The installed grant set, or `None` before the first install. Behind an
    /// `Arc` so a consumer clones a pointer rather than the record vector, and
    /// so that clone can outlive the guard — a `RwLockReadGuard` is `!Send` and
    /// must never be held across the ledger await.
    installed: RwLock<Option<Arc<VerifiedGrantSet>>>,
    /// The payload hashes of the other sets that were offered at the installed
    /// set's sequence, or by a peer at the floor's while none is installed.
    /// Emptied by an install; locked only under `installed`'s write lock. Only
    /// the root can add to it: a set gets here verified.
    conflicts: Mutex<HashSet<[u8; 32]>>,
    /// The lowest sequence this run installs: the number of the newest set
    /// the seat knew of at its start, which the daemon reads from what it
    /// kept on disk. 0 until [`Self::set_floor`], never lowered. It holds
    /// while no set is installed, when the installed set cannot refuse an
    /// older one.
    floor: AtomicU64,
    /// Whether sets from other seats are judged ([`Self::open_to_peers`]). Read and
    /// written only under `installed`'s write lock, like `conflicts`.
    peers: Mutex<Peers>,
    /// This process's transport `EndpointId`. Fixed for the daemon run; all
    /// zeroes on a mesh-less seat, which no snapshot binds, so the plane names
    /// no seat and authorizes nothing.
    local_endpoint_id: [u8; 32],
    /// The seat's sole owner in `UserId`'s canonical display form, latched.
    /// `None` = an unowned seat, which denies: a grant names a human, and a
    /// seat with no human has no subject rather than a permissive default.
    subject_user: RwLock<Option<String>>,
    /// The locally-configured staleness ceiling, narrowed per set against the
    /// signer-declared cadence by [`Self::effective_staleness_secs`].
    max_set_staleness_secs: u64,
    /// What this seat does with a verdict.
    posture: EnforcePosture,
    /// Whether the aging band has already been reported for the CURRENT
    /// installed set. Cleared on the `Installed` arm of
    /// [`Self::install_if_greater`], which is the only event that can take a
    /// seat back out of the band — both triggers are monotonic in `now`, so
    /// without the latch the poller would append one `grant.set_aging` row per
    /// tick, forever, from the moment a set crossed half its ceiling.
    aging_latched: AtomicBool,
    /// Per class, the current window's index and who has had its
    /// `grant_set_stale` row in it — see [`Self::should_audit_stale_denial`]. A
    /// denial in a new window clears that class's keys, so none holds more than
    /// one window's, and a clock step one class sees leaves the others' alone.
    /// The clearing is lazy: a class that never goes stale again keeps its last
    /// window's keys until restart. A
    /// `std::sync::Mutex` and not the async one: every holder does a hash
    /// lookup and drops it, with no await inside, and an async mutex here
    /// would put a suspension point on the audit path of every denial.
    stale_denial_windows: Mutex<HashMap<GrantClass, StaleDenialWindow>>,
    /// Run once, when [`Self::observe_subject`] latches the FIRST subject —
    /// see [`Self::on_first_subject`].
    on_first_subject: std::sync::OnceLock<SubjectHook>,
}

impl GrantPlane {
    /// Build the plane from handles the daemon already holds.
    ///
    /// `subject_user` is the startup resolution and may legitimately be `None`:
    /// on a seat that has never accepted a client the `users` table is empty,
    /// and the owner row is created by the first connection from the daemon's own
    /// account. [`observe_subject`] latches it then.
    ///
    /// [`observe_subject`]: Self::observe_subject
    pub fn new(
        ledger: Arc<dyn GrantLedger>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        local_endpoint_id: [u8; 32],
        subject_user: Option<UserId>,
        max_set_staleness_secs: u64,
        posture: EnforcePosture,
    ) -> Self {
        Self {
            ledger,
            authorized,
            installed: RwLock::new(None),
            conflicts: Mutex::default(),
            floor: AtomicU64::new(0),
            peers: Mutex::default(),
            local_endpoint_id,
            subject_user: RwLock::new(subject_user.map(canonical_subject)),
            max_set_staleness_secs,
            posture,
            aging_latched: AtomicBool::new(false),
            stale_denial_windows: Mutex::new(HashMap::new()),
            on_first_subject: std::sync::OnceLock::new(),
        }
    }

    /// Register `hook` to run once, synchronously, when
    /// [`Self::observe_subject`] latches this seat's FIRST subject — after the
    /// latch is visible, with no lock held.
    ///
    /// What it is for: a seat whose first grant install precedes its first
    /// local client has no subject when the install lands, so anything that
    /// reads the grants AS the subject's (the key-holding seat's P4-28
    /// requester WARN) has nothing to say then, and nothing re-runs it once
    /// the subject appears — the authority went live silently (gortyn/4.6
    /// review F-30). A plane seeded with a subject at startup never latches,
    /// so the hook never runs; its registrant covers that case itself.
    ///
    /// One hook: a second registration is ignored and returns `false`.
    pub fn on_first_subject(&self, hook: impl Fn(&GrantPlane) + Send + Sync + 'static) -> bool {
        self.on_first_subject.set(Box::new(hook)).is_ok()
    }

    /// What this seat does with a verdict.
    pub fn posture(&self) -> EnforcePosture {
        self.posture
    }

    /// The seat's subject user in canonical display form, if it has one.
    pub fn subject_user(&self) -> Option<String> {
        self.subject_user
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Latch the seat subject the first time a local session resolves one.
    ///
    /// Called from the dispatch handshake, immediately after the store's user is
    /// resolved for the peer (`dispatch::owner`) — the one point where a local
    /// principal is established by peer-credential verification rather than
    /// guessed. Without
    /// that call a seat whose `users` table was empty at boot would carry no
    /// subject for the life of the process, and every verdict would deny
    /// `subject_user_unknown` until a restart.
    ///
    /// Idempotent, and a DIFFERENT later user is ignored and logged rather than
    /// adopted: silently re-pointing the plane at a second human would retarget
    /// every grant on the seat, which is an authorization event, not a
    /// bookkeeping one. It cannot happen while the identity store refuses a
    /// second user — the log line exists so that if it ever does, the
    /// seat says so instead of quietly following.
    pub fn observe_subject(&self, user_id: UserId) {
        let canonical = canonical_subject(user_id);
        let latched = {
            let mut slot = self
                .subject_user
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match slot.as_deref() {
                None => {
                    *slot = Some(canonical);
                    true
                }
                Some(held) if held == canonical => false,
                Some(held) => {
                    tracing::warn!(
                        target: "grants",
                        held,
                        observed = %canonical,
                        "a second local user resolved on this seat; the grant plane keeps its \
                         latched subject (grants are scoped to the first)"
                    );
                    false
                }
            }
        };
        // Outside the write guard: the hook reads the subject it just latched.
        if latched && let Some(hook) = self.on_first_subject.get() {
            hook(self);
        }
    }

    /// This seat's own `device_uuid`, when the installed snapshot binds exactly
    /// one device to this process's `EndpointId`.
    ///
    /// `None` on zero matches (not enrolled) and on a tie alike — see
    /// [`AuthorizedSet::sole_device_uuid_of`]. This is the seat *finding* its
    /// name; `proxenos_grants::verify` then re-proves it forward against the
    /// same snapshot before any grant is read, so a wrong answer here denies
    /// rather than authorizes.
    pub fn seat_device_uuid(&self) -> Option<String> {
        self.authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .sole_device_uuid_of(&self.local_endpoint_id)
            .map(str::to_owned)
    }

    /// This seat's endpoint id.
    pub fn local_endpoint_id(&self) -> [u8; 32] {
        self.local_endpoint_id
    }

    /// The installed member list, as it is now.
    pub fn membership(&self) -> AuthorizedSet {
        self.authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// This seat's own cert expiry, when the installed snapshot binds it —
    /// [`Self::aging_check`]'s second deadline, resolved here so the poller
    /// needs no second handle on the membership set.
    ///
    /// `None` on exactly the seats [`Self::seat_device_uuid`] cannot name, and
    /// it means "no second deadline to warn about" rather than an expiry of
    /// zero: a seat that is not enrolled has a stale-set problem to solve
    /// before it has a cert-expiry one.
    pub fn seat_cert_not_after(&self) -> Option<u64> {
        let set = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let device_uuid = set.sole_device_uuid_of(&self.local_endpoint_id)?;
        set.not_after_of(device_uuid)
    }

    /// The installed grant set, if one has installed this run.
    pub fn installed(&self) -> Option<Arc<VerifiedGrantSet>> {
        self.installed
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Raise the floor to `seq`: from here on this run installs no set below
    /// it, also while none is installed. A lower `seq` changes nothing.
    pub fn set_floor(&self, seq: u64) {
        self.floor.fetch_max(seq, Ordering::AcqRel);
    }

    /// The floor [`Self::set_floor`] set, 0 if it never ran.
    pub fn floor(&self) -> u64 {
        self.floor.load(Ordering::Acquire)
    }

    /// Install `candidate` iff its sequence is strictly greater than the
    /// installed one (ADR 0029 decision 4), and not below the floor. With no
    /// set installed, a candidate AT the floor installs: the floor is the
    /// number of the newest set the start found, and that set is offered
    /// first. Signature and shape verification
    /// already happened in `proxenos_mesh_cert::verify_grant_set`; this is the
    /// cross-set monotonicity check the ADR assigns to the consumer, and it is
    /// what makes revocation-by-omission irreversible.
    ///
    /// At the installed sequence the payload hashes decide: the installed set
    /// again is [`GrantSetDisposition::Same`], any other a
    /// [`GrantSetDisposition::Conflict`]. While no set is installed there is
    /// nothing to compare with, and a candidate at the floor installs.
    ///
    /// Unchanged bytes are still the CALLER's to absorb: the file poller holds
    /// the last bytes it read and never re-verifies them, which is the same
    /// split the snapshot path uses (`last_snapshot_bytes` at the tick, ahead
    /// of the gate).
    pub fn install_if_greater(&self, candidate: VerifiedGrantSet) -> GrantSetDisposition {
        self.install(candidate, false)
            .expect("only a peer's set can go unjudged")
    }

    /// From here on sets from other seats are judged. Called once, when this run's first
    /// offer has ended: the floor stands and the seat's own newest set has been judged,
    /// whose payload hash is `newest`.
    pub fn open_to_peers(&self, newest: Option<[u8; 32]>) {
        let _slot = self
            .installed
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *self.peers() = Peers::Open { newest };
    }

    /// Whether [`Self::open_to_peers`] has run.
    pub fn is_open_to_peers(&self) -> bool {
        let _slot = self
            .installed
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        matches!(*self.peers(), Peers::Open { .. })
    }

    /// [`Self::install_if_greater`] for a set that another seat handed over. `None` = not
    /// judged: before [`Self::open_to_peers`] a peer's set could come in ahead of the
    /// seat's own newer one, and bring a revoked grant back.
    ///
    /// While no set is in force, one with the floor's own number must be the very set
    /// that the first offer found; any other is a conflict.
    pub fn install_from_peer(&self, candidate: VerifiedGrantSet) -> Option<GrantSetDisposition> {
        self.install(candidate, true)
    }

    fn peers(&self) -> std::sync::MutexGuard<'_, Peers> {
        self.peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn install(&self, candidate: VerifiedGrantSet, from_peer: bool) -> Option<GrantSetDisposition> {
        let seq = candidate.seq();
        let hash = candidate.payload_sha256();
        let installed = Arc::new(candidate);
        // The revocation diff is taken across the swap but computed OUTSIDE
        // the lock: both `Arc`s are cloned under it (two refcount bumps), so
        // the pair is exactly the pre- and post-install sets and no third
        // install can interleave — while the write critical section stays as
        // short as it is today. That matters because the verdict path takes
        // this lock for READING on every gated request, so lengthening the
        // writer's hold would tax the hot path's tail for a forensic field.
        let previous = {
            let mut slot = self
                .installed
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut conflicts = self
                .conflicts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // Asked under the same lock as the floor and the swap: a peer's set comes
            // either before the opening, and is not judged, or after it, and meets both.
            let newest = match *self.peers() {
                Peers::Closed if from_peer => return None,
                Peers::Open { newest } if from_peer => newest,
                _ => None,
            };
            if let Some(held) = slot.as_ref().filter(|held| held.seq() == seq) {
                return Some(if held.payload_sha256() == hash {
                    GrantSetDisposition::Same { seq }
                } else {
                    let first = conflicts.insert(hash);
                    GrantSetDisposition::Conflict { seq, first }
                });
            }
            let floor = self.floor.load(Ordering::Acquire);
            if slot.is_none() && seq == floor && newest.is_some_and(|newest| newest != hash) {
                let first = conflicts.insert(hash);
                return Some(GrantSetDisposition::Conflict { seq, first });
            }
            let held = slot.as_ref().map(|s| s.seq());
            if seq < floor || held.is_some_and(|held| seq <= held) {
                return Some(GrantSetDisposition::RollbackRefused {
                    current: held.map_or(floor, |held| held.max(floor)),
                    candidate: seq,
                });
            }
            conflicts.clear();
            slot.replace(Arc::clone(&installed))
        };
        // A newer set is the one event that can take this seat back out of the
        // aging band, so it re-arms the once-per-entry latch. Deliberately on
        // this arm only: a refused candidate leaves the installed set exactly as
        // aged as it was, and re-arming there would let a seat being fed stale
        // candidates re-report on every one.
        self.aging_latched.store(false, Ordering::Relaxed);
        Some(GrantSetDisposition::Installed {
            seq,
            revoked_grant_ids: revoked_ids(previous.as_deref(), &installed),
        })
    }

    /// `min(signer_declared, locally_configured)` — the seat-side half of the
    /// refresh-cadence rule (ADR 0029 decision 4, gortyn/1.1 G6).
    ///
    /// **Narrow-only.** A signer may tighten a seat's staleness posture and may
    /// never loosen one, which is why this is `min` and not "the signer's if it
    /// declared one". An absent declaration is not a declaration of "no
    /// ceiling"; it hands the question wholly back to local config.
    ///
    /// A declared interval is nonzero by construction — `verify_grant_set`
    /// refuses zero, on the reasoning that a zero cadence declares every set
    /// stale at birth — so no guard is needed here for it.
    pub fn effective_staleness_secs(&self, set: &VerifiedGrantSet) -> u64 {
        match set.refresh_interval_secs() {
            Some(declared) => declared.min(self.max_set_staleness_secs),
            None => self.max_set_staleness_secs,
        }
    }

    /// The seat's own configured ceiling, before any signer narrowing — what
    /// the read surface renders beside the effective one so an operator can see
    /// which half is binding.
    pub fn configured_staleness_secs(&self) -> u64 {
        self.max_set_staleness_secs
    }

    /// Report the installed set ONCE on entering the advisory aging band
    /// (gortyn/1.1 Rider 2, ADR 0029 decision 4).
    ///
    /// The band is entered when either deadline is more than half spent:
    /// * the set's age has reached half its effective ceiling, or
    /// * `cert_not_after` is within half that ceiling of now.
    ///
    /// Both matter, and neither implies the other. A set re-signed this morning
    /// on a seat whose cert lapses tomorrow is perfectly fresh and about to
    /// authorize nothing; a seat with a decade of cert left can still be
    /// carrying a set nobody has refreshed since spring.
    ///
    /// **Driven from the poller tick, not from a verdict.** A per-verdict check
    /// would report exactly the seats that are busy and stay silent on the idle
    /// ones — and an idle seat is the likelier one to have gone unrefreshed.
    /// It is also why the caller passes the clock and the cert deadline: the
    /// plane holds no timer and reads no snapshot field of its own here.
    ///
    /// `None` means "nothing to say": no set installed, outside the band, or
    /// already reported for this set. Callers audit exactly what they get back.
    pub fn aging_check(
        &self,
        now_unix: u64,
        cert_not_after: Option<u64>,
    ) -> Option<GrantSetAgingReport> {
        let set = self.installed()?;
        let effective_ceiling_secs = self.effective_staleness_secs(&set);
        let age_secs = now_unix.saturating_sub(set.issued_at_unix());
        // Integer halving truncates, which widens the band by up to a second on
        // an odd ceiling. That is the harmless direction: the band is advisory
        // and warning marginally early costs nothing, while rounding the other
        // way would mean a ceiling of 1 has no band at all.
        let half = effective_ceiling_secs / 2;
        let in_band = age_secs >= half
            || cert_not_after.is_some_and(|not_after| not_after.saturating_sub(now_unix) <= half);
        if !in_band {
            return None;
        }
        // `swap` rather than load-then-store: two poller ticks cannot both
        // report, however the runtime interleaves them.
        if self.aging_latched.swap(true, Ordering::Relaxed) {
            return None;
        }
        Some(GrantSetAgingReport {
            seq: set.seq(),
            issued_at_unix: set.issued_at_unix(),
            age_secs,
            effective_ceiling_secs,
            ceiling_source: match set.refresh_interval_secs() {
                Some(declared) if declared <= self.max_set_staleness_secs => "signer",
                _ => "local",
            },
            cert_not_after_unix: cert_not_after.unwrap_or(0),
        })
    }

    /// Whether a `grant_set_stale` denial for `class` should be audited now —
    /// one row per class per staleness window (gortyn/1.1 Rider 2), and per
    /// requesting `sandbox` within the class (`docs/future/0150`).
    ///
    /// A stale set denies EVERY operation in a class, so a busy seat would
    /// otherwise append one identical `grant.denied{grant_set_stale}` row per
    /// request, indefinitely, burying the rest of the chain under a fact that
    /// is already fully stated by its first occurrence. Nothing else is
    /// suppressed: every other reason names a specific grant or a specific
    /// caller and is worth a row each time.
    ///
    /// Keyed by window index rather than by elapsed time since the last row: the
    /// window is a function of the clock, not of process state, so a restart
    /// into a fresh set adds at most one row per key. Per class rather than
    /// globally, because "ssh admission has been failing all afternoon" and
    /// "inference has been failing all afternoon" are two operator-visible
    /// outages, and collapsing them would hide the second. Per sandbox because
    /// the row names its requester: one shared row would name whichever sandbox
    /// drew it first, and a per-sandbox read of the chain would show the others
    /// as never refused. `None` (no local sandbox) shares the class's one row.
    ///
    /// The window is the effective ceiling itself: the ceiling is already the
    /// operator's own statement of how long they are willing to be unaware of a
    /// revocation, which makes it the right period for "tell me again".
    pub fn should_audit_stale_denial(
        &self,
        class: GrantClass,
        sandbox: Option<SandboxId>,
        now_unix: u64,
    ) -> bool {
        let ceiling = self
            .installed()
            .map_or(self.max_set_staleness_secs, |set| {
                self.effective_staleness_secs(&set)
            })
            .max(1);
        let window = now_unix / ceiling;
        let mut windows = self
            .stale_denial_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let seen = windows.entry(class).or_default();
        if seen.index != window {
            *seen = StaleDenialWindow {
                index: window,
                keys: HashSet::new(),
            };
        }
        seen.keys.insert(sandbox)
    }

    /// Decide whether `op` is authorized on this seat, spending a counted
    /// budget if one applies — the plane's verdict front door (gortyn/1.1).
    ///
    /// **Callers cannot pass a context.** That is the point of this method
    /// existing at all: a `VerifyCtx` has seven fields and three of them are
    /// policy, so the enforcement points assemble none of them. In particular
    /// they cannot pass a staleness ceiling — the trap the module docs name,
    /// where the CONFIGURED ceiling and the EFFECTIVE one are both in scope at
    /// a typical call site and the wrong one type-checks. Here there is
    /// nothing to get wrong: [`Self::effective_staleness_secs`] is the only
    /// value that reaches `max_set_staleness_secs`.
    ///
    /// `now_unix` is caller-passed rather than read here, so a fixture can pin
    /// a fixed NOW without a clock seam.
    ///
    /// Two pre-context denials, both structural:
    /// * no latched subject ⇒ [`DenyReason::SubjectUserUnknown`], the one
    ///   variant `proxenos_grants::verify` never returns, because
    ///   `VerifyCtx::subject_user` is a `&str` and cannot express absence.
    /// * no sole `device_uuid` for this process's `EndpointId` ⇒
    ///   [`DenyReason::SubjectSeatNotMember`]. `sole_device_uuid_of` fails
    ///   closed on a tie, and an unownable seat authorizes nothing.
    ///
    /// The membership set is CLONED out from under the lock before any await:
    /// a `RwLockReadGuard` is `!Send` and must never be held across the ledger
    /// spend.
    ///
    /// **Not cancellation-safe past the ledger await** — inherited verbatim
    /// from `proxenos_grants::verify`, which commits the spend inside
    /// `try_spend`. Enforcement points must not wrap this in a
    /// `timeout`/`select!` that abandons it; the daemon call sites run it as a
    /// `tokio::spawn(...).await` over owned values, so a dropped caller cannot
    /// leave a use consumed that nobody observed.
    pub async fn verify(&self, op: &ClassOperation<'_>, now_unix: u64) -> Verdict {
        self.verify_with_spend(op, now_unix).await.0
    }

    /// Verify and report whether this verdict consumed a counted use.
    /// The usage bit is derived from the same installed grant set as the verdict,
    /// never from a replacement installed while the ledger was awaited.
    pub async fn verify_with_spend(
        &self,
        op: &ClassOperation<'_>,
        now_unix: u64,
    ) -> (Verdict, bool) {
        // The set is CLONED out from under the lock before any await: a
        // `RwLockReadGuard` is `!Send` and must never be held across the
        // ledger spend.
        let snapshot = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        self.verify_against_with_spend(op, &snapshot, now_unix)
            .await
    }

    /// [`Self::verify`] against a membership set the CALLER already holds.
    ///
    /// The mesh serving planes snapshot the installed `AuthorizedSet` once per
    /// stream and hand it to their injected handler, so re-reading the live
    /// handle here would answer against a DIFFERENT set than the one the
    /// stream was accepted under — a race whose whole visible effect is an
    /// occasional inexplicable refusal. The caller's set wins, and the two
    /// entry points share this body so they cannot disagree about anything
    /// else.
    pub async fn verify_against(
        &self,
        op: &ClassOperation<'_>,
        set: &AuthorizedSet,
        now_unix: u64,
    ) -> Verdict {
        self.verify_against_with_spend(op, set, now_unix).await.0
    }

    /// [`Self::verify_with_spend`] against the caller's membership snapshot.
    pub async fn verify_against_with_spend(
        &self,
        op: &ClassOperation<'_>,
        set: &AuthorizedSet,
        now_unix: u64,
    ) -> (Verdict, bool) {
        let Some(subject_user) = self.subject_user() else {
            return (Verdict::Deny(DenyReason::SubjectUserUnknown), false);
        };
        // The seat FINDS its name here purely so the denial carries the right
        // reason; `verify` re-proves it FORWARD against the same snapshot
        // before reading any grant, so a wrong answer denies rather than
        // authorizes.
        let Some(seat) = set
            .sole_device_uuid_of(&self.local_endpoint_id)
            .map(str::to_owned)
        else {
            return (Verdict::Deny(DenyReason::SubjectSeatNotMember), false);
        };
        let installed = self.installed();
        let ctx = self.ctx(set, &seat, &subject_user, installed.as_deref(), now_unix);
        let verdict = proxenos_grants::verify(op, &ctx, &*self.ledger).await;
        let spent = match &verdict {
            Verdict::Allow { grant_id } => installed.as_ref().is_some_and(|set| {
                set.records()
                    .iter()
                    .any(|record| record.grant_id() == grant_id && record.use_count().is_some())
            }),
            Verdict::Deny(_) => false,
        };
        (verdict, spent)
    }

    /// The local agent door's approval-aware verdict (gortyn/phase-6, P6-15):
    /// [`proxenos_grants::self_seat_verify`] in the plane's ONE context — the
    /// classification an ask starts from, and the standing-first pass it
    /// repeats under the sheet permit before any helper starts.
    ///
    /// The daemon reaches the entry ONLY through here, never by building its
    /// own `VerifyCtx` (the context anti-fork, this type's reason to exist):
    /// the effective staleness ceiling, the proved seat and the latched
    /// subject come from `Self::ctx`, and the LIVE membership handle is
    /// read per call — the local door has no per-request snapshot. The
    /// pre-context denials are [`Self::verify`]'s.
    ///
    /// `factors` is the enrolled-factor set. Empty, nothing is askable and
    /// the answer is exactly [`Self::verify_with_spend`]'s — the structural
    /// "off" (review F14).
    ///
    /// **Not cancellation-safe past the ledger await**, like [`Self::verify`].
    pub async fn self_seat_verify(
        &self,
        sign: &SelfSeatSign<'_>,
        factors: &[EnrolledFactor],
        now_unix: u64,
    ) -> SelfSeatVerdict {
        let snapshot = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(subject_user) = self.subject_user() else {
            return SelfSeatVerdict::Deny(pre_context_denial(DenyReason::SubjectUserUnknown));
        };
        let Some(seat) = snapshot
            .sole_device_uuid_of(&self.local_endpoint_id)
            .map(str::to_owned)
        else {
            return SelfSeatVerdict::Deny(pre_context_denial(DenyReason::SubjectSeatNotMember));
        };
        let installed = self.installed();
        let ctx = self.ctx(
            &snapshot,
            &seat,
            &subject_user,
            installed.as_deref(),
            now_unix,
        );
        proxenos_grants::self_seat_verify(sign, &ctx, &*self.ledger, factors).await
    }

    /// The fresh spend-last call (gortyn/phase-6, P6-15; Q04):
    /// [`proxenos_grants::self_seat_spend`] in the plane's context, against
    /// the LIVE set read NOW — nothing from the classification survives the
    /// wait for the permit and the factor's readiness.
    ///
    /// **Not cancellation-safe past the ledger await**, like [`Self::verify`].
    pub async fn self_seat_spend(
        &self,
        sign: &SelfSeatSign<'_>,
        factors: &[EnrolledFactor],
        now_unix: u64,
    ) -> ApprovalSpend {
        let snapshot = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(subject_user) = self.subject_user() else {
            return ApprovalSpend::Deny(pre_context_denial(DenyReason::SubjectUserUnknown));
        };
        let Some(seat) = snapshot
            .sole_device_uuid_of(&self.local_endpoint_id)
            .map(str::to_owned)
        else {
            return ApprovalSpend::Deny(pre_context_denial(DenyReason::SubjectSeatNotMember));
        };
        let installed = self.installed();
        let ctx = self.ctx(
            &snapshot,
            &seat,
            &subject_user,
            installed.as_deref(),
            now_unix,
        );
        proxenos_grants::self_seat_spend(sign, &ctx, &*self.ledger, factors).await
    }

    /// The post-answer check (gortyn/phase-6, P6-15; R2-Q02):
    /// [`proxenos_grants::self_seat_recheck`] for the SPENT `grant_id`, in the
    /// plane's context. Synchronous — one read of each lock and no await, so
    /// nothing can interleave between the helper's answer and this judgment —
    /// and non-spending. Its pre-context denials are [`Self::verify`]'s: no
    /// latched subject is `subject_user_unknown`, no sole `device_uuid` for
    /// this process's endpoint `subject_seat_not_member`.
    pub fn self_seat_recheck(
        &self,
        sign: &SelfSeatSign<'_>,
        grant_id: &str,
        now_unix: u64,
    ) -> Result<(), DenyReason> {
        // Cloned out like every other entry's, so no guard is held while the
        // installed set's own lock is read.
        let snapshot = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(subject_user) = self.subject_user() else {
            return Err(DenyReason::SubjectUserUnknown);
        };
        let Some(seat) = snapshot.sole_device_uuid_of(&self.local_endpoint_id) else {
            return Err(DenyReason::SubjectSeatNotMember);
        };
        let installed = self.installed();
        proxenos_grants::self_seat_recheck(
            sign,
            &self.ctx(
                &snapshot,
                seat,
                &subject_user,
                installed.as_deref(),
                now_unix,
            ),
            grant_id,
        )
    }

    /// Is `op` still authorized RIGHT NOW against `set`, ignoring budgets —
    /// the retention predicate the mesh sweep asks (gortyn/1.1).
    ///
    /// Sync, because it runs on the supervisor loop inside `sweep()`: there is
    /// no ledger to await, and an async predicate here would put a suspension
    /// point on the teardown path.
    ///
    /// **Not [`Self::verify_against`].** `covered` skips the ledger and
    /// staleness by design — budgets gate NEW operations, so an exhausted
    /// count is not a withdrawal of authorization, and asking `verify` here
    /// would tear down the very stream a count-of-1 grant just admitted (and
    /// spend a use per sweep tick doing it). The teardown triggers are
    /// revocation-by-omission, TTL expiry, membership loss, and a lost
    /// capability key.
    ///
    /// The two pre-context denials collapse to `false`, which is the same
    /// fail-closed answer they produce on the verdict path: a seat with no
    /// subject or no sole `device_uuid` retains nothing.
    pub fn covered_against(
        &self,
        op: &ClassOperation<'_>,
        set: &AuthorizedSet,
        now_unix: u64,
    ) -> bool {
        let Some(subject_user) = self.subject_user() else {
            return false;
        };
        let Some(seat) = set
            .sole_device_uuid_of(&self.local_endpoint_id)
            .map(str::to_owned)
        else {
            return false;
        };
        let installed = self.installed();
        let ctx = self.ctx(set, &seat, &subject_user, installed.as_deref(), now_unix);
        proxenos_grants::covered(op, &ctx)
    }

    /// Current signing-key coverage for the local broker's identities filter.
    /// This is a read without spending, sharing the grant crate's membership,
    /// lifetime and requester rules. A signature still requires `verify`.
    ///
    /// The live-handle entry point DELEGATES to
    /// [`Self::covered_signing_keys_against`] rather than restating it: the
    /// local door's identities filter and the key-holding seat's must apply
    /// the same filters (P4-18), and a copy is where they would drift
    /// (gortyn/4.6 review F-101). The `verify` / `verify_against` split,
    /// applied the same way.
    pub fn covered_signing_keys(
        &self,
        requester: proxenos_grants::Requester<'_>,
        now_unix: u64,
    ) -> Vec<String> {
        let snapshot = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        self.covered_signing_keys_against(requester, &snapshot, now_unix)
    }

    /// [`Self::covered_signing_keys`] answered against a CALLER-SUPPLIED
    /// membership snapshot — the `verify` / `verify_against` split, applied to
    /// the coverage read (gortyn/4.2).
    ///
    /// The mesh serving planes snapshot the installed `AuthorizedSet` once per
    /// REQUEST and hand it to their injected handler, so re-reading the live
    /// handle here would answer against a different set than the one the
    /// request's requester was resolved from — the identities answer and the
    /// verdict would then disagree about who is asking. The caller's set wins.
    pub fn covered_signing_keys_against(
        &self,
        requester: proxenos_grants::Requester<'_>,
        set: &AuthorizedSet,
        now_unix: u64,
    ) -> Vec<String> {
        let Some(subject) = self.subject_user() else {
            return Vec::new();
        };
        let Some(seat) = set.sole_device_uuid_of(&self.local_endpoint_id) else {
            return Vec::new();
        };
        let installed = self.installed();
        proxenos_grants::covered_signing_keys(
            requester,
            &self.ctx(set, seat, &subject, installed.as_deref(), now_unix),
        )
    }

    /// The local agent door's two coverage reads (gortyn/phase-6, P6-22): the
    /// keys a STANDING record covers and the keys an ALLOWANCE covers, kept
    /// apart so the door can list them in three tiers, and read in ONE
    /// context — one membership snapshot and one installed set — so the two
    /// halves never describe different installs. The live handle, like
    /// [`Self::covered_signing_keys`]; no spend, no budget, no staleness.
    /// The seat's own faults (no subject, no sole seat, no longer a member, no
    /// capability key) cover nothing.
    pub fn signing_key_coverage(
        &self,
        requester: proxenos_grants::Requester<'_>,
        now_unix: u64,
    ) -> proxenos_grants::SigningKeyCoverage {
        let snapshot = self
            .authorized
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(subject) = self.subject_user() else {
            return proxenos_grants::SigningKeyCoverage::default();
        };
        let Some(seat) = snapshot.sole_device_uuid_of(&self.local_endpoint_id) else {
            return proxenos_grants::SigningKeyCoverage::default();
        };
        let installed = self.installed();
        proxenos_grants::signing_key_coverage(
            requester,
            &self.ctx(&snapshot, seat, &subject, installed.as_deref(), now_unix),
        )
    }

    /// Every `ssh-signing` record that NAMES this requester, against a
    /// CALLER-SUPPLIED snapshot (gortyn/4.2, P4-15 + P4-18).
    ///
    /// The key-holding seat's open gate and its sign coverage pre-check are
    /// this ONE read, so the two cannot disagree about who is named. Unlike
    /// [`Self::covered_signing_keys_against`] it applies no standing
    /// eligibility: a prompt-marked or over-window record still NAMES its
    /// requester, and refusing it here would hide the verdict's own
    /// `prompt_unavailable` / `class_window_exceeded` behind the wrong
    /// `no_matching_grant`. It authorizes nothing — the verdict still runs.
    ///
    /// The `Err` arm is the SEAT's own fault, under its own reason.
    pub fn signing_records_naming_against(
        &self,
        requester: proxenos_grants::Requester<'_>,
        set: &AuthorizedSet,
        now_unix: u64,
    ) -> Result<proxenos_grants::SigningRecordsNaming, proxenos_grants::DenyReason> {
        let Some(subject) = self.subject_user() else {
            return Err(proxenos_grants::DenyReason::SubjectUserUnknown);
        };
        let Some(seat) = set.sole_device_uuid_of(&self.local_endpoint_id) else {
            return Err(proxenos_grants::DenyReason::SubjectSeatNotMember);
        };
        let installed = self.installed();
        proxenos_grants::signing_records_naming(
            requester,
            &self.ctx(set, seat, &subject, installed.as_deref(), now_unix),
        )
    }

    /// The ONE `VerifyCtx` assembly, shared by the verdict and the retention
    /// predicate so the two can never disagree about the context a grant is
    /// read in — this type's whole reason for existing.
    fn ctx<'a>(
        &self,
        snapshot: &'a AuthorizedSet,
        local_device_uuid: &'a str,
        subject_user: &'a str,
        set: Option<&'a VerifiedGrantSet>,
        now_unix: u64,
    ) -> VerifyCtx<'a> {
        VerifyCtx {
            snapshot,
            set,
            subject_user,
            local_device_uuid,
            local_endpoint_id: self.local_endpoint_id,
            now_unix,
            // The EFFECTIVE ceiling — `min(signer-declared, locally-configured)`.
            // With no set installed the value is unreachable (`verify` denies
            // `no_grant_set` before the staleness gate can matter, and
            // `covered` never reads the field at all), but the configured
            // ceiling is the honest stand-in rather than a zero that would read
            // as "everything is stale".
            max_set_staleness_secs: set.map_or(self.max_set_staleness_secs, |s| {
                self.effective_staleness_secs(s)
            }),
        }
    }
}

/// A denial raised before any `VerifyCtx` exists — it names no grant, because
/// no record was read.
fn pre_context_denial(reason: DenyReason) -> SelfSeatDenial {
    SelfSeatDenial {
        reason,
        grant_id: None,
        human_in_loop: None,
    }
}

/// `UserId` in the canonical lowercase hyphenated form a grant's
/// `subject_user` is signed over. Converted in exactly one place so the plane
/// and the wire cannot spell the same user two ways.
fn canonical_subject(user_id: UserId) -> String {
    user_id.0.to_string()
}

/// Grant ids in `previous` and not in `current` — what this install revoked.
///
/// `None` (no previous set) yields empty: a first install revokes nothing it
/// can name. Duplicate ids cannot appear on either side — `verify_grant_set`
/// drops every copy of a duplicated id — so a `HashSet` of the current ids is
/// a faithful membership test rather than a lossy one.
fn revoked_ids(previous: Option<&VerifiedGrantSet>, current: &VerifiedGrantSet) -> Vec<String> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    let held: std::collections::HashSet<&str> =
        current.records().iter().map(|r| r.grant_id()).collect();
    previous
        .records()
        .iter()
        .map(|r| r.grant_id())
        .filter(|id| !held.contains(id))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_grants::binding::SshAdmissionBindingV1;
    use proxenos_grants::{Binding, GrantClass, LedgerError, encode_binding};
    use proxenos_mesh_cert::{
        CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1, GrantRecordPayload,
        GrantSet, MeshRoot, VerifierPolicy, verify_grant_set,
    };

    use prost::Message as _;

    const NOW: u64 = 1_800_000_000;
    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const PEER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const DAY: u64 = 24 * 3600;

    /// A ledger that refuses every spend. These tests never reach the ledger —
    /// the plane's verdict path lands with its enforcement points — but
    /// `GrantPlane::new` requires one, and a double that always refuses is the
    /// fail-closed choice for a seam under test by accident rather than design.
    struct NeverSpends;

    #[async_trait::async_trait]
    impl GrantLedger for NeverSpends {
        async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
            Ok(false)
        }
    }

    /// A minimal thread-scoped subscriber counting `target: "grants"` WARN
    /// events. `observe_subject`'s three `Some(..)` arms all keep the latched
    /// value unchanged — the second-user warning is the arms' whole observable
    /// difference, and it is load-bearing ("the seat says so instead of
    /// quietly following"), so the log IS what a test must pin.
    #[derive(Default)]
    struct GrantsWarnCounter(std::sync::atomic::AtomicUsize);

    impl GrantsWarnCounter {
        fn count(&self) -> usize {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl tracing::Subscriber for GrantsWarnCounter {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target() == "grants" && *metadata.level() == tracing::Level::WARN
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The endpoint id `snapshot_with` assigns to the nth member.
    fn endpoint(n: u8) -> [u8; 32] {
        let mut id = [0u8; 32];
        id[0] = n;
        id
    }

    /// A snapshot binding `members` in order to endpoints 1, 2, … — the ~25
    /// lines duplicated from `proxenos-grants`' fixtures rather than shared, per
    /// the repo's duplicate-over-cross-crate-test-deps convention.
    fn snapshot_with(root: &MeshRoot, members: &[&str]) -> AuthorizedSet {
        snapshot_keyless(root, members, &[])
    }

    /// The same, with the capability slot of each member in `keyless` empty.
    fn snapshot_keyless(root: &MeshRoot, members: &[&str], keyless: &[&str]) -> AuthorizedSet {
        let certs: Vec<_> = members
            .iter()
            .enumerate()
            .map(|(i, dev)| {
                root.mint(CertPayload {
                    format_version: 0,
                    endpoint_id: endpoint((i + 1) as u8).to_vec(),
                    device_uuid: (*dev).to_owned(),
                    role: String::new(),
                    allowed_routes: vec![],
                    chain_depth: 1,
                    not_after_unix: NOW + 86_400,
                    capability_pubkey: if keyless.contains(dev) {
                        vec![]
                    } else {
                        proxenos_mesh_cert::CapabilityKey::generate()
                            .public_bytes()
                            .to_vec()
                    },
                    transport_key_kind: 0,
                    not_before_unix: NOW - 86_400,
                    key_provenance: 0,
                    issuer_key_sec1: vec![],
                    user_id: String::new(),
                })
                .expect("mint cert")
            })
            .collect();
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("snapshot")
    }

    /// A grant set at `seq` carrying one minimal admission record per id — the
    /// cheapest legal record shape, since only the ids matter here.
    fn set_with(root: &MeshRoot, seq: u64, ids: &[&str]) -> VerifiedGrantSet {
        let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: vec![PEER.into()],
            target_services: vec!["ssh".into()],
        }))
        .expect("fixture binding");
        let records = ids
            .iter()
            .map(|id| {
                root.mint_grant_record(
                    GRANT_SSH_ADMISSION_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                        grant_id: (*id).to_owned(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::SshAdmission.discriminant(),
                        binding: binding.clone(),
                        not_before_unix: NOW - 60,
                        expires_at_unix: NOW + 3600,
                        use_count: None,
                        human_in_loop: false,
                    },
                )
                .expect("mint record")
            })
            .collect();
        let signed = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, NOW, None, None, records)
            .expect("sign set");
        verify_grant_set(&signed, &root.root_public_sec1(), SEAT).expect("verify set")
    }

    /// The refresh-cadence variant, which needs no records.
    fn set_refresh(root: &MeshRoot, seq: u64, refresh: Option<u64>) -> VerifiedGrantSet {
        let signed = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, seq, NOW, None, refresh, vec![])
            .expect("sign set");
        verify_grant_set(&signed, &root.root_public_sec1(), SEAT).expect("verify set")
    }

    fn plane(authorized: AuthorizedSet, local: [u8; 32], ceiling: u64) -> GrantPlane {
        GrantPlane::new(
            Arc::new(NeverSpends),
            Arc::new(RwLock::new(authorized)),
            local,
            None,
            ceiling,
            EnforcePosture::Off,
        )
    }

    #[test]
    fn posture_reports_the_constructed_value() {
        // Both non-default postures: `Default::default()` is `Off`, so a
        // posture() that answers the default instead of the constructed value
        // would demote an armed seat to computing nothing.
        for posture in [EnforcePosture::Audit, EnforcePosture::On] {
            let p = GrantPlane::new(
                Arc::new(NeverSpends),
                Arc::new(RwLock::new(AuthorizedSet::default())),
                endpoint(1),
                None,
                90 * DAY,
                posture,
            );
            assert_eq!(p.posture(), posture);
        }
    }

    #[test]
    fn observe_subject_latches_once_keeps_and_warns_on_a_second_user() {
        use uuid::Uuid;
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        let a = UserId(Uuid::new_v4());
        let b = UserId(Uuid::new_v4());

        let counter = Arc::new(GrantsWarnCounter::default());
        tracing::subscriber::with_default(counter.clone(), || {
            p.observe_subject(a);
            assert_eq!(p.subject_user(), Some(canonical_subject(a)), "latched");

            // Re-observing the SAME user is the silent no-op arm.
            p.observe_subject(a);
            assert_eq!(counter.count(), 0, "an equal re-observation is silent");

            // A DIFFERENT user is kept out AND warned about.
            p.observe_subject(b);
            assert_eq!(counter.count(), 1, "the second-user warning fired");
        });
        assert_eq!(
            p.subject_user(),
            Some(canonical_subject(a)),
            "the latched subject never followed the second user"
        );
    }

    /// The first-subject hook runs exactly once, on the FIRST latch, after
    /// the subject is readable — never on a re-observation or a refused
    /// second user (gortyn/4.6 review F-30).
    #[test]
    fn the_first_subject_hook_runs_once_on_the_first_latch() {
        use uuid::Uuid;
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let hooked = seen.clone();
        assert!(p.on_first_subject(move |plane| {
            hooked.lock().unwrap().push(plane.subject_user());
        }));
        assert!(!p.on_first_subject(|_| {}), "one hook");
        let a = UserId(Uuid::new_v4());
        p.observe_subject(a);
        p.observe_subject(a);
        p.observe_subject(UserId(Uuid::new_v4()));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![Some(canonical_subject(a))],
            "once, and with the latched subject already visible"
        );
    }

    #[test]
    fn an_unenrolled_seat_names_no_device_uuid() {
        // The deny-all boot posture and the mesh-less daemon are the same state
        // here, and it is the correct one: ADR 0029 decision 3 makes current
        // enrollment a precondition for EVERY class, the purely local
        // inference-egress included.
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        assert_eq!(p.seat_device_uuid(), None);
    }

    #[test]
    fn the_plane_names_the_seat_the_snapshot_binds_to_its_own_endpoint() {
        let root = MeshRoot::generate();
        let set = snapshot_with(&root, &[SEAT, PEER]);

        assert_eq!(
            plane(set.clone(), endpoint(1), 90 * DAY).seat_device_uuid(),
            Some(SEAT.to_owned())
        );
        assert_eq!(
            plane(set.clone(), endpoint(2), 90 * DAY).seat_device_uuid(),
            Some(PEER.to_owned()),
            "the plane names whoever ITS endpoint is bound to, never a fixed member"
        );
        assert_eq!(
            plane(set, endpoint(9), 90 * DAY).seat_device_uuid(),
            None,
            "an endpoint the snapshot does not bind names no seat"
        );
    }

    /// Tests 13 and 14 of `future/0102`, commit 6, at the gate itself. A peer's set is not
    /// judged before this run's first offer has ended. After it the floor holds, and while
    /// no set is in force one with the floor's number must be the very set that was found.
    #[test]
    fn a_peers_set_meets_the_first_offer_table() {
        let root = MeshRoot::generate();
        let own = set_with(&root, 5, &["own"]);
        let other = set_with(&root, 5, &["other"]);
        let conflict = |first| Some(GrantSetDisposition::Conflict { seq: 5, first });
        let refused =
            |current, candidate| Some(GrantSetDisposition::RollbackRefused { current, candidate });
        let fresh = || plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);

        // Closed: before the floor, after it, and with a set in force.
        let p = fresh();
        assert!(!p.is_open_to_peers());
        assert_eq!(p.install_from_peer(set_with(&root, 9, &[])), None);
        p.set_floor(5);
        for seq in [4, 9] {
            assert_eq!(p.install_from_peer(set_with(&root, seq, &[])), None);
        }
        assert!(p.installed().is_none());
        p.install_if_greater(own.clone());
        assert_eq!(p.install_from_peer(set_with(&root, 9, &[])), None);
        assert_eq!(p.install_from_peer(own.clone()), None);
        assert_eq!(p.installed().unwrap().seq(), 5);

        // Open with a set in force: the gate's own rules.
        p.open_to_peers(Some(own.payload_sha256()));
        assert!(p.is_open_to_peers());
        assert_eq!(p.install_from_peer(set_with(&root, 4, &[])), refused(5, 4));
        assert_eq!(
            p.install_from_peer(own.clone()),
            Some(GrantSetDisposition::Same { seq: 5 })
        );
        assert_eq!(p.install_from_peer(other.clone()), conflict(true));
        assert_eq!(
            p.install_from_peer(set_with(&root, 6, &[])),
            Some(GrantSetDisposition::Installed {
                seq: 6,
                revoked_grant_ids: vec!["own".into()],
            })
        );

        // Open, and the seat's own newest set was refused: none is in force.
        let opened = || {
            let p = fresh();
            p.set_floor(5);
            p.open_to_peers(Some(own.payload_sha256()));
            p
        };
        let p = opened();
        assert_eq!(p.install_from_peer(set_with(&root, 4, &[])), refused(5, 4));
        assert_eq!(p.install_from_peer(other.clone()), conflict(true));
        assert_eq!(p.install_from_peer(other.clone()), conflict(false));
        assert!(p.installed().is_none(), "no set in force");
        let installed = |answer| matches!(answer, Some(GrantSetDisposition::Installed { .. }));
        assert!(installed(p.install_from_peer(set_with(&root, 6, &[]))));
        assert!(
            installed(opened().install_from_peer(own.clone())),
            "the very set"
        );
        // The operator's file at the floor's number installs, as before.
        assert!(installed(Some(opened().install_if_greater(other))));

        // Open, and the first offer found nothing.
        let p = fresh();
        p.open_to_peers(None);
        assert!(installed(p.install_from_peer(set_with(&root, 1, &[]))));
    }

    /// Test 14a of `future/0102`, commit 6. This run's first offer and a peer's newer set
    /// at the same time: the newest one is in force at the end, nothing older ever comes
    /// after it, and the floor is the first offer's.
    #[test]
    fn the_first_offer_and_a_peers_set_at_the_same_time() {
        let root = MeshRoot::generate();
        let (own, newer) = (set_with(&root, 5, &["own"]), set_with(&root, 6, &["newer"]));
        for round in 0..1000 {
            let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
            let start = std::sync::Barrier::new(2);
            let early = std::thread::scope(|scope| {
                let peer = scope.spawn(|| {
                    start.wait();
                    let mut unjudged = 0;
                    loop {
                        match p.install_from_peer(newer.clone()) {
                            None => unjudged += 1,
                            Some(answer) => break (unjudged, answer),
                        }
                    }
                });
                start.wait();
                p.set_floor(5);
                let own_answer = p.install_if_greater(own.clone());
                assert!(
                    matches!(own_answer, GrantSetDisposition::Installed { seq: 5, .. }),
                    "{round}: a peer's set was judged before the seat's own: {own_answer:?}"
                );
                p.open_to_peers(Some(own.payload_sha256()));
                peer.join().unwrap()
            });
            let revoked_grant_ids = vec!["own".to_owned()];
            let installed = GrantSetDisposition::Installed {
                seq: 6,
                revoked_grant_ids,
            };
            assert_eq!(early.1, installed, "{round}, after {} tries", early.0);
            assert_eq!(p.installed().unwrap().seq(), 6);
            assert_eq!(p.floor(), 5);
        }
    }

    /// The floor is what a run knows of the sets before it. Below it nothing
    /// installs, also while no set is installed; at it, the set installs once;
    /// above it, the gate's own rule decides.
    #[test]
    fn nothing_below_the_floor_installs_table() {
        let root = MeshRoot::generate();
        let installed = |seq| GrantSetDisposition::Installed {
            seq,
            revoked_grant_ids: vec![],
        };
        let same = |seq| GrantSetDisposition::Same { seq };
        let refused =
            |current, candidate| GrantSetDisposition::RollbackRefused { current, candidate };
        // (floor, the offers in order, each with the answer it gets)
        let table: &[(u64, &[(u64, GrantSetDisposition)])] = &[
            (0, &[(1, installed(1)), (1, same(1)), (2, installed(2))]),
            (2, &[(1, refused(2, 1)), (2, installed(2)), (2, same(2))]),
            (
                2,
                &[(1, refused(2, 1)), (1, refused(2, 1)), (3, installed(3))],
            ),
            (
                2,
                &[(3, installed(3)), (2, refused(3, 2)), (1, refused(3, 1))],
            ),
            (
                5,
                &[(4, refused(5, 4)), (6, installed(6)), (5, refused(6, 5))],
            ),
        ];
        for (floor, offers) in table {
            let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
            p.set_floor(*floor);
            let mut highest = None;
            for (seq, answer) in *offers {
                let at = format!("floor {floor}, offer {seq}, after {highest:?}");
                assert_eq!(
                    &p.install_if_greater(set_with(&root, *seq, &[])),
                    answer,
                    "{at}"
                );
                if matches!(answer, GrantSetDisposition::Installed { .. }) {
                    highest = Some(*seq);
                }
                assert_eq!(p.installed().map(|s| s.seq()), highest, "{at}");
                assert!(highest.is_none_or(|held| held >= *floor), "{at}");
            }
        }
    }

    /// At the installed set's number what the root signed decides: the installed set
    /// again is no refusal, any other set at that number is one, and neither moves the
    /// gate. Revocation is omission, so to take the other set could undo one.
    #[test]
    fn at_the_installed_number_the_signed_content_decides_table() {
        let root = MeshRoot::generate();
        let five = || set_with(&root, 5, &["g-1"]);
        let refused =
            |current, candidate| GrantSetDisposition::RollbackRefused { current, candidate };
        let installed = |seq, revoked: &[&str]| GrantSetDisposition::Installed {
            seq,
            revoked_grant_ids: revoked.iter().map(|id| (*id).to_owned()).collect(),
        };
        // The same signed bytes in a file that somebody added a field to.
        let mut changed = root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 7, NOW, None, None, vec![])
            .unwrap()
            .encode_to_vec();
        let seven = GrantSet::decode(changed.as_slice()).unwrap();
        prost::encoding::string::encode(99, &"added".to_owned(), &mut changed);
        let [seven, changed] = [seven, GrantSet::decode(changed.as_slice()).unwrap()]
            .map(|set| verify_grant_set(&set, &root.root_public_sec1(), SEAT).unwrap());

        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        p.set_floor(3);
        let conflict = GrantSetDisposition::Conflict {
            seq: 5,
            first: true,
        };
        for (row, set, answer, held) in [
            (
                "below the floor, none installed",
                set_with(&root, 2, &[]),
                refused(3, 2),
                None,
            ),
            ("the first", five(), installed(5, &[]), Some(5)),
            (
                "itself",
                five(),
                GrantSetDisposition::Same { seq: 5 },
                Some(5),
            ),
            (
                "another at its number",
                set_with(&root, 5, &[]),
                conflict,
                Some(5),
            ),
            (
                "itself after that",
                five(),
                GrantSetDisposition::Same { seq: 5 },
                Some(5),
            ),
            (
                "lower",
                set_with(&root, 4, &["g-1"]),
                refused(5, 4),
                Some(5),
            ),
            (
                "below the floor",
                set_with(&root, 2, &[]),
                refused(5, 2),
                Some(5),
            ),
            ("higher", seven, installed(7, &["g-1"]), Some(7)),
            (
                "itself, wrapper changed",
                changed,
                GrantSetDisposition::Same { seq: 7 },
                Some(7),
            ),
        ] {
            let before = p.installed().map(|set| set.payload_sha256());
            let hash = set.payload_sha256();
            let installs = matches!(answer, GrantSetDisposition::Installed { .. });
            assert_eq!(p.install_if_greater(set), answer, "{row}");
            assert_eq!(p.installed().map(|set| set.seq()), held, "{row}");
            let after = p.installed().map(|set| set.payload_sha256());
            assert_eq!(after, if installs { Some(hash) } else { before }, "{row}");
        }
    }

    /// Another set at the installed number is new once, each of them, and once more
    /// after an install: the caller writes its row by that.
    #[test]
    fn a_conflict_is_new_once_while_the_installed_set_stays() {
        let root = MeshRoot::generate();
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        p.install_if_greater(set_with(&root, 1, &[]));
        let offer = |seq, id| match p.install_if_greater(set_with(&root, seq, &[id])) {
            GrantSetDisposition::Conflict { seq: at, first } if at == seq => first,
            other => panic!("{seq} {id}: {other:?}"),
        };
        assert_eq!(
            [
                offer(1, "g-1"),
                offer(1, "g-1"),
                offer(1, "g-2"),
                offer(1, "g-1")
            ],
            [true, false, true, false]
        );
        p.install_if_greater(set_with(&root, 2, &[]));
        assert_eq!([offer(2, "g-1"), offer(2, "g-1")], [true, false]);
        // What was seen goes with the set it was seen beside.
        assert_eq!(p.conflicts.lock().unwrap().len(), 1);
        p.install_if_greater(set_with(&root, 3, &[]));
        assert!(p.conflicts.lock().unwrap().is_empty());
    }

    #[test]
    fn the_floor_is_never_lowered() {
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        assert_eq!(p.floor(), 0);
        p.set_floor(5);
        p.set_floor(3);
        assert_eq!(p.floor(), 5);
        p.set_floor(6);
        assert_eq!(p.floor(), 6);
    }

    #[test]
    fn a_grant_set_installs_only_when_strictly_newer() {
        let root = MeshRoot::generate();
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        assert!(p.installed().is_none(), "nothing installed at boot");

        assert_eq!(
            p.install_if_greater(set_with(&root, 2, &[])),
            GrantSetDisposition::Installed {
                seq: 2,
                revoked_grant_ids: vec![]
            }
        );
        assert_eq!(p.installed().map(|s| s.seq()), Some(2));

        assert_eq!(
            p.install_if_greater(set_with(&root, 1, &[])),
            GrantSetDisposition::RollbackRefused {
                current: 2,
                candidate: 1
            },
            "a lower sequence is a rollback"
        );
        assert_eq!(
            p.install_if_greater(set_with(&root, 2, &[])),
            GrantSetDisposition::Same { seq: 2 },
            "the installed set again"
        );
        assert_eq!(
            p.installed().map(|s| s.seq()),
            Some(2),
            "a refused candidate leaves the installed set standing"
        );

        assert_eq!(
            p.install_if_greater(set_with(&root, 3, &[])),
            GrantSetDisposition::Installed {
                seq: 3,
                revoked_grant_ids: vec![]
            }
        );
        assert_eq!(p.installed().map(|s| s.seq()), Some(3));
    }

    /// Revocation is BY OMISSION, so the gate is the only place that can name
    /// what an install revoked — the previous set is gone the instant the swap
    /// lands. Without this diff the chain records a record count going down and
    /// nothing else, and "when was g-beta revoked?" has no answer anywhere.
    #[test]
    fn an_install_names_the_grants_the_new_set_omits() {
        let root = MeshRoot::generate();
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);

        // A first install revokes nothing it can NAME: there is no previous set
        // to diff against, which is a different fact from "nothing was revoked".
        assert_eq!(
            p.install_if_greater(set_with(&root, 1, &["g-alpha", "g-beta", "g-gamma"])),
            GrantSetDisposition::Installed {
                seq: 1,
                revoked_grant_ids: vec![]
            }
        );

        // Two omitted, one carried, one new — the diff is one-directional.
        let GrantSetDisposition::Installed {
            revoked_grant_ids, ..
        } = p.install_if_greater(set_with(&root, 2, &["g-alpha", "g-delta"]))
        else {
            panic!("a strictly newer set installs");
        };
        let mut revoked = revoked_grant_ids;
        revoked.sort();
        assert_eq!(
            revoked,
            vec!["g-beta".to_owned(), "g-gamma".to_owned()],
            "an added grant is not a revocation, and a carried one is not either"
        );

        // A refused candidate revokes nothing: the installed set never moved,
        // so a rollback must not be reported as a mass revocation.
        assert_eq!(
            p.install_if_greater(set_with(&root, 2, &[])),
            GrantSetDisposition::Conflict {
                seq: 2,
                first: true
            }
        );
        assert_eq!(
            p.installed().map(|s| s.records().len()),
            Some(2),
            "and the refused candidate's records never landed"
        );
    }

    #[test]
    fn the_effective_ceiling_is_the_min_of_signer_declared_and_local() {
        let root = MeshRoot::generate();
        let local = 90 * DAY;
        let p = plane(AuthorizedSet::default(), endpoint(1), local);

        // Narrow-only, in all four directions.
        assert_eq!(
            p.effective_staleness_secs(&set_refresh(&root, 1, None)),
            local,
            "no declaration hands the question wholly back to local config"
        );
        assert_eq!(
            p.effective_staleness_secs(&set_refresh(&root, 1, Some(3600))),
            3600,
            "a tighter signer cadence binds"
        );
        assert_eq!(
            p.effective_staleness_secs(&set_refresh(&root, 1, Some(local + 1))),
            local,
            "a looser signer cadence does NOT widen the seat"
        );
        assert_eq!(
            p.effective_staleness_secs(&set_refresh(&root, 1, Some(local - 1))),
            local - 1
        );
        assert_eq!(p.configured_staleness_secs(), local);
    }

    #[test]
    fn the_subject_latches_once_and_a_second_user_never_retargets_it() {
        let p = plane(AuthorizedSet::default(), endpoint(1), 90 * DAY);
        assert_eq!(p.subject_user(), None, "an unowned seat has no subject");

        let first = UserId(uuid::Uuid::new_v4());
        p.observe_subject(first);
        assert_eq!(p.subject_user(), Some(first.0.to_string()));

        p.observe_subject(first);
        assert_eq!(p.subject_user(), Some(first.0.to_string()), "idempotent");

        // Silently adopting a second human would retarget every grant on the
        // seat — an authorization event, not bookkeeping.
        p.observe_subject(UserId(uuid::Uuid::new_v4()));
        assert_eq!(
            p.subject_user(),
            Some(first.0.to_string()),
            "the latched subject stands"
        );
    }

    #[test]
    fn the_default_posture_is_off_and_computes_no_verdict() {
        assert_eq!(EnforcePosture::default(), EnforcePosture::Off);
        assert!(!EnforcePosture::Off.evaluates());
        // Audit and On differ in what they DO with a verdict, never in whether
        // they reach one: an audit posture that skipped evaluation could not
        // report budget_exhausted, which is among the outcomes most worth
        // seeing before arming.
        assert!(EnforcePosture::Audit.evaluates());
        assert!(EnforcePosture::On.evaluates());

        for (posture, s) in [
            (EnforcePosture::Off, "off"),
            (EnforcePosture::Audit, "audit"),
            (EnforcePosture::On, "on"),
        ] {
            assert_eq!(posture.as_str(), s);
        }
    }

    // =========================================================================
    // The verdict front door (gortyn/1.1 PR-2)
    // =========================================================================

    /// A ledger that grants every spend — the `NeverSpends` twin, for the arms
    /// that must reach an `Allow`.
    struct AlwaysSpends;

    #[async_trait::async_trait]
    impl GrantLedger for AlwaysSpends {
        async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
            Ok(true)
        }
    }

    /// A counting ledger for the budget arm. Written here rather than enabling
    /// `proxenos-grants/test-memory-ledger` as a dev-dep feature: workspace
    /// feature unification would then reach `MemoryLedger` into every crate
    /// built by the same `--workspace` invocation, and that type's whole
    /// premise is that a shipped binary cannot name it (a memory ledger loses
    /// its counts on restart, silently re-arming every spent budget — ADR 0029
    /// decision 9 calls that a defect class, not a limitation).
    #[derive(Default)]
    struct BudgetLedger(std::sync::Mutex<std::collections::HashMap<String, u32>>);

    #[async_trait::async_trait]
    impl GrantLedger for BudgetLedger {
        async fn try_spend(
            &self,
            grant_id: &str,
            limit: u32,
            _: u64,
            _: u64,
        ) -> Result<bool, LedgerError> {
            let mut spent = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let used = spent.entry(grant_id.to_owned()).or_insert(0);
            if *used >= limit {
                return Ok(false);
            }
            *used += 1;
            Ok(true)
        }
    }

    /// A grant set carrying ONE `inference-egress` record covering
    /// `anthropic` @ `api.anthropic.com` for `claude-x`, any class.
    fn egress_set(
        root: &MeshRoot,
        seq: u64,
        refresh: Option<u64>,
        issued_at: u64,
        use_count: Option<u32>,
    ) -> VerifiedGrantSet {
        use proxenos_grants::binding::{InferenceEgressBindingV1, ProviderScopeV1};
        let binding = encode_binding(&Binding::InferenceEgressV1(InferenceEgressBindingV1 {
            provider_scopes: vec![ProviderScopeV1 {
                provider: "anthropic".into(),
                any_endpoint_host: false,
                endpoint_host: "api.anthropic.com".into(),
                any_model: false,
                models: vec!["claude-x".into()],
            }],
            any_request_class: true,
            request_classes: vec![],
        }))
        .expect("fixture binding");
        let record = root
            .mint_grant_record(
                proxenos_mesh_cert::GRANT_INFERENCE_EGRESS_PROFILE_V1,
                GrantRecordPayload {
                    format_version: proxenos_mesh_cert::GRANT_INFERENCE_EGRESS_PROFILE_V1
                        .format_version(),
                    grant_id: "g-egress".to_owned(),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GrantClass::InferenceEgress.discriminant(),
                    binding,
                    not_before_unix: NOW - 60,
                    expires_at_unix: NOW + 3600,
                    use_count,
                    human_in_loop: false,
                },
            )
            .expect("mint record");
        let signed = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                seq,
                issued_at,
                None,
                refresh,
                vec![record],
            )
            .expect("sign set");
        verify_grant_set(&signed, &root.root_public_sec1(), SEAT).expect("verify set")
    }

    /// The operation `egress_set`'s record covers.
    fn egress_op() -> ClassOperation<'static> {
        ClassOperation::InferenceEgress {
            provider: "anthropic",
            endpoint_host: "api.anthropic.com",
            model: "claude-x",
            request_class: Some("frontier"),
        }
    }

    /// A plane whose seat IS bound, with a latched subject and a real ledger.
    fn armed_plane(root: &MeshRoot, ledger: Arc<dyn GrantLedger>, ceiling: u64) -> GrantPlane {
        GrantPlane::new(
            ledger,
            Arc::new(RwLock::new(snapshot_with(root, &[SEAT, PEER]))),
            endpoint(1),
            Some(UserId(USER.parse().expect("fixture user uuid"))),
            ceiling,
            EnforcePosture::On,
        )
    }

    #[tokio::test]
    async fn verify_denies_subject_user_unknown_before_any_context() {
        // The one DenyReason `proxenos_grants::verify` can never return —
        // `VerifyCtx::subject_user` is a `&str` and cannot express absence, so
        // it is raised HERE, before a ctx exists. The alternative (passing an
        // empty subject no record can match) is provably fail-closed but
        // reports `no_matching_grant` for a seat that is simply unowned.
        let root = MeshRoot::generate();
        let plane = GrantPlane::new(
            Arc::new(AlwaysSpends),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT, PEER]))),
            endpoint(1),
            None,
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            EnforcePosture::On,
        );
        plane.install_if_greater(egress_set(&root, 1, None, NOW, None));
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Deny(DenyReason::SubjectUserUnknown),
            "an unowned seat has no subject for a grant to name"
        );
    }

    #[tokio::test]
    async fn verify_denies_subject_seat_not_member_when_no_sole_uuid_binds() {
        // `sole_device_uuid_of` fails closed on zero matches AND on a tie. A
        // mesh-less seat carries the all-zero endpoint id, which no snapshot
        // binds — so it names no seat and authorizes nothing, which is what
        // makes an unenrolled seat's local spending revoked too.
        let root = MeshRoot::generate();
        let plane = GrantPlane::new(
            Arc::new(AlwaysSpends),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT, PEER]))),
            [0u8; 32],
            Some(UserId(USER.parse().expect("fixture user uuid"))),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            EnforcePosture::On,
        );
        plane.install_if_greater(egress_set(&root, 1, None, NOW, None));
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Deny(DenyReason::SubjectSeatNotMember)
        );
    }

    /// Coordinator-roles part 1, pin 7: the member list and the grant set
    /// install apart, so a key can go before or after the grants arrive. Each
    /// verdict, retention read and signing read asks the list installed then,
    /// for this seat and for the peer an operation names.
    #[tokio::test]
    async fn a_lost_key_denies_whichever_of_the_two_lists_came_first() {
        let root = MeshRoot::generate();
        let members = [SEAT, PEER];
        let admission = ClassOperation::SshAdmission {
            dialer: PEER,
            target_service: "ssh",
        };
        let no_key = Verdict::Deny(DenyReason::NoCapabilityKey);
        for keyless in [SEAT, PEER] {
            for grants_first in [true, false] {
                let at = format!("{keyless}, the grants first: {grants_first}");
                let plane = armed_plane(&root, Arc::new(NeverSpends), 90 * 24 * 3600);
                let install = || {
                    let set = set_with(&root, 1, &["g-1"]);
                    assert!(matches!(
                        plane.install_if_greater(set),
                        GrantSetDisposition::Installed { .. }
                    ));
                };
                let drop_key = || {
                    *plane.authorized.write().unwrap() =
                        snapshot_keyless(&root, &members, &[keyless]);
                };
                if grants_first {
                    install();
                    assert!(
                        matches!(plane.verify(&admission, NOW).await, Verdict::Allow { .. }),
                        "{at}: the control"
                    );
                    drop_key();
                } else {
                    drop_key();
                    install();
                }
                assert_eq!(plane.verify(&admission, NOW).await, no_key, "{at}");
                let list = plane.authorized.read().unwrap().clone();
                assert!(!plane.covered_against(&admission, &list, NOW), "{at}");
                assert_eq!(
                    plane.signing_records_naming_against(
                        proxenos_grants::Requester::Peer(PEER),
                        &list,
                        NOW
                    ),
                    Err(DenyReason::NoCapabilityKey),
                    "{at}"
                );

                *plane.authorized.write().unwrap() = snapshot_with(&root, &members);
                assert!(
                    matches!(plane.verify(&admission, NOW).await, Verdict::Allow { .. }),
                    "{at}: with the key back, on the same grants"
                );
            }
        }
    }

    #[tokio::test]
    async fn verify_denies_no_grant_set_until_one_installs_then_allows() {
        let root = MeshRoot::generate();
        let plane = armed_plane(
            &root,
            Arc::new(AlwaysSpends),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        );
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Deny(DenyReason::NoGrantSet),
            "no installed set means no human authorization — never a permissive default"
        );
        plane.install_if_greater(egress_set(&root, 1, None, NOW, None));
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Allow {
                grant_id: "g-egress".to_owned()
            }
        );
        // The binding is matched on all four strings; a different host is a
        // different authorization even for the same provider and model.
        assert_eq!(
            plane
                .verify(
                    &ClassOperation::InferenceEgress {
                        provider: "anthropic",
                        endpoint_host: "api.anthropic.com.evil.example",
                        model: "claude-x",
                        request_class: Some("frontier"),
                    },
                    NOW
                )
                .await,
            Verdict::Deny(DenyReason::NoMatchingGrant),
            "the endpoint host is an equality match, not a suffix one"
        );
    }

    #[tokio::test]
    async fn verify_narrows_the_staleness_ceiling_to_the_signer_declared_cadence() {
        // Rider 2's seat-side half, observable end-to-end for the first time:
        // `verify` reads the EFFECTIVE ceiling, so a signer declaring a
        // one-hour cadence tightens a seat configured for ninety days. The
        // trap this pins is that BOTH ceilings are in scope at a call site and
        // the wrong one type-checks — which is exactly why `verify` takes no
        // ceiling parameter at all.
        const HOUR: u64 = 3600;
        const NINETY_DAYS: u64 = 90 * 24 * 3600;
        let root = MeshRoot::generate();
        let plane = armed_plane(&root, Arc::new(AlwaysSpends), NINETY_DAYS);
        // Composed two hours ago: fresh against the LOCAL ceiling, stale
        // against the SIGNER's.
        plane.install_if_greater(egress_set(&root, 1, Some(HOUR), NOW - 2 * HOUR, None));
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Deny(DenyReason::GrantSetStale),
            "the signer's tighter cadence binds; the configured 90 days does not"
        );
        // The same age with NO declared cadence is fresh — proving the denial
        // above came from the narrowing and not from the age alone.
        let plane = armed_plane(&root, Arc::new(AlwaysSpends), NINETY_DAYS);
        plane.install_if_greater(egress_set(&root, 1, None, NOW - 2 * HOUR, None));
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Allow {
                grant_id: "g-egress".to_owned()
            }
        );
    }

    #[tokio::test]
    async fn verify_spends_a_counted_budget_and_denies_once_exhausted() {
        // The ledger is the LAST step, and the spend rides inside `verify` so
        // exactly-once is the ledger's atomic step rather than a
        // check-then-act the caller could interleave. Budgets are per ATTEMPT:
        // a failover chain walking two hosted candidates spends twice.
        let root = MeshRoot::generate();
        let plane = GrantPlane::new(
            Arc::new(BudgetLedger::default()),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT, PEER]))),
            endpoint(1),
            Some(UserId(USER.parse().expect("fixture user uuid"))),
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
            EnforcePosture::On,
        );
        plane.install_if_greater(egress_set(&root, 1, None, NOW, Some(1)));
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Allow {
                grant_id: "g-egress".to_owned()
            }
        );
        assert_eq!(
            plane.verify(&egress_op(), NOW).await,
            Verdict::Deny(DenyReason::BudgetExhausted),
            "the second attempt finds the budget spent"
        );
    }

    #[tokio::test]
    async fn counted_verdict_keeps_spend_metadata_across_replacement_during_ledger_await() {
        struct HeldLedger {
            entered: tokio::sync::Notify,
            release: tokio::sync::Notify,
        }
        #[async_trait::async_trait]
        impl GrantLedger for HeldLedger {
            async fn try_spend(
                &self,
                _: &str,
                _: u32,
                _: u64,
                _: u64,
            ) -> Result<bool, LedgerError> {
                self.entered.notify_one();
                self.release.notified().await;
                Ok(true)
            }
        }
        let root = MeshRoot::generate();
        let ledger = Arc::new(HeldLedger {
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let plane = Arc::new(armed_plane(&root, ledger.clone(), 3600));
        plane.install_if_greater(egress_set(&root, 1, None, NOW, Some(1)));
        let verifying = plane.clone();
        let task =
            tokio::spawn(async move { verifying.verify_with_spend(&egress_op(), NOW).await });
        tokio::time::timeout(std::time::Duration::from_secs(2), ledger.entered.notified())
            .await
            .unwrap();
        // The same id now names an uncounted record. A live-set read would
        // misclassify the in-flight spend and let the tenant suppress its row.
        plane.install_if_greater(egress_set(&root, 2, None, NOW, None));
        ledger.release.notify_one();
        let (verdict, spent) = task.await.unwrap();
        assert!(matches!(verdict, Verdict::Allow { .. }));
        assert!(spent, "usage belongs to the verdict's captured grant set");
        assert!(!plane.verify_with_spend(&egress_op(), NOW).await.1);
    }

    /// The band reports on ENTRY and then goes quiet, because both triggers
    /// are monotonic in `now` — without the latch the poller would append one
    /// row per tick forever. A newer set is the one thing that re-arms it.
    #[test]
    fn the_aging_band_reports_once_per_installed_set() {
        const CEILING: u64 = 1_000;
        let root = MeshRoot::generate();
        let plane = plane(snapshot_with(&root, &[SEAT]), endpoint(1), CEILING);
        plane.install_if_greater(set_refresh(&root, 1, None));

        assert_eq!(
            plane.aging_check(NOW, None),
            None,
            "a set installed this instant is nowhere near its ceiling"
        );
        let report = plane
            .aging_check(NOW + CEILING / 2, None)
            .expect("half the ceiling spent is the band");
        assert_eq!(report.seq, 1);
        assert_eq!(report.age_secs, CEILING / 2);
        assert_eq!(report.effective_ceiling_secs, CEILING);
        assert_eq!(report.cert_not_after_unix, 0, "no cert deadline supplied");
        assert_eq!(
            plane.aging_check(NOW + CEILING / 2 + 1, None),
            None,
            "latched: the same set never reports twice"
        );

        for (offered, answer) in [
            (
                set_refresh(&root, 1, None),
                GrantSetDisposition::Same { seq: 1 },
            ),
            (
                set_refresh(&root, 1, Some(CEILING)),
                GrantSetDisposition::Conflict {
                    seq: 1,
                    first: true,
                },
            ),
        ] {
            assert_eq!(plane.install_if_greater(offered), answer);
            assert_eq!(
                plane.aging_check(NOW + CEILING / 2, None),
                None,
                "only an install re-arms the latch: {answer:?}"
            );
        }

        plane.install_if_greater(set_refresh(&root, 2, None));
        assert!(
            plane.aging_check(NOW + CEILING / 2, None).is_some(),
            "a newer set re-arms the latch"
        );
    }

    /// The second trigger, which the set alone cannot express: a perfectly
    /// fresh set on a seat whose own cert is about to lapse.
    #[test]
    fn a_lapsing_seat_cert_enters_the_band_on_a_fresh_set() {
        const CEILING: u64 = 1_000;
        let root = MeshRoot::generate();
        let plane = plane(snapshot_with(&root, &[SEAT]), endpoint(1), CEILING);
        plane.install_if_greater(set_refresh(&root, 1, None));

        assert_eq!(
            plane.aging_check(NOW, Some(NOW + 10 * CEILING)),
            None,
            "a distant cert expiry is not a warning"
        );
        let report = plane
            .aging_check(NOW, Some(NOW + CEILING / 4))
            .expect("a cert lapsing inside half the ceiling is the band");
        assert_eq!(report.age_secs, 0, "the SET is brand new; the CERT is not");
        assert_eq!(report.cert_not_after_unix, NOW + CEILING / 4);
    }

    /// `ceiling_source` tells an operator which half of the `min()` to change;
    /// reporting the wrong one sends them to edit a value that is not binding.
    #[test]
    fn the_ceiling_source_names_the_binding_half() {
        const CEILING: u64 = 1_000;
        let root = MeshRoot::generate();

        let local = plane(snapshot_with(&root, &[SEAT]), endpoint(1), CEILING);
        local.install_if_greater(set_refresh(&root, 1, None));
        assert_eq!(
            local
                .aging_check(NOW + CEILING, None)
                .expect("band")
                .ceiling_source,
            "local",
            "no declaration hands the question wholly back to local config"
        );

        let signer = plane(snapshot_with(&root, &[SEAT]), endpoint(1), CEILING);
        signer.install_if_greater(set_refresh(&root, 1, Some(100)));
        let report = signer.aging_check(NOW + CEILING, None).expect("band");
        assert_eq!(report.ceiling_source, "signer");
        assert_eq!(
            report.effective_ceiling_secs, 100,
            "the narrowed value, not the configured one"
        );
    }

    /// A stale set denies every operation in a class, so the row is worth
    /// writing once a window — not once a request.
    #[test]
    fn a_stale_denial_audits_once_per_class_per_window() {
        const CEILING: u64 = 1_000;
        let root = MeshRoot::generate();
        let plane = plane(snapshot_with(&root, &[SEAT]), endpoint(1), CEILING);
        plane.install_if_greater(set_refresh(&root, 1, None));

        let t = 10 * CEILING;
        assert!(plane.should_audit_stale_denial(GrantClass::SshAdmission, None, t));
        assert!(
            !plane.should_audit_stale_denial(GrantClass::SshAdmission, None, t + 1),
            "the same class in the same window is already fully stated"
        );
        assert!(
            plane.should_audit_stale_denial(GrantClass::InferenceEgress, None, t),
            "a different class is a different operator-visible outage"
        );
        assert!(
            plane.should_audit_stale_denial(GrantClass::SshAdmission, None, t + CEILING),
            "the next window says it again"
        );
    }

    /// The row names its requester (future/0150), so one shared row would show
    /// every other sandbox as never refused. The keys last one window.
    #[test]
    fn a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys() {
        const CEILING: u64 = 1_000;
        let root = MeshRoot::generate();
        let plane = plane(snapshot_with(&root, &[SEAT]), endpoint(1), CEILING);
        plane.install_if_greater(set_refresh(&root, 1, None));
        let a = Some(SandboxId(uuid::Uuid::from_u128(1)));
        let b = Some(SandboxId(uuid::Uuid::from_u128(2)));
        let class = GrantClass::InferenceEgress;

        let t = 10 * CEILING;
        assert!(plane.should_audit_stale_denial(class, a, t));
        assert!(
            !plane.should_audit_stale_denial(class, a, t + 1),
            "the same sandbox in the same window already has its row"
        );
        assert!(
            plane.should_audit_stale_denial(class, b, t + 1),
            "another sandbox's refusal is its own row"
        );
        assert!(
            plane.should_audit_stale_denial(class, None, t + 1),
            "no local sandbox is its own key, not a sandbox's row"
        );
        assert!(
            !plane.should_audit_stale_denial(class, None, t + 2),
            "the no-sandbox requests share one row"
        );
        let keys = |class| {
            plane
                .stale_denial_windows
                .lock()
                .unwrap()
                .get(&class)
                .map_or(0, |window| window.keys.len())
        };
        assert_eq!(keys(class), 3);
        assert!(plane.should_audit_stale_denial(GrantClass::SshSigning, a, t));

        assert!(
            plane.should_audit_stale_denial(class, a, t + CEILING),
            "the next window says it again"
        );
        assert_eq!(
            keys(class),
            1,
            "the last window's keys are gone: a long-lived daemon does not \
             accumulate every sandbox it ever refused"
        );
        assert!(
            !plane.should_audit_stale_denial(GrantClass::SshSigning, a, t),
            "a clock step one class sees leaves the other classes' keys alone"
        );
    }

    // =========================================================================
    // The local door's approval entry (gortyn/phase-6, P6-15)
    // =========================================================================

    const KEY_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    /// The P-256 base point, uncompressed: a valid key for a factor whose
    /// signatures these tests never check (the entry reads only the SET's
    /// presence; the verify is `proxenos-grants`' `approval` module's).
    const P256_GENERATOR: [u8; 65] = [
        0x04, 0x6b, 0x17, 0xd1, 0xf2, 0xe1, 0x2c, 0x42, 0x47, 0xf8, 0xbc, 0xe6, 0xe5, 0x63, 0xa4,
        0x40, 0xf2, 0x77, 0x03, 0x7d, 0x81, 0x2d, 0xeb, 0x33, 0xa0, 0xf4, 0xa1, 0x39, 0x45, 0xd8,
        0x98, 0xc2, 0x96, 0x4f, 0xe3, 0x42, 0xe2, 0xfe, 0x1a, 0x7f, 0x9b, 0x8e, 0xe7, 0xeb, 0x4a,
        0x7c, 0x0f, 0x9e, 0x16, 0x2b, 0xce, 0x33, 0x57, 0x6b, 0x31, 0x5e, 0xce, 0xcb, 0xb6, 0x40,
        0x68, 0x37, 0xbf, 0x51, 0xf5,
    ];

    fn a_factor() -> Vec<EnrolledFactor> {
        use proxenos_grants::approval::{
            FactorKind, FactorPolicy, FactorPublicKey, FactorRegistration,
        };
        vec![EnrolledFactor {
            kind: FactorKind::MacosSecureEnclave,
            policy: FactorPolicy::BiometryCurrentSet,
            registration: FactorRegistration::SeatEnrolled,
            public_key: FactorPublicKey::from_sec1(&P256_GENERATOR).expect("the base point"),
        }]
    }

    fn git_signature() -> SelfSeatSign<'static> {
        SelfSeatSign {
            key_fp: KEY_FP,
            kind: proxenos_grants::SignKind::Sshsig { namespace: "git" },
        }
    }

    /// A set carrying ONE `ssh-signing` allowance ("g-allow", human-in-loop)
    /// covering the seat's own `git` signatures with `KEY_FP`.
    fn allowance_set(
        root: &MeshRoot,
        refresh: Option<u64>,
        issued_at: u64,
        use_count: Option<u32>,
    ) -> VerifiedGrantSet {
        let binding = encode_binding(&Binding::SshSigningV1(
            proxenos_grants::SshSigningBindingV1 {
                allow_self_requester: true,
                key_fingerprints: vec![KEY_FP.into()],
                kinds: vec![proxenos_grants::binding::SIGN_KIND_SSHSIG.into()],
                sshsig_namespaces: vec!["git".into()],
                ..Default::default()
            },
        ))
        .expect("fixture binding");
        let record = root
            .mint_grant_record(
                proxenos_mesh_cert::GRANT_SSH_SIGNING_PROFILE_V1,
                GrantRecordPayload {
                    format_version: proxenos_mesh_cert::GRANT_SSH_SIGNING_PROFILE_V1
                        .format_version(),
                    grant_id: "g-allow".to_owned(),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GrantClass::SshSigning.discriminant(),
                    binding,
                    not_before_unix: NOW - 60,
                    expires_at_unix: NOW + 3600,
                    use_count,
                    human_in_loop: true,
                },
            )
            .expect("mint record");
        let signed = root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                issued_at,
                None,
                refresh,
                vec![record],
            )
            .expect("sign set");
        verify_grant_set(&signed, &root.root_public_sec1(), SEAT).expect("verify set")
    }

    /// Through the plane, in its ONE context: with no factor the allowance is
    /// `prompt_unavailable` (the structural off — P6-15); with one, the ask is
    /// classified unspent, spent under the permit, and rechecked after.
    #[tokio::test]
    async fn the_self_seat_entry_answers_in_the_planes_context() {
        let root = MeshRoot::generate();
        let ledger = Arc::new(BudgetLedger::default());
        let plane = armed_plane(&root, ledger.clone(), DEFAULT_CEILING);
        plane.install_if_greater(allowance_set(&root, None, NOW, Some(2)));

        assert_eq!(
            plane.self_seat_verify(&git_signature(), &[], NOW).await,
            SelfSeatVerdict::Deny(SelfSeatDenial {
                reason: DenyReason::PromptUnavailable,
                grant_id: None,
                human_in_loop: None,
            })
        );
        assert_eq!(
            plane
                .self_seat_verify(&git_signature(), &a_factor(), NOW)
                .await,
            SelfSeatVerdict::NeedsApproval
        );
        assert_eq!(
            plane
                .self_seat_spend(&git_signature(), &a_factor(), NOW)
                .await,
            ApprovalSpend::Pending {
                grant_id: "g-allow".into(),
                counted: true,
                any_user: false,
            }
        );
        assert_eq!(
            plane.self_seat_recheck(&git_signature(), "g-allow", NOW),
            Ok(())
        );
        assert_eq!(
            plane.self_seat_recheck(&git_signature(), "g-other", NOW),
            Err(DenyReason::NoMatchingGrant),
            "the check is for the spent id only"
        );
    }

    /// The local door's two coverage reads through the plane (P6-22): the
    /// allowance's key is in the ALLOWANCE set and not the standing one; the
    /// standing half is the plane's own `covered_signing_keys`; and a seat
    /// with no owner, or not in the snapshot, covers nothing in either half.
    #[test]
    fn the_door_coverage_reads_both_sets_in_the_planes_context() {
        let root = MeshRoot::generate();
        let plane = armed_plane(&root, Arc::new(AlwaysSpends), DEFAULT_CEILING);
        plane.install_if_greater(allowance_set(&root, None, NOW, Some(2)));
        let coverage = plane.signing_key_coverage(proxenos_grants::Requester::SelfSeat, NOW);
        assert_eq!(coverage.allowance, [KEY_FP]);
        assert!(coverage.standing.is_empty());
        assert_eq!(
            coverage.standing,
            plane.covered_signing_keys(proxenos_grants::Requester::SelfSeat, NOW)
        );
        let unowned = GrantPlane::new(
            Arc::new(AlwaysSpends),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT]))),
            endpoint(1),
            None,
            DEFAULT_CEILING,
            EnforcePosture::On,
        );
        let unenrolled = GrantPlane::new(
            Arc::new(AlwaysSpends),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT]))),
            endpoint(9),
            Some(UserId(USER.parse().expect("fixture user uuid"))),
            DEFAULT_CEILING,
            EnforcePosture::On,
        );
        for plane in [&unowned, &unenrolled] {
            plane.install_if_greater(allowance_set(&root, None, NOW, None));
            assert_eq!(
                plane.signing_key_coverage(proxenos_grants::Requester::SelfSeat, NOW),
                proxenos_grants::SigningKeyCoverage::default()
            );
        }
    }

    /// The same two pre-context denials `verify` gives, on all three calls.
    #[tokio::test]
    async fn the_self_seat_entry_denies_before_any_context_like_verify() {
        let root = MeshRoot::generate();
        let unowned = GrantPlane::new(
            Arc::new(AlwaysSpends),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT]))),
            endpoint(1),
            None,
            DEFAULT_CEILING,
            EnforcePosture::On,
        );
        let unenrolled = GrantPlane::new(
            Arc::new(AlwaysSpends),
            Arc::new(RwLock::new(snapshot_with(&root, &[SEAT]))),
            endpoint(9),
            Some(UserId(USER.parse().expect("fixture user uuid"))),
            DEFAULT_CEILING,
            EnforcePosture::On,
        );
        for (plane, reason) in [
            (&unowned, DenyReason::SubjectUserUnknown),
            (&unenrolled, DenyReason::SubjectSeatNotMember),
        ] {
            plane.install_if_greater(allowance_set(&root, None, NOW, None));
            let denial = SelfSeatDenial {
                reason,
                grant_id: None,
                human_in_loop: None,
            };
            assert_eq!(
                plane
                    .self_seat_verify(&git_signature(), &a_factor(), NOW)
                    .await,
                SelfSeatVerdict::Deny(denial.clone())
            );
            assert_eq!(
                plane
                    .self_seat_spend(&git_signature(), &a_factor(), NOW)
                    .await,
                ApprovalSpend::Deny(denial)
            );
            assert_eq!(
                plane.self_seat_recheck(&git_signature(), "g-allow", NOW),
                Err(reason)
            );
        }
    }

    /// The context anti-fork (P6-15): the entry reads the EFFECTIVE staleness
    /// ceiling the plane assembles — a signer's one-hour cadence binds a seat
    /// configured for ninety days, on the classification AND the post-answer
    /// check. The same age with no declared cadence passes, so the denial is
    /// the narrowing's.
    #[tokio::test]
    async fn the_self_seat_entry_reads_the_effective_staleness_ceiling() {
        const HOUR: u64 = 3600;
        let root = MeshRoot::generate();
        let plane = armed_plane(&root, Arc::new(AlwaysSpends), 90 * DAY);
        plane.install_if_greater(allowance_set(&root, Some(HOUR), NOW - 2 * HOUR, None));
        assert_eq!(
            plane
                .self_seat_verify(&git_signature(), &a_factor(), NOW)
                .await,
            SelfSeatVerdict::Deny(SelfSeatDenial {
                reason: DenyReason::GrantSetStale,
                grant_id: None,
                human_in_loop: None,
            })
        );
        assert_eq!(
            plane.self_seat_recheck(&git_signature(), "g-allow", NOW),
            Err(DenyReason::GrantSetStale)
        );

        let plane = armed_plane(&root, Arc::new(AlwaysSpends), 90 * DAY);
        plane.install_if_greater(allowance_set(&root, None, NOW - 2 * HOUR, None));
        assert_eq!(
            plane
                .self_seat_verify(&git_signature(), &a_factor(), NOW)
                .await,
            SelfSeatVerdict::NeedsApproval
        );
        assert_eq!(
            plane.self_seat_recheck(&git_signature(), "g-allow", NOW),
            Ok(())
        );
    }

    const DEFAULT_CEILING: u64 = proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS;
}
