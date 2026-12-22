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
//! Per session: NodeAddr self-publish (`presence` only), then fetch at the
//! poll cadence + on every server-initiated [`Notify`] — push shortcuts the
//! poll, NEVER replaces it — with the directory query riding each poll for
//! derived dialing. Fetched snapshots go to the supervisor loop as
//! [`Event::CoordinatorSnapshot`]: the ONE install gate arbitrates (highest
//! valid epoch wins; the client never installs anything itself, and the
//! artifact is re-verified there against the daemon's OWN pinned root and
//! policy — H9). A `send-me-yours` answer re-feeds the coordinator from the
//! retained installed snapshot (every member is a re-feeder; the ZDR
//! stale-coordinator recovery).
//!
//! These connections are deliberately NOT supervised presence connections:
//! no keepalive, no presence machine, no registry entry — coordinator
//! liveness is fetch success, and a lost connection redials with the
//! standard backoff. Steady-state fleet operation does not depend on the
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

use proxenos_ipc::{IrohTransport, MeshConn, MeshError, MeshId, MeshTransport};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::COORD_ALPN;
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
/// measured one.
///
/// Two waits are outside that sum, so a slow exchange can still be cut: a
/// `Notify` push the coordinator finishes first (up to one more deadline), and
/// the end of an answer still on the link when the coordinator's write returns
/// (up to one stream window, about 1.25 MB). A fetch request is tiny, so its
/// answer has nearly all of the 75 s: a snapshot of 1,000 members (about
/// 320 kB) needs about 35 kbit/s, and a 4 MiB frame, the largest allowed,
/// about 450 kbit/s. On a slower link an answer that used to arrive late now
/// does not arrive.
const ANSWER_LIMIT: Duration = Duration::from_secs(75);
const _: () = assert!(
    ANSWER_LIMIT.as_nanos() > 2 * crate::coord_server::REQUEST_EXCHANGE_DEADLINE.as_nanos()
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
            match relay_hint {
                Some(url) => {
                    transport
                        .dial_with_relay(id, &url, &hints, COORD_ALPN)
                        .await
                }
                None => transport.dial(id, &hints, COORD_ALPN).await,
            }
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
                        tracing::warn!(target: "mesh", peer = %hex(&target.id), url = %url, "relay_hint_stripped");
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
        // The byzantion/6.1 session edges: advisory connectedness for the
        // status report (coordinator connections have no registry entry, so
        // this is their one signal into the loop). Best-effort — a stopped
        // loop has no report to serve.
        let _ = tx
            .send(Event::CoordinatorSession {
                id: target.id,
                connected: true,
            })
            .await;
        let ended_by = session(&conn, &gate, &authority, &self_addr, poll, &tx, &shutdown).await;
        // A session the relay ceiling ended escalates the backoff instead of
        // resetting it: a coordinator reachable only over a de-authorized
        // relay would otherwise be redialed and closed every ~second forever.
        // The refusal that closed the session decides, never a fresh read of
        // a path or ceiling that may have moved since.
        let relay_refused = ended_by == Some(Refusal::RelayDeauthorized);
        let _ = tx
            .send(Event::CoordinatorSession {
                id: target.id,
                connected: false,
            })
            .await;
        if shutdown.is_cancelled() {
            // A refusal that ended the session already closed it with its
            // own code; a second close would name a reason chosen from a
            // fresh read, the rule the backoff above keeps too.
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
        tracing::info!(target: "mesh", coordinator = %hex(&target.id), "coordinator_disconnected");
        // Reconnect after loss with backoff (never a tight loop).
        attempt = if relay_refused {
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
/// cancels, self-publishing once the first fetch has bound the session.
/// Returns the refusal that closed it, if one did.
#[allow(clippy::too_many_arguments)]
async fn session(
    conn: &Arc<dyn MeshConn>,
    gate: &Gate,
    authority: &[u8],
    self_addr: &NodeAddr,
    poll: Duration,
    tx: &mpsc::Sender<Event>,
    shutdown: &CancellationToken,
) -> Ended {
    // The self-publish follows the FIRST successful fetch, never precedes it:
    // the hosted router (byzantion/10.2) refuses every directory op until a
    // fetch binds the session's slot, and this publish is issued once per
    // session with no retry — so publishing first left every seat permanently
    // absent from a hosted coordinator's directory, which is where derived
    // dial targets come from. A directory nobody is in means no seat ever
    // redials another, so seat-to-seat presence cannot re-form after any
    // disruption. Single-mesh accepts the publish in either order.
    let mut published = false;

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
                    poll_once(conn, gate, authority, tx).await?;
                    if !published {
                        publish_self(conn, gate, self_addr).await?;
                        published = true;
                    }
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
                    poll_once(conn, gate, authority, tx).await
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

/// The NodeAddr self-publish — "presence" only; a refusal is advisory-layer
/// noise, never fatal to the membership channel. The published relay_url
/// derives LIVE from the ceiling (byzantion/5.3): the effective set's first
/// entry once installed (LAN-only publishes none), the bootstrap config relay
/// before. `Err` = the session ends (see [`Ended`]); the caller redials.
async fn publish_self(
    conn: &Arc<dyn MeshConn>,
    gate: &Gate,
    self_addr: &NodeAddr,
) -> Result<(), Ended> {
    let entry = NodeAddr {
        published_at_unix: now_unix(),
        relay_url: gate
            .ceiling
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .self_relay_url(),
        ..self_addr.clone()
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
        tracing::debug!(target: "mesh", reason = %r.reason, "node_addr publish refused");
    }
    Ok(())
}

/// One poll pass: fetch (+ the reconciliation answer) and the directory
/// query. `Err` = the session ends (see [`Ended`]); the caller redials.
async fn poll_once(
    conn: &Arc<dyn MeshConn>,
    gate: &Gate,
    authority: &[u8],
    tx: &mpsc::Sender<Event>,
) -> Result<(), Ended> {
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
    match resp.body {
        Some(coord_response::Body::Newer(n)) => {
            // Into the ONE gate — verification and the epoch door happen
            // there, never here.
            if tx
                .send(Event::CoordinatorSnapshot { bytes: n.snapshot })
                .await
                .is_err()
            {
                return Err(None);
            }
        }
        Some(coord_response::Body::SendMeYours(_)) => {
            // The coordinator is behind us — re-feed it (the artifact is
            // self-authenticating; the coordinator re-verifies on ingest).
            let bytes = gate
                .installed
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .bytes
                .clone();
            if let Some(snapshot) = bytes {
                let resp = request(
                    conn,
                    gate,
                    CoordRequest {
                        body: Some(coord_request::Body::Publish(PublishRequest { snapshot })),
                    },
                )
                .await?;
                if let Some(coord_response::Body::PublishRefused(r)) = resp.body {
                    tracing::warn!(target: "mesh", reason = %r.reason, "reconciliation publish refused");
                }
            }
        }
        Some(coord_response::Body::NotNewer(_)) => {}
        Some(coord_response::Body::FetchRefused(r)) => {
            tracing::warn!(target: "mesh", reason = %r.reason, "coordinator fetch refused");
        }
        _ => return Err(None), // protocol error — drop the connection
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
    if let Some(coord_response::Body::Listing(l)) = resp.body
        && tx
            .send(Event::DirectoryListing {
                source: coordinator,
                entries: l.entries,
            })
            .await
            .is_err()
    {
        return Err(None);
    }
    Ok(())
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
    use proxenos_ipc::{CloseCause, MeshStream, PathKind, PathMetrics};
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
