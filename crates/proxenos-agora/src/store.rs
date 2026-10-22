// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The RAM-only membership store + the ONE install gate (byzantion/2.1).
//!
//! Every intake channel routes through [`AgoraState::install`] — the boot
//! file (startup + SIGHUP), any-member publish, and fetch-reconciliation
//! pulls — and both serving halves consume its output: the relay gate and
//! the coordinator half's admission share the ONE
//! `Arc<RwLock<AuthorizedSet>>`, and the served snapshot is whatever this
//! gate last installed. Lockstep by construction (ratified fork 1).
//!
//! **Freshness rides the coordination channels, never file polling.** The
//! boot file is a SIGHUP-only intake (the deployment channel — read-only to
//! the service); steady-state freshness is THIS half's job: publish,
//! push-notify, member polls, and bidirectional reconciliation bound the
//! update window to ~one poll interval (the stated ZDR freshness
//! limitation). There is deliberately no periodic file re-read.
//!
//! **Zero-Data-Retention**: nothing here has a persistence API. The store is
//! process RAM; restart ⇒ deny-all until the deploy channel re-feeds it,
//! then current within ~one poll interval of the first member contact (the
//! reconciliation arm). Verification always resolves against the PINNED
//! anchor, never a key carried in the artifact. (The per-authority
//! snapshots map — ADR 0016 ⑤ keying, ≤ 1 entry — collapsed into the shared
//! single installed slot at byzantion/5.4, the recorded ADR 0020
//! simplification; fetch still byte-checks the authority claim, and the map
//! returns when a second authority is real.)
//!
//! Since byzantion/5.4 (ADR 0020) the serving state and its methods live in
//! `proxenos_mesh::coord_server` — ONE implementation for both personas.
//! [`AgoraState`] composes a [`CoordServerState`] and keeps only what is
//! agora's: the standalone install gate (this file) and the relay half's
//! shared set. Fetch/directory/notify delegate.
//!
//! Observability: tracing on target `agora` — `snapshot_installed`,
//! `snapshot_rejected`, `snapshot_rollback_refused`, `directory_pruned`
//! (names are parsing-stable for the recorded-run harnesses, the
//! observability-contract idiom; agora-side events are an operational
//! stream, never a seat's tamper-evident chain).

use std::sync::{Arc, Mutex, PoisonError, RwLock};

use proxenos_ipc::MeshId;
use proxenos_mesh::coord::NodeAddr;
use proxenos_mesh::coord_server::{
    CoordInstallSink, CoordServerState, InstallDisposition, InstalledSnapshot,
};
use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};

pub use proxenos_mesh::coord_server::FetchOutcome;

/// Where install bytes came from — log attribution only (the daemon-side
/// audit discriminants are the seat's concern, not agora's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestSource {
    /// The read-only deployment boot file (startup or SIGHUP).
    Boot,
    /// A member's `publish` over `proxenos/coord/1` (including the client's
    /// answer to the `send-me-yours` reconciliation arm).
    Publish,
}

impl std::fmt::Display for IngestSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Boot => write!(f, "boot"),
            Self::Publish => write!(f, "publish"),
        }
    }
}

/// Outcome of one pass through the install gate.
#[derive(Debug)]
pub enum InstallOutcome {
    /// Verified and installed; both halves now gate on the new set.
    Installed {
        /// The new epoch.
        epoch: u64,
        /// Members in the new set.
        members: usize,
        /// Peers that left the set (old ∖ new) — the sweeps' kill list and
        /// the once-per-peer-per-epoch removal record.
        removed: Vec<[u8; 32]>,
    },
    /// Byte-identical to the installed snapshot — an idempotent no-op (a
    /// re-publish of current state is not an error and not a rollback).
    AlreadyCurrent {
        /// The (unchanged) installed epoch.
        epoch: u64,
    },
    /// Equal-or-lower epoch refused (install-iff-greater, byzantion/1.2) —
    /// the untrusted channel cannot replay stale state to un-revoke.
    RollbackRefused {
        /// The installed epoch.
        current: u64,
        /// The refused candidate's epoch.
        candidate: u64,
    },
    /// Decode/verification failure — the installed set is kept (fail
    /// closed; installing empty on tamper would be a DoS lever).
    Invalid {
        /// What failed (operational text).
        reason: String,
    },
}

/// The standalone persona's state: the install gate + the composed serving
/// state. See the module docs.
pub struct AgoraState {
    policy: VerifierPolicy,
    /// The ONE set both halves gate on.
    shared: Arc<RwLock<AuthorizedSet>>,
    /// The single installed/served slot (shared with `coord`; written only
    /// by [`install`](Self::install)).
    installed: Arc<RwLock<InstalledSnapshot>>,
    /// The composed serving state (byzantion/5.4) — fetch, the advisory
    /// directory, and the notify watch live there.
    coord: Arc<CoordServerState>,
    /// Serializes the install DECISION together with its two COMMITS
    /// (byzantion/10.4a).
    ///
    /// Membership (`shared`) and the served bytes (`installed`) are separate
    /// locks, and they were written in separate critical sections. Two
    /// concurrent publishes of epochs N and N+1 could therefore commit
    /// membership in order and served bytes in the opposite order, leaving
    /// admission gating on one epoch while `Fetch` served the other — and
    /// `installed.epoch` moving BACKWARDS, which is exactly what
    /// install-iff-greater exists to make impossible. Concurrency here is not
    /// hypothetical: inbound `Publish` runs per connection, and a fresh
    /// ceremony has several seats publishing the new epoch at once.
    ///
    /// Held across the already-current check, both commits, and the
    /// `on_installed` hook, so the push a receiver sees never precedes the
    /// state it announces. Verification stays OUTSIDE it — it is pure, it is
    /// the expensive part, and holding a lock across it would serialize
    /// signature checks for no benefit.
    install: Mutex<()>,
}

impl AgoraState {
    /// New state around the process-wide shared set (empty, epoch 0 — the
    /// deny-all boot posture until [`install`](Self::install) feeds it).
    pub fn new(
        root_pub: Vec<u8>,
        policy: VerifierPolicy,
        shared: Arc<RwLock<AuthorizedSet>>,
    ) -> Self {
        let installed = Arc::new(RwLock::new(InstalledSnapshot::default()));
        let coord = Arc::new(CoordServerState::new(
            root_pub,
            shared.clone(),
            installed.clone(),
        ));
        Self {
            policy,
            shared,
            installed,
            coord,
            install: Mutex::new(()),
        }
    }

    /// The composed serving state — the accept loop hands it to the shared
    /// `serve_conn` (byzantion/5.4).
    pub fn coord_state(&self) -> Arc<CoordServerState> {
        self.coord.clone()
    }

    /// The pinned authority (SEC1 bytes) this instance serves.
    pub fn authority(&self) -> &[u8] {
        self.coord.authority()
    }

    /// The installed epoch (0 = deny-all boot state).
    pub fn epoch(&self) -> u64 {
        self.shared
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch()
    }

    /// Whether `id` is in the installed set (the sweeps' membership probe).
    /// Fail closed on a poisoned lock, like every other consumer of the
    /// shared set.
    pub fn is_member(&self, id: &[u8; 32]) -> bool {
        self.coord.is_member(id)
    }

    /// Whether the installed membership set is empty — the input to a hosted
    /// slot's warming predicate (byzantion/10.2). A poisoned lock reports
    /// NON-empty so a corrupt slot never enters the relaxed warming admission
    /// (fail closed, matching [`is_member`](Self::is_member)). Note emptiness
    /// is NOT `epoch == 0`: a Production-policy install over a software-custody
    /// snapshot yields `epoch > 0` with an empty set.
    pub fn membership_is_empty(&self) -> bool {
        self.shared.read().map(|s| s.is_empty()).unwrap_or(false)
    }

    /// Subscribe to install pushes (the coordinator half's notify feed).
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.coord.subscribe()
    }

    /// THE install gate: decode + verify against the pinned anchor +
    /// install-iff-greater + the `on_installed` directory-prune/push hook.
    /// Every intake channel routes here; hygiene, not trust — consumers
    /// re-verify (H9).
    pub fn install(&self, bytes: &[u8], source: IngestSource) -> InstallOutcome {
        self.install_floored(bytes, source, 0)
    }

    /// [`install`](Self::install) under an external epoch floor (byzantion/10.2
    /// hardening H3). Two SEPARATE rules decide: a candidate strictly BELOW
    /// `floor` is a replay and is refused, and — independently — a candidate
    /// not strictly greater than the INSTALLED epoch is the ordinary
    /// install-iff-greater refusal. So a hosted slot recreated after a prune
    /// refuses a revoked ex-member's retained stale (self-including) snapshot,
    /// which necessarily predates the epoch that revoked them, while the
    /// mesh's own live epoch — equal to the floor, strictly greater than the
    /// fresh slot's 0 — still refills it. Floor 0 (every single-mesh caller,
    /// via `install`) is behavior-identical to the pre-floor gate.
    pub fn install_floored(
        &self,
        bytes: &[u8],
        source: IngestSource,
        floor: u64,
    ) -> InstallOutcome {
        self.install_gated(bytes, source, floor, None)
    }

    /// [`install_floored`](Self::install_floored) plus hardening H3's
    /// self-inclusion clause (byzantion/10.5.0).
    ///
    /// `require_self_included` names the AUTHENTICATED publisher. When it is
    /// `Some` AND the installed membership is currently EMPTY, the verified
    /// candidate must contain that peer or the install is refused. Filling an
    /// empty slot is the one moment a non-member can reach this gate at all: a
    /// hosted slot with empty membership is WARMING, so it binds any
    /// voucher-holder, and the epoch floor only bounds the replay within one
    /// process lifetime — after a relay restart the floors reset and an old
    /// validly-signed snapshot installs. Filling the slot then ends warming,
    /// stranding every member the stale snapshot omits.
    ///
    /// Scoped to the empty case on purpose: once membership is non-empty the
    /// slot no longer warms, so the router's own `is_member` bind check has
    /// already established the publisher is a member, and a member publishing
    /// a snapshot that removes THEMSELVES is legitimate (a seat retiring).
    ///
    /// The refusal reuses `Invalid` rather than adding a variant:
    /// [`InstallDisposition`]
    /// is the publish response's vocabulary, and this phase adds no wire
    /// surface. The snapshot is genuinely valid — it is the PUBLISHER that is
    /// unauthorized — so the reason string says so and stays greppable.
    pub fn install_gated(
        &self,
        bytes: &[u8],
        source: IngestSource,
        floor: u64,
        require_self_included: Option<[u8; 32]>,
    ) -> InstallOutcome {
        let candidate = match crate::boot::verify_snapshot_bytes(
            self.coord.authority(),
            bytes,
            self.policy,
        ) {
            Ok(c) => c,
            Err(e) => {
                let reason = e.to_string();
                tracing::warn!(target: "agora", source = %source, reason = %reason, "snapshot_rejected");
                return InstallOutcome::Invalid { reason };
            }
        };

        // Everything from here to the push is ONE install (byzantion/10.4a):
        // the decision and both commits, so concurrent publishes cannot
        // interleave their writes. See the field's docs.

        // Everything from here to the push is ONE install (byzantion/10.4a):
        // the decision and both commits, so concurrent publishes cannot
        // interleave their writes. See the field's docs. Taken BEFORE the
        // self-inclusion check so "is membership empty" and "install" are one
        // decision — otherwise two racing strangers could both observe an
        // empty slot.
        let _install = self.install.lock().unwrap_or_else(PoisonError::into_inner);

        // H3's self-inclusion clause (byzantion/10.5.0) — only while the slot
        // is empty; see the method docs.
        if let Some(peer) = require_self_included {
            let empty = self
                .shared
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty();
            if empty && !candidate.contains(&peer) {
                let reason =
                    "publisher not included in the snapshot filling an empty set".to_string();
                // No `peer`: an endpoint id at `warn` reaches the journal under
                // the default filter (future/0188).
                tracing::warn!(
                    target: "agora",
                    source = %source,
                    epoch = candidate.epoch(),
                    "snapshot_rejected"
                );
                return InstallOutcome::Invalid { reason };
            }
        }

        // Byte-identical to the installed snapshot: idempotent, silent.
        {
            let installed = self
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            if installed.bytes.as_deref() == Some(bytes) {
                return InstallOutcome::AlreadyCurrent {
                    epoch: installed.epoch,
                };
            }
        }

        let (epoch, members, removed) = {
            let mut cur = self.shared.write().unwrap_or_else(PoisonError::into_inner);
            let installed = cur.epoch();
            // Two rules, deliberately separate. A candidate strictly BELOW
            // anything ever installed for this root is a replay (H3); a
            // candidate not strictly newer than what IS installed is the
            // ordinary install-iff-greater refusal. Folding them into one `<=`
            // against `max(installed, floor)` permanently locks a returning
            // mesh out of a slot recreated after a prune: there the installed
            // epoch is 0 while the floor is the mesh's own live epoch, so its
            // CURRENT snapshot refuses itself and nothing can ever fill the
            // slot again. H3's threat is a revoked ex-member's retained
            // snapshot, necessarily at an epoch strictly below the one that
            // revoked them — `<` defeats it, and the `<=` bought only the
            // honest refill's permanent denial.
            if candidate.epoch() < floor || candidate.epoch() <= installed {
                let cand = candidate.epoch();
                // Honest in the refusal: report the effective bar the
                // candidate failed, so a recreated slot names the remembered
                // floor rather than its own 0. `installed`/`floor` ride the
                // tracing line so the operator can tell the two rules apart.
                let current = installed.max(floor);
                drop(cur);
                tracing::warn!(
                    target: "agora",
                    source = %source,
                    current,
                    candidate = cand,
                    installed,
                    floor,
                    "snapshot_rollback_refused"
                );
                return InstallOutcome::RollbackRefused {
                    current,
                    candidate: cand,
                };
            }
            let removed: Vec<[u8; 32]> = cur
                .member_ids()
                .filter(|id| !candidate.contains(id))
                .copied()
                .collect();
            *cur = candidate;
            (cur.epoch(), cur.len(), removed)
        };

        {
            let mut installed = self
                .installed
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            installed.bytes = Some(bytes.to_vec());
            installed.epoch = epoch;
        }

        tracing::info!(target: "agora", source = %source, epoch, members, "snapshot_installed");
        // The shared post-install hook: prune the advisory directory to
        // current members, then push — receivers (live coord connections)
        // fetch on the SAME path they poll on; push is a latency
        // optimization, never the only path.
        self.coord.on_installed(epoch);
        InstallOutcome::Installed {
            epoch,
            members,
            removed,
        }
    }

    /// Serve a fetch claim (delegates to the shared serving state).
    pub fn fetch(&self, authority_claim: &[u8], installed_epoch: u64) -> FetchOutcome {
        self.coord.fetch(authority_claim, installed_epoch)
    }

    /// Upsert a member's self-published directory entry (delegates —
    /// about-self + membership re-check live in the shared serving state).
    pub fn directory_publish(&self, peer: [u8; 32], entry: NodeAddr) -> Result<(), String> {
        self.coord.directory_publish(peer, entry)
    }

    /// The advisory directory listing (current members' entries).
    pub fn directory_list(&self) -> Vec<NodeAddr> {
        self.coord.directory_list()
    }
}

/// The standalone persona's install sink (byzantion/5.4 — the second of
/// EXACTLY two [`CoordInstallSink`] implementations, ADR 0020): an inbound
/// coord `Publish` routes through [`AgoraState::install`], the same gate
/// the boot file and SIGHUP feed.
#[async_trait::async_trait]
impl CoordInstallSink for AgoraState {
    async fn publish(&self, _peer: MeshId, bytes: Vec<u8>) -> InstallDisposition {
        // Unused, like proxd's sink and for the same reason: the single-mesh
        // `serve_conn` admits only members, and a single-mesh relay with an
        // empty set admits nobody at all — there is no warming window here, so
        // no empty slot for a stranger to fill (H3 is a hosted-path clause).
        match self.install(&bytes, IngestSource::Publish) {
            InstallOutcome::Installed { epoch, .. } => InstallDisposition::Installed { epoch },
            InstallOutcome::AlreadyCurrent { epoch } => {
                InstallDisposition::AlreadyCurrent { epoch }
            }
            InstallOutcome::RollbackRefused { current, candidate } => {
                InstallDisposition::RollbackRefused { current, candidate }
            }
            InstallOutcome::Invalid { reason } => InstallDisposition::Invalid { reason },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use proxenos_mesh_cert::{CertPayload, MeshRoot};

    fn payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: crate::boot::now_unix() + 30 * 86_400,
            format_version: 0, // stamped by mint
            capability_pubkey: vec![],
            transport_key_kind: 0, // stamped by mint
            not_before_unix: 0,
            key_provenance: 0,       // stamped by mint
            issuer_key_sec1: vec![], // stamped by mint
        }
    }

    fn snapshot_bytes(
        root: &MeshRoot,
        epoch: u64,
        members: &[([u8; 32], &str)],
        revoked: &[&str],
    ) -> Vec<u8> {
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| root.mint(payload(*id, dev)).unwrap())
            .collect();
        root.sign_snapshot(epoch, &certs, revoked)
            .expect("sign snapshot")
            .encode_to_vec()
    }

    fn state_for(root: &MeshRoot) -> AgoraState {
        AgoraState::new(
            root.root_public_sec1(),
            VerifierPolicy::AllowDevSoftware,
            Arc::new(RwLock::new(AuthorizedSet::default())),
        )
    }

    fn ids(n: usize) -> Vec<[u8; 32]> {
        (0..n).map(|i| [i as u8 + 1; 32]).collect()
    }

    #[test]
    fn install_matrix_verify_failures_keep_the_installed_set() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "00000000-0000-4000-8000-0000000000da")];
        let state = state_for(&root);
        let good = snapshot_bytes(&root, 1, &members, &[]);
        assert!(matches!(
            state.install(&good, IngestSource::Boot),
            InstallOutcome::Installed {
                epoch: 1,
                members: 1,
                ..
            }
        ));

        // Outer tamper: flipped byte → Invalid, set kept.
        let mut tampered = snapshot_bytes(&root, 2, &members, &[]);
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(matches!(
            state.install(&tampered, IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(state.epoch(), 1);
        assert!(state.is_member(&idv[0]));

        // Foreign authority: signed by another root → Invalid, set kept.
        let other = MeshRoot::generate();
        let foreign = snapshot_bytes(&other, 2, &members, &[]);
        assert!(matches!(
            state.install(&foreign, IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(state.epoch(), 1);

        // Undecodable garbage → Invalid, set kept.
        assert!(matches!(
            state.install(b"not a snapshot", IngestSource::Publish),
            InstallOutcome::Invalid { .. }
        ));
        assert_eq!(state.epoch(), 1);
    }

    #[test]
    fn install_iff_greater_and_the_removal_diff() {
        let root = MeshRoot::generate();
        let idv = ids(2);
        let (a, b) = (idv[0], idv[1]);
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let state = state_for(&root);

        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        assert!(matches!(
            state.install(&snap2, IngestSource::Boot),
            InstallOutcome::Installed { epoch: 2, .. }
        ));

        // Lower epoch → rollback refused, set kept.
        let snap1 = snapshot_bytes(
            &root,
            1,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
        assert!(matches!(
            state.install(&snap1, IngestSource::Publish),
            InstallOutcome::RollbackRefused {
                current: 2,
                candidate: 1
            }
        ));
        assert!(state.is_member(&b), "rollback cannot un-admit or revoke");

        // Equal epoch, DIFFERENT bytes → refused (publishing a change
        // requires a new epoch).
        let snap2_revoking = snapshot_bytes(
            &root,
            2,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
        assert!(matches!(
            state.install(&snap2_revoking, IngestSource::Publish),
            InstallOutcome::RollbackRefused {
                current: 2,
                candidate: 2
            }
        ));

        // Byte-identical re-publish → idempotent, not an error.
        assert!(matches!(
            state.install(&snap2, IngestSource::Publish),
            InstallOutcome::AlreadyCurrent { epoch: 2 }
        ));

        // Greater epoch revoking b → installed, removal diff names exactly b.
        let snap3 = snapshot_bytes(
            &root,
            3,
            &members,
            &["00000000-0000-4000-8000-0000000000db"],
        );
        match state.install(&snap3, IngestSource::Publish) {
            InstallOutcome::Installed {
                epoch,
                members,
                removed,
            } => {
                assert_eq!(epoch, 3);
                assert_eq!(members, 1);
                assert_eq!(removed, vec![b]);
            }
            other => panic!("expected install, got {other:?}"),
        }
        assert!(!state.is_member(&b));
    }

    /// byzantion/10.4a: membership and served bytes are ONE install. Two
    /// publishes racing — a fresh ceremony has several seats publishing the new
    /// epoch at once — must never leave admission gating on one epoch while
    /// `Fetch` serves another, and the served epoch must never move backwards.
    #[test]
    fn concurrent_installs_keep_membership_and_served_bytes_in_lockstep() {
        use std::sync::Barrier;

        // Shape chosen by measurement against the unserialized version, since
        // the commit region is a few instructions and verification — the
        // expensive part — runs BEFORE it, so racers largely desynchronize
        // before they reach the locks. Caught it: 2 racers × 64 rounds ≈ 1 run
        // in 5; 8 × 256 → 15/20; 8 × 1024 → 19/20 (≈1.3 s). MORE racers made
        // it worse (32 × 64 → 7/20): past the core count they queue instead of
        // overlapping, so rounds are the lever, not width.
        //
        // So this is an exact guard on the invariant — it cannot false-fail
        // against correct code — and a PROBABILISTIC reproducer of the race
        // itself. Sized for the former; the latter is why it is worth its
        // second of runtime.
        const ROUNDS: usize = 1024;
        const EPOCHS: u64 = 8;
        let root = MeshRoot::generate();
        let idv = ids(2);
        let members = [
            (idv[0], "00000000-0000-4000-8000-0000000000da"),
            (idv[1], "00000000-0000-4000-8000-0000000000db"),
        ];
        let authority = root.root_public_sec1();
        let snaps: Vec<Vec<u8>> = (2..2 + EPOCHS)
            .map(|epoch| snapshot_bytes(&root, epoch, &members, &[]))
            .collect();
        let top = 2 + EPOCHS - 1;
        let top_snap = snaps.last().expect("snapshots").clone();

        for round in 0..ROUNDS {
            let state = Arc::new(state_for(&root));
            let barrier = Arc::new(Barrier::new(snaps.len()));
            std::thread::scope(|scope| {
                for snap in &snaps {
                    let (state, barrier) = (Arc::clone(&state), Arc::clone(&barrier));
                    scope.spawn(move || {
                        barrier.wait();
                        state.install(snap, IngestSource::Publish);
                    });
                }
            });

            // The highest epoch can never be refused by install-iff-greater,
            // so it always wins — whatever order the racers landed in.
            assert_eq!(state.epoch(), top, "round {round}: install-iff-greater");
            // ...and what we SERVE is the epoch we admit on. With the commits
            // in separate critical sections a lower epoch's bytes could land
            // last, serving stale membership while gating on the newest.
            match state.fetch(&authority, 0) {
                FetchOutcome::Newer { snapshot } => assert_eq!(
                    snapshot, top_snap,
                    "round {round}: served bytes must match the installed epoch"
                ),
                other => panic!("round {round}: expected newer, got {other:?}"),
            }
        }
    }

    #[test]
    fn fetch_arms_and_the_unknown_authority_refusal() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "00000000-0000-4000-8000-0000000000da")];
        let state = state_for(&root);
        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        state.install(&snap2, IngestSource::Boot);

        let authority = root.root_public_sec1();
        // Behind → the stored bytes come back verbatim.
        match state.fetch(&authority, 1) {
            FetchOutcome::Newer { snapshot } => assert_eq!(snapshot, snap2),
            other => panic!("expected newer, got {other:?}"),
        }
        // Current → not-newer. Deny-all boot (0) → newer.
        assert!(matches!(state.fetch(&authority, 2), FetchOutcome::NotNewer));
        assert!(matches!(
            state.fetch(&authority, 0),
            FetchOutcome::Newer { .. }
        ));
        // Ahead → the reconciliation arm.
        assert!(matches!(
            state.fetch(&authority, 3),
            FetchOutcome::SendMeYours
        ));
        // Unknown authority → refused (a claim the pinned anchor can't
        // resolve is never served, never guessed).
        assert!(matches!(
            state.fetch(b"someone else", 1),
            FetchOutcome::Refused { .. }
        ));
    }

    #[test]
    fn directory_about_self_membership_and_prune() {
        let root = MeshRoot::generate();
        let idv = ids(3);
        let (a, b, stranger) = (idv[0], idv[1], idv[2]);
        let members = [
            (a, "00000000-0000-4000-8000-0000000000da"),
            (b, "00000000-0000-4000-8000-0000000000db"),
        ];
        let state = state_for(&root);
        state.install(&snapshot_bytes(&root, 1, &members, &[]), IngestSource::Boot);

        let entry = |id: [u8; 32]| NodeAddr {
            endpoint_id: id.to_vec(),
            services: vec!["presence".into()],
            relay_url: None,
            published_at_unix: 1_800_000_000,
        };

        // About-self holds: a may publish a's entry, not b's.
        state.directory_publish(a, entry(a)).unwrap();
        let err = state.directory_publish(a, entry(b)).unwrap_err();
        assert!(err.contains("about-self"));

        // A non-member peer (revoked between admit and sweep) is refused.
        let err = state
            .directory_publish(stranger, entry(stranger))
            .unwrap_err();
        assert!(err.contains("member"));

        state.directory_publish(b, entry(b)).unwrap();
        assert_eq!(state.directory_list().len(), 2);

        // Epoch advance revoking b prunes b's entry.
        state.install(
            &snapshot_bytes(
                &root,
                2,
                &members,
                &["00000000-0000-4000-8000-0000000000db"],
            ),
            IngestSource::Publish,
        );
        let listing = state.directory_list();
        assert_eq!(listing.len(), 1);
        assert_eq!(listing[0].endpoint_id, a.to_vec());
    }

    #[test]
    fn install_pushes_the_epoch_to_subscribers() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "00000000-0000-4000-8000-0000000000da")];
        let state = state_for(&root);
        let mut rx = state.subscribe();
        assert_eq!(*rx.borrow_and_update(), 0);

        state.install(&snapshot_bytes(&root, 1, &members, &[]), IngestSource::Boot);
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 1);

        // A refused install pushes nothing.
        state.install(
            &snapshot_bytes(&root, 1, &members, &[]),
            IngestSource::Publish,
        );
        assert!(!rx.has_changed().unwrap());
    }
}
