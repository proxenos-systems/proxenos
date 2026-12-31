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
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use prost::Message as _;
use proxenos_ipc::{MeshConn, MeshId};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio_util::sync::CancellationToken;

use crate::carrier::{CarrierGate, SendAdmission};
use crate::coord::{
    CoordRequest, CoordResponse, DirectoryAck, DirectoryListing, DirectoryRefused, FetchNewer,
    FetchNotNewer, FetchRefused, FetchSendMeYours, FrameError, MAX_REQUEST_BESIDE_SNAPSHOT,
    NodeAddr, Notify, PublishInstalled, PublishRefused, coord_request, coord_response,
    decode_request, encode_frame, read_frame_body, read_frame_len, read_request, skip_frame_body,
    write_encoded, write_frame,
};
use crate::supervisor::{hex, now_unix};
use crate::{CLOSE_PROTOCOL_ERROR, CLOSE_REVOKED, CLOSE_SHUTDOWN};

/// How long a HOSTED coord connection may stay in Phase 1 before it is closed
/// unbound ([`serve_conn_routed`]).
///
/// [`serve_conn`] closes a non-member before reading a frame; the hosted router
/// cannot, because the transport relaxation admits any peer while SOME slot is
/// warming and refusing here by slot state is exactly the enumeration oracle H1
/// exists to prevent. Without a bound, a connection admitted during one warming
/// window parks on `accept_stream()` for the process lifetime — no idle timeout,
/// no epoch watch, no admission recheck — so N connections opened in one 120 s
/// window leave N QUIC connections and N tasks resident forever.
///
/// A timer is the right bound precisely because it is peer- and
/// registry-state-independent: it fires identically for a member and a stranger,
/// so it carries no signal. 30 s is enormous headroom against the real client:
/// `coordinator.rs::session` starts a poll interval whose first tick fires
/// immediately, and a poll begins with the binding fetch, so that fetch is its
/// first frame.
const PHASE1_BIND_DEADLINE: Duration = Duration::from_secs(30);

/// How long one wait on the peer may take before the session is dropped:
/// reading a request, writing its answer, or pushing a [`Notify`]. Both
/// [`serve_conn`] and [`serve_conn_routed`] use it, the latter once its session is
/// bound: from the answer to the binding fetch on.
///
/// On a hosted relay's coordinator it holds any wait for room too
/// ([`ExchangeRoom`]), and there a write returns when all but
/// `proxenos_ipc::HOSTED_COORDINATOR_WINDOW` of the answer is confirmed.
///
/// Not a policy bound — a liveness one. A `select!` arm's body is not polled by
/// the select, so an unbounded `read_request`/`write_frame`/`open_stream` inside
/// an arm parks the loop's other arms for as long as the peer chooses: the epoch
/// arm and shutdown, and in the hosted loop [`PHASE2_ADMISSION_RECHECK`] too.
/// Without this, a loop never tears down a session that stalls mid-frame (only
/// never serves it), and in the hosted loop the entitlement bound
/// `PHASE2_ADMISSION_RECHECK` claims does not hold for it.
///
/// It does not cover the request's own work between the two: a hosted publish
/// that waits for its turn parks the other arms meanwhile (see [`PUBLISH_LIMIT`]).
///
/// The limit covers the whole frame, not progress on it: a frame at
/// `MAX_FRAME_LEN` needs about 1.1 Mbit/s to arrive in time. A slower peer is
/// dropped, redials, and starts that frame again.
pub(crate) const REQUEST_EXCHANGE_DEADLINE: Duration = Duration::from_secs(30);

/// How long a [`CoordInstallSink`] may take over one publish, its waiting
/// included. The publishing seat gives the exchange up after its own limit, which
/// leaves this much beside one `REQUEST_EXCHANGE_DEADLINE` to read the request
/// and one to write the answer. Nothing here cuts a sink off. A hosted slot's
/// waits at most 10 s for its turn, which leaves 3 s for the pass: the figure for
/// a list of the largest size that was measured, on one machine. The sinks of a
/// seat and of a relay for one mesh have no limit of their own.
pub const PUBLISH_LIMIT: Duration = Duration::from_secs(13);

/// How often a BOUND hosted coord session re-evaluates its admission
/// ([`serve_conn_routed`] Phase 2).
///
/// Phase 2's only teardown trigger used to be `epoch_rx.changed()`, and
/// membership does not change when entitlement lapses — so a lapsed tenant kept
/// its coord session indefinitely, for free. This tick is what turns a lapse
/// into a teardown, and it makes the coord plane's entitlement bound
/// `sweep_slack_secs + PHASE2_ADMISSION_RECHECK` (the relay plane's bound is
/// `sweep_slack_secs` alone, since the registry sweep can reach a relay
/// connection directly). The tick stands still while a request is served, so a
/// lapse in that time ends the session only after it. A publish that waits for its
/// turn and a wait for room are part of that.
///
/// A module const rather than config: a configurable value would cost a field
/// on `ResolvedSlot` and let a tenant-facing knob move a payment bound.
const PHASE2_ADMISSION_RECHECK: Duration = Duration::from_secs(30);

/// The most bytes one directory entry may take, encoded.
///
/// A seat's entry takes about 110 today. With every service a seat publishes
/// and a relay address with no path, whose host name is the longest DNS allows,
/// it takes under 350. No rule limits a relay address's path, so a long one can
/// still take a seat's entry over.
const MAX_DIRECTORY_ENTRY_BYTES: usize = 1024;
// An entry over the limit must still be read, so that its member hears why it is refused.
const _: () = assert!(crate::coord::MAX_REQUEST_BESIDE_SNAPSHOT >= 2 * MAX_DIRECTORY_ENTRY_BYTES);

/// Bytes of one list that a member publishes to a hosted slot.
pub const MAX_HOSTED_LIST_BYTES: usize = 1024 * 1024;

/// The largest request that a bound hosted session reads whole: the largest list,
/// and what may stand beside it.
const MAX_HOSTED_REQUEST: usize = MAX_HOSTED_LIST_BYTES + MAX_REQUEST_BESIDE_SNAPSHOT;

/// The most service names one directory entry may carry. A count beside the
/// byte limit, because a short name takes more memory than bytes. A seat
/// publishes at most four today.
const MAX_DIRECTORY_ENTRY_SERVICES: usize = 16;

/// The Phase-2 teardown of a bound session that is no longer admitted —
/// spelled once for its three triggers (epoch advance, periodic recheck,
/// pre-dispatch). `CLOSE_REVOKED` and the reason bytes are identical whatever
/// the cause: a peer learns that it is out, never why, and the operator gets
/// the distinction from the slot's own event stream. Two kill paths reading
/// state at two moments is the shape that produced this bug. [`serve_conn`]
/// uses it for the pre-dispatch question it asks under agora's policy.
fn close_revoked(conn: &Arc<dyn MeshConn>, peer: &MeshId) {
    tracing::info!(target: "agora", peer = %hex(peer), "coord_conn_revoked");
    conn.close(CLOSE_REVOKED, b"revoked");
}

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
        /// The whole answer, a [`FetchNewer`] frame with its length first. Every
        /// session that asks for this list sends from this one copy.
        frame: Arc<Vec<u8>>,
    },
    /// The claim is current.
    NotNewer,
    /// The client is ahead — the reconciliation arm.
    SendMeYours,
    /// Unknown authority, or a list whose answer is larger than a frame.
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
    ///
    /// `peer` is the AUTHENTICATED publisher (the connection's endpoint id),
    /// threaded since byzantion/10.5.0 so a persona can require the publisher
    /// to be inside the snapshot it is installing — hardening H3's
    /// self-inclusion clause, which was unimplementable while this method took
    /// only bytes. Personas that gate membership before accepting a connection
    /// at all (the single-mesh [`serve_conn`], which closes a non-member
    /// outright) may ignore it; the hosted multi-slot router cannot, because an
    /// EMPTY slot is warming and therefore binds any voucher-holder.
    async fn publish(&self, peer: MeshId, bytes: Vec<u8>) -> InstallDisposition;
}

/// Whether `id` is a member of `set` at `now`: named by the installed
/// snapshot, with a certificate that has not lapsed since. The one question
/// every live-peer check here and in agora asks, so that a lapse ends a
/// membership without waiting for the next install.
///
/// Fail closed: nobody is a member of a set whose lock is poisoned, nor at
/// `now == 0`, which is what `now_unix` answers when the clock cannot be read
/// and which every certificate would otherwise outlive.
pub fn member_at(set: &RwLock<AuthorizedSet>, id: &MeshId, now: u64) -> bool {
    now != 0 && set.read().is_ok_and(|s| s.contains_at(id, now))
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
    /// The finished answer with the installed list and its epoch, made when it is
    /// first asked for.
    newer: Mutex<Option<(u64, Arc<Vec<u8>>)>>,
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
            newer: Mutex::new(None),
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

    /// Whether `id` is a member now (the revocation and lapse probe; see
    /// [`member_at`]).
    pub fn is_member(&self, id: &[u8; 32]) -> bool {
        self.is_member_at(id, now_unix())
    }

    /// [`is_member`](Self::is_member) at an instant the caller already holds.
    pub fn is_member_at(&self, id: &[u8; 32], now: u64) -> bool {
        member_at(&self.authorized, id, now)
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
            std::cmp::Ordering::Less => match self.newer_frame(&installed) {
                Ok(frame) => FetchOutcome::Newer { frame },
                Err(e) => FetchOutcome::Refused {
                    reason: e.to_string(),
                },
            },
            std::cmp::Ordering::Equal => FetchOutcome::NotNewer,
            // The client is ahead — every member is a re-feeder (the ZDR
            // stale-restart recovery: ~one poll interval to current).
            std::cmp::Ordering::Greater => FetchOutcome::SendMeYours,
        }
    }

    /// The answer that carries `installed`, made once for each installed list. The
    /// caller holds the installed slot, so no install lands in between.
    fn newer_frame(&self, installed: &InstalledSnapshot) -> Result<Arc<Vec<u8>>, FrameError> {
        let mut newer = self.newer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((epoch, frame)) = &*newer
            && *epoch == installed.epoch
        {
            return Ok(frame.clone());
        }
        let snapshot = installed.bytes.clone().unwrap_or_default();
        let frame = Arc::new(encode_frame(&CoordResponse {
            body: Some(coord_response::Body::Newer(FetchNewer { snapshot })),
        })?);
        *newer = Some((installed.epoch, frame.clone()));
        Ok(frame)
    }

    /// Upsert a member's self-published directory entry (about-self
    /// enforced against the AUTHENTICATED peer; stored verbatim). An entry over
    /// `MAX_DIRECTORY_ENTRY_BYTES` or `MAX_DIRECTORY_ENTRY_SERVICES` is refused,
    /// and the peer's earlier entry stays.
    pub fn directory_publish(&self, peer: [u8; 32], entry: NodeAddr) -> Result<(), String> {
        if entry.endpoint_id.as_slice() != peer.as_slice() {
            return Err("not about-self: entry endpoint_id must equal the publishing peer".into());
        }
        // Admission already proved membership; re-check so an entry can't
        // land in the sweep window between revocation and teardown.
        if !self.is_member(&peer) {
            return Err("not a current member".into());
        }
        if entry.encoded_len() > MAX_DIRECTORY_ENTRY_BYTES {
            return Err(format!("entry over {MAX_DIRECTORY_ENTRY_BYTES} bytes"));
        }
        if entry.services.len() > MAX_DIRECTORY_ENTRY_SERVICES {
            return Err(format!(
                "entry over {MAX_DIRECTORY_ENTRY_SERVICES} services"
            ));
        }
        // An exact-size copy: a decoded field can own a larger buffer than its
        // text.
        let entry = entry.clone();
        self.directory
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(peer, entry);
        Ok(())
    }

    /// The advisory directory listing (current members' entries). Filtered
    /// here too, because a certificate can lapse with no install to prune it.
    /// Takes the set's lock under the directory's, so a caller holds neither.
    pub fn directory_list(&self) -> Vec<NodeAddr> {
        self.member_entries(NodeAddr::clone)
    }

    /// `of` for the entry of each current member.
    fn member_entries<T>(&self, of: impl Fn(&NodeAddr) -> T) -> Vec<T> {
        let now = now_unix();
        self.directory
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(id, _)| self.is_member_at(id, now))
            .map(|(_, entry)| of(entry))
            .collect()
    }

    /// The post-install hook — BOTH personas' gates call this after a
    /// successful install (never on refusal): prune the advisory directory
    /// to current members, then push the epoch to live connections.
    pub fn on_installed(&self, epoch: u64) {
        self.prune_directory(epoch);
        // The last list's answer goes with it; sessions that still send it have it.
        *self.newer.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // Push signal — receivers (live coord connections) fetch on the
        // SAME path they poll on; push is a latency optimization, never the
        // only path.
        let _ = self.epoch_tx.send(epoch);
    }

    /// Prune the advisory directory to current members. Split from
    /// [`Self::on_installed`] for the seat's same-epoch ceiling heal, which
    /// can remove members (a cert that expired since the install) but has no
    /// new epoch to push.
    pub fn prune_directory(&self, epoch: u64) {
        let now = now_unix();
        let pruned: usize = {
            let mut dir = self
                .directory
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let before = dir.len();
            dir.retain(|id, _| self.is_member_at(id, now));
            before - dir.len()
        };
        if pruned > 0 {
            tracing::info!(target: "agora", pruned, epoch, "directory_pruned");
        }
    }
}

/// Which rule admits each request and each Notify on a connection
/// [`serve_conn`] serves. The caller must say: there is no default, because a
/// forgotten seat would fall back to the weaker rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarrierPolicy {
    /// A seat: the installed set must admit the peer, key included, at that
    /// request (`crate::carrier`).
    Seat,
    /// Agora, exempt by name: it keeps the membership checks this module
    /// already makes, and serves a keyless member.
    Agora,
}

impl CarrierPolicy {
    fn admit(self, gate: &CarrierGate, action: &'static str) -> Option<SendAdmission> {
        match self {
            Self::Seat => gate.admit_send(action),
            Self::Agora => Some(SendAdmission::agora_exempt()),
        }
    }
}

/// Serve one accepted coord connection until it closes, `shutdown` cancels,
/// or the peer leaves the set. Both personas spawn one of these per
/// accepted connection — the host's own loop never pumps coord bytes (the
/// byzantion/4.3 structural invariant, kept).
///
/// Streams are request/response pairs (`handle_request`); a protocol
/// violation (unreadable frame, a request over its bound, absent body) closes
/// the connection. The epoch watch drives the per-conn epoch-advance arm:
/// membership recheck → a server-opened [`Notify`] stream for a survivor, or
/// `(CLOSE_REVOKED, b"revoked")` for a departed peer. The
/// subscribe-then-recheck at entry closes the admit-vs-subscribe race (an
/// install landing between admission and this task's start is observed by
/// the initial membership check).
///
/// Every wait on the peer inside an arm is under `REQUEST_EXCHANGE_DEADLINE`.
/// One that runs out closes the connection here, as a protocol violation or a
/// failed answer does, where a refused carrier's stays the sweep's to close: on
/// a seat the supervisor's registry also holds the connection, so a loop that
/// only ended would leave it open, unserved.
///
/// A caller whose connection teardown is externally owned (the supervisor
/// registry: shutdown + sweeps close registered connections) may pass a
/// token that never fires — connection closure ends the task.
pub async fn serve_conn(
    state: Arc<CoordServerState>,
    sink: Arc<dyn CoordInstallSink>,
    conn: Arc<dyn MeshConn>,
    shutdown: CancellationToken,
    policy: CarrierPolicy,
) {
    let peer = conn.peer_id();
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_opened");
    let gate = CarrierGate::new(peer, state.authorized.clone());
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
                let pushed = tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE, async {
                    let Ok(mut stream) = conn.open_stream().await else {
                        return false;
                    };
                    // After the open, not before it: the open can wait, and an
                    // install can land while it does. This matters on a seat
                    // only; agora's policy always admits.
                    let Some(by) = policy.admit(&gate, "coord notify") else {
                        return false;
                    };
                    send_notify(&mut stream, by, &state, epoch).await
                })
                .await;
                match pushed {
                    Ok(true) => {
                        tracing::info!(target: "agora", peer = %hex(&peer), epoch, "notify_pushed");
                    }
                    Ok(false) => {}
                    Err(_elapsed) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), "coord notify timed out");
                        conn.close(CLOSE_PROTOCOL_ERROR, b"request-deadline");
                        break;
                    }
                }
            }
            res = conn.accept_stream() => {
                let mut stream = match res {
                    Ok(s) => s,
                    Err(_) => break, // connection closed
                };
                let framed =
                    tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE, read_request(&mut stream)).await;
                let request = match framed {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), error = %e, "coord frame error");
                        conn.close(CLOSE_PROTOCOL_ERROR, b"bad-frame");
                        break;
                    }
                    Err(_elapsed) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), "coord request read timed out");
                        conn.close(CLOSE_PROTOCOL_ERROR, b"request-deadline");
                        break;
                    }
                };
                // Agora's membership question, asked again after the read: the
                // read can wait, and an install can land while it does. A seat
                // asks its own, stricter one next, and leaves the close of a
                // removed peer to the sweep.
                if policy == CarrierPolicy::Agora && !state.is_member(&peer) {
                    close_revoked(&conn, &peer);
                    break;
                }
                let Some(by) = policy.admit(&gate, "coord request") else {
                    continue;
                };
                let Some(response) = dispatch(&state, sink.as_ref(), peer, by, request).await
                else {
                    tracing::debug!(target: "agora", peer = %hex(&peer), "coord request without body");
                    conn.close(CLOSE_PROTOCOL_ERROR, b"no-body");
                    break;
                };
                let written =
                    tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE, response.write(&mut stream))
                        .await;
                match written {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => {
                        conn.close(CLOSE_PROTOCOL_ERROR, b"answer-failed");
                        break;
                    }
                    Err(_elapsed) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), "coord answer write timed out");
                        conn.close(CLOSE_PROTOCOL_ERROR, b"request-deadline");
                        break;
                    }
                }
            }
        }
    }
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
}

/// A hosted per-slot serving context (byzantion/10.2) — what
/// [`serve_conn_routed`] needs once it resolves a session's slot.
pub struct ResolvedSlot {
    /// The slot's serving state (fetch / directory / notify, pinned to its
    /// root).
    pub state: Arc<CoordServerState>,
    /// The slot's install sink — a `Publish` routes through its OWN pinned gate,
    /// so a cross-signed snapshot fails verify-on-ingest (isolation).
    pub sink: Arc<dyn CoordInstallSink>,
    /// The connection-liveness predicate: keep the coord connection while the
    /// peer is a member of this slot OR the slot is warming (a warming squatter
    /// that becomes a non-member is closed on the next epoch advance). The
    /// resolver captures `now` / `warming_secs` inside. In Phase 1 a refusal
    /// WITHHOLDS the slot (answered exactly like an unknown authority — H1);
    /// only the Phase-2 epoch-advance recheck of an already-bound member
    /// closes with `CLOSE_REVOKED`.
    pub admits: Arc<dyn Fn(&MeshId) -> bool + Send + Sync>,
    /// Room for the session's large requests and its directory answers.
    pub room: ExchangeRoom,
    /// Why a list past [`MAX_HOSTED_LIST_BYTES`] is refused. Asked once for each
    /// such list, whose bytes nobody kept.
    pub list_too_large: Arc<dyn Fn() -> String + Send + Sync>,
}

/// Room for a session's large requests while they are read, and for its directory
/// answers while they are sent, in bytes. Whoever finds none waits, within the
/// limit of its exchange.
pub struct ExchangeRoom {
    /// One place, for all sessions of the machine.
    pub machine: Arc<Semaphore>,
    /// The mesh's bytes.
    pub mesh: Arc<Semaphore>,
    /// The bytes of the box, over all meshes.
    pub all: Arc<Semaphore>,
}

/// What [`ExchangeRoom::take`] gave, back when it is dropped.
#[must_use = "the room is given back when this is dropped"]
struct HeldRoom<'a> {
    _machine: SemaphorePermit<'a>,
    _mesh: SemaphorePermit<'a>,
    _all: SemaphorePermit<'a>,
}

impl ExchangeRoom {
    /// The machine's place first, then the mesh's room, then the box's: so what
    /// waits for the box holds no more than its own mesh's room.
    async fn take(&self, bytes: usize) -> Result<HeldRoom<'_>, FrameError> {
        let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
        let closed = std::io::Error::other;
        Ok(HeldRoom {
            _machine: self.machine.acquire().await.map_err(closed)?,
            _mesh: self.mesh.acquire_many(bytes).await.map_err(closed)?,
            _all: self.all.acquire_many(bytes).await.map_err(closed)?,
        })
    }
}

/// What a bound hosted session read.
enum HostedRequest {
    Whole(CoordRequest),
    /// A frame larger than any that is served: nothing of it was kept.
    ListTooLarge,
}

/// Read one request of a bound hosted session. A large one has its room before its
/// buffer is made, and gives it back when it is decoded. One past
/// [`MAX_HOSTED_REQUEST`] is read to its end all the same, because a seat reads no
/// answer before it has sent the whole request.
async fn read_hosted_request<S>(
    stream: &mut S,
    room: &ExchangeRoom,
) -> Result<HostedRequest, FrameError>
where
    S: tokio::io::AsyncRead + Unpin + ?Sized,
{
    let len = read_frame_len(stream).await?;
    let bytes = len as usize;
    if bytes > MAX_HOSTED_REQUEST {
        skip_frame_body(stream, len).await?;
        return Ok(HostedRequest::ListTooLarge);
    }
    let _room = if bytes > MAX_REQUEST_BESIDE_SNAPSHOT {
        Some(room.take(bytes).await?)
    } else {
        None
    };
    let frame = read_frame_body(stream, len).await?;
    Ok(HostedRequest::Whole(decode_request(&frame)?))
}

/// Read one request of a hosted session that no slot is bound to yet. A seat
/// fetches first, and nothing else is served, so a larger frame is not read.
async fn read_unbound_request<S>(stream: &mut S) -> Result<CoordRequest, FrameError>
where
    S: tokio::io::AsyncRead + Unpin + ?Sized,
{
    let len = read_frame_len(stream).await?;
    if len as usize > MAX_REQUEST_BESIDE_SNAPSHOT {
        return Err(FrameError::TooLargeBeforeFetch { claimed: len });
    }
    decode_request(&read_frame_body(stream, len).await?)
}

/// Answer a directory query of a bound hosted session, with room for the answer
/// until it is written. `Ok(false)`, and nothing is sent, if the peer is no longer
/// admitted once there is room.
async fn send_directory<S>(
    stream: &mut S,
    state: &CoordServerState,
    room: &ExchangeRoom,
    admitted: impl Fn() -> bool,
) -> Result<bool, FrameError>
where
    S: tokio::io::AsyncWrite + Unpin + ?Sized,
{
    loop {
        // An entry's tag and length take three bytes at most, the frame's own 16.
        let entries = state.member_entries(|entry| entry.encoded_len() + 3);
        let bytes = 16 + entries.iter().sum::<usize>();
        // A mesh has room for one frame of the largest size. A wait for more would
        // never end by itself, and would hold up the others of its mesh.
        let claimed = u32::try_from(bytes).unwrap_or(u32::MAX);
        if claimed > crate::coord::MAX_FRAME_LEN {
            return Err(FrameError::TooLarge { claimed });
        }
        let _room = room.take(bytes).await?;
        if !admitted() {
            return Ok(false);
        }
        let frame = encode_frame(&directory_listing(state))?;
        // Entries that came while this waited: ask for their room too.
        if frame.len() <= bytes {
            return write_encoded(stream, &frame).await.map(|()| true);
        }
    }
}

/// Resolve a fetch authority claim to its per-slot [`ResolvedSlot`] — the
/// hosted multi-tenant router (byzantion/10.2). Single-mesh personas use
/// [`serve_conn`] with a fixed state and NEVER this; agora's slot registry
/// implements it. `None` ⇒ unknown authority (the fetch is refused). A slot is
/// NEVER created here — creation is the voucher-verified relay path's
/// (purchase-gated).
pub trait CoordSlotResolver: Send + Sync {
    /// Resolve `authority_claim` (SEC1 root bytes) to its slot, or `None`.
    fn resolve(&self, authority_claim: &[u8]) -> Option<ResolvedSlot>;

    /// The session is bound to the slot that `authority_claim` resolved to, and
    /// stays with it.
    fn bound(&self, authority_claim: &[u8]);
}

/// Serve one accepted coord connection in HOSTED (multi-slot) mode
/// (byzantion/10.2). Unlike [`serve_conn`] (a fixed authority), this resolves
/// the session's slot from the FIRST fetch's authority claim and routes every
/// subsequent request to it; `Publish`/directory before a successful fetch are
/// refused, and a fetch for an unknown authority is refused (a slot is never
/// created here). A fetch that resolves a slot the peer is NOT admitted to is
/// answered byte-identically to the unknown-authority arm and the session
/// stays in Phase 1 — no paid-status enumeration oracle (H1). Once bound, the
/// session serves exactly one authority — a fetch for a different authority is
/// refused by the bound state's byte-check. A slot's isolation is the resolver's
/// routing plus each slot's own install gate.
///
/// The per-request semantics are `dispatch`'s, with two requests of a bound session
/// answered here: a directory query, whose answer waits for room, and a list that is
/// too large, whose bytes nobody kept.
///
/// An unbound session reads small requests only. A bound one waits for room
/// ([`ExchangeRoom`]) for a large request and for a directory answer. All sessions
/// send an installed list from one copy. How many sessions there are is the
/// caller's to bound.
pub async fn serve_conn_routed(
    resolver: Arc<dyn CoordSlotResolver>,
    conn: Arc<dyn MeshConn>,
    shutdown: CancellationToken,
) {
    let peer = conn.peer_id();
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_opened");

    // Phase 1 — accept streams until the FIRST fetch binds a slot. There is no
    // epoch arm yet (no slot to watch). Publish/directory before a successful
    // fetch are refused; an unknown-authority fetch — and, indistinguishably,
    // a fetch for a slot the peer is not admitted to (H1) — is refused and
    // Phase 1 continues (a later fetch may name an admitting slot).
    //
    // The WHOLE phase runs under ONE absolute deadline rather than a select
    // arm, because a select arm does not bound its own body: once
    // `accept_stream` wins, `select!` drops the other branch futures and runs
    // the handler, so an `await` inside it — `read_unbound_request`, a
    // `write_frame` against a peer that will not read — parks the deadline and
    // the shutdown arm along with it. A peer that opens one stream and sends
    // three bytes of a length prefix would otherwise sit here for the process
    // lifetime, which is exactly the leak the deadline exists to close.
    let outcome = tokio::time::timeout(PHASE1_BIND_DEADLINE, async {
        loop {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => {
                    conn.close(CLOSE_SHUTDOWN, b"shutdown");
                    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
                    return None;
                }
                res = conn.accept_stream() => {
                    let mut stream = match res { Ok(s) => s, Err(_) => return None };
                    let request = match read_unbound_request(&mut stream).await {
                        Ok(r) => r,
                        Err(e) => {
                            tracing::debug!(target: "agora", peer = %hex(&peer), error = %e, "coord frame error");
                            return None;
                        }
                    };
                    // Classify, cloning the fetch claim so `request` can move into
                    // dispatch below without holding a borrow of its body.
                    let claim = match request.body.as_ref() {
                        Some(coord_request::Body::Fetch(f)) => f.authority_key_sec1.clone(),
                        Some(coord_request::Body::Publish(_)) => {
                            let _ = write_frame(&mut stream, &refused_before_fetch(false)).await;
                            continue;
                        }
                        Some(coord_request::Body::DirPublish(_))
                        | Some(coord_request::Body::DirQuery(_)) => {
                            let _ = write_frame(&mut stream, &refused_before_fetch(true)).await;
                            continue;
                        }
                        None => return None,
                    };
                    match resolver.resolve(&claim) {
                        None => {
                            let _ = write_frame(&mut stream, &fetch_unknown_authority()).await;
                        }
                        Some(rs) => {
                            let mut rx = rs.state.subscribe();
                            // Mark the current epoch seen (notify announces CHANGES),
                            // then recheck admission — an install racing this bind is
                            // caught here; a later one fires the watch (Phase 2).
                            let _ = *rx.borrow_and_update();
                            if !(rs.admits)(&peer) {
                                // A resolved slot the peer is not admitted to is
                                // WITHHELD: the same frame as the None arm, loop
                                // continued — byte-identical on the wire, so a
                                // non-member cannot distinguish "root X has a
                                // slot" (= is a customer) from "no slot" (H1 —
                                // slot existence is an ADR 0012 §2 operator-only
                                // concession). CLOSE_REVOKED stays reserved for
                                // Phase 2's teardown of an already-bound member.
                                tracing::debug!(target: "agora", peer = %hex(&peer), "coord fetch withheld (peer not admitted to the resolved slot)");
                                let _ = write_frame(&mut stream, &fetch_unknown_authority()).await;
                                continue;
                            }
                            resolver.bound(&claim);
                            return Some((rs, rx, stream, request));
                        }
                    }
                }
            }
        }
    })
    .await;
    let (bound, mut epoch_rx, mut stream, fetch) = match outcome {
        Ok(Some(bound)) => bound,
        Ok(None) => return, // closed inside Phase 1; it logged its own reason
        Err(_elapsed) => {
            // Deliberately state-independent: the same close at the same
            // elapsed time for every unbound connection, so it is not an oracle.
            tracing::debug!(target: "agora", peer = %hex(&peer), "coord bind deadline; closing unbound");
            conn.close(CLOSE_PROTOCOL_ERROR, b"bind-deadline");
            tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
            return;
        }
    };

    // The fetch that bound it is answered outside that deadline, which is for a
    // peer that names no slot: a list on a slow line has the limit that every other
    // answer has.
    let fetch = HostedRequest::Whole(fetch);
    let served = serve_bound(&bound, &conn, &peer, &mut stream, fetch).await;
    drop(stream);
    if !served {
        tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
        return;
    }

    // Phase 2 — bound to one slot. The epoch arm mirrors serve_conn (Notify a
    // survivor, CLOSE_REVOKED a departed peer — the warming→filled squatter);
    // accepted requests dispatch against the bound slot.
    //
    // Admission is re-evaluated on THREE triggers, all calling the same closure
    // the bind used: an epoch advance, a periodic tick, and immediately before
    // every dispatch. The epoch arm alone was not enough — membership does not
    // change when entitlement lapses, so a lapsed tenant's session kept
    // fetching, publishing and receiving notifies for free until it or the
    // process ended. The tick is what turns a lapse into a teardown; the
    // pre-dispatch check is what keeps a lapsed session from being SERVED in
    // the window before the next tick.
    let mut recheck = tokio::time::interval_at(
        tokio::time::Instant::now() + PHASE2_ADMISSION_RECHECK,
        PHASE2_ADMISSION_RECHECK,
    );
    recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => {
                conn.close(CLOSE_SHUTDOWN, b"shutdown");
                break;
            }
            _ = recheck.tick() => {
                if !(bound.admits)(&peer) {
                    close_revoked(&conn, &peer);
                    break;
                }
            }
            res = epoch_rx.changed() => {
                if res.is_err() {
                    break; // state dropped — shutting down
                }
                let epoch = *epoch_rx.borrow_and_update();
                if !(bound.admits)(&peer) {
                    close_revoked(&conn, &peer);
                    break;
                }
                let pushed = tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE, async {
                    if let Ok(mut stream) = conn.open_stream().await {
                        let by = SendAdmission::agora_exempt();
                        send_notify(&mut stream, by, &bound.state, epoch).await;
                    }
                })
                .await;
                if pushed.is_err() {
                    tracing::debug!(target: "agora", peer = %hex(&peer), "coord notify timed out");
                    break;
                }
            }
            res = conn.accept_stream() => {
                let mut stream = match res { Ok(s) => s, Err(_) => break };
                // Bounded, for the same reason Phase 1 is: this body is not
                // polled by the select, so an unbounded frame read parks the
                // recheck tick, the epoch arm and shutdown with it — a bound
                // session that stalls mid-frame would never be torn down, only
                // never served. A real client opens the stream and writes the
                // frame in the same breath.
                let framed = tokio::time::timeout(
                    REQUEST_EXCHANGE_DEADLINE,
                    read_hosted_request(&mut stream, &bound.room),
                )
                .await;
                let request = match framed {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), error = %e, "coord frame error");
                        break;
                    }
                    Err(_elapsed) => {
                        tracing::debug!(target: "agora", peer = %hex(&peer), "coord request read timed out, any wait for room included");
                        break;
                    }
                };
                if !serve_bound(&bound, &conn, &peer, &mut stream, request).await {
                    break;
                }
            }
        }
    }
    tracing::info!(target: "agora", peer = %hex(&peer), "coord_conn_closed");
}

/// Answer one request of a bound session. `false`: the session is over.
async fn serve_bound(
    bound: &ResolvedSlot,
    conn: &Arc<dyn MeshConn>,
    peer: &MeshId,
    stream: &mut Box<dyn proxenos_ipc::MeshStream>,
    request: HostedRequest,
) -> bool {
    // Re-check before serving, not only on the tick: between two
    // ticks a session can lapse, and this is the request that
    // would have been served for free.
    if !(bound.admits)(peer) {
        close_revoked(conn, peer);
        return false;
    }
    let answer = match request {
        HostedRequest::ListTooLarge => {
            Some(Answer::Message(publish_refused((bound.list_too_large)())))
        }
        // Not through `dispatch`: its answer waits for room.
        HostedRequest::Whole(CoordRequest {
            body: Some(coord_request::Body::DirQuery(_)),
        }) => None,
        HostedRequest::Whole(request) => {
            let by = SendAdmission::agora_exempt();
            let sink = bound.sink.as_ref();
            match dispatch(&bound.state, sink, *peer, by, request).await {
                Some(answer) => Some(answer),
                None => return false,
            }
        }
    };
    // Bounded too: a peer that stops reading its own
    // response is the same stall wearing a different hat.
    let written = tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE, async {
        match answer {
            Some(answer) => answer.write(stream).await.map(|()| true),
            None => {
                let admitted = || (bound.admits)(peer);
                send_directory(stream, &bound.state, &bound.room, admitted).await
            }
        }
    })
    .await;
    match written {
        Ok(Ok(true)) => {}
        // It lapsed while the answer waited for room.
        Ok(Ok(false)) => {
            close_revoked(conn, peer);
            return false;
        }
        Ok(Err(e)) => {
            tracing::debug!(target: "agora", peer = %hex(peer), error = %e, "coord answer not sent");
            return false;
        }
        Err(_elapsed) => {
            tracing::debug!(target: "agora", peer = %hex(peer), "coord answer timed out, any wait for room included");
            return false;
        }
    }
    true
}

/// Push one epoch advance, and say whether it was written. Best effort: the
/// peer polls the same path.
async fn send_notify(
    stream: &mut Box<dyn proxenos_ipc::MeshStream>,
    _by: SendAdmission,
    state: &CoordServerState,
    epoch: u64,
) -> bool {
    write_frame(
        stream,
        &Notify {
            authority_key_sec1: state.authority().to_vec(),
            epoch,
        },
    )
    .await
    .is_ok()
}

/// A `Publish`/directory request arrived before any successful fetch bound the
/// session's slot — refused with the matching response type.
fn refused_before_fetch(directory: bool) -> CoordResponse {
    if directory {
        CoordResponse {
            body: Some(coord_response::Body::DirRefused(DirectoryRefused {
                reason: "directory before fetch".to_string(),
            })),
        }
    } else {
        publish_refused("publish before fetch".to_string())
    }
}

fn publish_refused(reason: String) -> CoordResponse {
    CoordResponse {
        body: Some(coord_response::Body::PublishRefused(PublishRefused {
            reason,
        })),
    }
}

/// The current members' directory entries, as an answer.
fn directory_listing(state: &CoordServerState) -> CoordResponse {
    CoordResponse {
        body: Some(coord_response::Body::Listing(DirectoryListing {
            entries: state.directory_list(),
        })),
    }
}

/// What [`dispatch`] answers with.
enum Answer {
    Message(CoordResponse),
    /// The installed list's finished frame, which all sessions share.
    List(Arc<Vec<u8>>),
}

impl Answer {
    async fn write<S>(self, stream: &mut S) -> Result<(), FrameError>
    where
        S: tokio::io::AsyncWrite + Unpin + ?Sized,
    {
        let frame = match self {
            // The message is gone before the peer is waited for.
            Self::Message(message) => Arc::new(encode_frame(&message)?),
            Self::List(frame) => frame,
        };
        write_encoded(stream, &frame).await
    }
}

/// A fetch named an authority with no purchase-gated slot — also the WITHHELD
/// answer when the named slot exists but the peer is not admitted to it (H1:
/// the two cases must stay byte-identical, or slot existence becomes a
/// paid-status oracle).
fn fetch_unknown_authority() -> CoordResponse {
    CoordResponse {
        body: Some(coord_response::Body::FetchRefused(FetchRefused {
            reason: "unknown authority".to_string(),
        })),
    }
}

/// Dispatch one request against ONE resolved serving state. Pure with respect
/// to the connection — `peer` is the AUTHENTICATED identity (admission proved
/// membership; about-self checks bind to it). `Publish` is the one arm that
/// leaves this module: it routes through the persona's install gate via the
/// sink.
///
/// [`serve_conn_routed`] reuses the exact per-request semantics after it
/// resolves the session's slot (fetch-first authority routing) — the per-slot
/// `state`/`sink` are the slot's own, so isolation is the caller's resolution
/// plus this function's unchanged, single-authority body. [`serve_conn`] calls
/// it identically. `_by` is the caller's admission of this one request.
async fn dispatch(
    state: &CoordServerState,
    sink: &dyn CoordInstallSink,
    peer: MeshId,
    _by: SendAdmission,
    request: CoordRequest,
) -> Option<Answer> {
    let body = match request.body? {
        coord_request::Body::Fetch(f) => {
            match state.fetch(&f.authority_key_sec1, f.installed_epoch) {
                FetchOutcome::Newer { frame } => return Some(Answer::List(frame)),
                FetchOutcome::NotNewer => coord_response::Body::NotNewer(FetchNotNewer {}),
                FetchOutcome::SendMeYours => coord_response::Body::SendMeYours(FetchSendMeYours {}),
                FetchOutcome::Refused { reason } => {
                    coord_response::Body::FetchRefused(FetchRefused { reason })
                }
            }
        }
        coord_request::Body::Publish(p) => match sink.publish(peer, p.snapshot).await {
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
        coord_request::Body::DirQuery(_) => return Some(Answer::Message(directory_listing(state))),
    };
    Some(Answer::Message(CoordResponse { body: Some(body) }))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use proxenos_ipc::{CloseCause, MeshError, MeshStream, PathMetrics, PlainMeshStream};
    use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot, VerifierPolicy};

    use super::*;
    use crate::coord::read_frame;

    /// A connection that accepts nothing, ever — the shape of a peer that
    /// dialled, was admitted by the coarse transport relaxation, and then went
    /// quiet. `accept_stream`/`closed` are `pending()`, so under a paused clock
    /// the runtime is idle and the deadline auto-advances.
    struct SilentConn {
        peer: MeshId,
        closes: Mutex<Vec<(u32, Vec<u8>)>>,
    }

    #[async_trait::async_trait]
    impl MeshConn for SilentConn {
        fn peer_id(&self) -> MeshId {
            self.peer
        }
        fn alpn(&self) -> Vec<u8> {
            crate::COORD_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("silent".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// A connection that yields exactly ONE stream, which then never delivers
    /// a frame — the peer that opens a stream and writes nothing (or three
    /// bytes of a four-byte length prefix). The stall is inside the select
    /// arm's BODY, which is the case `SilentConn` cannot reach.
    struct StalledStreamConn {
        peer: MeshId,
        closes: Mutex<Vec<(u32, Vec<u8>)>>,
        handed_out: AtomicBool,
    }

    /// A stream whose reads never complete and whose writes are discarded.
    struct StalledStream;

    impl tokio::io::AsyncRead for StalledStream {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            _buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Pending
        }
    }
    impl tokio::io::AsyncWrite for StalledStream {
        fn poll_write(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            std::task::Poll::Ready(Ok(buf.len()))
        }
        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for StalledStreamConn {
        fn peer_id(&self) -> MeshId {
            self.peer
        }
        fn alpn(&self) -> Vec<u8> {
            crate::COORD_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("stalled".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            if self.handed_out.swap(true, Ordering::SeqCst) {
                std::future::pending().await
            } else {
                Ok(Box::new(PlainMeshStream::new(StalledStream)))
            }
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// A resolver that must never be consulted: an unbound connection never
    /// names an authority, so Phase 1 has nothing to resolve.
    struct NeverResolves;
    impl CoordSlotResolver for NeverResolves {
        fn resolve(&self, _authority_claim: &[u8]) -> Option<ResolvedSlot> {
            panic!("Phase 1 resolves only on a fetch; this connection sent none")
        }
        fn bound(&self, _authority_claim: &[u8]) {
            panic!("nothing was resolved")
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unbound_hosted_session_is_closed_on_the_bind_deadline() {
        // P14: `serve_conn` closes a non-member before reading a frame; the
        // hosted router cannot, so an admitted-but-silent peer used to park on
        // `accept_stream()` for the process lifetime — no idle timeout, no
        // epoch watch, no recheck. N connections opened inside one warming
        // window leaked N QUIC connections and N tasks, permanently.
        let conn = Arc::new(SilentConn {
            peer: [7u8; 32],
            closes: Mutex::new(Vec::new()),
        });
        let started = tokio::time::Instant::now();

        // Returns rather than hanging — the assertion is that this completes.
        serve_conn_routed(
            Arc::new(NeverResolves),
            conn.clone(),
            CancellationToken::new(),
        )
        .await;

        assert_eq!(
            conn.closes.lock().unwrap().as_slice(),
            [(CLOSE_PROTOCOL_ERROR, b"bind-deadline".to_vec())],
            "closed once, on the documented code + reason"
        );
        assert!(
            started.elapsed() >= PHASE1_BIND_DEADLINE,
            "and not before the deadline"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_stalled_mid_frame_is_closed_on_the_bind_deadline() {
        // The sharp half, and the one an arm-local deadline could not reach:
        // `select!` stops polling its branches once a branch is chosen, so an
        // `await` in the handler body parks the deadline too. A peer that
        // opens ONE stream and then writes nothing would otherwise hold the
        // connection, its task and (on a 4 MiB length claim) its buffer for
        // the process lifetime — the exact leak the deadline exists to close.
        let conn = Arc::new(StalledStreamConn {
            peer: [9u8; 32],
            closes: Mutex::new(Vec::new()),
            handed_out: AtomicBool::new(false),
        });
        let started = tokio::time::Instant::now();

        serve_conn_routed(
            Arc::new(NeverResolves),
            conn.clone(),
            CancellationToken::new(),
        )
        .await;

        assert_eq!(
            conn.closes.lock().unwrap().as_slice(),
            [(CLOSE_PROTOCOL_ERROR, b"bind-deadline".to_vec())],
            "the deadline must reach a connection stalled INSIDE the arm body"
        );
        assert!(started.elapsed() >= PHASE1_BIND_DEADLINE);
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_beats_the_bind_deadline() {
        // Precedence: the `biased;` select puts shutdown first, so a drain
        // closes `shutdown` and never `bind-deadline`.
        let conn = Arc::new(SilentConn {
            peer: [8u8; 32],
            closes: Mutex::new(Vec::new()),
        });
        let token = CancellationToken::new();
        token.cancel();
        serve_conn_routed(Arc::new(NeverResolves), conn.clone(), token).await;
        assert_eq!(
            conn.closes.lock().unwrap().as_slice(),
            [(CLOSE_SHUTDOWN, b"shutdown".to_vec())]
        );
    }

    /// A connection that hands out the accepted streams it holds, the last one
    /// first, and at most one opened one. With none left, either call waits for
    /// ever, as `open_bi` does for a peer that grants no stream credit.
    struct OneStreamConn {
        closes: Mutex<Vec<(u32, Vec<u8>)>>,
        accepts: Mutex<Vec<tokio::io::DuplexStream>>,
        opens: Mutex<Option<tokio::io::DuplexStream>>,
    }

    impl OneStreamConn {
        fn new(
            accepts: Option<tokio::io::DuplexStream>,
            opens: Option<tokio::io::DuplexStream>,
        ) -> Arc<Self> {
            Arc::new(Self {
                closes: Mutex::new(Vec::new()),
                accepts: Mutex::new(accepts.into_iter().collect()),
                opens: Mutex::new(opens),
            })
        }

        fn closes(&self) -> Vec<(u32, Vec<u8>)> {
            self.closes.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for OneStreamConn {
        fn peer_id(&self) -> MeshId {
            PEER
        }
        fn alpn(&self) -> Vec<u8> {
            crate::COORD_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            let stream = self.opens.lock().unwrap().take();
            match stream {
                Some(s) => Ok(Box::new(PlainMeshStream::new(s))),
                None => std::future::pending().await,
            }
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            let stream = self.accepts.lock().unwrap().pop();
            match stream {
                Some(s) => Ok(Box::new(PlainMeshStream::new(s))),
                None => std::future::pending().await,
            }
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    const PEER: MeshId = [7u8; 32];
    const AUTHORITY: &[u8] = b"authority";
    const POLICIES: [CarrierPolicy; 2] = [CarrierPolicy::Agora, CarrierPolicy::Seat];

    /// No test here publishes.
    struct NoInstalls;
    #[async_trait::async_trait]
    impl CoordInstallSink for NoInstalls {
        async fn publish(&self, _peer: MeshId, _bytes: Vec<u8>) -> InstallDisposition {
            panic!("no test here publishes")
        }
    }

    /// Serving state whose one member is [`PEER`], keyed, so either policy
    /// admits it.
    fn one_member() -> Arc<CoordServerState> {
        Arc::new(CoordServerState::new(
            AUTHORITY.to_vec(),
            Arc::new(RwLock::new(crate::carrier::testing::keyed_set(PEER))),
            Arc::default(),
        ))
    }

    /// A whole fetch frame. Nothing is installed, so its answer is not-newer.
    async fn fetch_frame() -> Vec<u8> {
        let mut frame = Vec::new();
        let body = coord_request::Body::Fetch(crate::coord::FetchRequest {
            authority_key_sec1: AUTHORITY.to_vec(),
            installed_epoch: 0,
        });
        write_frame(&mut frame, &CoordRequest { body: Some(body) })
            .await
            .unwrap();
        frame
    }

    /// Every authority resolves to this one state, and every peer is admitted.
    struct OneSlot(Arc<CoordServerState>);
    impl CoordSlotResolver for OneSlot {
        fn resolve(&self, _authority_claim: &[u8]) -> Option<ResolvedSlot> {
            Some(ResolvedSlot {
                state: self.0.clone(),
                sink: Arc::new(NoInstalls),
                admits: Arc::new(|_| true),
                room: ExchangeRoom {
                    machine: Arc::new(Semaphore::new(1)),
                    mesh: Arc::new(Semaphore::new(4 << 20)),
                    all: Arc::new(Semaphore::new(32 << 20)),
                },
                list_too_large: Arc::new(|| "too large".to_string()),
            })
        }
        fn bound(&self, _authority_claim: &[u8]) {}
    }

    /// Run one loop to its end and say how long that took. The outer limit is
    /// paused time too: without it, a wait with no limit hangs the test instead
    /// of failing it.
    async fn ends(serving: impl Future<Output = ()>) -> Duration {
        let started = tokio::time::Instant::now();
        tokio::time::timeout(Duration::from_secs(600), serving)
            .await
            .expect("the loop must end by itself");
        started.elapsed()
    }

    async fn serve_single(
        conn: &Arc<OneStreamConn>,
        state: &Arc<CoordServerState>,
        shutdown: &CancellationToken,
        policy: CarrierPolicy,
    ) -> Duration {
        ends(serve_conn(
            state.clone(),
            Arc::new(NoInstalls),
            conn.clone(),
            shutdown.clone(),
            policy,
        ))
        .await
    }

    /// At the deadline, and not at some multiple of it.
    fn assert_at_the_deadline(took: Duration, row: &str) {
        let late = REQUEST_EXCHANGE_DEADLINE + Duration::from_secs(1);
        assert!(
            (REQUEST_EXCHANGE_DEADLINE..late).contains(&took),
            "{row}: ended after {took:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_request_stalled_mid_frame_is_closed_at_the_deadline() {
        for policy in POLICIES {
            let (mut theirs, ours) = tokio::io::duplex(64);
            let conn = OneStreamConn::new(Some(ours), None);
            // Three bytes of the four-byte length, and the stream stays open.
            tokio::io::AsyncWriteExt::write_all(&mut theirs, &[0, 0, 0])
                .await
                .unwrap();

            let took = serve_single(&conn, &one_member(), &CancellationToken::new(), policy).await;

            assert_at_the_deadline(took, &format!("{policy:?}"));
            assert_eq!(
                conn.closes(),
                [(CLOSE_PROTOCOL_ERROR, b"request-deadline".to_vec())],
                "{policy:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_answer_nobody_reads_is_closed_at_the_deadline() {
        for policy in POLICIES {
            // One byte of room: the request gets in because the loop reads it,
            // and the answer's second byte waits for a reader.
            let (mut theirs, ours) = tokio::io::duplex(1);
            let conn = OneStreamConn::new(Some(ours), None);
            let request = fetch_frame().await;
            let (state, never) = (one_member(), CancellationToken::new());

            let (took, sent) = tokio::join!(
                serve_single(&conn, &state, &never, policy),
                tokio::io::AsyncWriteExt::write_all(&mut theirs, &request),
            );

            sent.unwrap();
            assert_at_the_deadline(took, &format!("{policy:?}"));
            assert_eq!(
                conn.closes(),
                [(CLOSE_PROTOCOL_ERROR, b"request-deadline".to_vec())],
                "{policy:?}"
            );
        }
    }

    /// The three ends that are the peer's doing and not a deadline's. On a seat
    /// the registry holds the connection too, so a loop that only ended would
    /// leave it open with nobody serving it (owed t13/166).
    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_session_that_cannot_go_on_closes_its_connection() {
        let unreadable = vec![0xff; 4];
        let mut bodiless = Vec::new();
        write_frame(&mut bodiless, &CoordRequest { body: None })
            .await
            .unwrap();
        // The peer drops the stream once its request is in, so the answer has
        // nowhere to go.
        let rows = [
            ("bad-frame", unreadable, false),
            ("no-body", bodiless, false),
            ("answer-failed", fetch_frame().await, true),
        ];
        for policy in POLICIES {
            for (reason, request, hangs_up) in &rows {
                let (mut theirs, ours) = tokio::io::duplex(1024);
                let conn = OneStreamConn::new(Some(ours), None);
                tokio::io::AsyncWriteExt::write_all(&mut theirs, request)
                    .await
                    .unwrap();
                let _held = (!hangs_up).then_some(theirs);

                let took =
                    serve_single(&conn, &one_member(), &CancellationToken::new(), policy).await;

                assert_eq!(took, Duration::ZERO, "{policy:?}, {reason}: it waited");
                assert_eq!(
                    conn.closes(),
                    [(CLOSE_PROTOCOL_ERROR, reason.as_bytes().to_vec())],
                    "{policy:?}, {reason}"
                );
            }
        }
    }

    /// A whole frame that publishes `entry`.
    async fn entry_frame(entry: NodeAddr) -> Vec<u8> {
        let entry = Some(entry);
        let body = coord_request::Body::DirPublish(crate::coord::DirectoryPublish { entry });
        let mut frame = Vec::new();
        write_frame(&mut frame, &CoordRequest { body: Some(body) })
            .await
            .unwrap();
        frame
    }

    /// A directory entry with a relay address of 2,400 bytes.
    async fn request_over_the_bound() -> Vec<u8> {
        entry_frame(NodeAddr {
            relay_url: Some("a".repeat(2400)),
            ..NodeAddr::default()
        })
        .await
    }

    /// A stream that holds the bytes of `request`, and the peer's end of it.
    async fn stream_with(request: &[u8]) -> (tokio::io::DuplexStream, tokio::io::DuplexStream) {
        let (mut theirs, ours) = tokio::io::duplex(4096);
        tokio::io::AsyncWriteExt::write_all(&mut theirs, request)
            .await
            .unwrap();
        (theirs, ours)
    }

    async fn answer_on(mut theirs: tokio::io::DuplexStream) -> Vec<u8> {
        let mut answer = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut theirs, &mut answer)
            .await
            .unwrap();
        answer
    }

    /// Like any frame that cannot be read: no answer, and the session ends.
    #[tokio::test(start_paused = true)]
    async fn a_request_over_the_bound_ends_a_single_mesh_session() {
        for policy in POLICIES {
            let (theirs, ours) = stream_with(&request_over_the_bound().await).await;
            let conn = OneStreamConn::new(Some(ours), None);

            let took = serve_single(&conn, &one_member(), &CancellationToken::new(), policy).await;

            assert_eq!(took, Duration::ZERO, "{policy:?}: it waited");
            assert_eq!(
                conn.closes(),
                [(CLOSE_PROTOCOL_ERROR, b"bad-frame".to_vec())],
                "{policy:?}"
            );
            assert_eq!(answer_on(theirs).await, b"", "{policy:?}");
        }
    }

    /// The hosted twin, before the first fetch and after it. This loop ends and
    /// drops its connection.
    #[tokio::test(start_paused = true)]
    async fn a_request_over_the_bound_ends_a_hosted_session() {
        for bound in [false, true] {
            let (theirs, ours) = stream_with(&request_over_the_bound().await).await;
            let conn = OneStreamConn::new(Some(ours), None);
            let (fetched, fetch) = stream_with(&fetch_frame().await).await;
            if bound {
                conn.accepts.lock().unwrap().push(fetch);
            } else {
                drop(fetch);
            }

            let took = ends(serve_conn_routed(
                Arc::new(OneSlot(one_member())),
                conn.clone(),
                CancellationToken::new(),
            ))
            .await;

            assert_eq!(took, Duration::ZERO, "bound: {bound}: it waited");
            assert_eq!(conn.closes(), [], "bound: {bound}");
            assert_eq!(answer_on(theirs).await, b"", "bound: {bound}");
            assert_eq!(!answer_on(fetched).await.is_empty(), bound);
        }
    }

    /// An entry over its own limit and under the request's bound: its member hears
    /// why it is refused, and the session goes on. The hosted loop takes an entry
    /// only after a fetch, so each session starts with one.
    #[tokio::test(start_paused = true)]
    async fn an_entry_a_little_too_large_hears_why_and_its_session_goes_on() {
        // `None` is the hosted loop.
        for policy in POLICIES.map(Some).into_iter().chain([None]) {
            let conn = OneStreamConn::new(None, None);
            let entry = entry_of(MAX_DIRECTORY_ENTRY_BYTES + 1, 1);
            let requests = [
                fetch_frame().await,
                entry_frame(entry).await,
                fetch_frame().await,
            ];
            let mut theirs = Vec::new();
            for request in &requests {
                let (end, ours) = stream_with(request).await;
                theirs.push(end);
                // The connection hands out its last stream first.
                conn.accepts.lock().unwrap().insert(0, ours);
            }
            let (state, done) = (one_member(), CancellationToken::new());

            let serving = async {
                if let Some(policy) = policy {
                    serve_single(&conn, &state, &done, policy).await
                } else {
                    let slot = Arc::new(OneSlot(state.clone()));
                    ends(serve_conn_routed(slot, conn.clone(), done.clone())).await
                }
            };
            let client = async {
                let mut answers = Vec::new();
                for end in &mut theirs {
                    // A limit, because a session that ended leaves the streams it
                    // never took open.
                    let answer = read_frame::<_, CoordResponse>(end);
                    let answer = tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE, answer).await;
                    answers.push(answer.ok().and_then(Result::ok).and_then(|a| a.body));
                }
                done.cancel();
                answers
            };
            let (_, answers) = tokio::join!(serving, client);

            use coord_response::Body::{DirRefused, NotNewer};
            assert!(
                matches!(
                    &answers[..],
                    [Some(NotNewer(_)), Some(DirRefused(refused)), Some(NotNewer(_))]
                        if refused.reason == "entry over 1024 bytes"
                ),
                "{policy:?}: {answers:?}"
            );
            assert_eq!(
                conn.closes(),
                [(CLOSE_SHUTDOWN, b"shutdown".to_vec())],
                "{policy:?}: only the test's own shutdown closes it"
            );
        }
    }

    /// The install lands, and the epoch watch fires, while the loop is inside
    /// its read. The close alone would prove nothing: the epoch arm makes the
    /// same one a turn later. The empty answer is the claim.
    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_request_is_answered_only_while_its_sender_is_a_member() {
        let (mut theirs, ours) = tokio::io::duplex(1024);
        let conn = OneStreamConn::new(Some(ours), None);
        let request = fetch_frame().await;
        let (last, head) = request.split_last().unwrap();
        let (state, never) = (one_member(), CancellationToken::new());

        let client = async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            theirs.write_all(head).await.unwrap();
            // The clock moves only once the loop has nothing left to do, so
            // after this it is waiting for the last byte.
            tokio::time::sleep(Duration::from_millis(1)).await;
            *state.authorized.write().unwrap() = AuthorizedSet::default();
            state.on_installed(2);
            theirs.write_all(&[*last]).await.unwrap();
            let mut answer = Vec::new();
            theirs.read_to_end(&mut answer).await.unwrap();
            answer
        };
        let (_, answer) = tokio::join!(
            serve_single(&conn, &state, &never, CarrierPolicy::Agora),
            client,
        );

        assert_eq!(answer, b"", "a removed peer was answered");
        assert_eq!(conn.closes(), [(CLOSE_REVOKED, b"revoked".to_vec())]);
    }

    /// The control. Each wait uses all but the last second of its own limit, so
    /// a shorter limit, or one shared by the read and the write, fails here.
    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_request_finished_inside_the_deadline_is_answered() {
        let nearly = REQUEST_EXCHANGE_DEADLINE - Duration::from_secs(1);
        for policy in POLICIES {
            let (mut theirs, ours) = tokio::io::duplex(1);
            let conn = OneStreamConn::new(Some(ours), None);
            let request = fetch_frame().await;
            let (last, head) = request.split_last().unwrap();
            let (state, done) = (one_member(), CancellationToken::new());

            let client = async {
                use tokio::io::AsyncWriteExt;
                theirs.write_all(head).await.unwrap();
                tokio::time::sleep(nearly).await;
                // Not unwrapped: a loop that gave up early dropped its end, and
                // the answer below is what says so.
                let _ = theirs.write_all(&[*last]).await;
                tokio::time::sleep(nearly).await;
                let answer = read_frame::<_, CoordResponse>(&mut theirs).await;
                done.cancel();
                answer
            };
            let (_, answer) = tokio::join!(serve_single(&conn, &state, &done, policy), client);

            let answer = answer.unwrap_or_else(|e| panic!("{policy:?}: no answer: {e}"));
            assert!(
                matches!(answer.body, Some(coord_response::Body::NotNewer(_))),
                "{policy:?}: {answer:?}"
            );
            assert_eq!(
                conn.closes(),
                [(CLOSE_SHUTDOWN, b"shutdown".to_vec())],
                "{policy:?}: only the test's own shutdown closes it"
            );
        }
    }

    /// The two waits of a Notify: for the stream, and for room to write on it.
    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_notify_nobody_takes_is_closed_at_the_deadline() {
        for policy in POLICIES {
            for opens in [false, true] {
                let row = format!("{policy:?}, opens: {opens}");
                let (_theirs, ours) = tokio::io::duplex(1);
                let conn = OneStreamConn::new(None, opens.then_some(ours));
                let (state, never) = (one_member(), CancellationToken::new());

                let install = async {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    state.on_installed(2);
                };
                let (took, ()) = tokio::join!(serve_single(&conn, &state, &never, policy), install);

                assert_at_the_deadline(took, &row);
                assert_eq!(
                    conn.closes(),
                    [(CLOSE_PROTOCOL_ERROR, b"request-deadline".to_vec())],
                    "{row}"
                );
            }
        }
    }

    /// Keeps the text of every event, whoever wrote it.
    #[derive(Clone, Default)]
    struct Lines(Arc<Mutex<Vec<String>>>);

    impl tracing::field::Visit for Lines {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0.lock().unwrap().push(format!("{value:?}"));
            }
        }
    }

    impl tracing::Subscriber for Lines {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut self.clone());
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The line says that a notice went out, so a person asking why a seat did
    /// not fetch at once can trust it (owed t13/169). A notice that did not go
    /// out leaves the session as it was: only the test's shutdown ends it.
    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_notify_is_logged_as_pushed_only_when_it_was_written() {
        for policy in POLICIES {
            for (row, pushed) in [("no stream", 0), ("no reader", 0), ("written", 1)] {
                let (theirs, ours) = tokio::io::duplex(1024);
                let _reader = (row != "no reader").then_some(theirs);
                let conn: Arc<dyn MeshConn> = match row {
                    "no stream" => Arc::new(SilentConn {
                        peer: PEER,
                        closes: Mutex::new(Vec::new()),
                    }),
                    _ => OneStreamConn::new(None, Some(ours)),
                };
                let (state, done) = (one_member(), CancellationToken::new());
                let lines = Lines::default();
                let _logged = tracing::subscriber::set_default(lines.clone());

                let install = async {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    state.on_installed(2);
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    done.cancel();
                };
                let serving = serve_conn(
                    state.clone(),
                    Arc::new(NoInstalls),
                    conn,
                    done.clone(),
                    policy,
                );
                let (took, ()) = tokio::join!(ends(serving), install);

                let said = lines.0.lock().unwrap().clone();
                assert_eq!(
                    said.iter().filter(|l| *l == "notify_pushed").count(),
                    pushed,
                    "{policy:?}, {row}: {said:?}"
                );
                assert_eq!(took, Duration::from_millis(2), "{policy:?}, {row}");
            }
        }
    }

    /// The hosted twin. This loop ends and drops its connection, as it does at
    /// Phase 2's other limits, so there is no close of its own to see.
    #[tokio::test(start_paused = true)]
    async fn a_hosted_notify_nobody_takes_ends_the_session_at_the_deadline() {
        for opens in [false, true] {
            let (mut theirs, ours) = tokio::io::duplex(1024);
            let (_theirs, notify) = tokio::io::duplex(1);
            let conn = OneStreamConn::new(Some(ours), opens.then_some(notify));
            let request = fetch_frame().await;
            let state = one_member();

            let client = async {
                tokio::io::AsyncWriteExt::write_all(&mut theirs, &request)
                    .await
                    .unwrap();
                // The answer binds the session, so Phase 2 has begun.
                let bound: CoordResponse = read_frame(&mut theirs).await.unwrap();
                tokio::time::sleep(Duration::from_millis(1)).await;
                state.on_installed(2);
                bound
            };
            let (took, bound) = tokio::join!(
                ends(serve_conn_routed(
                    Arc::new(OneSlot(state.clone())),
                    conn.clone(),
                    CancellationToken::new(),
                )),
                client,
            );

            assert!(matches!(
                bound.body,
                Some(coord_response::Body::NotNewer(_))
            ));
            assert_at_the_deadline(took, &format!("opens: {opens}"));
            assert_eq!(conn.closes(), [], "opens: {opens}");
        }
    }

    /// Says how long a published list was, and installs none.
    struct SaysHowLong;
    #[async_trait::async_trait]
    impl CoordInstallSink for SaysHowLong {
        async fn publish(&self, _peer: MeshId, bytes: Vec<u8>) -> InstallDisposition {
            InstallDisposition::Invalid {
                reason: format!("{} bytes", bytes.len()),
            }
        }
    }

    /// One slot for every authority, with its room in the test's hands.
    struct SlotWithRoom {
        state: Arc<CoordServerState>,
        machine: Arc<Semaphore>,
        mesh: Arc<Semaphore>,
        all: Arc<Semaphore>,
        bound: Mutex<Vec<Vec<u8>>>,
        admits: Arc<AtomicBool>,
    }

    /// The room of the slot below, for one large list and not for two.
    const ROOM: usize = 1_500_000;

    impl SlotWithRoom {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: one_member(),
                machine: Arc::new(Semaphore::new(1)),
                mesh: Arc::new(Semaphore::new(ROOM)),
                all: Arc::new(Semaphore::new(ROOM)),
                bound: Mutex::default(),
                admits: Arc::new(AtomicBool::new(true)),
            })
        }

        /// What is free: the machine's place, the mesh's bytes and the box's.
        fn free(&self) -> (usize, usize, usize) {
            let free = |room: &Arc<Semaphore>| room.available_permits();
            (free(&self.machine), free(&self.mesh), free(&self.all))
        }
    }

    impl CoordSlotResolver for SlotWithRoom {
        fn resolve(&self, _authority_claim: &[u8]) -> Option<ResolvedSlot> {
            let admits = self.admits.clone();
            Some(ResolvedSlot {
                state: self.state.clone(),
                sink: Arc::new(SaysHowLong),
                admits: Arc::new(move |_| admits.load(Ordering::Relaxed)),
                room: ExchangeRoom {
                    machine: self.machine.clone(),
                    mesh: self.mesh.clone(),
                    all: self.all.clone(),
                },
                list_too_large: Arc::new(|| "past the limit".to_string()),
            })
        }
        fn bound(&self, authority_claim: &[u8]) {
            self.bound.lock().unwrap().push(authority_claim.to_vec());
        }
    }

    fn list_frame(bytes: usize) -> Vec<u8> {
        let snapshot = vec![7; bytes];
        let body = coord_request::Body::Publish(crate::coord::PublishRequest { snapshot });
        encode_frame(&CoordRequest { body: Some(body) }).unwrap()
    }

    fn query_frame() -> Vec<u8> {
        let body = coord_request::Body::DirQuery(crate::coord::DirectoryQuery {});
        encode_frame(&CoordRequest { body: Some(body) }).unwrap()
    }

    /// A session on `slot` that has fetched, so that it is bound, and the peer's
    /// ends of `more` further streams. It ends when `done` is cancelled.
    async fn bound_session(
        slot: &Arc<SlotWithRoom>,
        more: usize,
        done: &CancellationToken,
    ) -> (tokio::task::JoinHandle<()>, Vec<tokio::io::DuplexStream>) {
        let conn = OneStreamConn::new(None, None);
        let mut theirs = Vec::new();
        for _ in 0..=more {
            let (end, ours) = tokio::io::duplex(4096);
            theirs.push(end);
            // The connection hands out its last stream first.
            conn.accepts.lock().unwrap().insert(0, ours);
        }
        let task = tokio::spawn(serve_conn_routed(slot.clone(), conn, done.clone()));
        let mut first = theirs.remove(0);
        tokio::io::AsyncWriteExt::write_all(&mut first, &fetch_frame().await)
            .await
            .unwrap();
        let _: CoordResponse = read_frame(&mut first).await.unwrap();
        (task, theirs)
    }

    /// Why a publish was refused.
    async fn refusal(stream: &mut tokio::io::DuplexStream) -> String {
        let answer: CoordResponse = read_frame(stream).await.expect("an answer");
        match answer.body {
            Some(coord_response::Body::PublishRefused(refused)) => refused.reason,
            other => panic!("not a refused publish: {other:?}"),
        }
    }

    /// Before its first fetch a session reads no frame over 2 KiB: the claimed
    /// length is enough to end it, and nothing waits for the rest.
    #[tokio::test(start_paused = true)]
    async fn an_unbound_session_ends_at_the_length_of_a_large_request() {
        for (claimed, waits) in [
            (MAX_REQUEST_BESIDE_SNAPSHOT, PHASE1_BIND_DEADLINE),
            (MAX_REQUEST_BESIDE_SNAPSHOT + 1, Duration::ZERO),
        ] {
            let (_theirs, ours) = stream_with(&(claimed as u32).to_be_bytes()).await;
            let conn = OneStreamConn::new(Some(ours), None);
            let serving = serve_conn_routed(SlotWithRoom::new(), conn, CancellationToken::new());
            assert_eq!(ends(serving).await, waits, "{claimed}");
        }
    }

    /// Up to the largest request a list is read whole, and past it the peer still
    /// hears why, once it has sent all of it. The session goes on, and no room is
    /// left taken.
    #[tokio::test(start_paused = true)]
    async fn a_list_past_the_limit_is_answered_and_its_session_goes_on() {
        let slot = SlotWithRoom::new();
        // The tags and lengths around a list of this size take eight bytes.
        let largest = MAX_HOSTED_REQUEST - 8;
        assert_eq!(list_frame(largest).len(), 4 + MAX_HOSTED_REQUEST);
        let rows = [
            (100, "100 bytes".to_string()),
            (largest, format!("{largest} bytes")),
            (largest + 1, "past the limit".to_string()),
            (4 * 1024 * 1024 - 100, "past the limit".to_string()),
            (100, "100 bytes".to_string()),
        ];
        let done = CancellationToken::new();
        let (task, theirs) = bound_session(&slot, rows.len(), &done).await;
        for ((bytes, says), mut stream) in rows.into_iter().zip(theirs) {
            tokio::io::AsyncWriteExt::write_all(&mut stream, &list_frame(bytes))
                .await
                .unwrap();
            assert_eq!(refusal(&mut stream).await, says, "{bytes}");
            assert_eq!(slot.free(), (1, ROOM, ROOM), "{bytes}");
        }
        assert_eq!(*slot.bound.lock().unwrap(), [AUTHORITY.to_vec()], "once");
        done.cancel();
        task.await.unwrap();
    }

    /// A large request takes its room before a byte of it is read, and waits for
    /// it. A small one needs none.
    #[tokio::test(start_paused = true)]
    async fn a_large_request_waits_for_its_room() {
        const LIST: usize = 1_000_000;
        // Who holds the room: this machine, others of its mesh, or other meshes.
        for held_by in 0..3 {
            let slot = SlotWithRoom::new();
            let done = CancellationToken::new();
            let (task, theirs) = bound_session(&slot, 2, &done).await;
            let [mut small, mut large] = <[_; 2]>::try_from(theirs).unwrap();
            let (room, held) = [
                (&slot.machine, 1),
                (&slot.mesh, ROOM - LIST / 2),
                (&slot.all, ROOM - LIST / 2),
            ][held_by];
            let holder = room.clone().acquire_many_owned(held as u32).await.unwrap();

            tokio::io::AsyncWriteExt::write_all(&mut small, &list_frame(100))
                .await
                .unwrap();
            assert_eq!(refusal(&mut small).await, "100 bytes", "{held_by}");

            let frame = list_frame(LIST);
            let sends = tokio::io::AsyncWriteExt::write_all(&mut large, &frame);
            tokio::pin!(sends);
            let wait = REQUEST_EXCHANGE_DEADLINE / 2;
            assert!(
                tokio::time::timeout(wait, &mut sends).await.is_err(),
                "{held_by}: it was read with no room"
            );
            drop(holder);
            sends.await.unwrap();
            assert_eq!(refusal(&mut large).await, format!("{LIST} bytes"));
            assert_eq!(slot.free(), (1, ROOM, ROOM), "{held_by}");
            done.cancel();
            task.await.unwrap();
        }
    }

    /// Each other way out of a large read gives its room back too.
    #[tokio::test(start_paused = true)]
    async fn a_large_request_that_is_never_whole_gives_its_room_back() {
        const LIST: usize = 1_000_000;
        for row in [
            "unreadable",
            "hung up",
            "deadline",
            "the session is dropped",
        ] {
            let slot = SlotWithRoom::new();
            let done = CancellationToken::new();
            let (task, mut theirs) = bound_session(&slot, 1, &done).await;
            let mut stream = theirs.remove(0);
            let mut frame = list_frame(LIST);
            if row == "unreadable" {
                // No such field type.
                frame[4] = 0xff;
            } else {
                frame.truncate(LIST / 2);
            }
            tokio::io::AsyncWriteExt::write_all(&mut stream, &frame)
                .await
                .unwrap();
            if row != "unreadable" {
                tokio::time::sleep(Duration::from_millis(1)).await;
                let (machine, mesh, all) = slot.free();
                assert_eq!((machine, mesh), (0, all), "{row}");
                assert!(mesh < ROOM - LIST, "{row}: {mesh}");
            }
            match row {
                "hung up" => drop(stream),
                "the session is dropped" => task.abort(),
                _ => {}
            }
            let ended = tokio::time::timeout(2 * REQUEST_EXCHANGE_DEADLINE, task).await;
            assert!(ended.is_ok(), "{row}: the session goes on");
            assert_eq!(slot.free(), (1, ROOM, ROOM), "{row}");
        }
    }

    /// A directory answer has room of its size until the peer has taken it, and
    /// waits for that.
    #[tokio::test(start_paused = true)]
    async fn a_directory_answer_holds_its_room_until_it_is_sent() {
        let slot = SlotWithRoom::new();
        let entry = entry_of(MAX_DIRECTORY_ENTRY_BYTES, 1);
        slot.state.directory_publish(PEER, entry.clone()).unwrap();
        let answer = encode_frame(&directory_listing(&slot.state)).unwrap().len();
        let done = CancellationToken::new();
        let conn = OneStreamConn::new(None, None);
        // Room for less than the answer on the way to the peer.
        let (mut theirs, ours) = tokio::io::duplex(answer / 2);
        let (mut first, fetch) = stream_with(&fetch_frame().await).await;
        conn.accepts.lock().unwrap().extend([ours, fetch]);
        let task = tokio::spawn(serve_conn_routed(slot.clone(), conn, done.clone()));
        let _: CoordResponse = read_frame(&mut first).await.unwrap();

        let all_but_a_little = slot.mesh.clone().acquire_many_owned(ROOM as u32 - 100);
        let holder = all_but_a_little.await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut theirs, &query_frame())
            .await
            .unwrap();
        let mut byte = [0];
        let first_byte = tokio::io::AsyncReadExt::read_exact(&mut theirs, &mut byte);
        let wait = tokio::time::timeout(REQUEST_EXCHANGE_DEADLINE / 2, first_byte).await;
        assert!(wait.is_err(), "it was sent with no room");
        drop(holder);
        tokio::time::sleep(Duration::from_millis(1)).await;
        let (machine, mesh, all) = slot.free();
        assert_eq!((machine, mesh), (0, all), "half of it is sent");
        assert!((answer..answer + 32).contains(&(ROOM - mesh)), "{mesh}");

        let listed: CoordResponse = read_frame(&mut theirs).await.unwrap();
        let entries = vec![entry];
        let want = coord_response::Body::Listing(DirectoryListing { entries });
        assert_eq!(listed.body, Some(want));
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(slot.free(), (1, ROOM, ROOM));
        done.cancel();
        task.await.unwrap();
    }

    /// The answer to the fetch that binds a session has the limit that every other
    /// answer has, from the fetch on, and the session does not end as an unbound one.
    #[tokio::test(start_paused = true)]
    async fn the_first_answer_has_a_whole_limit_of_its_own() {
        let slot = SlotWithRoom::new();
        // More than the way to the peer takes.
        *slot.state.installed.write().unwrap() = InstalledSnapshot {
            bytes: Some(vec![7; 10_000]),
            epoch: 1,
        };
        slot.state.on_installed(1);
        let (mut theirs, ours) = tokio::io::duplex(4096);
        let conn = OneStreamConn::new(Some(ours), None);
        let done = CancellationToken::new();
        let task = tokio::spawn(serve_conn_routed(slot, conn.clone(), done));
        tokio::time::sleep(PHASE1_BIND_DEADLINE * 2 / 3).await;
        tokio::io::AsyncWriteExt::write_all(&mut theirs, &fetch_frame().await)
            .await
            .unwrap();
        let took = ends(async { task.await.unwrap() }).await;
        assert_at_the_deadline(took, "from the fetch on");
        assert_eq!(conn.closes(), [], "the close of an unbound session");
    }

    /// A directory answer that the peer does not take gives its room back, whatever
    /// ends the exchange.
    #[tokio::test(start_paused = true)]
    async fn a_directory_answer_that_is_never_taken_gives_its_room_back() {
        for row in ["deadline", "hung up", "the session is dropped"] {
            let slot = SlotWithRoom::new();
            let entry = entry_of(MAX_DIRECTORY_ENTRY_BYTES, 1);
            slot.state.directory_publish(PEER, entry).unwrap();
            let conn = OneStreamConn::new(None, None);
            // Room for less than the answer on the way to the peer.
            let (mut theirs, ours) = tokio::io::duplex(256);
            let (mut first, fetch) = stream_with(&fetch_frame().await).await;
            conn.accepts.lock().unwrap().extend([ours, fetch]);
            let done = CancellationToken::new();
            let task = tokio::spawn(serve_conn_routed(slot.clone(), conn, done));
            let _: CoordResponse = read_frame(&mut first).await.unwrap();
            tokio::io::AsyncWriteExt::write_all(&mut theirs, &query_frame())
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(1)).await;
            let (machine, mesh, all) = slot.free();
            assert_eq!((machine, mesh), (0, all), "{row}");
            assert!(mesh < ROOM, "{row}: it takes no room");
            match row {
                "hung up" => drop(theirs),
                "the session is dropped" => task.abort(),
                _ => {}
            }
            let ended = tokio::time::timeout(2 * REQUEST_EXCHANGE_DEADLINE, task).await;
            assert!(ended.is_ok(), "{row}: the session goes on");
            assert_eq!(slot.free(), (1, ROOM, ROOM), "{row}");
        }
    }

    /// A directory too large for a frame waits for no room: its session ends at once.
    #[tokio::test(start_paused = true)]
    async fn a_directory_past_a_frame_waits_for_no_room() {
        let slot = SlotWithRoom::new();
        let mut entry = entry_of(MAX_DIRECTORY_ENTRY_BYTES, 1);
        entry.relay_url = Some("a".repeat(crate::coord::MAX_FRAME_LEN as usize));
        // Not through `directory_publish`, which refuses an entry of this size.
        slot.state.directory.write().unwrap().insert(PEER, entry);
        let done = CancellationToken::new();
        let (task, mut theirs) = bound_session(&slot, 1, &done).await;
        tokio::io::AsyncWriteExt::write_all(&mut theirs[0], &query_frame())
            .await
            .unwrap();
        let ended = ends(async { task.await.unwrap() }).await;
        assert_eq!(ended, Duration::ZERO, "it waited");
        assert_eq!(slot.free(), (1, ROOM, ROOM));
    }

    /// A peer that is let in no longer once there is room for its directory answer is
    /// sent none, and its session ends as for every other removed peer.
    #[tokio::test(start_paused = true)]
    async fn a_peer_removed_while_it_waits_for_room_is_sent_no_directory() {
        let slot = SlotWithRoom::new();
        let conn = OneStreamConn::new(None, None);
        let (mut theirs, ours) = tokio::io::duplex(4096);
        let (mut first, fetch) = stream_with(&fetch_frame().await).await;
        conn.accepts.lock().unwrap().extend([ours, fetch]);
        let task = tokio::spawn(serve_conn_routed(
            slot.clone(),
            conn.clone(),
            CancellationToken::new(),
        ));
        let _: CoordResponse = read_frame(&mut first).await.unwrap();

        let holder = slot.mesh.clone().acquire_many_owned(ROOM as u32).await;
        tokio::io::AsyncWriteExt::write_all(&mut theirs, &query_frame())
            .await
            .unwrap();
        // The query is read, and waits.
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(slot.free().0, 0, "it has the machine's place");
        slot.admits.store(false, Ordering::Relaxed);
        drop(holder);
        let mut sent = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut theirs, &mut sent)
            .await
            .unwrap();
        assert!(sent.is_empty(), "{} bytes were sent", sent.len());
        task.await.unwrap();
        assert_eq!(conn.closes(), [(CLOSE_REVOKED, b"revoked".to_vec())]);
        assert_eq!(slot.free(), (1, ROOM, ROOM));
    }

    /// Every fetch of one installed list gets the same copy of its answer, and the
    /// next list one of its own.
    #[test]
    fn an_installed_list_s_answer_is_made_once() {
        let state = one_member();
        let install = |epoch: u64, bytes: &[u8]| {
            *state.installed.write().unwrap() = InstalledSnapshot {
                bytes: Some(bytes.to_vec()),
                epoch,
            };
            state.on_installed(epoch);
        };
        let fetched = || match state.fetch(AUTHORITY, 0) {
            FetchOutcome::Newer { frame } => frame,
            other => panic!("not a list: {other:?}"),
        };
        let answer = |snapshot: &[u8]| {
            let snapshot = snapshot.to_vec();
            let body = coord_response::Body::Newer(FetchNewer { snapshot });
            encode_frame(&CoordResponse { body: Some(body) }).unwrap()
        };
        install(1, b"one");
        let one = fetched();
        assert_eq!(*one, answer(b"one"));
        assert!((0..100).all(|_| Arc::ptr_eq(&one, &fetched())));
        install(2, b"two");
        assert_eq!(
            Arc::strong_count(&one),
            1,
            "the state still keeps the old one"
        );
        assert_eq!(*fetched(), answer(b"two"));
        // An install whose hook has not run yet is served all the same.
        state.installed.write().unwrap().epoch = 3;
        state.installed.write().unwrap().bytes = Some(b"three".to_vec());
        assert_eq!(*fetched(), answer(b"three"));
    }

    const OTHER: MeshId = [9u8; 32];

    /// A set verified at `at`, one keyed member per row, each with the last
    /// second of its certificate.
    fn set_at(at: u64, members: &[(MeshId, u64)]) -> AuthorizedSet {
        let root = MeshRoot::generate();
        let certs: Vec<_> = members
            .iter()
            .enumerate()
            .map(|(i, (id, not_after_unix))| {
                root.mint(CertPayload {
                    endpoint_id: id.to_vec(),
                    device_uuid: format!("00000000-0000-4000-8000-0000000000{i:02x}"),
                    user_id: "u".to_string(),
                    role: "member".to_string(),
                    chain_depth: 1,
                    not_after_unix: *not_after_unix,
                    capability_pubkey: CapabilityKey::generate().public_bytes().to_vec(),
                    ..Default::default()
                })
                .expect("mint")
            })
            .collect();
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).expect("sign"),
            &root.root_public_sec1(),
            at,
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("the snapshot verifies");
        assert_eq!(set.len(), members.len(), "every row is a member at `at`");
        set
    }

    /// [`PEER`] in the installed set, its certificate a minute past its end,
    /// beside [`OTHER`], whose certificate is good.
    fn peer_lapsed() -> AuthorizedSet {
        let now = now_unix();
        set_at(now - 3600, &[(PEER, now - 60), (OTHER, now + 86_400)])
    }

    #[test]
    fn a_membership_ends_with_its_certificate_and_fails_closed() {
        const END: u64 = 1_790_000_000;
        let set = Arc::new(RwLock::new(set_at(END - 3600, &[(PEER, END)])));
        for (id, now, member, row) in [
            (PEER, END - 1, true, "inside its life"),
            (PEER, END, true, "its last second"),
            (PEER, END + 1, false, "one second past"),
            (OTHER, END, false, "never named"),
            (PEER, 0, false, "a clock that cannot be read"),
        ] {
            assert_eq!(member_at(&set, &id, now), member, "{row}");
        }

        let held = set.clone();
        let _ = std::thread::spawn(move || {
            let _guard = held.write().unwrap();
            panic!("an install that dies in its write");
        })
        .join();
        assert!(set.is_poisoned());
        assert!(!member_at(&set, &PEER, END), "a poisoned set");
    }

    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_peer_whose_certificate_lapsed_is_closed_as_revoked() {
        for policy in POLICIES {
            let state = one_member();
            *state.authorized.write().unwrap() = peer_lapsed();
            let conn = OneStreamConn::new(None, None);

            serve_single(&conn, &state, &CancellationToken::new(), policy).await;

            assert_eq!(
                conn.closes(),
                [(CLOSE_REVOKED, b"revoked".to_vec())],
                "{policy:?}"
            );
        }
    }

    /// The certificate runs out while the loop is inside its read. No install
    /// is announced, because a lapse has none.
    #[tokio::test(start_paused = true)]
    async fn a_single_mesh_request_finished_after_the_lapse_is_not_answered() {
        let (mut theirs, ours) = tokio::io::duplex(1024);
        let conn = OneStreamConn::new(Some(ours), None);
        let request = fetch_frame().await;
        let (last, head) = request.split_last().unwrap();
        let (state, never) = (one_member(), CancellationToken::new());

        let client = async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            theirs.write_all(head).await.unwrap();
            // As above: after this the loop is waiting for the last byte.
            tokio::time::sleep(Duration::from_millis(1)).await;
            *state.authorized.write().unwrap() = peer_lapsed();
            theirs.write_all(&[*last]).await.unwrap();
            let mut answer = Vec::new();
            theirs.read_to_end(&mut answer).await.unwrap();
            answer
        };
        let (_, answer) = tokio::join!(
            serve_single(&conn, &state, &never, CarrierPolicy::Agora),
            client,
        );

        assert_eq!(answer, b"", "a lapsed peer was answered");
        assert_eq!(conn.closes(), [(CLOSE_REVOKED, b"revoked".to_vec())]);
    }

    /// Both members publish, then [`PEER`]'s certificate lapses.
    fn directory_with_a_lapsed_entry() -> Arc<CoordServerState> {
        let state = one_member();
        let end = now_unix() + 86_400;
        *state.authorized.write().unwrap() = set_at(now_unix(), &[(PEER, end), (OTHER, end)]);
        for id in [PEER, OTHER] {
            let mut entry = entry_of(300, 1);
            entry.endpoint_id = id.to_vec();
            state.directory_publish(id, entry).unwrap();
        }
        *state.authorized.write().unwrap() = peer_lapsed();
        state
    }

    /// Read from the map: the listing has a filter of its own.
    #[test]
    fn a_prune_drops_a_lapsed_members_entry() {
        let state = directory_with_a_lapsed_entry();
        assert_eq!(state.directory.read().unwrap().len(), 2, "both published");
        state.prune_directory(1);
        let left: Vec<MeshId> = state.directory.read().unwrap().keys().copied().collect();
        assert_eq!(left, [OTHER]);
    }

    #[test]
    fn the_listing_omits_a_lapsed_member_before_any_install() {
        let state = directory_with_a_lapsed_entry();
        let listed: Vec<Vec<u8>> = state
            .directory_list()
            .into_iter()
            .map(|e| e.endpoint_id)
            .collect();
        assert_eq!(listed, [OTHER.to_vec()]);
    }

    /// [`PEER`]'s entry with `services` names, its relay address padded until
    /// the whole entry encodes to `bytes`.
    fn entry_of(bytes: usize, services: usize) -> NodeAddr {
        let mut entry = NodeAddr {
            endpoint_id: PEER.to_vec(),
            services: vec![crate::PRESENCE_SERVICE.to_string(); services],
            relay_url: Some(String::new()),
            published_at_unix: 1_800_000_000,
        };
        // One more byte goes to the length of an address of 128 bytes or more.
        let padding = bytes - entry.encoded_len() - 1;
        entry.relay_url = Some("a".repeat(padding));
        assert_eq!(entry.encoded_len(), bytes, "the row's own size");
        entry
    }

    #[test]
    fn a_directory_entry_at_the_limit_is_stored() {
        let state = one_member();
        let entry = entry_of(MAX_DIRECTORY_ENTRY_BYTES, MAX_DIRECTORY_ENTRY_SERVICES);
        assert_eq!(state.directory_publish(PEER, entry.clone()), Ok(()));
        assert_eq!(state.directory_list(), [entry]);
    }

    /// Each row is over one limit and inside the other.
    #[test]
    fn a_directory_entry_over_the_limit_is_refused_and_the_earlier_one_stays() {
        let state = one_member();
        let earlier = entry_of(300, 1);
        state.directory_publish(PEER, earlier.clone()).unwrap();
        for (bytes, services, reason) in [
            (1025, 16, "entry over 1024 bytes"),
            (1000, 17, "entry over 16 services"),
        ] {
            assert_eq!(
                state.directory_publish(PEER, entry_of(bytes, services)),
                Err(reason.to_string()),
                "{bytes} bytes, {services} services"
            );
            assert_eq!(
                state.directory_list(),
                std::slice::from_ref(&earlier),
                "{reason}"
            );
        }
    }

    /// A field sent twice keeps the first one's buffer when it is decoded; what
    /// is stored must not.
    #[test]
    fn a_stored_directory_entry_keeps_no_spare_buffer() {
        const SPARE: usize = 100_000;
        let first = NodeAddr {
            endpoint_id: vec![0; SPARE],
            services: Vec::new(),
            relay_url: Some("a".repeat(SPARE)),
            published_at_unix: 0,
        };
        let sent = entry_of(300, 1);
        let wire = [first.encode_to_vec(), sent.encode_to_vec()].concat();
        let decoded = NodeAddr::decode(wire.as_slice()).unwrap();
        assert_eq!(decoded, sent);
        let buffers = |e: &NodeAddr| {
            [
                e.endpoint_id.capacity(),
                e.relay_url.as_ref().unwrap().capacity(),
            ]
        };
        assert!(
            buffers(&decoded).iter().all(|b| *b >= SPARE),
            "the decoder no longer keeps the buffer, so this test shows nothing"
        );

        let state = one_member();
        state.directory_publish(PEER, decoded).unwrap();
        let stored = state.directory.read().unwrap();
        assert!(
            buffers(&stored[&PEER])
                .iter()
                .all(|b| *b <= MAX_DIRECTORY_ENTRY_BYTES),
            "stored buffers: {:?}",
            buffers(&stored[&PEER])
        );
    }
}
