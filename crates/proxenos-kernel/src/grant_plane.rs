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
//! it. That seam would be ceremony: `a2a::MeshStatusSource` exists because the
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

use std::sync::{Arc, RwLock};

use proxenos_grants::GrantLedger;
use proxenos_mesh_cert::{AuthorizedSet, VerifiedGrantSet};
use proxenos_types::UserId;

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
    /// Equal or lower sequence — refused, and the installed set stands.
    ///
    /// Equal counts as a rollback deliberately. Revocation is omission, so two
    /// different sets sharing a sequence are two different answers to "what is
    /// authorized here", and honouring the second would let a replayed or
    /// forked set undo a revocation without ever going backwards. The signer
    /// owns the counter and advances it by exactly one; a collision is its bug,
    /// and refusing to the set already held is the safe direction.
    RollbackRefused {
        /// The sequence still installed.
        current: u64,
        /// The refused candidate's sequence.
        candidate: u64,
    },
}

/// The seat's grant-plane state: the installed set, the ledger, and the
/// identity a grant is checked against. One instance per daemon run.
pub struct GrantPlane {
    /// The seat-local use-count ledger. `dyn` because `proxenos_grants::verify`
    /// consumes it that way — the plane adds no second dispatch of its own.
    ///
    /// Held from the plane's first commit and read by none of its methods yet:
    /// the verdict path lands with the enforcement points, in the PR whose
    /// review question is "can this deny something it shouldn't". Taking it at
    /// construction rather than adding it later keeps `new` and its one
    /// production call site from churning twice for a field that was always
    /// going to be here.
    #[allow(
        dead_code,
        reason = "read by the verdict path, which lands with the enforcement points"
    )]
    ledger: Arc<dyn GrantLedger>,
    /// The LIVE installed membership set — the same `Arc` the mesh supervisor's
    /// install gate writes. Read-only here; the supervisor stays the one writer.
    authorized: Arc<RwLock<AuthorizedSet>>,
    /// The installed grant set, or `None` before the first install. Behind an
    /// `Arc` so a consumer clones a pointer rather than the record vector, and
    /// so that clone can outlive the guard — a `RwLockReadGuard` is `!Send` and
    /// must never be held across the ledger await.
    installed: RwLock<Option<Arc<VerifiedGrantSet>>>,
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
}

impl GrantPlane {
    /// Build the plane from handles the daemon already holds.
    ///
    /// `subject_user` is the startup resolution and may legitimately be `None`:
    /// on a seat that has never accepted a client the `users` table is empty,
    /// and the owner row is created by the first connection. [`observe_subject`]
    /// latches it then.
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
            local_endpoint_id,
            subject_user: RwLock::new(subject_user.map(canonical_subject)),
            max_set_staleness_secs,
            posture,
        }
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
    /// Called from the dispatch handshake, immediately after
    /// `get_or_create_local_user` — the one point where a local principal is
    /// established by peer-credential verification rather than guessed. Without
    /// that call a seat whose `users` table was empty at boot would carry no
    /// subject for the life of the process, and every verdict would deny
    /// `subject_user_unknown` until a restart.
    ///
    /// Idempotent, and a DIFFERENT later user is ignored and logged rather than
    /// adopted: silently re-pointing the plane at a second human would retarget
    /// every grant on the seat, which is an authorization event, not a
    /// bookkeeping one. It cannot happen while `get_or_create_local_user`
    /// refuses a second user — the log line exists so that if it ever does, the
    /// seat says so instead of quietly following.
    pub fn observe_subject(&self, user_id: UserId) {
        let canonical = canonical_subject(user_id);
        let mut slot = self
            .subject_user
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match slot.as_deref() {
            None => *slot = Some(canonical),
            Some(held) if held == canonical => {}
            Some(held) => tracing::warn!(
                target: "grants",
                held,
                observed = %canonical,
                "a second local user resolved on this seat; the grant plane keeps its \
                 latched subject (grants are scoped to the first)"
            ),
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

    /// The installed grant set, if one has installed this run.
    pub fn installed(&self) -> Option<Arc<VerifiedGrantSet>> {
        self.installed
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Install `candidate` iff its sequence is strictly greater than the
    /// installed one (ADR 0029 decision 4). Signature and shape verification
    /// already happened in `proxenos_mesh_cert::verify_grant_set`; this is the
    /// cross-set monotonicity check the ADR assigns to the consumer, and it is
    /// what makes revocation-by-omission irreversible.
    ///
    /// Byte-identical redelivery is the CALLER's to absorb: the file poller
    /// holds the last bytes it read and never re-verifies unchanged ones, which
    /// is the same split the snapshot path uses (`last_snapshot_bytes` at the
    /// tick, ahead of the gate). With one source that is the whole story. A
    /// second source — coordinator publish — arrives with its own bytes and
    /// will need an `AlreadyCurrent` arm here; it is deliberately absent rather
    /// than present-and-unreachable.
    pub fn install_if_greater(&self, candidate: VerifiedGrantSet) -> GrantSetDisposition {
        let seq = candidate.seq();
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
            let current = slot.as_ref().map_or(0, |s| s.seq());
            if let Some(held) = slot.as_ref()
                && seq <= held.seq()
            {
                return GrantSetDisposition::RollbackRefused {
                    current,
                    candidate: seq,
                };
            }
            slot.replace(Arc::clone(&installed))
        };
        GrantSetDisposition::Installed {
            seq,
            revoked_grant_ids: revoked_ids(previous.as_deref(), &installed),
        }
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
        MeshRoot, VerifierPolicy, verify_grant_set,
    };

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
        // Equal refuses too. Revocation is omission, so two different sets at
        // one sequence are two different answers to "what is authorized here",
        // and honouring the second would undo a revocation without ever going
        // backwards.
        assert_eq!(
            p.install_if_greater(set_with(&root, 2, &[])),
            GrantSetDisposition::RollbackRefused {
                current: 2,
                candidate: 2
            },
            "an equal sequence is a rollback"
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
            GrantSetDisposition::RollbackRefused {
                current: 2,
                candidate: 2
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
}
