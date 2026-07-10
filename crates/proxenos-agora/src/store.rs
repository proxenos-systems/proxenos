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
//! reconciliation arm). Snapshots are keyed by authority from birth
//! (ADR 0016 ⑤) — a single pinned anchor today, so the map holds at most one
//! entry; verification always resolves against the PINNED anchor, never a
//! key carried in the artifact.
//!
//! Observability: tracing on target `agora` — `snapshot_installed`,
//! `snapshot_rejected`, `snapshot_rollback_refused`, `directory_pruned`
//! (names are parsing-stable for the recorded-run harnesses, the
//! observability-contract idiom; agora-side events are an operational
//! stream, never a seat's tamper-evident chain).

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use proxenos_mesh::coord::NodeAddr;
use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};

/// The latest installed snapshot for one authority.
struct StoredSnapshot {
    bytes: Vec<u8>,
    epoch: u64,
}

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

/// The shared coordinator state. See the module docs.
pub struct AgoraState {
    /// The pinned SEC1 anchor (the ONE authority this instance serves).
    root_pub: Vec<u8>,
    policy: VerifierPolicy,
    /// The ONE set both halves gate on.
    shared: Arc<RwLock<AuthorizedSet>>,
    /// Latest snapshot per authority (ADR 0016 ⑤ keying; ≤ 1 entry today).
    snapshots: RwLock<HashMap<Vec<u8>, StoredSnapshot>>,
    /// The advisory directory: self-published entries, stored VERBATIM,
    /// pruned to members on every epoch advance. Never authorization.
    directory: RwLock<HashMap<[u8; 32], NodeAddr>>,
    /// Install push signal (the coordinator half notifies live members).
    epoch_tx: tokio::sync::watch::Sender<u64>,
}

impl AgoraState {
    /// New state around the process-wide shared set (empty, epoch 0 — the
    /// deny-all boot posture until [`install`](Self::install) feeds it).
    pub fn new(
        root_pub: Vec<u8>,
        policy: VerifierPolicy,
        shared: Arc<RwLock<AuthorizedSet>>,
    ) -> Self {
        let (epoch_tx, _) = tokio::sync::watch::channel(0);
        Self {
            root_pub,
            policy,
            shared,
            snapshots: RwLock::new(HashMap::new()),
            directory: RwLock::new(HashMap::new()),
            epoch_tx,
        }
    }

    /// The pinned authority (SEC1 bytes) this instance serves.
    pub fn authority(&self) -> &[u8] {
        &self.root_pub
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
        self.shared.read().map(|s| s.contains(id)).unwrap_or(false)
    }

    /// Subscribe to install pushes (the coordinator half's notify feed).
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.epoch_tx.subscribe()
    }

    /// THE install gate: decode + verify against the pinned anchor +
    /// install-iff-greater + directory prune + push signal. Every intake
    /// channel routes here; hygiene, not trust — consumers re-verify (H9).
    pub fn install(&self, bytes: &[u8], source: IngestSource) -> InstallOutcome {
        let candidate = match crate::boot::verify_snapshot_bytes(&self.root_pub, bytes, self.policy)
        {
            Ok(c) => c,
            Err(e) => {
                let reason = e.to_string();
                tracing::warn!(target: "agora", source = %source, reason = %reason, "snapshot_rejected");
                return InstallOutcome::Invalid { reason };
            }
        };

        // Byte-identical to the stored snapshot: idempotent, silent.
        {
            let snapshots = self
                .snapshots
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(stored) = snapshots.get(&self.root_pub)
                && stored.bytes == bytes
            {
                return InstallOutcome::AlreadyCurrent {
                    epoch: stored.epoch,
                };
            }
        }

        let (epoch, members, removed) = {
            let mut cur = self.shared.write().unwrap_or_else(PoisonError::into_inner);
            if candidate.epoch() <= cur.epoch() {
                let (current, cand) = (cur.epoch(), candidate.epoch());
                drop(cur);
                tracing::warn!(
                    target: "agora",
                    source = %source,
                    current,
                    candidate = cand,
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

        self.snapshots
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                self.root_pub.clone(),
                StoredSnapshot {
                    bytes: bytes.to_vec(),
                    epoch,
                },
            );

        // Prune the advisory directory to current members.
        let pruned: usize = {
            let mut dir = self
                .directory
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let before = dir.len();
            let set = self.shared.read().unwrap_or_else(PoisonError::into_inner);
            dir.retain(|id, _| set.contains(id));
            before - dir.len()
        };
        if pruned > 0 {
            tracing::info!(target: "agora", pruned, epoch, "directory_pruned");
        }

        tracing::info!(target: "agora", source = %source, epoch, members, "snapshot_installed");
        // Push signal — receivers (live coord connections) fetch on the SAME
        // path they poll on; push is a latency optimization, never the only
        // path.
        let _ = self.epoch_tx.send(epoch);
        InstallOutcome::Installed {
            epoch,
            members,
            removed,
        }
    }

    /// Serve a fetch claim: strictly newer → the snapshot bytes; current →
    /// not-newer; client ahead → the reconciliation arm (send-me-yours).
    pub fn fetch(&self, authority_claim: &[u8], installed_epoch: u64) -> FetchOutcome {
        if authority_claim != self.root_pub.as_slice() {
            return FetchOutcome::Refused {
                reason: "unknown authority".to_string(),
            };
        }
        let snapshots = self
            .snapshots
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let stored_epoch = snapshots.get(&self.root_pub).map_or(0, |s| s.epoch);
        match installed_epoch.cmp(&stored_epoch) {
            std::cmp::Ordering::Less => FetchOutcome::Newer {
                snapshot: snapshots
                    .get(&self.root_pub)
                    .map(|s| s.bytes.clone())
                    .unwrap_or_default(),
            },
            std::cmp::Ordering::Equal => FetchOutcome::NotNewer,
            // The client is ahead — every member is a re-feeder (the ZDR
            // stale-restart recovery: ~one poll interval to current).
            std::cmp::Ordering::Greater => FetchOutcome::SendMeYours,
        }
    }

    /// Upsert a member's self-published directory entry (about-self
    /// enforced against the AUTHENTICATED peer; stored verbatim).
    pub fn directory_publish(&self, peer: [u8; 32], entry: NodeAddr) -> Result<(), String> {
        if entry.endpoint_id.as_slice() != peer.as_slice() {
            return Err("not about-self: entry endpoint_id must equal the publishing peer".into());
        }
        // Admission already proved membership; re-check so an entry can't
        // land in the sweep window between revocation and teardown.
        let member = self
            .shared
            .read()
            .map(|s| s.contains(&peer))
            .unwrap_or(false);
        if !member {
            return Err("not a current member".into());
        }
        self.directory
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(peer, entry);
        Ok(())
    }

    /// The advisory directory listing (current members' entries).
    pub fn directory_list(&self) -> Vec<NodeAddr> {
        self.directory
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }
}

/// Outcome of a fetch claim against the store.
#[derive(Debug)]
pub enum FetchOutcome {
    /// The store holds a strictly newer snapshot.
    Newer {
        /// The encoded `SignedSnapshot`.
        snapshot: Vec<u8>,
    },
    /// The claim is current.
    NotNewer,
    /// The client is ahead — the reconciliation arm.
    SendMeYours,
    /// Unknown authority (or a future refusal class).
    Refused {
        /// Operational text.
        reason: String,
    },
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
            not_after_unix: u64::MAX,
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
        root.sign_snapshot(epoch, &certs, revoked).encode_to_vec()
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
        let members = [(idv[0], "dev-a")];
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
        let members = [(a, "dev-a"), (b, "dev-b")];
        let state = state_for(&root);

        let snap2 = snapshot_bytes(&root, 2, &members, &[]);
        assert!(matches!(
            state.install(&snap2, IngestSource::Boot),
            InstallOutcome::Installed { epoch: 2, .. }
        ));

        // Lower epoch → rollback refused, set kept.
        let snap1 = snapshot_bytes(&root, 1, &members, &["dev-b"]);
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
        let snap2_revoking = snapshot_bytes(&root, 2, &members, &["dev-b"]);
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
        let snap3 = snapshot_bytes(&root, 3, &members, &["dev-b"]);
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

    #[test]
    fn fetch_arms_and_the_unknown_authority_refusal() {
        let root = MeshRoot::generate();
        let idv = ids(1);
        let members = [(idv[0], "dev-a")];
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
        let members = [(a, "dev-a"), (b, "dev-b")];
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
            &snapshot_bytes(&root, 2, &members, &["dev-b"]),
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
        let members = [(idv[0], "dev-a")];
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
