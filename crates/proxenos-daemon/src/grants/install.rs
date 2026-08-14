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

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use prost::Message as _;
use proxenos_kernel::{GrantPlane, GrantSetDisposition};
use proxenos_mesh_cert::{GrantError, GrantSet, GrantSetPayload, verify_grant_set};
use tokio_util::sync::CancellationToken;

/// Where a delivered grant set came from.
///
/// All three arms registered from birth, on `SnapshotSource`'s shape: the two
/// distribution paths the phase-1 PRD sequences after the file land as a new
/// VALUE here — and as a new value in the `grant.set_installed` payload's
/// append-only `source` vocabulary — rather than as a second installer with its
/// own gate. The alternative was to add each arm with its path, which is how a
/// vocabulary that must stay append-only acquires a rename.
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
pub(crate) fn install_grant_set(
    plane: &GrantPlane,
    root_pub_sec1: &[u8],
    bytes: &[u8],
    source: GrantSetSource,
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
            return GrantSetOutcome::Rejected { reason: e.reason() };
        }
    };
    // Read off before the move: the gate consumes the set, and the disposition
    // carries only the sequence.
    let (issued_at, records, dropped, duplicates) = (
        verified.issued_at_unix(),
        verified.records().len(),
        verified.dropped_unverifiable(),
        verified.dropped_duplicate_ids().len(),
    );
    match plane.install_if_greater(verified) {
        GrantSetDisposition::Installed { seq } => {
            tracing::info!(
                target: "grants",
                seq,
                issued_at,
                records,
                // Surfaced rather than swallowed: a dropped record is a grant
                // the operator believes they issued and the seat will never
                // honour, and duplicates mean two records claimed one ledger
                // key. Both are signer bugs that otherwise present as "the
                // grant just doesn't work".
                dropped_unverifiable = dropped,
                dropped_duplicate_ids = duplicates,
                seat,
                source = %source,
                "grant_set_installed"
            );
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
            GrantSetOutcome::RollbackRefused { current, candidate }
        }
    }
}

/// The file source's per-tick state: the last bytes read, so a steady state —
/// and a steadily-BAD file — is silent.
pub(crate) struct GrantSetPoller {
    plane: Arc<GrantPlane>,
    root_pub_sec1: Vec<u8>,
    last_bytes: Option<Vec<u8>>,
}

impl GrantSetPoller {
    pub(crate) fn new(plane: Arc<GrantPlane>, root_pub_sec1: Vec<u8>) -> Self {
        Self {
            plane,
            root_pub_sec1,
            last_bytes: None,
        }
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
    /// own current set.
    pub(crate) fn on_tick(&mut self, bytes: Option<Vec<u8>>) -> Option<GrantSetOutcome> {
        let bytes = bytes?;
        if self.last_bytes.as_deref() == Some(bytes.as_slice()) {
            return None;
        }
        let outcome = install_grant_set(
            &self.plane,
            &self.root_pub_sec1,
            &bytes,
            GrantSetSource::File,
        );
        // Remember the bytes on every verdict EXCEPT a park. A rejected file
        // must not re-log every tick — but a park is not a verdict about these
        // bytes at all: the seat could not name itself, and the tick after the
        // supervisor installs the snapshot must judge the very same file.
        if outcome != GrantSetOutcome::Parked {
            self.last_bytes = Some(bytes);
        }
        Some(outcome)
    }
}

/// Poll the grant-set artifact on the snapshot cadence (gortyn/1.1).
///
/// The first tick fires immediately (tokio's interval contract, the
/// `reconcile_pools` idiom) so a seat that restarts with a set installs it now
/// rather than a cadence later. It will usually PARK: the mesh supervisor's own
/// first tick has not necessarily landed the snapshot yet, so the seat cannot
/// name itself — which is exactly why a park does not consume the bytes.
pub(crate) async fn grant_set_file_task(
    plane: Arc<GrantPlane>,
    root_pub_sec1: Vec<u8>,
    set_path: PathBuf,
    interval: Duration,
    shutdown: CancellationToken,
) {
    let mut poller = GrantSetPoller::new(plane, root_pub_sec1);
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = ticker.tick() => {
                // An absent or unreadable file is `None` — the not-yet-delivered
                // steady state, not an error to report.
                poller.on_tick(tokio::fs::read(&set_path).await.ok());
            }
        }
    }
    tracing::debug!(target: "grants", "grant-set file poller stopped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_grants::{GrantLedger, LedgerError};
    use proxenos_kernel::EnforcePosture;
    use proxenos_mesh_cert::{
        AuthorizedSet, CertPayload, GRANT_SET_PROFILE_V1, MeshRoot, VerifierPolicy,
    };
    use std::sync::RwLock;

    const NOW: u64 = 1_800_000_000;
    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const OTHER: &str = "00000000-0000-4000-8000-00000000bee2";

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
                authorized,
                root: MeshRoot::generate(),
            }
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

        /// A record-free set at `seq`, as it arrives on the wire. Records would
        /// only be noise: the install gate keys on the sequence alone.
        fn set_bytes(&self, seq: u64, scope: Option<&str>) -> Vec<u8> {
            self.set_bytes_from(&self.root, seq, scope)
        }

        fn set_bytes_from(&self, root: &MeshRoot, seq: u64, scope: Option<&str>) -> Vec<u8> {
            root.sign_grant_set(GRANT_SET_PROFILE_V1, seq, NOW, scope, None, vec![])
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
    #[test]
    fn a_park_retries_the_same_bytes_and_an_installed_set_is_never_reverified() {
        let rig = Rig::new();
        let mut poller = GrantSetPoller::new(rig.plane.clone(), rig.root_pub());
        let bytes = rig.set_bytes(2, None);

        assert_eq!(
            poller.on_tick(Some(bytes.clone())),
            Some(GrantSetOutcome::Parked),
            "an unenrolled seat cannot scope-verify anything"
        );
        assert_eq!(rig.installed_seq(), None);

        rig.enroll();
        assert_eq!(
            poller.on_tick(Some(bytes.clone())),
            Some(GrantSetOutcome::Installed { seq: 2 }),
            "the SAME bytes must be judged once the seat has a name"
        );

        // Unchanged bytes never reach the gate again: re-verifying a signature
        // every tick is work for nothing, and the disposition would be
        // RollbackRefused — an alarm about the operator's own current set.
        assert_eq!(poller.on_tick(Some(bytes.clone())), None);
        assert_eq!(rig.installed_seq(), Some(2));

        // An absent/unreadable file keeps the installed set AND the memo.
        assert_eq!(poller.on_tick(None), None);
        assert_eq!(poller.on_tick(Some(bytes)), None);
        assert_eq!(rig.installed_seq(), Some(2));
    }

    /// A steadily-bad artifact is judged once, not once per tick — the log has
    /// to stay readable while the operator fixes it.
    #[test]
    fn an_undecodable_artifact_is_rejected_once_and_leaves_the_installed_set() {
        let rig = Rig::new();
        rig.enroll();
        let mut poller = GrantSetPoller::new(rig.plane.clone(), rig.root_pub());
        assert_eq!(
            poller.on_tick(Some(rig.set_bytes(1, None))),
            Some(GrantSetOutcome::Installed { seq: 1 })
        );

        let junk = b"not a grant set".to_vec();
        assert_eq!(
            poller.on_tick(Some(junk.clone())),
            Some(GrantSetOutcome::Rejected {
                reason: REJECT_REASON_DECODE
            })
        );
        assert_eq!(poller.on_tick(Some(junk)), None, "judged once");
        assert_eq!(
            rig.installed_seq(),
            Some(1),
            "a rejection never disturbs the installed set"
        );
    }

    /// Scope is what makes per-seat distribution sound: a set is root-signed
    /// but not secret, so handing this seat the higher-`seq` set composed for
    /// another one would otherwise install cleanly and read as "every grant I
    /// had was revoked".
    #[test]
    fn a_set_composed_for_another_seat_is_refused_by_name() {
        let rig = Rig::new();
        rig.enroll();
        let root_pub = rig.root_pub();
        assert_eq!(
            install_grant_set(
                &rig.plane,
                &root_pub,
                &rig.set_bytes(3, Some(SEAT)),
                GrantSetSource::File
            ),
            GrantSetOutcome::Installed { seq: 3 },
            "a set scoped to THIS seat installs"
        );
        assert_eq!(
            install_grant_set(
                &rig.plane,
                &root_pub,
                &rig.set_bytes(4, Some(OTHER)),
                GrantSetSource::File
            ),
            GrantSetOutcome::Rejected {
                reason: GrantError::ScopeMismatch.reason()
            },
        );
        assert_eq!(rig.installed_seq(), Some(3), "and 3 still stands");
    }

    /// The pinned anchor is the seat's, never the artifact's own claim — a set
    /// from a different mesh is a valid, self-consistent artifact.
    #[test]
    fn a_set_signed_by_another_root_is_refused() {
        let rig = Rig::new();
        rig.enroll();
        let stranger = MeshRoot::generate();
        let bytes = rig.set_bytes_from(&stranger, 9, None);
        assert_eq!(
            install_grant_set(&rig.plane, &rig.root_pub(), &bytes, GrantSetSource::File),
            GrantSetOutcome::Rejected {
                reason: GrantError::AuthorityMismatch.reason()
            },
        );
        assert_eq!(rig.installed_seq(), None);
    }

    /// Install-iff-STRICTLY-greater (ADR 0029 decision 4). Equal refuses too:
    /// revocation is omission, so two different sets at one sequence are two
    /// different answers to "what is authorized here", and honouring the second
    /// would undo a revocation without ever going backwards.
    #[test]
    fn the_installer_refuses_an_equal_or_lower_sequence() {
        let rig = Rig::new();
        rig.enroll();
        let root_pub = rig.root_pub();
        let install =
            |bytes: Vec<u8>| install_grant_set(&rig.plane, &root_pub, &bytes, GrantSetSource::File);
        assert_eq!(
            install(rig.set_bytes(5, None)),
            GrantSetOutcome::Installed { seq: 5 }
        );
        // Same sequence, DIFFERENT bytes (a scope claim distinguishes them):
        // not the poller's byte-identical case, a genuine fork.
        assert_eq!(
            install(rig.set_bytes(5, Some(SEAT))),
            GrantSetOutcome::RollbackRefused {
                current: 5,
                candidate: 5
            }
        );
        assert_eq!(
            install(rig.set_bytes(4, None)),
            GrantSetOutcome::RollbackRefused {
                current: 5,
                candidate: 4
            }
        );
        assert_eq!(rig.installed_seq(), Some(5));
        assert_eq!(
            install(rig.set_bytes(6, None)),
            GrantSetOutcome::Installed { seq: 6 }
        );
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
        let path = dir.path().join("grant-set.bin");
        std::fs::write(&path, rig.set_bytes(7, None)).unwrap();

        let shutdown = CancellationToken::new();
        let task = tokio::spawn(grant_set_file_task(
            rig.plane.clone(),
            rig.root_pub(),
            path,
            Duration::from_secs(3600),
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
}
