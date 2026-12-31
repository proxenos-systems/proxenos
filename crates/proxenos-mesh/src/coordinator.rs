// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon-side coordinator client (byzantion/2.1): one task per
//! coordinator — static `[[mesh.coordinators]]` entries (spawned at `run()`
//! start; bootstrap + manual override) and, since byzantion/5.4,
//! directory-derived targets (membership ∩ directory-`coord`, reconciled on
//! the tick) — dialing `proxenos/coord/1` CLIENT-side on the daemon's own
//! endpoint. The daemon endpoint also SERVES that ALPN when
//! `serve_coordinator` is set (byzantion/5.4, ADR 0020 — the shared
//! `coord_server` implementation; the phase-2 inbound tripwire is retired).
//!
//! Per session: fetch at the poll cadence + on every server-initiated
//! [`Notify`] — push shortcuts the poll, NEVER replaces it — with the
//! directory query riding each poll for derived dialing. Where that listing
//! does not hold this seat's own NodeAddr as it is now, the seat publishes it
//! ([`OwnEntry`]). Fetched snapshots go to the supervisor loop as
//! [`Event::CoordinatorSnapshot`]: the ONE install gate arbitrates (highest
//! valid epoch wins; the client never installs anything itself, and the
//! artifact is re-verified there against the daemon's OWN pinned root and
//! policy — H9). A `send-me-yours` answer re-feeds the coordinator from the
//! retained installed snapshot (every member is a re-feeder; the ZDR
//! stale-coordinator recovery). One that refuses the snapshot is sent the same
//! one again after a growing wait ([`RefusedList`]).
//!
//! These connections are deliberately NOT supervised presence connections:
//! no keepalive, no presence machine, no registry entry (they come from
//! `dial_coordination`, the one dial that needs no registration) —
//! coordinator liveness is fetch success, and a lost connection redials with
//! the standard backoff. Steady-state fleet operation does not depend on the
//! coordinator at all (members keep installed sets and keep meshing).
//!
//! Membership gates this client too (t13/92), static entries included: once
//! a snapshot has installed, every request and every dial first asks whether
//! the coordinator is a current member at this instant (`contains_at`). A
//! session whose coordinator is not ends with a revoked close (2) and the
//! client PARKS, re-checking once per poll interval and dialing again only
//! when a later snapshot names it again; a session whose selected path
//! transits a relay outside the ceiling closes relay-deauthorized (5) and
//! redials with the backoff (the configured hint stripped if it names that
//! relay). The epoch-0 bootstrap window gates nothing.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use proxenos_ipc::{CloseCause, IrohTransport, MeshConn, MeshError, MeshId};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::coord::{
    CoordRequest, CoordResponse, DirectoryPublish, DirectoryQuery, FetchRequest, NodeAddr, Notify,
    PublishRequest, coord_request, coord_response, read_frame, write_frame,
};
use crate::relays::RelayCeiling;
use crate::supervisor::{
    CoordinatorPeer, DIAL_BOUND, Event, InstalledSnapshot, backoff_delay, hex, now_unix,
};

type DialFuture = Pin<Box<dyn Future<Output = Result<Box<dyn MeshConn>, MeshError>> + Send>>;

/// One coordinator dial attempt: target id, the ceiling-filtered relay hint,
/// the direct hints. A seam only so the bound can be tested without iroh.
type Dial = Box<dyn Fn(MeshId, Option<String>, Vec<SocketAddr>) -> DialFuture + Send + Sync>;

/// How long a coordinator may take over one exchange: a request from the
/// stream's open to the end of its answer, or the frame of a `Notify` stream
/// it opened (owed/release-readiness/t13/116). Past it the session closes and
/// the client redials: a member that keeps its connection and never answers
/// would otherwise hold this client's polling for good.
///
/// Why 75 s: a coordinator that keeps its own limits may spend
/// `REQUEST_EXCHANGE_DEADLINE` reading the request and as long again writing
/// the answer, so a limit at or under their sum could cut an exchange the
/// coordinator still allows. The 15 s above the sum is a chosen margin, not a
/// measured one, and a publish may use `PUBLISH_LIMIT` of it.
///
/// Two waits are outside that sum, so a slow exchange can still be cut: a
/// `Notify` push the coordinator finishes first (up to one more deadline), and
/// the end of an answer still on the link when the coordinator's write returns
/// (up to one stream window, `proxenos_ipc::MESH_STREAM_WINDOW`: 1.25 MB). A
/// fetch request is tiny, so its answer has nearly all of the 75 s: a snapshot
/// of 1,000 members (about 320 kB) needs about 35 kbit/s, and a 4 MiB frame,
/// the largest allowed, about 450 kbit/s. On a slower link an answer that used
/// to arrive late now does not arrive.
///
/// A hosted relay's coordinator has less on the link
/// (`proxenos_ipc::HOSTED_COORDINATOR_WINDOW`), so there its own 30 s for the
/// answer decide: 1,000 members need about 70 kbit/s, and a list of 1 MiB about
/// 260 kbit/s.
const ANSWER_LIMIT: Duration = Duration::from_secs(75);
const _: () = assert!(
    ANSWER_LIMIT.as_nanos()
        > 2 * crate::coord_server::REQUEST_EXCHANGE_DEADLINE.as_nanos()
            + crate::coord_server::PUBLISH_LIMIT.as_nanos()
);

/// Why this client itself ends a coordinator session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The coordinator is not a current member: removed, or its cert has
    /// lapsed (`future/0120`).
    NotMember,
    /// The live connection's selected path transits a relay outside the
    /// effective ceiling: the dial-time strip, held for the session's life.
    RelayDeauthorized,
    /// The coordinator kept one exchange open past [`ANSWER_LIMIT`].
    Unanswered,
}

impl Refusal {
    /// The close the registry sweep uses for the same condition; for
    /// [`Self::Unanswered`], the one the coordinator's serving loop uses for a
    /// peer that keeps it waiting.
    fn close(self) -> (u32, &'static [u8]) {
        match self {
            Self::NotMember => (crate::CLOSE_REVOKED, b"revoked"),
            Self::RelayDeauthorized => (crate::CLOSE_RELAY_DEAUTHORIZED, b"relay-deauthorized"),
            Self::Unanswered => (crate::CLOSE_PROTOCOL_ERROR, b"request-deadline"),
        }
    }
}

/// How long a session that ended without a refusal waits to learn why. The
/// connection stays open when only a stream failed, so the wait needs a bound;
/// and a coordinator that drops the connection ends the stream first, so one
/// look is not enough. Both leave the coordinator back to back, so what
/// separates them here is the link's jitter. Half a second is a chosen
/// allowance for that, not a measured one, and it is short beside the redial's
/// own delay of a second or more.
const CAUSE_WAIT: Duration = Duration::from_millis(500);

/// How a session ended, as the redial delay and the log need it.
#[derive(Debug, PartialEq, Eq)]
enum SessionEnd {
    /// This client closed it.
    Refused(Refusal),
    /// The coordinator closed it, or dropped the connection (code 0, no
    /// reason).
    ClosedByCoordinator { code: u64, reason: Vec<u8> },
    /// Anything else: the connection was lost, its close did not arrive within
    /// [`CAUSE_WAIT`], or an answer could not be read.
    Lost,
}

impl SessionEnd {
    fn new(refusal: Ended, cause: Option<CloseCause>) -> Self {
        match (refusal, cause) {
            (Some(refusal), _) => Self::Refused(refusal),
            (None, Some(CloseCause::Peer { code, reason })) => {
                Self::ClosedByCoordinator { code, reason }
            }
            (None, _) => Self::Lost,
        }
    }

    /// Whether the next redial waits longer than the last one did, instead of
    /// starting again at the first step. `passed` = the session had one whole
    /// pass answered.
    ///
    /// - A relay refusal always: a coordinator reachable only over a
    ///   de-authorized relay would otherwise be redialed and closed every
    ///   second or so for good. The refusal that closed the session decides,
    ///   never a fresh read of a path or ceiling that may have moved since.
    /// - A session the coordinator closed, or left unanswered, before one whole
    ///   pass: a keyless seat refused after the handshake (t13/164), or a link
    ///   too slow for its snapshot (t13/167), meets the same end every time.
    /// - Never a plain loss: a seat whose network blinked is back at once.
    fn lengthens_the_wait(&self, passed: bool) -> bool {
        match self {
            Self::Refused(Refusal::RelayDeauthorized) => true,
            Self::Refused(Refusal::Unanswered) | Self::ClosedByCoordinator { .. } => !passed,
            Self::Refused(Refusal::NotMember) | Self::Lost => false,
        }
    }
}

/// The `cause` of the `coordinator_disconnected` line. A coordinator's reason
/// is its own bytes: escaped, and only the first [`REASON_SHOWN`] of them.
impl std::fmt::Display for SessionEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(refusal) => {
                let (code, reason) = refusal.close();
                write!(f, "closed by this seat ({code}, {})", reason.escape_ascii())
            }
            Self::ClosedByCoordinator { code, reason } => {
                let shown = &reason[..reason.len().min(REASON_SHOWN)];
                write!(
                    f,
                    "closed by the coordinator ({code}, {})",
                    shown.escape_ascii()
                )
            }
            Self::Lost => f.write_str("lost"),
        }
    }
}

/// How many bytes of a coordinator's close reason reach the log.
const REASON_SHOWN: usize = 64;

/// How many characters of a refusal's reason reach the log. A hosted relay's
/// longest one fits, whose end says the limit that a list is over.
const REFUSAL_SHOWN: usize = 128;

/// A refusal's reason for the log, or a relay address out of a directory. It is the
/// coordinator's own text: cut, and escaped, so that it starts no line and no
/// terminal follows it.
pub(crate) fn shown(reason: &str) -> String {
    let start: String = reason.chars().take(REFUSAL_SHOWN).collect();
    start.escape_debug().to_string()
}

/// The checks one coordinator client runs before every dial and request:
/// the shared state they read, written only by the ONE install gate and
/// never held across an await.
struct Gate {
    target: MeshId,
    installed: Arc<RwLock<InstalledSnapshot>>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    ceiling: Arc<RwLock<RelayCeiling>>,
}

/// Whether a coordinator's word is taken: a current member at this instant,
/// or anyone before the first install (epoch 0, the bootstrap window, has no
/// set to judge by). The one rule for this client's gate and for the
/// supervisor's handling of what a coordinator sends. The `installed` guard
/// drops before `authorized` is read: the install gate holds `authorized`'s
/// write guard while it reads `installed`, so the two are never nested here.
pub(crate) fn admitted(
    installed: &RwLock<InstalledSnapshot>,
    authorized: &RwLock<AuthorizedSet>,
    id: &MeshId,
) -> bool {
    let epoch = installed
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .epoch;
    epoch == 0
        || authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_at(id, now_unix())
}

impl Gate {
    /// Not a member at this instant (see [`admitted`]).
    fn not_member(&self) -> bool {
        !admitted(&self.installed, &self.authorized, &self.target)
    }

    /// What, if anything, ends a live session before its next request.
    fn refusal(&self, conn: &dyn MeshConn) -> Option<Refusal> {
        if self.not_member() {
            return Some(Refusal::NotMember);
        }
        let ceiling = self.ceiling.read().unwrap_or_else(PoisonError::into_inner);
        (ceiling.active() && ceiling.excludes(&conn.path())).then_some(Refusal::RelayDeauthorized)
    }
}

/// The long-running client for one configured coordinator. Dial → session →
/// (on loss) backoff → redial, until shutdown.
///
/// The configured `relay_url` passes the ceiling chokepoint per attempt
/// (byzantion/5.3 — a discovered third dial site beyond the PRD's two
/// composition sites, covered for the same reason: post-install, seat
/// traffic to the coordinator must not transit a de-authorized relay).
/// Strip-not-refuse, and inert during the epoch-0 bootstrap window — the
/// window in which a fresh seat reaches its coordinator OVER a relay stays
/// open.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn client(
    transport: Arc<IrohTransport>,
    target: CoordinatorPeer,
    authority: Vec<u8>,
    self_addr: NodeAddr,
    installed: Arc<RwLock<InstalledSnapshot>>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    ceiling: Arc<RwLock<RelayCeiling>>,
    poll: Duration,
    tx: mpsc::Sender<Event>,
    shutdown: CancellationToken,
) {
    let dial: Dial = Box::new(move |id, relay_hint, hints| {
        let transport = transport.clone();
        Box::pin(async move {
            transport
                .dial_coordination(id, relay_hint.as_deref(), &hints)
                .await
        })
    });
    run(
        dial, DIAL_BOUND, target, authority, self_addr, installed, authorized, ceiling, poll, tx,
        shutdown,
    )
    .await;
}

/// The client loop behind [`client`], with the dial and its bound injected.
#[allow(clippy::too_many_arguments)]
async fn run(
    dial: Dial,
    dial_bound: Duration,
    target: CoordinatorPeer,
    authority: Vec<u8>,
    self_addr: NodeAddr,
    installed: Arc<RwLock<InstalledSnapshot>>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    ceiling: Arc<RwLock<RelayCeiling>>,
    poll: Duration,
    tx: mpsc::Sender<Event>,
    shutdown: CancellationToken,
) {
    let gate = Gate {
        target: target.id,
        installed,
        authorized,
        ceiling,
    };
    let mut attempt: u32 = 0;
    // Why a fetch was refused, as the log said it last. Kept over redials: a hosted
    // relay soon ends a session whose fetches it refuses.
    let mut fetch_refused = None;
    let mut parked = false;
    // The relay_hint_stripped dedup — once per epoch (this task's local
    // slice of the supervisor's once-per-(peer, epoch) contract).
    let mut stripped_at_epoch: Option<u64> = None;
    loop {
        if shutdown.is_cancelled() {
            return;
        }
        let delay = backoff_delay(attempt);
        if !delay.is_zero() {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(delay) => {}
            }
        }
        // A coordinator that is not a member is never dialed: the client
        // parks, re-checking once per poll interval, and a static entry
        // (config) comes back without a restart once a later snapshot
        // names it again.
        if gate.not_member() {
            if !parked {
                parked = true;
                tracing::info!(target: "mesh", coordinator = %hex(&target.id), "coordinator_parked: not a member");
            }
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(poll) => {}
            }
            attempt = 0;
            continue;
        }
        if parked {
            parked = false;
            tracing::info!(target: "mesh", coordinator = %hex(&target.id), "coordinator_unparked: a member again");
        }
        let relay_hint: Option<String> = match &target.relay_url {
            Some(url) => {
                let (permitted, epoch) = {
                    let c = gate.ceiling.read().unwrap_or_else(PoisonError::into_inner);
                    (c.permits(url), c.epoch)
                };
                if permitted {
                    Some(url.clone())
                } else {
                    if stripped_at_epoch != Some(epoch) {
                        stripped_at_epoch = Some(epoch);
                        tracing::warn!(target: "mesh", peer = %hex(&target.id), url = %shown(url), "relay_hint_stripped");
                    }
                    None
                }
            }
            None => None,
        };
        // Bound the attempt: unbounded, a dial that never resolves parks this
        // loop for good — no retry, no log line (suspected in future/0157's
        // stalled run, unconfirmed).
        let attempt_dial = tokio::time::timeout(
            dial_bound,
            dial(target.id, relay_hint, target.hints.clone()),
        );
        let conn = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            res = attempt_dial => match res {
                Ok(Ok(c)) => Arc::<dyn MeshConn>::from(c),
                Ok(Err(e)) => {
                    tracing::debug!(target: "mesh", coordinator = %hex(&target.id), error = %e, "coordinator dial failed");
                    attempt = attempt.saturating_add(1).min(16);
                    continue;
                }
                // INFO, unlike an ordinary failure: a dial that hangs to the
                // bound is the 0157 signature, and it must show at the
                // default log level.
                Err(_) => {
                    tracing::info!(target: "mesh", coordinator = %hex(&target.id), bound_secs = dial_bound.as_secs(), "coordinator dial timed out");
                    attempt = attempt.saturating_add(1).min(16);
                    continue;
                }
            }
        };
        tracing::info!(target: "mesh", coordinator = %hex(&target.id), "coordinator_connected");
        // The byzantion/6.1 session edges: connectedness for the status report
        // and for who is still followed (coordinator connections have no
        // registry entry; besides these edges only a listing tells the loop).
        // Best-effort: a stopped loop needs neither.
        let _ = tx
            .send(Event::CoordinatorSession {
                id: target.id,
                connected: true,
            })
            .await;
        let mut passed = false;
        let ended_by = session(
            &conn,
            &gate,
            &authority,
            &self_addr,
            poll,
            &tx,
            &shutdown,
            &mut passed,
            &mut fetch_refused,
        )
        .await;
        let _ = tx
            .send(Event::CoordinatorSession {
                id: target.id,
                connected: false,
            })
            .await;
        if shutdown.is_cancelled() {
            // A refusal that ended the session already closed it with its
            // own code; a second close would name a reason chosen from a
            // fresh read, the rule the redial delay below keeps too.
            if ended_by.is_some() {
                return;
            }
            // The supervisor cancels a derived client when its coordinator
            // stops being a member (removed or lapsed), usually before this
            // session's next request: that close is a revocation, as the
            // gate's own would be (t13/92).
            let (code, reason) = if gate.not_member() {
                Refusal::NotMember.close()
            } else {
                (crate::CLOSE_SHUTDOWN, &b"shutdown"[..])
            };
            conn.close(code, reason);
            return;
        }
        // Past the block above, so a shutdown that lands in this wait finds a
        // session that had already ended by itself: nothing is left to close
        // with a reason, and the drop closes what is still open.
        let cause = if ended_by.is_some() {
            None
        } else {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                closed = tokio::time::timeout(CAUSE_WAIT, conn.closed()) => closed.ok(),
            }
        };
        let end = SessionEnd::new(ended_by, cause);
        tracing::info!(target: "mesh", coordinator = %hex(&target.id), cause = %end, "coordinator_disconnected");
        // Reconnect after loss with backoff (never a tight loop).
        attempt = if end.lengthens_the_wait(passed) {
            attempt.saturating_add(1).clamp(1, 16)
        } else {
            1
        };
    }
}

/// Why a session's request or pass stopped: `Some` = the gate refused, or the
/// coordinator overran [`ANSWER_LIMIT`], and the session closed with that
/// refusal's code; `None` = the connection is
/// unusable (or a protocol error), the event channel closed, or shutdown
/// cancelled the session (which `run` handles first); no refusal closed it.
type Ended = Option<Refusal>;

/// One connected session: poll + notify until the connection dies or shutdown
/// cancels, keeping this seat's own directory entry right on the way
/// ([`OwnEntry`]). Returns the refusal that closed it, if one did. Sets
/// `passed` once the first whole pass (fetch, directory query, and the
/// self-publish it calls for) was ANSWERED; a refusal is an answer: the hosted
/// router refuses a seat whose slot is not ready yet and closes it later, and
/// that seat keeps the short redial delay.
#[allow(clippy::too_many_arguments)]
async fn session(
    conn: &Arc<dyn MeshConn>,
    gate: &Gate,
    authority: &[u8],
    self_addr: &NodeAddr,
    poll: Duration,
    tx: &mpsc::Sender<Event>,
    shutdown: &CancellationToken,
    passed: &mut bool,
    fetch_refused: &mut Option<String>,
) -> Ended {
    let mut own = OwnEntry::default();
    let mut refused = RefusedList::default();
    // The first tick fires immediately (the startup fetch).
    let mut tick = tokio::time::interval(poll);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        // One pass, a poll tick or a Notify, raced WHOLE against the cancel:
        // a coordinator that takes a request and never answers cannot hold
        // this task or its connection past it, and an answer after the
        // cancel is never read, so it pushes no event.
        let pass = async {
            let res: Result<(), Ended> = tokio::select! {
                biased;
                _ = tick.tick() => {
                    let (list, fetch) = (&mut refused, &mut *fetch_refused);
                    let polled = poll_once(conn, gate, authority, self_addr, list, fetch, tx);
                    if let Some(row) = polled.await? {
                        own.keep(conn, gate, self_addr, row).await?;
                    }
                    *passed = true;
                    Ok(())
                }
                res = conn.accept_stream() => {
                    // The one server-initiated stream: Notify. The client
                    // answers by running the SAME fetch path it polls on.
                    // A malformed one drops the connection (protocol
                    // error), and the client redials fresh.
                    let mut stream = res.map_err(|_| None)?;
                    let read = read_frame::<_, Notify>(&mut stream);
                    let Ok(framed) = tokio::time::timeout(ANSWER_LIMIT, read).await else {
                        let overdue = close_refused(conn.as_ref(), gate, Refusal::Unanswered);
                        return Err(Some(overdue));
                    };
                    let n = framed.map_err(|_| None)?;
                    tracing::debug!(target: "mesh", epoch = n.epoch, "coordinator_notify");
                    let (list, fetch) = (&mut refused, &mut *fetch_refused);
                    poll_once(conn, gate, authority, self_addr, list, fetch, tx).await?;
                    Ok(())
                }
            };
            res
        };
        tokio::pin!(pass);
        // The gate, re-checked once per poll interval while the pass is
        // pending (t13/92): a static client is never cancelled, so a
        // removed coordinator that holds a read open would otherwise keep its
        // session until `ANSWER_LIMIT`. Mid-fetch it is that same check.
        let mut recheck = tokio::time::interval_at(tokio::time::Instant::now() + poll, poll);
        loop {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return None,
                res = &mut pass => {
                    if let Err(ended) = res {
                        return ended;
                    }
                    break;
                }
                _ = recheck.tick() => {
                    if let Some(refusal) = gate.refusal(conn.as_ref()) {
                        return Some(close_refused(conn.as_ref(), gate, refusal));
                    }
                }
            }
        }
    }
}

/// Close a refused session with the refusal's own code (t13/92), and hand the
/// refusal back for the caller to end on.
fn close_refused(conn: &dyn MeshConn, gate: &Gate, refusal: Refusal) -> Refusal {
    let (code, reason) = refusal.close();
    tracing::info!(target: "mesh", coordinator = %hex(&gate.target), ?refusal, "coordinator session closed");
    conn.close(code, reason);
    refusal
}

/// This seat's own row in one coordinator's directory, over one session. The
/// listing that rides each poll says what the coordinator holds, so the row is
/// published when that is not what this seat would publish now: at first, after
/// a list that changed its first relay, and when the coordinator lost it.
/// Nothing is published while the two agree.
///
/// Two bounds. A coordinator that shows the row and drops it by turns gets at
/// most one publish a poll, since a match starts the wait again. One that never
/// lists the row as it was published, an older build that drops a field it does
/// not know, is asked about once a minute for as long as the session lasts.
#[derive(Default)]
struct OwnEntry {
    /// The entry last published, without its time stamp.
    tried: Option<NodeAddr>,
    /// Publishes of `tried` that no listing has shown yet, and when the next
    /// one is due.
    attempt: u32,
    due: Option<tokio::time::Instant>,
    /// The log's last word is that an entry was refused.
    refused: bool,
}

impl OwnEntry {
    /// One look, after a poll whose fetch the coordinator took. It never comes
    /// before one: the hosted router (byzantion/10.2) refuses every directory
    /// op until a fetch binds the session's slot. An entry that is refused, or
    /// that the listing does not show, is published again after
    /// [`backoff_delay`], a wait that grows to about a minute; a changed one at
    /// once. A refusal is advisory-layer noise, never fatal to the membership
    /// channel. `Err` = the session ends (see [`Ended`]); the caller redials.
    async fn keep(
        &mut self,
        conn: &Arc<dyn MeshConn>,
        gate: &Gate,
        self_addr: &NodeAddr,
        listed: Option<NodeAddr>,
    ) -> Result<(), Ended> {
        // The published relay_url derives LIVE from the ceiling
        // (byzantion/5.3): the effective set's first entry once installed
        // (LAN-only publishes none), the bootstrap config relay before.
        let wanted = NodeAddr {
            published_at_unix: 0,
            relay_url: gate
                .ceiling
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .self_relay_url(),
            ..self_addr.clone()
        };
        let held = listed.map(|row| NodeAddr {
            published_at_unix: 0,
            ..row
        });
        let coordinator = &gate.target;
        if held.as_ref() == Some(&wanted) {
            if self.refused {
                tracing::info!(target: "mesh", coordinator = %hex(coordinator), "own directory entry taken");
            }
            *self = Self {
                tried: Some(wanted),
                ..Self::default()
            };
            return Ok(());
        }
        if self.tried.as_ref() != Some(&wanted) {
            *self = Self {
                tried: Some(wanted.clone()),
                refused: self.refused,
                ..Self::default()
            };
        }
        let now = tokio::time::Instant::now();
        if self.due.is_some_and(|due| now < due) {
            return Ok(());
        }
        self.attempt = self.attempt.saturating_add(1);
        self.due = Some(now + backoff_delay(self.attempt));
        let entry = NodeAddr {
            published_at_unix: now_unix(),
            ..wanted
        };
        let resp = request(
            conn,
            gate,
            CoordRequest {
                body: Some(coord_request::Body::DirPublish(DirectoryPublish {
                    entry: Some(entry),
                })),
            },
        )
        .await?;
        if let Some(coord_response::Body::DirRefused(r)) = resp.body {
            let reason = shown(&r.reason);
            // Once for each entry: one refused for good is tried again for as
            // long as the session lasts.
            if self.refused && self.attempt > 1 {
                tracing::debug!(target: "mesh", coordinator = %hex(coordinator), %reason, "own directory entry refused again");
            } else {
                self.refused = true;
                tracing::warn!(target: "mesh", coordinator = %hex(coordinator), %reason, "own directory entry refused; peers that learn addresses from this coordinator may not find this seat");
            }
        }
        Ok(())
    }
}

/// What a coordinator's last answer said about the member list it holds. A
/// refused fetch and a newer list are neither: the newer one is not installed
/// here yet, and the next poll asks with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListAtCoordinator {
    /// It holds the list of this epoch, which this seat had installed then.
    Holds(u64),
    /// It is behind this seat, and has not taken this seat's list.
    Behind,
}

/// The member list that one coordinator refused, over one session. A coordinator
/// that is behind asks for this seat's list at every poll. One that has refused it
/// gets the same list again after [`backoff_delay`], a wait that grows to about a
/// minute; a newer list goes at the next poll.
///
/// The wait comes after every refusal, "busy" too. The reason is text for a person
/// to read, and what this seat does must not hang on its wording.
#[derive(Default)]
struct RefusedList {
    epoch: u64,
    /// How often it was refused, and when it is due again.
    refusals: u32,
    due: Option<tokio::time::Instant>,
    /// The reason that the log said last, as it said it. For the log alone.
    said: Option<String>,
}

impl RefusedList {
    /// Whether the list of `epoch` is not to be sent yet.
    fn waits(&self, epoch: u64) -> bool {
        self.epoch == epoch
            && self
                .due
                .is_some_and(|due| tokio::time::Instant::now() < due)
    }

    /// The list of `epoch` was refused now, for `reason` as the log shows it. Says
    /// whether that is what the log said of this list last.
    fn refused(&mut self, epoch: u64, reason: &str) -> bool {
        if self.epoch != epoch {
            *self = Self {
                epoch,
                ..Self::default()
            };
        }
        self.refusals = self.refusals.saturating_add(1);
        self.due = Some(tokio::time::Instant::now() + backoff_delay(self.refusals));
        self.said.replace(reason.to_owned()).as_deref() == Some(reason)
    }
}

/// One poll pass: fetch (+ the reconciliation answer) and the directory
/// query. Returns the listing's row about this seat, if it has one; `None` where
/// the fetch was refused, and `fetch_refused` holds the reason as the log said it
/// last. `Err` = the session ends (see [`Ended`]); the caller redials.
async fn poll_once(
    conn: &Arc<dyn MeshConn>,
    gate: &Gate,
    authority: &[u8],
    self_addr: &NodeAddr,
    refused: &mut RefusedList,
    fetch_refused: &mut Option<String>,
    tx: &mpsc::Sender<Event>,
) -> Result<Option<Option<NodeAddr>>, Ended> {
    use coord_response::Body::{Newer, NotNewer, SendMeYours};
    let coordinator = gate.target;
    let claimed_epoch = gate
        .installed
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .epoch;
    let resp = request(
        conn,
        gate,
        CoordRequest {
            body: Some(coord_request::Body::Fetch(FetchRequest {
                authority_key_sec1: authority.to_vec(),
                installed_epoch: claimed_epoch,
            })),
        },
    )
    .await?;
    let taken = matches!(&resp.body, Some(Newer(_) | SendMeYours(_) | NotNewer(_)));
    // Before a list is sent: the session can end on that, and a refusal is over then too.
    if taken && fetch_refused.take().is_some() {
        tracing::info!(target: "mesh", coordinator = %hex(&coordinator), "the coordinator answers this seat's fetches again");
    }
    let says = |list| Event::CoordinatorList {
        id: coordinator,
        list,
    };
    let list = match resp.body {
        Some(coord_response::Body::Newer(n)) => {
            // Before the list itself: once that is installed, an older word
            // would say that this coordinator does not have it.
            if tx.send(says(None)).await.is_err() {
                return Err(None);
            }
            // Into the ONE gate — verification and the epoch door happen
            // there, never here.
            if tx
                .send(Event::CoordinatorSnapshot { bytes: n.snapshot })
                .await
                .is_err()
            {
                return Err(None);
            }
            None
        }
        Some(coord_response::Body::SendMeYours(_)) => {
            // The coordinator is behind us — re-feed it (the artifact is
            // self-authenticating; the coordinator re-verifies on ingest),
            // unless it has just refused this very list.
            let (epoch, bytes) = {
                let installed = gate
                    .installed
                    .read()
                    .unwrap_or_else(PoisonError::into_inner);
                let bytes = if refused.waits(installed.epoch) {
                    None
                } else {
                    installed.bytes.clone()
                };
                (installed.epoch, bytes)
            };
            let mut list = Some(ListAtCoordinator::Behind);
            if let Some(snapshot) = bytes {
                let resp = request(
                    conn,
                    gate,
                    CoordRequest {
                        body: Some(coord_request::Body::Publish(PublishRequest { snapshot })),
                    },
                )
                .await?;
                match resp.body {
                    // Another epoch than the one sent says nothing about this
                    // list. A coordinator that has a newer one by now refuses
                    // this one instead, and the next poll learns of it.
                    Some(coord_response::Body::Installed(r)) => {
                        list = (r.epoch == epoch).then_some(ListAtCoordinator::Holds(epoch));
                    }
                    Some(coord_response::Body::PublishRefused(r)) => {
                        let reason = shown(&r.reason);
                        // Once for each list and reason: one refused for good is
                        // sent again for as long as the session lasts.
                        if refused.refused(epoch, &reason) {
                            tracing::debug!(target: "mesh", coordinator = %hex(&coordinator), %reason, "reconciliation publish refused again");
                        } else {
                            tracing::warn!(target: "mesh", coordinator = %hex(&coordinator), %reason, "reconciliation publish refused");
                        }
                    }
                    _ => {}
                }
            }
            list
        }
        Some(coord_response::Body::NotNewer(_)) => Some(ListAtCoordinator::Holds(claimed_epoch)),
        Some(coord_response::Body::FetchRefused(r)) => {
            let reason = shown(&r.reason);
            // Once for each reason, as for a refused list. The next poll asks again.
            if fetch_refused.replace(reason.clone()).as_ref() == Some(&reason) {
                tracing::debug!(target: "mesh", coordinator = %hex(&coordinator), %reason, "coordinator fetch refused again");
            } else {
                tracing::warn!(target: "mesh", coordinator = %hex(&coordinator), %reason, "coordinator fetch refused");
            }
            None
        }
        _ => return Err(None), // protocol error — drop the connection
    };
    // From this seat or from another machine. The log's last word was the refusal,
    // so it says that this is over.
    if matches!(list, Some(ListAtCoordinator::Holds(_))) && std::mem::take(refused).refusals > 0 {
        tracing::info!(target: "mesh", coordinator = %hex(&coordinator), "the coordinator has the member list now");
    }
    if tx.send(says(list)).await.is_err() {
        return Err(None);
    }

    // The directory ride-along (advisory; feeds derived dialing).
    let resp = request(
        conn,
        gate,
        CoordRequest {
            body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
        },
    )
    .await?;
    let mut own = None;
    if let Some(coord_response::Body::Listing(l)) = resp.body {
        let is_own = |row: &&NodeAddr| row.endpoint_id == self_addr.endpoint_id;
        own = l.entries.iter().find(is_own).cloned();
        let listing = Event::DirectoryListing {
            source: coordinator,
            entries: l.entries,
        };
        if tx.send(listing).await.is_err() {
            return Err(None);
        }
    }
    Ok(taken.then_some(own))
}

/// One request/response round-trip on a fresh stream. `Err(None)` = the
/// connection is unusable — or, checked first, refused (t13/92, `Err(Some(_))`): the
/// session closes with the refusal's code before any stream opens, so a
/// removed coordinator receives no request after the install that removed
/// it, whether a poll tick or its own `Notify` prompted the request. An
/// exchange that outlasts [`ANSWER_LIMIT`] is refused the same way.
async fn request(
    conn: &Arc<dyn MeshConn>,
    gate: &Gate,
    req: CoordRequest,
) -> Result<CoordResponse, Ended> {
    if let Some(refusal) = gate.refusal(conn.as_ref()) {
        return Err(Some(close_refused(conn.as_ref(), gate, refusal)));
    }
    let exchange = async {
        let mut stream = conn.open_stream().await.ok()?;
        write_frame(&mut stream, &req).await.ok()?;
        read_frame(&mut stream).await.ok()
    };
    match tokio::time::timeout(ANSWER_LIMIT, exchange).await {
        Ok(answer) => answer.ok_or(None),
        Err(_elapsed) => Err(Some(close_refused(
            conn.as_ref(),
            gate,
            Refusal::Unanswered,
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::COORD_ALPN;
    use proxenos_ipc::{MeshStream, MeshTransport as _, PathKind, PathMetrics};
    use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};

    const PATIENCE: Duration = Duration::from_secs(15);

    /// An installed set naming `id` as its one member (a live-fleet-shaped
    /// cert lifetime at the real clock).
    fn set_naming(id: MeshId) -> AuthorizedSet {
        let root = MeshRoot::generate();
        let cert = root
            .mint(CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: "00000000-0000-4000-8000-0000000000c0".to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: now_unix() + 30 * 86_400,
                format_version: 0,
                capability_pubkey: vec![],
                transport_key_kind: 0,
                not_before_unix: 0,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            })
            .unwrap();
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &[cert], &[]).unwrap(),
            &root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    fn installed_at(epoch: u64) -> Arc<RwLock<InstalledSnapshot>> {
        Arc::new(RwLock::new(InstalledSnapshot { bytes: None, epoch }))
    }

    type CloseRecord = Vec<(u32, Vec<u8>)>;

    /// A coordinator connection that answers nothing: it reports `metrics`
    /// as its path, records each close (and signals it), and counts every
    /// stream the client tries to open (each refused). With `then` set, the
    /// first close or refused open moves the reported path to it: the path
    /// a dead connection reads after its session ended. With `cancel_on_close`
    /// set, the first close also cancels that token: a shutdown landing just
    /// as a refusal closes the session.
    #[derive(Clone)]
    struct StubConn {
        metrics: Arc<std::sync::Mutex<PathMetrics>>,
        then: Option<PathMetrics>,
        cancel_on_close: Option<CancellationToken>,
        closes: Arc<std::sync::Mutex<CloseRecord>>,
        closed_tx: mpsc::UnboundedSender<()>,
        opens: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl StubConn {
        fn move_path(&self) {
            if let Some(then) = &self.then {
                *self.metrics.lock().unwrap() = then.clone();
            }
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for StubConn {
        fn peer_id(&self) -> MeshId {
            [7; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            COORD_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            self.metrics.lock().unwrap().clone()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            self.opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.move_path();
            Err(MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
            self.move_path();
            if let Some(token) = &self.cancel_on_close {
                token.cancel();
            }
            let _ = self.closed_tx.send(());
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    fn stub(metrics: PathMetrics) -> (StubConn, mpsc::UnboundedReceiver<()>) {
        let (closed_tx, closed_rx) = mpsc::unbounded_channel();
        (
            StubConn {
                metrics: Arc::new(std::sync::Mutex::new(metrics)),
                then: None,
                cancel_on_close: None,
                closes: Arc::default(),
                closed_tx,
                opens: Arc::default(),
            },
            closed_rx,
        )
    }

    /// t13/92 (re-admission): a client whose coordinator is not a member
    /// never dials it, however long it waits, and dials again within one
    /// poll interval once a snapshot names the coordinator again. A static
    /// entry is config: it must come back without a restart. Paused time.
    #[tokio::test(start_paused = true)]
    async fn a_parked_coordinator_client_dials_again_once_its_target_is_a_member() {
        let target = [7u8; 32];
        let (calls_tx, mut calls_rx) = mpsc::unbounded_channel::<()>();
        let dial: Dial = Box::new(move |_, _, _| {
            let _ = calls_tx.send(());
            Box::pin(async { Err(MeshError::Dial("stub".into())) })
        });
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let (tx, mut events) = mpsc::channel(8);
        let shutdown = CancellationToken::new();
        let poll = Duration::from_secs(60);
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            authorized.clone(),
            Arc::default(),
            poll,
            tx,
            shutdown.clone(),
        ));

        // A dial is a Some; a timeout (or a loop that ended) is not.
        assert!(
            !matches!(
                tokio::time::timeout(poll * 3, calls_rx.recv()).await,
                Ok(Some(()))
            ),
            "a coordinator that is not a member is never dialed"
        );
        assert!(events.try_recv().is_err(), "a parked client has no session");

        *authorized.write().unwrap() = set_naming(target);
        tokio::time::timeout(poll + PATIENCE, calls_rx.recv())
            .await
            .expect("re-admitted, the parked client dials within one poll interval")
            .expect("dial closure alive");

        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
    }

    /// t13/92 (removal mid-session): a coordinator that stops being a member
    /// once the session is up gets no request: the session closes revoked
    /// (2) before any stream opens, and the client parks rather than
    /// redialing. The dial itself removes the target, so the first request
    /// is the first check after the removal.
    #[tokio::test(start_paused = true)]
    async fn a_coordinator_removed_mid_session_gets_no_request_and_is_not_redialed() {
        let target = [7u8; 32];
        let authorized = Arc::new(RwLock::new(set_naming(target)));
        let (conn, mut closed_rx) = stub(PathMetrics::default());
        let (calls_tx, mut calls_rx) = mpsc::unbounded_channel::<()>();
        let dial: Dial = {
            let (conn, authorized) = (conn.clone(), authorized.clone());
            Box::new(move |_, _, _| {
                let _ = calls_tx.send(());
                *authorized.write().unwrap() = AuthorizedSet::default();
                let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                Box::pin(async move { Ok(conn) })
            })
        };
        let (tx, _events) = mpsc::channel(8);
        let shutdown = CancellationToken::new();
        let poll = Duration::from_secs(60);
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            authorized,
            Arc::default(),
            poll,
            tx,
            shutdown.clone(),
        ));

        tokio::time::timeout(PATIENCE, closed_rx.recv())
            .await
            .expect("the session closes")
            .expect("stub alive");
        assert_eq!(
            conn.closes.lock().unwrap().clone(),
            vec![(2, b"revoked".to_vec())]
        );
        assert_eq!(
            conn.opens.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "no request reaches a removed coordinator"
        );
        calls_rx.recv().await.expect("the one dial");
        assert!(
            !matches!(
                tokio::time::timeout(poll * 3, calls_rx.recv()).await,
                Ok(Some(()))
            ),
            "a removed coordinator is not redialed"
        );

        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
    }

    /// t13/92 (a derived client): the supervisor cancels a derived client
    /// whose coordinator stops being a member, usually before the session's
    /// next request, so the gate never runs. That close is still revoked
    /// (2); a cancel while the coordinator is a member (a directory drop, a
    /// seat shutdown) stays shutdown (0). A full event channel holds the
    /// client at its connected edge, so the cancel lands mid-session.
    #[tokio::test(start_paused = true)]
    async fn a_derived_client_cancelled_for_non_membership_closes_revoked() {
        for (member, want) in [
            (true, (crate::CLOSE_SHUTDOWN, b"shutdown".to_vec())),
            (false, (crate::CLOSE_REVOKED, b"revoked".to_vec())),
        ] {
            let target = [7u8; 32];
            let authorized = Arc::new(RwLock::new(set_naming(target)));
            let (conn, mut closed_rx) = stub(PathMetrics::default());
            let (calls_tx, mut calls_rx) = mpsc::unbounded_channel::<()>();
            let dial: Dial = {
                let conn = conn.clone();
                Box::new(move |_, _, _| {
                    let _ = calls_tx.send(());
                    let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                    Box::pin(async move { Ok(conn) })
                })
            };
            let (tx, mut events) = mpsc::channel(1);
            tx.try_send(Event::CoordinatorSession {
                id: target,
                connected: false,
            })
            .unwrap();
            let shutdown = CancellationToken::new();
            let task = tokio::spawn(run(
                dial,
                Duration::from_millis(50),
                CoordinatorPeer {
                    id: target,
                    relay_url: None,
                    hints: vec![],
                },
                vec![],
                NodeAddr::default(),
                installed_at(1),
                authorized.clone(),
                Arc::default(),
                Duration::from_secs(60),
                tx,
                shutdown.clone(),
            ));

            calls_rx.recv().await.expect("the one dial");
            if !member {
                *authorized.write().unwrap() = AuthorizedSet::default();
            }
            shutdown.cancel();
            tokio::time::timeout(PATIENCE, async { while events.recv().await.is_some() {} })
                .await
                .expect("the loop drops its event sender");
            tokio::time::timeout(PATIENCE, closed_rx.recv())
                .await
                .expect("the session closes")
                .expect("stub alive");
            assert_eq!(
                conn.closes.lock().unwrap().clone(),
                vec![want],
                "member={member}"
            );
            assert_eq!(
                conn.opens.load(std::sync::atomic::Ordering::SeqCst),
                0,
                "the cancel lands before any request"
            );
            tokio::time::timeout(PATIENCE, task)
                .await
                .expect("the loop honours shutdown")
                .unwrap();
        }
    }

    /// A coordinator connection whose every stream is one end of an
    /// in-memory pipe: the test holds the far end, so it reads each request
    /// and answers it, late, or never.
    #[derive(Clone)]
    struct PipeConn {
        far_tx: mpsc::UnboundedSender<tokio::io::DuplexStream>,
        closes: Arc<std::sync::Mutex<CloseRecord>>,
        closed_tx: mpsc::UnboundedSender<()>,
        /// Streams the coordinator opens (a Notify); none once its sender
        /// is gone.
        inbound: Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<tokio::io::DuplexStream>>>,
    }

    #[async_trait::async_trait]
    impl MeshConn for PipeConn {
        fn peer_id(&self) -> MeshId {
            [7; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            COORD_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            let (near, far) = tokio::io::duplex(64 * 1024);
            let _ = self.far_tx.send(far);
            Ok(Box::new(proxenos_ipc::PlainMeshStream::new(near)))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            match self.inbound.lock().await.recv().await {
                Some(near) => Ok(Box::new(proxenos_ipc::PlainMeshStream::new(near))),
                None => std::future::pending().await,
            }
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
            let _ = self.closed_tx.send(());
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// t13/92 (an unanswered request): a coordinator that takes the fetch
    /// and never answers cannot hold the client past its cancel. The cancel
    /// ends the session mid-request with the close any cancel gets (revoked
    /// (2) for a non-member, shutdown (0) for a member), and an answer that
    /// comes after it is never read: no snapshot or listing event.
    #[tokio::test(start_paused = true)]
    async fn a_coordinator_request_that_is_never_answered_does_not_outlive_the_cancel() {
        for (member, want) in [
            (true, (crate::CLOSE_SHUTDOWN, b"shutdown".to_vec())),
            (false, (crate::CLOSE_REVOKED, b"revoked".to_vec())),
        ] {
            let target = [7u8; 32];
            let authorized = Arc::new(RwLock::new(set_naming(target)));
            let (far_tx, mut far_rx) = mpsc::unbounded_channel();
            let (closed_tx, mut closed_rx) = mpsc::unbounded_channel();
            let conn = PipeConn {
                far_tx,
                closes: Arc::default(),
                closed_tx,
                inbound: Arc::new(tokio::sync::Mutex::new(mpsc::unbounded_channel().1)),
            };
            let dial: Dial = {
                let conn = conn.clone();
                Box::new(move |_, _, _| {
                    let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                    Box::pin(async move { Ok(conn) })
                })
            };
            let (tx, mut events) = mpsc::channel(8);
            let shutdown = CancellationToken::new();
            let task = tokio::spawn(run(
                dial,
                Duration::from_millis(50),
                CoordinatorPeer {
                    id: target,
                    relay_url: None,
                    hints: vec![],
                },
                vec![],
                NodeAddr::default(),
                installed_at(1),
                authorized.clone(),
                Arc::default(),
                Duration::from_secs(60),
                tx,
                shutdown.clone(),
            ));

            let mut far = tokio::time::timeout(PATIENCE, far_rx.recv())
                .await
                .expect("the fetch opens a stream")
                .expect("conn alive");
            let req: CoordRequest = tokio::time::timeout(PATIENCE, read_frame(&mut far))
                .await
                .expect("the fetch is written")
                .expect("a request frame");
            assert!(matches!(req.body, Some(coord_request::Body::Fetch(_))));
            if !member {
                *authorized.write().unwrap() = AuthorizedSet::default();
            }
            shutdown.cancel();
            // The late answer, written after the cancel but before the
            // client task runs again: it is already readable when the
            // session wakes, so only the cancel winning the race keeps it
            // unread (a session that finished the request would push a
            // snapshot event, which the drain below refuses).
            let late = CoordResponse {
                body: Some(coord_response::Body::Newer(crate::coord::FetchNewer {
                    snapshot: vec![1],
                })),
            };
            write_frame(&mut far, &late)
                .await
                .expect("the near end is still open until the session wakes");
            tokio::time::timeout(PATIENCE, closed_rx.recv())
                .await
                .expect("the session closes")
                .expect("conn alive");
            assert_eq!(
                conn.closes.lock().unwrap().clone(),
                vec![want],
                "member={member}"
            );
            tokio::time::timeout(PATIENCE, task)
                .await
                .expect("the loop honours shutdown")
                .unwrap();

            while let Ok(event) = events.try_recv() {
                assert!(
                    matches!(event, Event::CoordinatorSession { .. }),
                    "member={member}: only the session edges, no snapshot or listing"
                );
            }
        }
    }

    /// t13/92 (a static client, never cancelled): a coordinator that holds
    /// a fetch open, never answering it, is still closed revoked (2) after a
    /// snapshot removes it, at the session's next re-check, and the client
    /// parks rather than redialing.
    #[tokio::test(start_paused = true)]
    async fn a_static_coordinator_that_never_answers_a_fetch_is_closed_at_the_next_recheck() {
        static_coordinator_that_never_answers(false).await;
    }

    /// The same for a Notify stream the coordinator opens and never writes a
    /// frame on: the session sits in the Notify read, which no request
    /// follows, so only the re-check closes it.
    #[tokio::test(start_paused = true)]
    async fn a_static_coordinator_that_never_finishes_a_notify_is_closed_at_the_next_recheck() {
        static_coordinator_that_never_answers(true).await;
    }

    /// The two tests above: `notify` picks the read the session is held in.
    async fn static_coordinator_that_never_answers(notify: bool) {
        let answer = CoordResponse {
            body: Some(coord_response::Body::NotNewer(
                crate::coord::FetchNotNewer {},
            )),
        };
        let target = [7u8; 32];
        let authorized = Arc::new(RwLock::new(set_naming(target)));
        let (far_tx, mut far_rx) = mpsc::unbounded_channel();
        let (closed_tx, mut closed_rx) = mpsc::unbounded_channel();
        let (inbound_tx, inbound_rx) = mpsc::unbounded_channel();
        let conn = PipeConn {
            far_tx,
            closes: Arc::default(),
            closed_tx,
            inbound: Arc::new(tokio::sync::Mutex::new(inbound_rx)),
        };
        let (calls_tx, mut calls_rx) = mpsc::unbounded_channel::<()>();
        let dial: Dial = {
            let conn = conn.clone();
            Box::new(move |_, _, _| {
                let _ = calls_tx.send(());
                let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                Box::pin(async move { Ok(conn) })
            })
        };
        let (tx, _events) = mpsc::channel(8);
        let shutdown = CancellationToken::new();
        let poll = Duration::from_secs(60);
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            authorized.clone(),
            Arc::default(),
            poll,
            tx,
            shutdown.clone(),
        ));
        calls_rx.recv().await.expect("the one dial");

        // The request case leaves the first fetch unanswered. The Notify
        // case answers the first pass (fetch, directory query, publish),
        // then opens a Notify stream and never writes on it.
        let mut held = Vec::new();
        let requests = if notify { 3 } else { 1 };
        for _ in 0..requests {
            let mut far = tokio::time::timeout(PATIENCE, far_rx.recv())
                .await
                .expect("a request opens a stream")
                .expect("conn alive");
            let _: CoordRequest = tokio::time::timeout(PATIENCE, read_frame(&mut far))
                .await
                .expect("the request is written")
                .expect("a request frame");
            if notify {
                write_frame(&mut far, &answer).await.expect("answered");
            }
            held.push(far);
        }
        if notify {
            let (near, far) = tokio::io::duplex(64 * 1024);
            inbound_tx.send(near).expect("conn alive");
            held.push(far);
        }

        *authorized.write().unwrap() = AuthorizedSet::default();
        tokio::time::timeout(poll + PATIENCE, closed_rx.recv())
            .await
            .expect("the session closes")
            .expect("conn alive");
        assert_eq!(
            conn.closes.lock().unwrap().clone(),
            vec![(crate::CLOSE_REVOKED, b"revoked".to_vec())],
            "notify={notify}"
        );
        assert!(
            !matches!(
                tokio::time::timeout(poll * 3, calls_rx.recv()).await,
                Ok(Some(()))
            ),
            "notify={notify}: a removed coordinator is not redialed"
        );

        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
        drop(held);
    }

    /// One client run over [`PipeConn`]s against a member coordinator the test
    /// plays: every dial hands back the same connection and is counted.
    struct PipeRig {
        conn: PipeConn,
        far_rx: mpsc::UnboundedReceiver<tokio::io::DuplexStream>,
        inbound_tx: mpsc::UnboundedSender<tokio::io::DuplexStream>,
        closed_rx: mpsc::UnboundedReceiver<()>,
        calls_rx: mpsc::UnboundedReceiver<()>,
        _events: mpsc::Receiver<Event>,
        ceiling: Arc<RwLock<RelayCeiling>>,
        installed: Arc<RwLock<InstalledSnapshot>>,
        shutdown: CancellationToken,
        task: tokio::task::JoinHandle<()>,
    }

    impl PipeRig {
        fn start(poll: Duration) -> Self {
            let target = [7u8; 32];
            let (far_tx, far_rx) = mpsc::unbounded_channel();
            let (closed_tx, closed_rx) = mpsc::unbounded_channel();
            let (inbound_tx, inbound_rx) = mpsc::unbounded_channel();
            let conn = PipeConn {
                far_tx,
                closes: Arc::default(),
                closed_tx,
                inbound: Arc::new(tokio::sync::Mutex::new(inbound_rx)),
            };
            let (calls_tx, calls_rx) = mpsc::unbounded_channel();
            let dial: Dial = {
                let conn = conn.clone();
                Box::new(move |_, _, _| {
                    let _ = calls_tx.send(());
                    let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                    Box::pin(async move { Ok(conn) })
                })
            };
            let (tx, _events) = mpsc::channel(256);
            let ceiling: Arc<RwLock<RelayCeiling>> = Arc::default();
            let installed = installed_at(1);
            let shutdown = CancellationToken::new();
            let task = tokio::spawn(run(
                dial,
                Duration::from_millis(50),
                CoordinatorPeer {
                    id: target,
                    relay_url: None,
                    hints: vec![],
                },
                vec![],
                NodeAddr {
                    endpoint_id: vec![9; 32],
                    services: vec![crate::PRESENCE_SERVICE.into()],
                    ..NodeAddr::default()
                },
                installed.clone(),
                Arc::new(RwLock::new(set_naming(target))),
                ceiling.clone(),
                poll,
                tx,
                shutdown.clone(),
            ));
            Self {
                conn,
                far_rx,
                inbound_tx,
                closed_rx,
                calls_rx,
                _events,
                ceiling,
                installed,
                shutdown,
                task,
            }
        }

        /// The client's next request, read whole, and the stream to answer on.
        async fn request(&mut self) -> (CoordRequest, tokio::io::DuplexStream) {
            let mut far = tokio::time::timeout(PATIENCE, self.far_rx.recv())
                .await
                .expect("a request opens a stream")
                .expect("conn alive");
            let req = tokio::time::timeout(PATIENCE, read_frame(&mut far))
                .await
                .expect("the request is written")
                .expect("a request frame");
            (req, far)
        }

        /// Answer the first pass (fetch, directory query, self-publish), each
        /// request `after` it was read.
        async fn answer_first_pass(&mut self, after: Duration) {
            for _ in 0..3 {
                let (_, mut far) = self.request().await;
                tokio::time::sleep(after).await;
                write_frame(&mut far, &not_newer())
                    .await
                    .expect("the client still waits for the answer");
            }
        }

        /// This seat has a new member list, whose one byte is its epoch.
        fn installs(&self, epoch: u8) {
            *self.installed.write().unwrap() = InstalledSnapshot {
                bytes: Some(vec![epoch]),
                epoch: epoch.into(),
            };
        }

        fn closes(&self) -> CloseRecord {
            self.conn.closes.lock().unwrap().clone()
        }

        /// How many dials the client has made since the last call.
        fn dials(&mut self) -> usize {
            std::iter::from_fn(|| self.calls_rx.try_recv().ok()).count()
        }

        async fn stop(self) {
            self.shutdown.cancel();
            tokio::time::timeout(PATIENCE, self.task)
                .await
                .expect("the loop honours shutdown")
                .unwrap();
        }
    }

    /// What a coordinator that answers keeps of the client's own entry, and what
    /// it refuses.
    #[derive(Default)]
    struct Directory {
        row: Option<NodeAddr>,
        /// When each publish came, and the relay it named.
        publishes: Vec<(tokio::time::Instant, Option<String>)>,
        /// A fetch was taken, so directory requests are too.
        bound: bool,
        /// Directory requests to publish that came before that.
        early: usize,
        /// How many more fetches are refused, and how many more publishes.
        refuse_fetches: usize,
        refuse_publishes: usize,
        /// Why a fetch is refused, if not for the bad reason.
        no_fetch: Option<&'static str>,
        /// The next request gets no answer and its stream ends, so the client redials.
        hang_up: bool,
        /// Keeps an entry without its services, as an older build would a field
        /// that it does not know.
        drops_a_field: bool,
        /// Its member list is older than the client's, until it takes that one.
        behind: bool,
        /// How many more member lists are refused.
        refuse_lists: usize,
        /// How many of those are refused as busy first.
        busy: usize,
        /// A member list gets no answer and its stream ends, so the client redials.
        cut_lists: bool,
        /// When each member list came, and its epoch.
        lists: Vec<(tokio::time::Instant, u8)>,
        /// When each fetch came, and each directory query.
        fetches: Vec<tokio::time::Instant>,
        queries: Vec<tokio::time::Instant>,
    }

    /// A reason that a log reader or a terminal would follow, and too long.
    fn a_bad_reason() -> String {
        format!("entry\nover\u{1b}[31m{}", "x".repeat(200))
    }

    /// The same as the log is to show it: cut, and nothing in it to follow.
    fn a_bad_reason_shown() -> String {
        format!(r"entry\nover\u{{1b}}[31m{}", "x".repeat(113))
    }

    impl Directory {
        /// Answers the client's requests for `time`, as the serving side does: no
        /// directory request is taken before a fetch was.
        async fn serve(&mut self, rig: &mut PipeRig, time: Duration) {
            use coord_request::Body as Asked;
            use coord_response::Body as Answer;
            let end = tokio::time::Instant::now() + time;
            while let Ok(far) = tokio::time::timeout_at(end, rig.far_rx.recv()).await {
                let mut far = far.expect("conn alive");
                let asked: CoordRequest = read_frame(&mut far).await.expect("a request frame");
                if std::mem::take(&mut self.hang_up) {
                    continue;
                }
                let refused = |reason: &str| {
                    Answer::DirRefused(crate::coord::DirectoryRefused {
                        reason: reason.into(),
                    })
                };
                let asked = asked.body.expect("a body");
                let now = tokio::time::Instant::now();
                match asked {
                    Asked::Fetch(_) => self.fetches.push(now),
                    Asked::DirQuery(_) => self.queries.push(now),
                    _ => {}
                }
                let answer = match asked {
                    Asked::Fetch(_) if self.refuse_fetches > 0 => {
                        self.refuse_fetches -= 1;
                        let reason = self.no_fetch.map_or_else(a_bad_reason, str::to_owned);
                        Answer::FetchRefused(crate::coord::FetchRefused { reason })
                    }
                    Asked::Fetch(_) => {
                        self.bound = true;
                        if self.behind {
                            Answer::SendMeYours(crate::coord::FetchSendMeYours {})
                        } else {
                            nothing_newer()
                        }
                    }
                    asked if !self.bound => {
                        self.early += usize::from(matches!(asked, Asked::DirPublish(_)));
                        refused("directory before fetch")
                    }
                    Asked::DirQuery(_) => {
                        let other = NodeAddr {
                            endpoint_id: vec![8; 32],
                            ..NodeAddr::default()
                        };
                        Answer::Listing(crate::coord::DirectoryListing {
                            entries: std::iter::once(other).chain(self.row.clone()).collect(),
                        })
                    }
                    Asked::DirPublish(p) => {
                        let mut entry = p.entry.expect("an entry");
                        self.publishes
                            .push((tokio::time::Instant::now(), entry.relay_url.clone()));
                        if self.refuse_publishes > 0 {
                            self.refuse_publishes -= 1;
                            refused(&a_bad_reason())
                        } else {
                            if self.drops_a_field {
                                entry.services.clear();
                            }
                            self.row = Some(entry);
                            Answer::DirAck(crate::coord::DirectoryAck {})
                        }
                    }
                    Asked::Publish(p) => {
                        let epoch = p.snapshot[0];
                        self.lists.push((now, epoch));
                        if self.cut_lists {
                            continue;
                        }
                        if self.refuse_lists > 0 {
                            self.refuse_lists -= 1;
                            let reason = if self.busy > 0 {
                                self.busy -= 1;
                                "busy".into()
                            } else {
                                a_bad_reason()
                            };
                            Answer::PublishRefused(crate::coord::PublishRefused { reason })
                        } else {
                            self.behind = false;
                            Answer::Installed(crate::coord::PublishInstalled {
                                epoch: epoch.into(),
                            })
                        }
                    }
                };
                let answer = CoordResponse { body: Some(answer) };
                write_frame(&mut far, &answer)
                    .await
                    .expect("the client waits");
            }
        }

        fn relay(&self) -> Option<&str> {
            self.row.as_ref()?.relay_url.as_deref()
        }
    }

    /// The relays that a list authorizes, installed at `epoch`.
    fn authorize(rig: &PipeRig, epoch: u64, url: &str) {
        let entry = proxenos_mesh_cert::RelayEntry {
            name: "one".into(),
            url: url.into(),
            roles: proxenos_mesh_cert::RELAY_ROLE_RELAY,
            region: String::new(),
        };
        *rig.ceiling.write().unwrap() = RelayCeiling {
            epoch,
            effective: crate::relays::effective_relays(&[entry], None),
            bootstrap_self: None,
        };
    }

    /// How many warnings carry the coordinator's bad reason, cut and escaped.
    fn warned_of_the_bad_reason(log: &crate::carrier::testing::Warns) -> usize {
        let shown = a_bad_reason_shown();
        let lines = log.logged();
        lines.iter().filter(|(_, reason)| *reason == shown).count()
    }

    /// The waits between the times.
    fn waits(at: impl IntoIterator<Item = tokio::time::Instant>) -> Vec<Duration> {
        let at: Vec<_> = at.into_iter().collect();
        at.windows(2).map(|w| w[1] - w[0]).collect()
    }

    /// A list that changes this seat's first relay while the session stays open
    /// changes its entry at the coordinator too, over that session. With nothing
    /// changed, no poll publishes again.
    #[tokio::test(start_paused = true)]
    async fn a_changed_relay_is_published_again_over_the_open_session() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut directory = Directory::default();
        authorize(&rig, 1, "https://old.example");
        directory.serve(&mut rig, Duration::from_secs(100)).await;
        assert_eq!(directory.relay(), Some("https://old.example"));
        assert_eq!(directory.publishes.len(), 1, "20 polls, nothing changed");

        authorize(&rig, 2, "https://new.example");
        directory.serve(&mut rig, Duration::from_secs(6)).await;
        assert_eq!(directory.relay(), Some("https://new.example"));
        directory.serve(&mut rig, Duration::from_secs(100)).await;
        assert_eq!(directory.publishes.len(), 2, "once for each entry");
        assert_eq!(rig.dials(), 1, "one session");
        rig.stop().await;
    }

    /// A session whose first fetches are refused, as a hosted coordinator refuses a
    /// seat whose slot is not ready, publishes once a later fetch is taken.
    #[tokio::test(start_paused = true)]
    async fn an_entry_is_published_after_the_first_fetch_that_is_taken() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut directory = Directory {
            refuse_fetches: 2,
            ..Directory::default()
        };
        authorize(&rig, 1, "https://one.example");
        directory.serve(&mut rig, Duration::from_secs(11)).await;
        assert_eq!(directory.early, 0, "none before a fetch that is taken");
        assert_eq!(directory.relay(), Some("https://one.example"));
        rig.stop().await;
    }

    /// A refused publish is tried again, with a growing wait, until it is taken.
    #[tokio::test(start_paused = true)]
    async fn a_refused_entry_is_published_again_until_it_is_taken() {
        let mut rig = PipeRig::start(Duration::from_secs(1));
        let mut directory = Directory {
            refuse_publishes: 4,
            ..Directory::default()
        };
        authorize(&rig, 1, "https://one.example");
        directory.serve(&mut rig, Duration::from_secs(60)).await;
        assert_eq!(directory.relay(), Some("https://one.example"));
        assert_eq!(directory.publishes.len(), 5, "four refused and one taken");
        let waits = waits(directory.publishes.iter().map(|(at, _)| *at));
        assert!(
            waits.is_sorted() && waits[3] >= Duration::from_secs(8),
            "{waits:?}"
        );
        rig.stop().await;
    }

    /// An entry that a coordinator refuses for good is tried about once a minute, and
    /// the log says so once, with the coordinator's reason. One that changes in
    /// between is tried at the next poll.
    #[tokio::test(start_paused = true)]
    async fn an_entry_refused_for_good_is_tried_about_once_a_minute() {
        let log = crate::carrier::testing::Warns::default();
        let _logged = tracing::subscriber::set_default(log.clone());
        let warned = || warned_of_the_bad_reason(&log);

        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut directory = Directory {
            refuse_publishes: usize::MAX,
            ..Directory::default()
        };
        directory.serve(&mut rig, Duration::from_secs(600)).await;
        let n = directory.publishes.len();
        assert!((12..=16).contains(&n), "{n} in ten minutes");
        assert_eq!(rig.dials(), 1, "a refusal does not end the session");
        assert_eq!(warned(), 1, "one line in ten minutes");

        authorize(&rig, 1, "https://one.example");
        directory.serve(&mut rig, Duration::from_secs(6)).await;
        let last = directory.publishes.last().expect("published");
        assert_eq!(last.1.as_deref(), Some("https://one.example"));
        assert_eq!(warned(), 2, "one for each entry");
        directory.refuse_publishes = 0;
        directory.serve(&mut rig, Duration::from_secs(11)).await;
        let taken = "own directory entry taken".to_string();
        assert!(log.said().contains(&taken), "{:?}", log.said());
        rig.stop().await;
    }

    /// A coordinator behind this seat that refuses its member list for good gets that
    /// list about once a minute, and the log says so once.
    #[tokio::test(start_paused = true)]
    async fn a_list_refused_for_good_is_sent_about_once_a_minute() {
        let log = crate::carrier::testing::Warns::default();
        let _logged = tracing::subscriber::set_default(log.clone());
        let mut rig = PipeRig::start(Duration::from_secs(5));
        rig.installs(5);
        let mut directory = Directory {
            behind: true,
            refuse_lists: usize::MAX,
            ..Directory::default()
        };
        directory.serve(&mut rig, Duration::from_secs(600)).await;
        let n = directory.lists.len();
        assert!((12..=16).contains(&n), "{n} in ten minutes");
        assert_eq!(rig.dials(), 1, "a refusal does not end the session");
        assert_eq!(warned_of_the_bad_reason(&log), 1, "{:?}", log.logged());
        rig.stop().await;
    }

    /// The wait is the refused list's alone: a newer one goes at the next poll, and a
    /// refusal of that one is said again.
    #[tokio::test(start_paused = true)]
    async fn a_newer_list_is_sent_at_the_next_poll_after_a_refused_one() {
        let log = crate::carrier::testing::Warns::default();
        let _logged = tracing::subscriber::set_default(log.clone());
        let mut rig = PipeRig::start(Duration::from_secs(5));
        rig.installs(5);
        let mut directory = Directory {
            behind: true,
            refuse_lists: usize::MAX,
            ..Directory::default()
        };
        // Between two polls, and past the short waits: each is a minute or more now.
        directory.serve(&mut rig, Duration::from_secs(102)).await;
        let before = directory.lists.len();
        while directory.lists.len() == before {
            assert!(directory.fetches.len() < 50, "never: it is sent again");
            directory.serve(&mut rig, Duration::from_secs(5)).await;
        }
        let refused = directory.lists.last().expect("just now").0;
        rig.installs(6);
        let installed = tokio::time::Instant::now();
        let waits = before >= 7 && installed - refused < Duration::from_secs(5);
        assert!(waits, "the old one waits still, for most of a minute");
        directory.serve(&mut rig, Duration::from_secs(100)).await;
        let sent = directory.lists.iter().find(|(_, epoch)| *epoch == 6);
        let waited = sent.expect("the newer list is sent").0 - installed;
        assert!(waited <= Duration::from_secs(5), "{waited:?}");
        assert_eq!(warned_of_the_bad_reason(&log), 2, "one for each list");
        rig.stop().await;
    }

    /// A list that is refused for another reason than before is a warning again, and the
    /// wait goes on growing: a relay that was busy says later what is wrong with the list.
    #[tokio::test(start_paused = true)]
    async fn another_reason_for_the_same_list_is_a_warning_and_the_wait_goes_on() {
        let log = crate::carrier::testing::Warns::default();
        let _logged = tracing::subscriber::set_default(log.clone());
        let mut rig = PipeRig::start(Duration::from_secs(5));
        rig.installs(5);
        let mut directory = Directory {
            behind: true,
            refuse_lists: usize::MAX,
            // Past the first waits, which are all one poll long.
            busy: 4,
            ..Directory::default()
        };
        directory.serve(&mut rig, Duration::from_secs(62)).await;
        let said: Vec<_> = log.logged().into_iter().map(|(_, reason)| reason).collect();
        assert_eq!(said, ["busy".to_string(), a_bad_reason_shown()]);
        let sent = waits(directory.lists.iter().map(|(at, _)| *at));
        assert!(sent.is_sorted(), "{sent:?}");
        assert!(sent.last() >= Some(&Duration::from_secs(16)), "{sent:?}");
        rig.stop().await;
    }

    /// A refused list is sent again, with a growing wait, until it is taken, and then
    /// no more; the log says once that it was. The polls go on meanwhile, each with its
    /// directory query.
    #[tokio::test(start_paused = true)]
    async fn a_refused_list_is_sent_with_a_growing_wait_until_it_is_taken() {
        let log = crate::carrier::testing::Warns::default();
        let _logged = tracing::subscriber::set_default(log.clone());
        let poll = Duration::from_secs(5);
        let mut rig = PipeRig::start(poll);
        rig.installs(5);
        let mut directory = Directory {
            behind: true,
            refuse_lists: 4,
            ..Directory::default()
        };
        directory.serve(&mut rig, Duration::from_secs(100)).await;
        assert!(!directory.behind, "taken in the end");
        let said = log.said();
        let taken = said
            .iter()
            .filter(|line| *line == "the coordinator has the member list now");
        assert_eq!(taken.count(), 1, "{said:?}");
        assert_eq!(directory.lists.len(), 5, "four refused and one taken");
        let sent = waits(directory.lists.iter().map(|(at, _)| *at));
        assert!(
            sent.is_sorted() && sent[3] >= Duration::from_secs(8),
            "{sent:?}"
        );
        for asked in [directory.fetches, directory.queries] {
            let asked = waits(asked);
            assert!(asked.len() >= 18, "{}", asked.len());
            assert!(asked.iter().all(|wait| *wait == poll), "{asked:?}");
        }
        rig.stop().await;
    }

    /// A coordinator that refuses each fetch is one warning for each reason, however
    /// many polls and sessions hear it. The log says once that it is over, also where the
    /// session ends right after, and a refusal after that is a warning again.
    #[tokio::test(start_paused = true)]
    async fn a_fetch_refused_for_good_is_one_warning_until_one_is_taken() {
        let log = crate::carrier::testing::Warns::default();
        let _logged = tracing::subscriber::set_default(log.clone());
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut directory = Directory {
            refuse_fetches: usize::MAX,
            ..Directory::default()
        };
        directory.serve(&mut rig, Duration::from_secs(47)).await;
        assert_eq!(directory.fetches.len(), 10, "every poll asks");
        directory.hang_up = true;
        directory.serve(&mut rig, Duration::from_secs(30)).await;
        assert_eq!(
            rig.dials(),
            2,
            "the session ended, and the next one asks too"
        );
        assert!(directory.fetches.len() >= 13, "{}", directory.fetches.len());
        // Each step is longer than a poll. Another reason, then fetches that are taken,
        // then the same reason again.
        let step = Duration::from_secs(12);
        directory.no_fetch = Some("unknown authority");
        directory.serve(&mut rig, step).await;
        directory.refuse_fetches = 0;
        directory.serve(&mut rig, step).await;
        directory.refuse_fetches = usize::MAX;
        directory.serve(&mut rig, step).await;
        // Fetches are taken, and each session ends on the list that this seat sends.
        rig.installs(5);
        (directory.behind, directory.cut_lists) = (true, true);
        directory.refuse_fetches = 0;
        directory.serve(&mut rig, step).await;
        assert!(directory.lists.len() >= 2, "{:?}", directory.lists);
        directory.refuse_fetches = usize::MAX;
        directory.serve(&mut rig, step).await;
        let warned: Vec<_> = log.logged().into_iter().map(|(_, reason)| reason).collect();
        let other = || "unknown authority".to_string();
        assert_eq!(warned, [a_bad_reason_shown(), other(), other(), other()]);
        let said = log.said();
        let over = said
            .iter()
            .filter(|line| *line == "the coordinator answers this seat's fetches again");
        assert_eq!(over.count(), 2, "{said:?}");
        rig.stop().await;
    }

    /// The longest fixed reason of a hosted relay, by its own text (agora's
    /// `a_list_far_too_large_hears_why_from_a_real_relay`), is not cut.
    #[test]
    fn a_hosted_relays_longest_reason_is_shown_whole() {
        let reason =
            "too large: a hosted relay takes a list of at most 2048 certificates and 1 MiB";
        assert_eq!(shown(reason), reason);
    }

    /// owed/release-readiness/t13/190: a coordinator's reason reaches the log cut and
    /// escaped, whether it refused a fetch or a member list.
    #[tokio::test(start_paused = true)]
    async fn the_reason_of_a_refused_fetch_and_of_a_refused_list_is_cut_and_escaped() {
        for (row, mut directory) in [
            (
                "coordinator fetch refused",
                Directory {
                    refuse_fetches: 1,
                    ..Directory::default()
                },
            ),
            (
                "reconciliation publish refused",
                Directory {
                    behind: true,
                    refuse_lists: 1,
                    ..Directory::default()
                },
            ),
        ] {
            let log = crate::carrier::testing::Warns::default();
            let _logged = tracing::subscriber::set_default(log.clone());
            let mut rig = PipeRig::start(Duration::from_secs(5));
            rig.installs(5);
            directory.serve(&mut rig, Duration::from_secs(4)).await;
            assert!(log.said().iter().any(|line| line == row), "{row}");
            assert_eq!(
                log.logged(),
                [(String::new(), a_bad_reason_shown())],
                "{row}"
            );
            rig.stop().await;
        }
    }

    /// A coordinator that does not list the entry as it was published, an older build
    /// that drops a field say, is asked about once a minute, and keeps the row.
    #[tokio::test(start_paused = true)]
    async fn an_entry_that_is_never_listed_whole_is_tried_about_once_a_minute() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut directory = Directory {
            drops_a_field: true,
            ..Directory::default()
        };
        directory.serve(&mut rig, Duration::from_secs(600)).await;
        let n = directory.publishes.len();
        assert!((12..=16).contains(&n), "{n} in ten minutes");
        assert!(directory.row.is_some());
        rig.stop().await;
    }

    /// A coordinator that loses this seat's entry while the session goes on gets it
    /// again.
    #[tokio::test(start_paused = true)]
    async fn an_entry_that_the_coordinator_lost_is_published_again() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut directory = Directory::default();
        authorize(&rig, 1, "https://one.example");
        directory.serve(&mut rig, Duration::from_secs(20)).await;
        assert!(directory.row.take().is_some(), "published");
        directory.serve(&mut rig, Duration::from_secs(6)).await;
        assert_eq!(directory.relay(), Some("https://one.example"));
        assert_eq!(rig.dials(), 1, "over the same session");
        rig.stop().await;
    }

    /// An answer the client takes for any request: nothing newer for a fetch,
    /// and nothing it acts on for the other two.
    fn not_newer() -> CoordResponse {
        CoordResponse {
            body: Some(coord_response::Body::NotNewer(
                crate::coord::FetchNotNewer {},
            )),
        }
    }

    /// owed/release-readiness/t13/116: a member coordinator that takes a
    /// request and never answers it is closed at exactly `ANSWER_LIMIT` and
    /// dialed again. Paused time, so the bound is read, not waited for.
    #[tokio::test(start_paused = true)]
    async fn a_member_coordinator_that_never_answers_a_request_is_closed_at_the_limit() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let (_, held) = rig.request().await;
        closed_at_the_limit_and_redialed(rig).await;
        drop(held);
    }

    /// The same for a `Notify` stream it opens and never writes a frame on.
    #[tokio::test(start_paused = true)]
    async fn a_member_coordinator_that_never_finishes_a_notify_is_closed_at_the_limit() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        rig.answer_first_pass(Duration::ZERO).await;
        let (near, held) = tokio::io::duplex(64 * 1024);
        rig.inbound_tx.send(near).expect("conn alive");
        closed_at_the_limit_and_redialed(rig).await;
        drop(held);
    }

    /// The two tests above, from the moment the client starts its wait.
    async fn closed_at_the_limit_and_redialed(mut rig: PipeRig) {
        assert_eq!(rig.dials(), 1, "one session so far");
        let started = tokio::time::Instant::now();
        tokio::time::timeout(ANSWER_LIMIT * 2, rig.closed_rx.recv())
            .await
            .expect("the session closes")
            .expect("conn alive");
        assert_eq!(started.elapsed(), ANSWER_LIMIT);
        assert_eq!(
            rig.closes(),
            vec![(crate::CLOSE_PROTOCOL_ERROR, b"request-deadline".to_vec())]
        );
        tokio::time::timeout(PATIENCE, rig.calls_rx.recv())
            .await
            .expect("the client dials again")
            .expect("dial closure alive");
        rig.stop().await;
    }

    /// The limit is per exchange, and a slow answer inside it is taken: three
    /// requests, each answered after 74 s, leave the session up although
    /// together they take three times as long, and the next poll comes on the
    /// same connection. The 74 s is written out, so a shorter limit fails here.
    #[tokio::test(start_paused = true)]
    async fn answers_just_inside_the_limit_keep_the_session() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        rig.answer_first_pass(Duration::from_secs(74)).await;
        let (next, _held) = rig.request().await;
        assert!(matches!(next.body, Some(coord_request::Body::Fetch(_))));
        assert!(rig.closes().is_empty(), "got {:?}", rig.closes());
        assert_eq!(rig.dials(), 1, "the session was never redialed");
        rig.stop().await;
    }

    /// Nothing asked, nothing overdue: between polls further apart than the
    /// limit, an idle session stays up.
    #[tokio::test(start_paused = true)]
    async fn an_idle_session_outlives_the_answer_limit() {
        let poll = ANSWER_LIMIT * 4;
        let mut rig = PipeRig::start(poll);
        rig.answer_first_pass(Duration::ZERO).await;
        tokio::time::sleep(poll - Duration::from_secs(1)).await;
        assert!(rig.closes().is_empty(), "got {:?}", rig.closes());
        let (next, _held) = rig.request().await;
        assert!(matches!(next.body, Some(coord_request::Body::Fetch(_))));
        assert_eq!(rig.dials(), 1, "the session was never redialed");
        rig.stop().await;
    }

    /// t13/92 case 2: a member coordinator whose live session's selected
    /// path transits a relay outside the installed ceiling closes
    /// relay-deauthorized (5) before its next request, as the registry
    /// sweep closes a seat connection on the same path. The relay here is a
    /// stub's report, not a relay: no live relayed path is run.
    #[tokio::test(start_paused = true)]
    async fn a_coordinator_session_on_a_relay_outside_the_ceiling_closes_relay_deauthorized() {
        let target = [7u8; 32];
        let (conn, mut closed_rx) = stub(PathMetrics {
            path_kind: PathKind::Relay,
            relay_url: Some("https://relay.example.test/".to_string()),
            ..PathMetrics::default()
        });
        let dial: Dial = {
            let conn = conn.clone();
            Box::new(move |_, _, _| {
                let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                Box::pin(async move { Ok(conn) })
            })
        };
        // Installed with an empty effective set: the signed LAN-only
        // posture, where every relay is outside the ceiling.
        let ceiling = Arc::new(RwLock::new(RelayCeiling {
            epoch: 1,
            ..RelayCeiling::default()
        }));
        let (tx, _events) = mpsc::channel(64);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            Arc::new(RwLock::new(set_naming(target))),
            ceiling,
            Duration::from_secs(60),
            tx,
            shutdown.clone(),
        ));

        tokio::time::timeout(PATIENCE, closed_rx.recv())
            .await
            .expect("the session closes")
            .expect("stub alive");
        assert_eq!(
            conn.closes.lock().unwrap().first().cloned(),
            Some((5, b"relay-deauthorized".to_vec()))
        );
        assert_eq!(
            conn.opens.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "no request rides a de-authorized relay"
        );

        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
    }

    /// A refusal that closed the session is the session's ONE close, even
    /// when shutdown is cancelled at that same moment: `run` adds no second
    /// close with a code chosen from a fresh read. The stub cancels shutdown
    /// inside the refusal's own close, so the cancel lands between that
    /// close and `run`'s shutdown check every time.
    #[tokio::test(start_paused = true)]
    async fn a_refused_session_is_closed_once_when_shutdown_lands_with_the_refusal() {
        let target = [7u8; 32];
        let shutdown = CancellationToken::new();
        let (mut conn, _closed_rx) = stub(PathMetrics {
            path_kind: PathKind::Relay,
            relay_url: Some("https://relay.example.test/".to_string()),
            ..PathMetrics::default()
        });
        conn.cancel_on_close = Some(shutdown.clone());
        let dial: Dial = {
            let conn = conn.clone();
            Box::new(move |_, _, _| {
                let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                Box::pin(async move { Ok(conn) })
            })
        };
        let ceiling = Arc::new(RwLock::new(RelayCeiling {
            epoch: 1,
            ..RelayCeiling::default()
        }));
        let (tx, _events) = mpsc::channel(64);
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            Arc::new(RwLock::new(set_naming(target))),
            ceiling,
            Duration::from_secs(60),
            tx,
            shutdown.clone(),
        ));

        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
        assert_eq!(
            *conn.closes.lock().unwrap(),
            vec![(5, b"relay-deauthorized".to_vec())],
            "the refusal's close is the only close"
        );
    }

    /// t13/92 case 2, over time: a coordinator reachable only over a relay
    /// outside the ceiling is redialed with a GROWING backoff, so each close
    /// costs more wait than the last. Reset to attempt 1 after every such
    /// close, the client dials and closes about once a second for good.
    /// Paused time: 70 s of backoff (1, 2, 4, 8, 16, 32 s bases, jittered)
    /// leaves room for at most 7 dials; a reset backoff makes more than 50.
    #[tokio::test(start_paused = true)]
    async fn a_coordinator_only_reachable_over_a_dropped_relay_is_redialed_with_a_growing_backoff()
    {
        let target = [7u8; 32];
        let (conn, _closed_rx) = stub(PathMetrics {
            path_kind: PathKind::Relay,
            relay_url: Some("https://relay.example.test/".to_string()),
            ..PathMetrics::default()
        });
        let dials = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let dial: Dial = {
            let conn = conn.clone();
            let dials = dials.clone();
            Box::new(move |_, _, _| {
                dials.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                Box::pin(async move { Ok(conn) })
            })
        };
        let ceiling = Arc::new(RwLock::new(RelayCeiling {
            epoch: 1,
            ..RelayCeiling::default()
        }));
        let (tx, _events) = mpsc::channel(256);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            Arc::new(RwLock::new(set_naming(target))),
            ceiling,
            Duration::from_secs(60),
            tx,
            shutdown.clone(),
        ));

        tokio::time::sleep(Duration::from_secs(70)).await;
        let n = dials.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            n >= 2,
            "a relay-deauthorized close is redialed: {n} dial(s)"
        );
        assert!(
            n <= 7,
            "the backoff grows after each relay-deauthorized close: {n} dials in 70 s"
        );
        assert!(
            conn.closes
                .lock()
                .unwrap()
                .iter()
                .all(|c| *c == (5, b"relay-deauthorized".to_vec())),
            "every session closes relay-deauthorized"
        );

        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
    }

    /// Runs one client against `conn` for 70 s of paused time under an
    /// installed LAN-only ceiling (every relay outside it), each dial handing
    /// back `conn` with its path reset to `at_dial`; returns the dial count.
    async fn dials_in_70s(conn: StubConn, at_dial: PathMetrics) -> usize {
        let target = [7u8; 32];
        let dials = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let dial: Dial = {
            let dials = dials.clone();
            Box::new(move |_, _, _| {
                dials.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                *conn.metrics.lock().unwrap() = at_dial.clone();
                let conn: Box<dyn MeshConn> = Box::new(conn.clone());
                Box::pin(async move { Ok(conn) })
            })
        };
        let ceiling = Arc::new(RwLock::new(RelayCeiling {
            epoch: 1,
            ..RelayCeiling::default()
        }));
        let (tx, _events) = mpsc::channel(256);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            Arc::new(RwLock::new(set_naming(target))),
            ceiling,
            Duration::from_secs(60),
            tx,
            shutdown.clone(),
        ));
        tokio::time::sleep(Duration::from_secs(70)).await;
        let n = dials.load(std::sync::atomic::Ordering::SeqCst);
        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
        n
    }

    /// The backoff follows the refusal that CLOSED the session, not a fresh
    /// read of the path afterwards: a session closed relay-deauthorized
    /// still grows the wait when the dead connection's path then reads
    /// direct. Read again, the reset makes about one dial a second.
    #[tokio::test(start_paused = true)]
    async fn a_relay_refusal_grows_the_wait_even_if_the_path_then_reads_direct() {
        let relay = PathMetrics {
            path_kind: PathKind::Relay,
            relay_url: Some("https://relay.example.test/".to_string()),
            ..PathMetrics::default()
        };
        let (mut conn, _closed_rx) = stub(relay.clone());
        conn.then = Some(PathMetrics {
            path_kind: PathKind::Direct,
            ..PathMetrics::default()
        });
        let n = dials_in_70s(conn.clone(), relay).await;
        assert!(
            (2..=7).contains(&n),
            "a relay-deauthorized close grows the wait: {n} dials in 70 s"
        );
        assert!(
            conn.closes
                .lock()
                .unwrap()
                .iter()
                .all(|c| *c == (5, b"relay-deauthorized".to_vec())),
            "every session closes relay-deauthorized"
        );
    }

    /// The other way round: a session that ended on a lost connection, with
    /// no refusal, resets the wait even when the dead connection's path then
    /// reads as a relay outside the ceiling. Read again, that loss would
    /// count as a relay refusal and the wait would grow.
    #[tokio::test(start_paused = true)]
    async fn a_lost_session_resets_the_wait_even_if_the_path_then_reads_a_dropped_relay() {
        let direct = PathMetrics {
            path_kind: PathKind::Direct,
            ..PathMetrics::default()
        };
        let (mut conn, _closed_rx) = stub(direct.clone());
        conn.then = Some(PathMetrics {
            path_kind: PathKind::Relay,
            relay_url: Some("https://relay.example.test/".to_string()),
            ..PathMetrics::default()
        });
        let n = dials_in_70s(conn.clone(), direct).await;
        assert!(
            n >= 30,
            "a lost session resets the wait to about a second: {n} dials in 70 s"
        );
        assert!(
            conn.closes.lock().unwrap().is_empty(),
            "no session was refused"
        );
    }

    /// A coordinator that answers a session's first requests from a script and
    /// then ends the next stream unanswered. The connection's own end follows
    /// `end_after` that stream's, with the cause given; with no end, the
    /// connection stays open.
    #[derive(Clone)]
    struct EndingConn {
        answers: Arc<std::sync::Mutex<std::collections::VecDeque<coord_response::Body>>>,
        end: Option<(Duration, CloseCause)>,
        stream_ended: CancellationToken,
        closes: Arc<std::sync::Mutex<CloseRecord>>,
    }

    impl EndingConn {
        fn new(answers: &[coord_response::Body], end: Option<(Duration, CloseCause)>) -> Self {
            Self {
                answers: Arc::new(std::sync::Mutex::new(answers.iter().cloned().collect())),
                end,
                stream_ended: CancellationToken::new(),
                closes: Arc::default(),
            }
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for EndingConn {
        fn peer_id(&self) -> MeshId {
            [7; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            COORD_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            let (near, mut far) = tokio::io::duplex(64 * 1024);
            let answer = self.answers.lock().unwrap().pop_front();
            let stream_ended = self.stream_ended.clone();
            tokio::spawn(async move {
                let _ = read_frame::<_, CoordRequest>(&mut far).await;
                match answer {
                    Some(body) => {
                        let _ = write_frame(&mut far, &CoordResponse { body: Some(body) }).await;
                    }
                    None => stream_ended.cancel(),
                }
            });
            Ok(Box::new(proxenos_ipc::PlainMeshStream::new(near)))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            let Some((after, cause)) = &self.end else {
                return std::future::pending().await;
            };
            self.stream_ended.cancelled().await;
            tokio::time::sleep(*after).await;
            cause.clone()
        }
    }

    /// A client polling every second, over whatever `next` hands back per dial.
    fn client_over(
        next: impl Fn() -> Box<dyn MeshConn> + Send + Sync + 'static,
    ) -> (
        mpsc::UnboundedReceiver<tokio::time::Instant>,
        mpsc::Receiver<Event>,
        CancellationToken,
        tokio::task::JoinHandle<()>,
    ) {
        let target = [7u8; 32];
        let (dials_tx, dials_rx) = mpsc::unbounded_channel();
        let dial: Dial = Box::new(move |_, _, _| {
            let _ = dials_tx.send(tokio::time::Instant::now());
            let conn = next();
            Box::pin(async move { Ok(conn) })
        });
        let (tx, events) = mpsc::channel(256);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: target,
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            installed_at(1),
            Arc::new(RwLock::new(set_naming(target))),
            Arc::default(),
            Duration::from_secs(1),
            tx,
            shutdown.clone(),
        ));
        (dials_rx, events, shutdown, task)
    }

    /// Dials in 70 s of paused time against a coordinator that ends every
    /// session the same way. A wait that grows leaves room for at most 7; one
    /// that starts again each time makes 20 or more, the session's own second
    /// of polling included.
    async fn dials_with_every_session_ending(
        answers: Vec<coord_response::Body>,
        end: Option<(Duration, CloseCause)>,
    ) -> usize {
        let (mut dials, mut events, shutdown, task) =
            client_over(move || Box::new(EndingConn::new(&answers, end.clone())));
        // Drained, so that a full channel never slows the client down.
        let drain = tokio::spawn(async move { while events.recv().await.is_some() {} });
        tokio::time::sleep(Duration::from_secs(70)).await;
        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
        drain.await.unwrap();
        std::iter::from_fn(|| dials.try_recv().ok()).count()
    }

    fn peer_close(code: u64, reason: &[u8]) -> CloseCause {
        CloseCause::Peer {
            code,
            reason: reason.to_vec(),
        }
    }

    fn nothing_newer() -> coord_response::Body {
        coord_response::Body::NotNewer(crate::coord::FetchNotNewer {})
    }

    /// What one poll reports of the coordinator's member list, by its answers.
    /// This seat has list 5 installed.
    #[tokio::test(start_paused = true)]
    async fn a_poll_reports_what_the_coordinator_said_of_its_list_table() {
        use crate::coord::{
            DirectoryListing, FetchNewer, FetchRefused, FetchSendMeYours, PublishInstalled,
            PublishRefused,
        };
        use coord_response::Body;
        let behind = || Body::SendMeYours(FetchSendMeYours {});
        let took = |epoch| Body::Installed(PublishInstalled { epoch });
        let refused = Body::PublishRefused(PublishRefused {
            reason: "busy".into(),
        });
        let newer = Body::Newer(FetchNewer { snapshot: vec![6] });
        let no = Body::FetchRefused(FetchRefused {
            reason: "unknown authority".into(),
        });
        let holds = Some(ListAtCoordinator::Holds(5));
        const REFUSED_JUST_NOW: &str = "behind, and it refused the same list just now";
        for (row, answers, want) in [
            ("the same", vec![nothing_newer()], vec![holds]),
            ("behind, then took it", vec![behind(), took(5)], vec![holds]),
            (
                "behind, and refused it",
                vec![behind(), refused],
                vec![Some(ListAtCoordinator::Behind)],
            ),
            // Nothing else is asked: the script holds no answer to a list.
            (
                REFUSED_JUST_NOW,
                vec![behind()],
                vec![Some(ListAtCoordinator::Behind)],
            ),
            (
                "behind, and answered with another number",
                vec![behind(), took(6)],
                vec![None],
            ),
            ("newer", vec![newer], vec![None, None]),
            ("a refused fetch", vec![no], vec![None]),
        ] {
            let gate = Gate {
                target: [7; 32],
                installed: Arc::new(RwLock::new(InstalledSnapshot {
                    bytes: Some(vec![5]),
                    epoch: 5,
                })),
                authorized: Arc::new(RwLock::new(set_naming([7; 32]))),
                ceiling: Arc::default(),
            };
            let mut script = answers;
            script.push(Body::Listing(DirectoryListing { entries: vec![] }));
            let conn: Arc<dyn MeshConn> = Arc::new(EndingConn::new(&script, None));
            let (tx, mut events) = mpsc::channel(8);
            let mut refused = RefusedList::default();
            if row == REFUSED_JUST_NOW {
                refused.refused(5, "busy");
            }
            let own = NodeAddr::default();
            poll_once(&conn, &gate, b"root", &own, &mut refused, &mut None, &tx)
                .await
                .unwrap_or_else(|ended| panic!("{row}: the session ended: {ended:?}"));
            drop(tx);
            let mut said = Vec::new();
            let mut cleared_first = None;
            while let Some(event) = events.recv().await {
                match event {
                    Event::CoordinatorList { id, list } => {
                        assert_eq!(id, [7; 32], "{row}");
                        said.push(list);
                    }
                    Event::CoordinatorSnapshot { .. } => cleared_first = Some(said == [None]),
                    _ => {}
                }
            }
            assert_eq!(said, want, "{row}");
            assert_eq!(
                cleared_first,
                (row == "newer").then_some(true),
                "{row}: only a newer list is handed on, after the old word went"
            );
        }
    }

    /// owed/release-readiness/t13/164: a coordinator that closes every session
    /// before its first answer, as a seat refusing a keyless member does, is
    /// redialed with a growing wait.
    #[tokio::test(start_paused = true)]
    async fn a_coordinator_that_closes_before_any_answer_is_redialed_with_a_growing_wait() {
        let end = Some((Duration::ZERO, peer_close(2, b"revoked")));
        let n = dials_with_every_session_ending(vec![], end).await;
        assert!((2..=7).contains(&n), "{n} dials in 70 s");
    }

    /// owed/release-readiness/t13/167: so is one whose sessions answer the
    /// fetch and are then cut at the publish. A completed request is not a
    /// completed pass.
    #[tokio::test(start_paused = true)]
    async fn a_session_cut_after_its_fetch_is_redialed_with_a_growing_wait() {
        let end = Some((Duration::ZERO, peer_close(4, b"request-deadline")));
        let answers = vec![nothing_newer(), nothing_newer()];
        let n = dials_with_every_session_ending(answers, end).await;
        assert!((2..=7).contains(&n), "{n} dials in 70 s");
    }

    /// The hosted coordinator drops the connection with no code of its own:
    /// the stream ends first and the close (0, no reason) arrives a little
    /// later. That still counts as the coordinator's close.
    #[tokio::test(start_paused = true)]
    async fn a_close_that_arrives_after_the_stream_ended_still_lengthens_the_wait() {
        let end = Some((Duration::from_millis(100), peer_close(0, b"")));
        let n = dials_with_every_session_ending(vec![], end).await;
        assert!((2..=7).contains(&n), "{n} dials in 70 s");
    }

    /// A stream that fails on a connection that stays open tells no cause. The
    /// client stops waiting for one and redials at the short delay.
    #[tokio::test(start_paused = true)]
    async fn a_failed_stream_on_an_open_connection_is_redialed_soon() {
        let n = dials_with_every_session_ending(vec![], None).await;
        assert!(n >= 20, "{n} dials in 70 s");
    }

    /// A connection lost before any answer, with its cause at hand, keeps the
    /// short delay: nobody refused anything.
    #[tokio::test(start_paused = true)]
    async fn a_connection_lost_before_any_answer_is_redialed_soon() {
        let end = Some((Duration::ZERO, CloseCause::Transport("timed out".into())));
        let n = dials_with_every_session_ending(vec![], end).await;
        assert!(n >= 20, "{n} dials in 70 s");
    }

    /// A coordinator that answered one whole pass and then closes, a restart
    /// say, is dialed again at the short delay. A refusal is an answer: the
    /// hosted router refuses a seat whose slot is not ready and closes later.
    #[tokio::test(start_paused = true)]
    async fn a_session_with_one_whole_pass_answered_is_redialed_soon() {
        let refused = vec![
            coord_response::Body::FetchRefused(crate::coord::FetchRefused {
                reason: "unknown authority".into(),
            }),
            coord_response::Body::DirRefused(crate::coord::DirectoryRefused {
                reason: "directory before fetch".into(),
            }),
            coord_response::Body::DirRefused(crate::coord::DirectoryRefused {
                reason: "directory before fetch".into(),
            }),
        ];
        for (row, answers) in [("answered", vec![nothing_newer(); 3]), ("refused", refused)] {
            let end = Some((Duration::ZERO, peer_close(0, b"shutdown")));
            let n = dials_with_every_session_ending(answers, end).await;
            assert!(n >= 20, "{row}: {n} dials in 70 s");
        }
    }

    /// A coordinator that never answers is redialed with a growing wait too:
    /// each session costs `ANSWER_LIMIT`, and the wait after the third is the
    /// third step (4 s), not the first.
    #[tokio::test(start_paused = true)]
    async fn an_unanswered_coordinator_is_redialed_with_a_growing_wait() {
        let mut rig = PipeRig::start(Duration::from_secs(5));
        let mut at = Vec::new();
        for _ in 0..4 {
            tokio::time::timeout(ANSWER_LIMIT * 2, rig.calls_rx.recv())
                .await
                .expect("the client dials again")
                .expect("dial closure alive");
            at.push(tokio::time::Instant::now());
        }
        let third_wait = at[3] - at[2] - ANSWER_LIMIT;
        assert!(third_wait >= Duration::from_secs(4), "{third_wait:?}");
        rig.stop().await;
    }

    /// A shutdown does not wait for a cause: the client is gone at once. The
    /// session had ended by itself, so it gets no close naming the shutdown.
    #[tokio::test(start_paused = true)]
    async fn a_shutdown_ends_the_wait_for_a_cause() {
        let conn = EndingConn::new(&[], None);
        let closes = conn.closes.clone();
        let (_dials, mut events, shutdown, task) = client_over(move || Box::new(conn.clone()));
        while !matches!(
            events.recv().await.expect("the client runs"),
            Event::CoordinatorSession {
                connected: false,
                ..
            }
        ) {}
        let started = tokio::time::Instant::now();
        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown")
            .unwrap();
        assert_eq!(started.elapsed(), Duration::ZERO);
        assert_eq!(closes.lock().unwrap().clone(), CloseRecord::new());
    }

    /// What the log says of an end. A coordinator's reason is its own bytes:
    /// control bytes are escaped and a long one is cut.
    #[test]
    fn the_logged_cause_names_who_closed_and_escapes_the_reason() {
        let cases = [
            (
                Some(Refusal::Unanswered),
                None,
                "closed by this seat (4, request-deadline)".to_string(),
            ),
            (
                None,
                Some(peer_close(2, b"revoked")),
                "closed by the coordinator (2, revoked)".to_string(),
            ),
            (
                None,
                Some(peer_close(0, b"")),
                "closed by the coordinator (0, )".to_string(),
            ),
            (
                None,
                Some(peer_close(9, b"a\nb\x1b[31m\xff")),
                r"closed by the coordinator (9, a\nb\x1b[31m\xff)".to_string(),
            ),
            (
                None,
                Some(peer_close(9, &[b'x'; 65])),
                format!("closed by the coordinator (9, {})", "x".repeat(64)),
            ),
            (
                None,
                Some(CloseCause::Transport("timed out".into())),
                "lost".to_string(),
            ),
            (None, None, "lost".to_string()),
        ];
        for (refusal, cause, want) in cases {
            assert_eq!(SessionEnd::new(refusal, cause).to_string(), want);
        }
    }

    /// On the real transport, a coordinator that closes with a code and one
    /// that only drops its connection both read as the coordinator's close:
    /// the rule above rests on the second, which the hosted router does.
    #[tokio::test]
    async fn a_closed_and_a_dropped_connection_both_read_as_the_peers_close() {
        let secret = || {
            let mut seed = [0u8; 32];
            rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
            iroh::SecretKey::from_bytes(&seed)
        };
        let (near_key, far_key) = (secret(), secret());
        let far_id = *far_key.public().as_bytes();
        let both = Arc::new(RwLock::new(set_of_keyed_members(&[
            *near_key.public().as_bytes(),
            far_id,
        ])));
        let bind = |key: iroh::SecretKey| {
            let hook = proxenos_ipc::AdmissionHook::new(both.clone());
            async move {
                IrohTransport::bind_local(key, vec![COORD_ALPN.to_vec()], hook)
                    .await
                    .unwrap()
                    .0
            }
        };
        let (near, far) = (bind(near_key).await, bind(far_key).await);
        for (row, close, want) in [
            ("closed", true, peer_close(4, b"request-deadline")),
            ("dropped", false, peer_close(0, b"")),
        ] {
            let hints = far.bound_sockets();
            let (dialed, accepted) = tokio::time::timeout(PATIENCE, async {
                tokio::try_join!(near.dial_for_test(far_id, &hints, COORD_ALPN), far.accept())
            })
            .await
            .unwrap_or_else(|_| panic!("{row}: the pair connects"))
            .unwrap_or_else(|e| panic!("{row}: {e}"));
            let accepted = accepted.into_conn_for_test();
            if close {
                accepted.close(crate::CLOSE_PROTOCOL_ERROR, b"request-deadline");
            }
            drop(accepted);
            let cause = tokio::time::timeout(PATIENCE, dialed.closed())
                .await
                .unwrap_or_else(|_| panic!("{row}: the close arrives"));
            assert_eq!(cause, want, "{row}");
            assert!(
                SessionEnd::new(None, Some(cause)).lengthens_the_wait(false),
                "{row}: before a whole pass, the next redial waits longer"
            );
        }
    }

    /// An installed set naming every id as a member with a capability key: a
    /// seat refuses a keyless one on every protocol it serves.
    fn set_of_keyed_members(ids: &[MeshId]) -> AuthorizedSet {
        let root = MeshRoot::generate();
        let certs: Vec<_> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                root.mint(CertPayload {
                    endpoint_id: id.to_vec(),
                    device_uuid: format!("00000000-0000-4000-8000-0000000000c{i}"),
                    user_id: "u".to_string(),
                    role: "member".to_string(),
                    chain_depth: 1,
                    not_after_unix: now_unix() + 30 * 86_400,
                    capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                        .public_bytes()
                        .to_vec(),
                    ..Default::default()
                })
                .unwrap()
            })
            .collect();
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    /// Reports its own drop: a timed-out attempt must be DROPPED (its
    /// connection with it), never detached and left running.
    struct DropGuard(mpsc::UnboundedSender<()>);

    impl Drop for DropGuard {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    /// future/0157: a dial that never resolves must cost one bounded attempt,
    /// then the backoff re-dials. Unbounded, the first dial parks the loop and
    /// the second never comes. Paused time: the bound and the backoff elapse
    /// without wall-clock waits.
    #[tokio::test(start_paused = true)]
    async fn a_hung_coordinator_dial_is_bounded_and_redialed() {
        let (calls_tx, mut calls_rx) = mpsc::unbounded_channel::<()>();
        let (dropped_tx, mut dropped_rx) = mpsc::unbounded_channel::<()>();
        let dial: Dial = Box::new(move |_, _, _| {
            let _ = calls_tx.send(());
            let guard = DropGuard(dropped_tx.clone());
            Box::pin(async move {
                let _guard = guard;
                std::future::pending().await
            })
        });
        let (tx, mut events) = mpsc::channel(8);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            dial,
            Duration::from_millis(50),
            CoordinatorPeer {
                id: [7; 32],
                relay_url: None,
                hints: vec![],
            },
            vec![],
            NodeAddr::default(),
            Arc::default(),
            Arc::default(),
            Arc::default(),
            Duration::from_secs(60),
            tx,
            shutdown.clone(),
        ));

        tokio::time::timeout(PATIENCE, calls_rx.recv())
            .await
            .expect("the first dial is immediate")
            .expect("dial closure alive");
        // The bound (50 ms) plus attempt 1's backoff (1–1.25 s).
        tokio::time::timeout(PATIENCE, calls_rx.recv())
            .await
            .expect("a hung dial must be bounded and re-dialed")
            .expect("dial closure alive");
        assert!(
            dropped_rx.try_recv().is_ok(),
            "the timed-out attempt is dropped before the re-dial"
        );
        assert!(
            events.try_recv().is_err(),
            "a timed-out attempt emits no CoordinatorSession edge"
        );

        shutdown.cancel();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the loop honours shutdown mid-dial")
            .unwrap();
        assert!(
            dropped_rx.try_recv().is_ok(),
            "shutdown drops the in-flight attempt"
        );
    }
}
