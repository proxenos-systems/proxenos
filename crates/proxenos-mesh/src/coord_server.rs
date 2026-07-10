// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The coordinator SERVING half (byzantion/5.4, ADR 0020) — ONE
//! implementation composed by BOTH personas: the standalone
//! `proxenos-agora` binary (its historical home) and the daemon supervisor
//! (IFF `serve_coordinator` — the embedded coordinator). It serves
//! `proxenos/coord/1`: membership fetch with bidirectional epoch
//! reconciliation, any-member publish, push-notify on install, and the
//! advisory NodeAddr directory.
//!
//! **ONE state, ONE gate.** [`CoordServerState`] is a projection over the
//! host persona's OWN trust state — the shared `AuthorizedSet` (the same
//! object admission and the sweeps read) and the shared
//! [`InstalledSnapshot`] slot (the served bytes ARE the installed bytes; a
//! divergence between what a persona trusts and what it serves is
//! unrepresentable). Inbound `Publish` routes through the persona's own
//! install gate via the two-implementation [`CoordInstallSink`] seam
//! (embedded: the supervisor loop; standalone: `AgoraState`) — this module
//! never installs anything itself.
//!
//! **The ZDR posture (ADR 0020, normative).** Served traffic (fetch,
//! dirpublish, dirquery, notify) is NEVER audited and emits ZERO
//! `MeshEvent`s — the events channel is structurally unreachable from this
//! module, and the crate takes no `proxenos-store`/`proxenos-audit` edge
//! (CI-pinned). Serving observability is tracing on target `agora`
//! (parsing-stable names, both personas). Received directory state is
//! process RAM; nothing here has a persistence API.
//!
//! Trust: the only trust-bearing artifact is the `SignedSnapshot` BYTES
//! inside fetch/publish frames, self-authenticating under each consumer's
//! own pinned root + policy (H9 — the sink's verify-on-ingest is hygiene).

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use proxenos_ipc::{MeshConn, MeshId};
use proxenos_mesh_cert::AuthorizedSet;
use tokio_util::sync::CancellationToken;

use crate::coord::{
    CoordRequest, CoordResponse, DirectoryAck, DirectoryListing, DirectoryRefused, FetchNewer,
    FetchNotNewer, FetchRefused, FetchSendMeYours, NodeAddr, Notify, PublishInstalled,
    PublishRefused, coord_request, coord_response, read_frame, write_frame,
};
use crate::supervisor::hex;
use crate::{CLOSE_REVOKED, CLOSE_SHUTDOWN};

/// The latest successfully-installed snapshot — the persona's single served
/// slot AND the coordinator clients' reconciliation source (fetch claims +
/// the `send-me-yours` answer; every member is a re-feeder — the ZDR
/// stale-coordinator recovery). Bytes are the verified artifact exactly as
/// installed; written ONLY by the persona's install gate.
#[derive(Default)]
pub struct InstalledSnapshot {
    /// The installed artifact, byte-exact (`None` until the first install —
    /// the deny-all boot posture).
    pub bytes: Option<Vec<u8>>,
    /// The installed epoch (0 = nothing installed).
    pub epoch: u64,
}

/// Outcome of a fetch claim against the served slot.
#[derive(Debug)]
pub enum FetchOutcome {
    /// The slot holds a strictly newer snapshot.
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

/// What the persona's install gate decided about one inbound candidate —
/// the shared disposition vocabulary the install-gate parity suite pins
/// across both personas (equivalent classifications for the same sequence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallDisposition {
    /// Verified and installed; the persona now gates on the new set.
    Installed {
        /// The new epoch.
        epoch: u64,
    },
    /// Byte-identical to the installed snapshot — an idempotent no-op
    /// (emits nothing: no event, no log — the ZDR re-publish arm).
    AlreadyCurrent {
        /// The (unchanged) installed epoch.
        epoch: u64,
    },
    /// Equal-or-lower epoch refused (install-iff-greater, byzantion/1.2).
    RollbackRefused {
        /// The installed epoch.
        current: u64,
        /// The refused candidate's epoch.
        candidate: u64,
    },
    /// Decode/verification failure — the installed set is kept (fail
    /// closed).
    Invalid {
        /// What failed (operational text).
        reason: String,
    },
}

impl InstallDisposition {
    /// Whether the candidate installed (the sweep-now signal).
    pub fn installed(&self) -> bool {
        matches!(self, Self::Installed { .. })
    }
}

/// The install seam between the shared serving loop and the persona's ONE
/// gate — EXACTLY two implementations exist (ADR 0020): the supervisor loop
/// (embedded — `Event::InboundPublish` → `try_install` →
/// `SnapshotSource::Publish` → immediate sweep) and `AgoraState`
/// (standalone). Deliberately NOT an injection parameter on the supervisor:
/// the embedded sink is constructed inside the supervisor from its own
/// channel — no seam exists through which the daemon could hand the serving
/// path a store or audit handle.
#[async_trait::async_trait]
pub trait CoordInstallSink: Send + Sync {
    /// Route one inbound `Publish` through the persona's install gate and
    /// report the disposition the response frame carries.
    async fn publish(&self, bytes: Vec<u8>) -> InstallDisposition;
}

/// The serving state — a projection over the host persona's own trust
/// state, plus the two pieces only the serving role needs: the
/// full-fidelity directory (the supervisor's lossy consumer projection is a
/// different view for a different job and STAYS separate) and the epoch
/// watch for push-notify.
pub struct CoordServerState {
    /// The pinned SEC1 anchor (the ONE authority this persona serves).
    root_pub: Vec<u8>,
    /// The persona's ONE authorized set (shared with admission + sweeps).
    authorized: Arc<RwLock<AuthorizedSet>>,
    /// The persona's single installed/served slot.
    installed: Arc<RwLock<InstalledSnapshot>>,
    /// The advisory directory: self-published entries, stored VERBATIM,
    /// pruned to members on every install. Never authorization.
    directory: RwLock<HashMap<[u8; 32], NodeAddr>>,
    /// Install push signal (per-conn notify subscribes here).
    epoch_tx: tokio::sync::watch::Sender<u64>,
}

impl CoordServerState {
    /// New serving state over the persona's own Arcs. The watch seeds from
    /// the currently-installed epoch: push-notify announces CHANGES to live
    /// connections, not history.
    pub fn new(
        root_pub: Vec<u8>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        installed: Arc<RwLock<InstalledSnapshot>>,
    ) -> Self {
        let epoch = installed
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch;
        let (epoch_tx, _) = tokio::sync::watch::channel(epoch);
        Self {
            root_pub,
            authorized,
            installed,
            directory: RwLock::new(HashMap::new()),
            epoch_tx,
        }
    }

    /// The pinned authority (SEC1 bytes) this persona serves.
    pub fn authority(&self) -> &[u8] {
        &self.root_pub
    }

    /// The installed epoch (0 = deny-all boot state).
    pub fn epoch(&self) -> u64 {
        self.authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch()
    }

    /// Whether `id` is in the installed set (the revocation probe). Fail
    /// closed on a poisoned lock, like every other consumer of the set.
    pub fn is_member(&self, id: &[u8; 32]) -> bool {
        self.authorized
            .read()
            .map(|s| s.contains(id))
            .unwrap_or(false)
    }

    /// Subscribe to install pushes (per-conn notify + revocation recheck).
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.epoch_tx.subscribe()
    }

    /// Serve a fetch claim against the single served slot: strictly newer →
    /// the snapshot bytes; current → not-newer; client ahead → the
    /// reconciliation arm (send-me-yours). The authority claim is
    /// byte-checked against the pinned anchor — a claim the anchor cannot
    /// resolve is refused, never served, never guessed. (The per-authority
    /// snapshots map collapsed into this slot at byzantion/5.4 — the
    /// recorded ADR 0020 simplification; the map returns when a second
    /// authority is real.)
    pub fn fetch(&self, authority_claim: &[u8], installed_epoch: u64) -> FetchOutcome {
        if authority_claim != self.root_pub.as_slice() {
            return FetchOutcome::Refused {
                reason: "unknown authority".to_string(),
            };
        }
        let installed = self
            .installed
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        match installed_epoch.cmp(&installed.epoch) {
            std::cmp::Ordering::Less => FetchOutcome::Newer {
                snapshot: installed.bytes.clone().unwrap_or_default(),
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
        if !self.is_member(&peer) {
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

    /// The post-install hook — BOTH personas' gates call this after a
    /// successful install (never on refusal): prune the advisory directory
    /// to current members, then push the epoch to live connections.
    pub fn on_installed(&self, epoch: u64) {
        let pruned: usize = {
            let mut dir = self
                .directory
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let before = dir.len();
            let set = self
                .authorized
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            dir.retain(|id, _| set.contains(id));
            before - dir.len()
        };
        if pruned > 0 {
            tracing::info!(target: "agora", pruned, epoch, "directory_pruned");
        }
        // Push signal — receivers (live coord connections) fetch on the
        // SAME path they poll on; push is a latency optimization, never the
        // only path.
        let _ = self.epoch_tx.send(epoch);
    }
}

/// Serve one accepted coord connection until it closes, `shutdown` cancels,
/// or the peer leaves the set. Both personas spawn one of these per
/// accepted connection — the host's own loop never pumps coord bytes (the
/// byzantion/4.3 structural invariant, kept).
///
/// Streams are request/response pairs (`handle_request`); a protocol
/// violation (unreadable frame, absent body) drops the connection. The
/// epoch watch drives the per-conn epoch-advance arm: membership recheck →
/// a server-opened [`Notify`] stream for a survivor, or
/// `(CLOSE_REVOKED, b"revoked")` for a departed peer. The
/// subscribe-then-recheck at entry closes the admit-vs-subscribe race (an
/// install landing between admission and this task's start is observed by
/// the initial membership check).
///
/// A caller whose connection teardown is externally owned (the supervisor
/// registry: shutdown + sweeps close registered connections) may pass a
/// token that never fires — connection closure ends the task.
pub async fn serve_conn(
    state: Arc<CoordServerState>,
    sink: Arc<dyn CoordInstallSink>,
    conn: Arc<dyn MeshConn>,
    shutdown: CancellationToken,
) {
    let peer = conn.peer_id();
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_opened");
    let mut epoch_rx = state.subscribe();
    // Mark the current epoch as seen (notify announces CHANGES), THEN
    // recheck membership — any install that raced this subscription is
    // caught by the check; any later one fires the watch.
    let _ = *epoch_rx.borrow_and_update();
    if !state.is_member(&peer) {
        tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_revoked");
        conn.close(CLOSE_REVOKED, b"revoked");
        tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
        return;
    }

    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => {
                conn.close(CLOSE_SHUTDOWN, b"shutdown");
                break;
            }
            res = epoch_rx.changed() => {
                if res.is_err() {
                    break; // state dropped — shutting down
                }
                let epoch = *epoch_rx.borrow_and_update();
                // Lockstep teardown first — a revoked member must not get
                // a notify.
                if !state.is_member(&peer) {
                    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_revoked");
                    conn.close(CLOSE_REVOKED, b"revoked");
                    break;
                }
                if let Ok(mut stream) = conn.open_stream().await {
                    let _ = write_frame(
                        &mut stream,
                        &Notify {
                            authority_key_sec1: state.authority().to_vec(),
                            epoch,
                        },
                    )
                    .await;
                }
                tracing::info!(target: "agora", peer = %hex(&peer), epoch, "notify_pushed");
            }
            res = conn.accept_stream() => {
                let mut stream = match res {
                    Ok(s) => s,
                    Err(_) => break, // connection closed
                };
                let request: CoordRequest = match read_frame(&mut stream).await {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), error = %e, "coord frame error");
                        break;
                    }
                };
                let Some(response) = handle_request(&state, sink.as_ref(), peer, request).await
                else {
                    tracing::debug!(target: "agora", peer = %hex(&peer), "coord request without body");
                    break;
                };
                if write_frame(&mut stream, &response).await.is_err() {
                    break;
                }
            }
        }
    }
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
}

/// Dispatch one request. Pure with respect to the connection — `peer` is
/// the AUTHENTICATED identity (admission proved membership; about-self
/// checks bind to it). `Publish` is the one arm that leaves this module: it
/// routes through the persona's install gate via the sink.
async fn handle_request(
    state: &CoordServerState,
    sink: &dyn CoordInstallSink,
    peer: MeshId,
    request: CoordRequest,
) -> Option<CoordResponse> {
    let body = match request.body? {
        coord_request::Body::Fetch(f) => {
            match state.fetch(&f.authority_key_sec1, f.installed_epoch) {
                FetchOutcome::Newer { snapshot } => {
                    coord_response::Body::Newer(FetchNewer { snapshot })
                }
                FetchOutcome::NotNewer => coord_response::Body::NotNewer(FetchNotNewer {}),
                FetchOutcome::SendMeYours => coord_response::Body::SendMeYours(FetchSendMeYours {}),
                FetchOutcome::Refused { reason } => {
                    coord_response::Body::FetchRefused(FetchRefused { reason })
                }
            }
        }
        coord_request::Body::Publish(p) => match sink.publish(p.snapshot).await {
            InstallDisposition::Installed { epoch }
            | InstallDisposition::AlreadyCurrent { epoch } => {
                coord_response::Body::Installed(PublishInstalled { epoch })
            }
            InstallDisposition::RollbackRefused { current, candidate } => {
                coord_response::Body::PublishRefused(PublishRefused {
                    reason: format!("rollback_refused: current={current} candidate={candidate}"),
                })
            }
            InstallDisposition::Invalid { reason } => {
                coord_response::Body::PublishRefused(PublishRefused { reason })
            }
        },
        coord_request::Body::DirPublish(d) => match d.entry {
            None => coord_response::Body::DirRefused(DirectoryRefused {
                reason: "missing entry".to_string(),
            }),
            Some(entry) => match state.directory_publish(peer, entry) {
                Ok(()) => coord_response::Body::DirAck(DirectoryAck {}),
                Err(reason) => coord_response::Body::DirRefused(DirectoryRefused { reason }),
            },
        },
        coord_request::Body::DirQuery(_) => coord_response::Body::Listing(DirectoryListing {
            entries: state.directory_list(),
        }),
    };
    Some(CoordResponse { body: Some(body) })
}
