// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The hosted relay's snapshot door (ADR 0028's door amendment;
//! join-ceremony plan 2, form 2b). Off unless `[relay.entitlement.door]` is
//! configured.
//!
//! Its own endpoint, under its own key, a member of no mesh, offering one
//! protocol name ([`proxenos_mesh::SUBMIT_ALPN`]). It takes a paid voucher
//! and a signed snapshot for that voucher's root and offers the snapshot to
//! that root's EXISTING, FILLED slot through the slot's standing install
//! gate. In order:
//!
//! 1. Before any handshake, the door's per-source cap (a relay setting of
//!    its own, `[transport]`'s `door_per_source_live_conns`, on at 4 when
//!    absent, counted apart from the coordinator's). After it, one box-wide bound on live door
//!    connections ([`DoorBounds::max_conns`]): over it, the connection is
//!    refused before anything is read. One request per connection, under one
//!    read deadline from accept to a complete request; the answer's write and
//!    the stream's shutdown under [`DoorBounds::answer_deadline`]. The read
//!    deadline bounds the wait: a request already complete when it passes is
//!    served.
//! 2. The request is capped at [`DoorBounds::request_cap`] bytes before any
//!    of it is parsed.
//! 3. The voucher verifies against the pinned issuers (`tier=paid`).
//! 4. The voucher's root names a slot that EXISTS. The door never creates a
//!    slot. "Filled" is the gate's to decide, at step 5 under the decision
//!    lock and again at step 9.
//! 5. to 9. The slot's staged intake, `AgoraState::door_gate`: the root's
//!    signature alone before the epoch, then every certificate, then the
//!    gate's one serialized decision.
//!
//! The wire (permanent once a seat speaks it; a change is a new protocol
//! name): the request is a big-endian `u16` voucher-token length, the
//! token's bytes, then the snapshot's bytes to the end. The two answers are
//! one byte each on the request's stream ([`ANSWER_INSTALLED`],
//! [`ANSWER_ALREADY_CURRENT`]); every refusal after the handshake, at every
//! step, is the connection closed with [`REFUSAL_CODE`] and an empty reason,
//! with no stream bytes. Step 1's per-source cap refuses before any
//! handshake, so its refusal is the transport's. The close of a connection
//! whose handshake the transport's deadline ends before `serve` takes it, or
//! of one closed because its peer broke the QUIC rules it was given (more
//! NAT-traversal addresses than the endpoint allows), says nothing of the
//! door's decision. "Delivered" below means the write and the stream's
//! shutdown returned: handed to QUIC, not known received. A stream the peer
//! stopped after the write returns the same way, so its answer counts as
//! delivered and holds its permit through the linger. An answer not
//! delivered within the
//! answer deadline closes as a refusal does, and its decision stands, so the
//! refusal code does not always mean nothing was installed. Like the read
//! deadline, the answer deadline bounds the wait, not the write: an answer
//! whose write completes as it passes is kept. A delivered answer is followed
//! by the same close once the submitter has closed or the answer linger
//! ([`DoorBounds::answer_linger`]) has passed, since
//! the door cannot tell that the byte arrived: a client reads the answer byte
//! first, and the code after an answer byte is not a refusal. A submitter
//! that closes first sees its own close, not the code. A peer sees any of
//! these closes only if the close's frames reach it: one the network loses
//! reads to the peer as an idle timeout, or as a reset if it sends again
//! while the door still runs. A handler ended
//! by the door's shutdown closes as a refusal does.
//!
//! Refusals are counted by step in memory. Each decision also emits one
//! `door_installed`, `door_already_current` or `door_refused` event at
//! `debug` (and to the opt-in
//! JSONL sink), naming the submitter's endpoint, the slot, and on a refusal
//! the refusing step's name ([`DoorRefusal::as_str`]), never a source
//! address. Nothing else about a submission is kept by this type. The sink's
//! write is synchronous, on a runtime worker or, for a successful answer that
//! took a turn, on the blocking thread that ran the decision. So a stalled
//! sink can hold a door permit: a refusal's after its close, and a successful
//! answer, with its permit, before it is sent. An over-bound refusal is
//! written by `serve` itself, so a stalled sink there also holds the door's
//! accept loop and its stop (owed t9/106). A stalled sink write on a worker
//! inside a handler holds the door's stop too: the stop's abort cannot
//! interrupt a synchronous write, and the stop joins its handlers. One on the
//! blocking thread does not hold the door's stop, but it holds its turn: that
//! mesh's one and one of the box's.
//!
//! It admits nobody: its handshake accepts any endpoint (that is what lets a
//! machine the relay refuses reach it), and nothing it decides touches relay
//! or coordinator admission.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use proxenos_ipc::{
    ConnSide, ExemptTransport, IrohTransport, KeylessAnswer, MembershipView, MeshConn, MeshId,
};
use proxenos_mesh_cert::{decode_token, verify_voucher};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::config::DoorSection;
use crate::events::EventLog;
use crate::slots::SlotRegistry;
use crate::store::DoorDecision;

/// The application close code of the one refusal (wire, permanent).
pub const REFUSAL_CODE: u32 = 7;
/// The answer byte for "installed" (wire, permanent).
pub const ANSWER_INSTALLED: u8 = 0x01;
/// The answer byte for "already current" (wire, permanent).
pub const ANSWER_ALREADY_CURRENT: u8 = 0x02;

/// How long the door's `serve`, and the coordinator's two loops, wait for
/// their endpoint's close. Provisional and unmeasured: the library's own
/// comment puts its probe timeout at "usually 3 seconds" (owed t9/96).
pub(crate) const ENDPOINT_CLOSE_BOUND: Duration = Duration::from_secs(3);

/// The step a refusal came from. Counts only, never returned on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum DoorRefusal {
    /// Step 1: the box-wide connection bound was full.
    OverBound,
    /// Step 1: no complete request before the read deadline, or the stream
    /// failed.
    Unread,
    /// Step 2: the request exceeded the cap.
    Oversize,
    /// Step 2: the request's framing did not parse.
    Malformed,
    /// Step 3: the voucher did not decode or verify.
    Voucher,
    /// Step 4: no registered slot for the voucher's root.
    NoSlot,
    /// Step 5: the slot's membership is empty.
    EmptySlot,
    /// Step 5: the slot was detached.
    SlotDetached,
    /// Step 5: identical bytes whose installed set does not name the
    /// submitter.
    CurrentNotNamed,
    /// Step 6: the snapshot's wrapper, or its payload's version and authority,
    /// could not be read, or a payload that the root signed did not decode.
    Decode,
    /// Step 6: the root's signature alone failed (version, authority claim,
    /// signature), before any epoch comparison.
    Signature,
    /// Step 7: the epoch was not strictly above the installed epoch, or was
    /// below the floor.
    EarlyEpoch,
    /// Step 8: the standing verification failed (revocation, certificates,
    /// duplicate bindings).
    Verify,
    /// Step 8: the verified candidate does not name the submitter.
    NotNamed,
    /// Step 9: the slot was detached before the decision.
    FinalDetached,
    /// Step 9: the slot was emptied before the decision.
    FinalEmpty,
    /// Step 9: another install made these bytes current, and its set does not
    /// name the submitter.
    FinalCurrentNotNamed,
    /// Step 9: the candidate no longer clears the installed epoch or floor.
    FinalEpoch,
    /// Between steps 7 and 8: no turn for the certificate pass in time, or no
    /// room to wait for one.
    Busy,
}

impl DoorRefusal {
    /// The step's name on a `door_refused` line (the JSONL sink's `detail`):
    /// the ONE mapping, append-only like the event names, since operators
    /// parse it. Never `{:?}`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OverBound => "over_bound",
            Self::Unread => "unread",
            Self::Oversize => "oversize",
            Self::Malformed => "malformed",
            Self::Voucher => "voucher",
            Self::NoSlot => "no_slot",
            Self::EmptySlot => "empty_slot",
            Self::SlotDetached => "slot_detached",
            Self::CurrentNotNamed => "current_not_named",
            Self::Decode => "decode",
            Self::Signature => "signature",
            Self::EarlyEpoch => "early_epoch",
            Self::Verify => "verify",
            Self::NotNamed => "not_named",
            Self::FinalDetached => "final_detached",
            Self::FinalEmpty => "final_empty",
            Self::FinalCurrentNotNamed => "final_current_not_named",
            Self::FinalEpoch => "final_epoch",
            Self::Busy => "busy",
        }
    }

    /// Every step, in the order they were added (the counters' index).
    pub const ALL: [Self; 19] = [
        Self::OverBound,
        Self::Unread,
        Self::Oversize,
        Self::Malformed,
        Self::Voucher,
        Self::NoSlot,
        Self::EmptySlot,
        Self::SlotDetached,
        Self::CurrentNotNamed,
        Self::Decode,
        Self::Signature,
        Self::EarlyEpoch,
        Self::Verify,
        Self::NotNamed,
        Self::FinalDetached,
        Self::FinalEmpty,
        Self::FinalCurrentNotNamed,
        Self::FinalEpoch,
        Self::Busy,
    ];
}

/// The door's numbers. [`DoorBounds::PROVISIONAL`] is what a relay runs;
/// ADR 0028's door amendment records each with its basis.
#[derive(Debug, Clone)]
pub struct DoorBounds {
    /// Bytes per request, checked before any parse.
    pub request_cap: usize,
    /// From accept to a complete request. It bounds the wait: a request
    /// already complete when it passes is served. A bound whose sum with the
    /// accept's instant the clock cannot represent (one near `Duration::MAX`)
    /// is no deadline: the read then waits for the request however long it
    /// takes.
    pub read_deadline: Duration,
    /// The answer's write and the stream's shutdown: a submitter that never
    /// reads (a zero stream window) cannot hold its permit past it (a delivered
    /// answer's permit is held on through its linger).
    pub answer_deadline: Duration,
    /// After a delivered answer, how long the door waits for the submitter to
    /// close before closing itself with [`REFUSAL_CODE`]. The permit is held
    /// through it, so a submitter that reads its answer and never closes holds
    /// its permit this long. An answer not delivered within the answer
    /// deadline has no linger.
    pub answer_linger: Duration,
    /// Live door connections on the box.
    pub max_conns: usize,
}

impl DoorBounds {
    /// The build's values, provisional (the PRD's §Bounds): a request of 16
    /// KiB holds a 67-member snapshot (59 with capability keys); a 10 s read
    /// deadline; a 5 s answer deadline; a 2 s answer linger; 16 live
    /// connections.
    pub const PROVISIONAL: Self = Self {
        request_cap: 16 * 1024,
        read_deadline: Duration::from_secs(10),
        answer_deadline: Duration::from_secs(5),
        answer_linger: Duration::from_secs(2),
        max_conns: 16,
    };
}

/// A clock in unix seconds, sampled ONCE for each run of the steps: a submission
/// that waits for its turn has a run before the wait and one after it, and only
/// the second can commit.
pub type DoorClock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Counts, by step and by answer. RAM only; no submitter, address, root or
/// request bytes.
#[derive(Debug, Default)]
pub struct DoorCounters {
    refused: [AtomicU64; DoorRefusal::ALL.len()],
    installed: AtomicU64,
    already_current: AtomicU64,
}

impl DoorCounters {
    fn refuse(&self, step: DoorRefusal) {
        self.refused[step as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// Refusals counted at `step`.
    pub fn refused(&self, step: DoorRefusal) -> u64 {
        self.refused[step as usize].load(Ordering::Relaxed)
    }

    /// Refusals at every step.
    pub fn refused_total(&self) -> u64 {
        self.refused.iter().map(|c| c.load(Ordering::Relaxed)).sum()
    }

    /// "Installed" answers.
    pub fn installed(&self) -> u64 {
        self.installed.load(Ordering::Relaxed)
    }

    /// "Already current" answers.
    pub fn already_current(&self) -> u64 {
        self.already_current.load(Ordering::Relaxed)
    }
}

/// The door endpoint's transport admission: any handshake. A machine the
/// relay refuses must be able to reach the door; the door's own steps carry
/// its security, never who connected. It names its exemption from the keyless
/// rule (coordinator-roles part 1) and answers that question as it answers
/// membership: anyone.
#[derive(Debug)]
pub struct AdmitAny;

impl MembershipView for AdmitAny {
    fn admits(&self, _id: &MeshId) -> bool {
        true
    }

    /// It knows no members, so every handshake keeps its slot for a while after
    /// its end.
    fn is_member(&self, _: &MeshId) -> bool {
        false
    }

    /// The door is on no relay.
    fn relayed_meshes(&self, _: &MeshId) -> Vec<[u8; 32]> {
        Vec::new()
    }

    fn has_room(&self, _: Option<&MeshId>) -> bool {
        true
    }

    fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
        KeylessAnswer::Exempt
    }
}

/// A door [`bind`] bound and that does not serve yet: its endpoint holds
/// its address and accepts no connection until [`serve`](Self::serve). A
/// dial meanwhile waits unanswered in the endpoint's queue. Dropped
/// unserved, the endpoint is dropped with it, which aborts it; its address
/// is free once the runtime reaps the aborted tasks.
pub struct BoundDoor {
    door: Arc<SnapshotDoor>,
    transport: ExemptTransport,
}

impl BoundDoor {
    /// Its endpoint (its id, its bound address).
    pub fn transport(&self) -> &Arc<IrohTransport> {
        self.transport.transport()
    }

    /// Serve until `shutdown`, or until its endpoint closes.
    pub fn serve(self, shutdown: CancellationToken) -> RunningDoor {
        tracing::info!("agora snapshot door up (proxenos/submit/1)");
        let task = tokio::spawn(self.door.clone().serve(self.transport.clone(), shutdown));
        RunningDoor {
            door: self.door,
            transport: self.transport.transport().clone(),
            task,
        }
    }
}

/// A door [`BoundDoor::serve`] started: the door, its endpoint, and its
/// serve task.
pub struct RunningDoor {
    /// The door (its counters, its permits).
    pub door: Arc<SnapshotDoor>,
    /// Its endpoint (its id, its bound address).
    pub transport: Arc<IrohTransport>,
    /// The serve task; it ends at shutdown, or when its endpoint closes.
    pub task: tokio::task::JoinHandle<()>,
}

/// Bind the hosted relay's door from its config table, as agora's start-up
/// does: `None` (no table) binds nothing. The door's key is loaded, never
/// generated, and must not be the coordinator's (`coordinator_id`); it binds
/// exactly the table's address under the door's own per-source `cap`
/// ([`crate::config::BoxCaps::door`]). It serves nothing until
/// [`BoundDoor::serve`]: start-up binds it before anything serves, so a
/// door misconfiguration refuses start-up, and serves it only once the relay
/// and the coordinator are up. Port 0 is the caller's to refuse, as `run`
/// does through its `Config` check: this binds whatever port it is given.
pub async fn bind(
    section: Option<&DoorSection>,
    coordinator_id: [u8; 32],
    registry: Arc<SlotRegistry>,
    issuers: Vec<Vec<u8>>,
    events: Arc<EventLog>,
    cap: proxenos_ipc::SourceCap,
) -> anyhow::Result<Option<BoundDoor>> {
    let Some(section) = section else {
        return Ok(None);
    };
    let key = proxenos_mesh::load_transport_key(&section.transport_key)?;
    if key.endpoint_id() == coordinator_id {
        anyhow::bail!(
            "[relay.entitlement.door] transport_key is the coordinator's: the door runs under a \
             key of its own"
        );
    }
    let transport = proxenos_mesh::endpoint::bind_door_endpoint(
        &key,
        Arc::new(AdmitAny),
        section.bind,
        cap,
        DoorBounds::PROVISIONAL.request_cap,
    )
    .await?;
    let door = SnapshotDoor::with_events(
        registry,
        issuers,
        DoorBounds::PROVISIONAL,
        Arc::new(crate::boot::now_unix),
        events,
    );
    Ok(Some(BoundDoor { door, transport }))
}

/// The door. See the module docs.
pub struct SnapshotDoor {
    registry: Arc<SlotRegistry>,
    events: Arc<EventLog>,
    issuers: Vec<Vec<u8>>,
    bounds: DoorBounds,
    clock: DoorClock,
    permits: Arc<Semaphore>,
    counters: Arc<DoorCounters>,
}

impl SnapshotDoor {
    /// A door over `registry`, verifying vouchers against `issuers`.
    /// Its events go to `tracing` only.
    pub fn new(
        registry: Arc<SlotRegistry>,
        issuers: Vec<Vec<u8>>,
        bounds: DoorBounds,
        clock: DoorClock,
    ) -> Arc<Self> {
        Self::with_events(
            registry,
            issuers,
            bounds,
            clock,
            Arc::new(EventLog::new(None)),
        )
    }

    /// [`new`](Self::new), emitting into the relay's event stream.
    pub fn with_events(
        registry: Arc<SlotRegistry>,
        issuers: Vec<Vec<u8>>,
        bounds: DoorBounds,
        clock: DoorClock,
        events: Arc<EventLog>,
    ) -> Arc<Self> {
        Arc::new(Self {
            permits: Arc::new(Semaphore::new(bounds.max_conns)),
            registry,
            events,
            issuers,
            bounds,
            clock,
            counters: Arc::new(DoorCounters::default()),
        })
    }

    /// The counters.
    pub fn counters(&self) -> &DoorCounters {
        &self.counters
    }

    /// Free connection permits (`max_conns` when idle).
    pub fn available_permits(&self) -> usize {
        self.permits.available_permits()
    }

    /// Serve `transport` until `shutdown` or the endpoint closes. If it closes by
    /// itself, one error line says so, and nothing binds the door anew. The caller
    /// binds the endpoint; its form (the coordinator's key or the door's own)
    /// is the caller's. On return the endpoint's close has started: it
    /// flushes the handlers' closes, and `serve` waits for it for at most
    /// `ENDPOINT_CLOSE_BOUND`, since the library's own wait for its peers
    /// has no bound. A close the bound's timer ends is abandoned, not
    /// resumed: the library logs one error line when the endpoint is then
    /// dropped, and its connection drivers run on until those connections
    /// drain or the runtime ends, so a caller that keeps its runtime keeps
    /// them.
    /// A connection `serve` has not yet taken from the transport when it stops
    /// accepting, its handshake complete, never reaches a handler: the
    /// endpoint's close ends it with code 0 and no answer byte. If another
    /// holder of the transport closes or rebinds its endpoint while `serve`
    /// runs, that close decides what live connections see, and `serve` can
    /// return before it completes.
    pub async fn serve(self: Arc<Self>, transport: ExemptTransport, shutdown: CancellationToken) {
        let mut tasks: JoinSet<()> = JoinSet::new();
        loop {
            while tasks.try_join_next().is_some() {}
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                res = transport.accept() => match res {
                    Ok(conn) => match self.permits.clone().try_acquire_owned() {
                        Ok(permit) => {
                            // The read deadline runs from here, not from the
                            // handler's first poll: the permit is held from
                            // now.
                            let accepted = tokio::time::Instant::now();
                            tasks.spawn(self.clone().handle(conn, permit, accepted));
                        }
                        Err(_) => {
                            self.refuse(&*conn, None, DoorRefusal::OverBound);
                        }
                    },
                    Err(_) => {
                        if !shutdown.is_cancelled() {
                            tracing::error!(
                                "the snapshot door closed by itself; it takes no list until agora is restarted"
                            );
                        }
                        break;
                    }
                },
            }
        }
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
        // Closed, not left to drop: the last handle dropped aborts the
        // endpoint's tasks, and the refusal close an aborted handler queued
        // can be lost with them.
        close_within(ENDPOINT_CLOSE_BOUND, transport.transport().close()).await;
    }

    /// One connection's handler, accepted at `accepted`. Its guard is built
    /// here, before the handler is first polled: a handler the door's
    /// shutdown aborts before it runs holds only its arguments, so a guard
    /// built inside it would not exist yet.
    fn handle(
        self: Arc<Self>,
        conn: Arc<dyn MeshConn>,
        permit: OwnedSemaphorePermit,
        accepted: tokio::time::Instant,
    ) -> impl Future<Output = ()> + Send + 'static {
        let unclosed = RefuseOnDrop(Some(conn.clone()));
        self.handle_guarded(conn, unclosed, permit, accepted)
    }

    /// [`handle`](Self::handle)'s body. The permit is dropped when this
    /// returns, on every path.
    ///
    /// The request's stream is held until the function returns, so every
    /// refusal closes the connection BEFORE the stream drops: a stream dropped
    /// first queues its own FIN or STOP_SENDING, which a refusal at another
    /// step would not show.
    async fn handle_guarded(
        self: Arc<Self>,
        conn: Arc<dyn MeshConn>,
        unclosed: RefuseOnDrop,
        _permit: OwnedSemaphorePermit,
        accepted: tokio::time::Instant,
    ) {
        let submitter = conn.peer_id();
        let mut held = None;
        // Moved after `held`, so it drops first: an abort closes the
        // connection before the stream drops, as a refusal does.
        let mut unclosed = unclosed;
        let reading = async {
            let stream = held.insert(
                conn.accept_stream()
                    .await
                    .map_err(|_| DoorRefusal::Unread)?,
            );
            let mut body = Vec::new();
            (&mut *stream)
                .take((self.bounds.request_cap as u64).saturating_add(1))
                .read_to_end(&mut body)
                .await
                .map_err(|_| DoorRefusal::Unread)?;
            if body.len() > self.bounds.request_cap {
                return Err(DoorRefusal::Oversize);
            }
            Ok((stream, body))
        };
        // One instant from the accept, with no second clock read. A sum the
        // clock cannot represent is no deadline: `+` would panic, and the
        // timer library's own fallback is a finite far-future instant.
        let read = match accepted.checked_add(self.bounds.read_deadline) {
            Some(deadline) => tokio::time::timeout_at(deadline, reading).await,
            None => Ok(reading.await),
        };
        let (stream, body) = match read {
            Ok(Ok(read)) => read,
            Ok(Err(step)) => {
                unclosed.disarm();
                return self.refuse(&*conn, None, step);
            }
            Err(_) => {
                unclosed.disarm();
                return self.refuse(&*conn, None, DoorRefusal::Unread);
            }
        };
        let (slot, decided) = self.clone().decide_in_turn(submitter, body).await;
        let answer = match decided {
            Ok(answer) => answer,
            Err(step) => {
                unclosed.disarm();
                return self.refuse(&*conn, slot, step);
            }
        };
        // The write and the shutdown under one deadline, which bounds the
        // wait, not the write: a write that completes as it passes is kept.
        // Delivered means the write and the shutdown returned, handed to
        // QUIC, not known received; a stream the peer stopped after the
        // write returns too. An answer not delivered within it (a submitter
        // that gives no credit, or never reads) closes with the refusal code
        // at once; a delivered one closes with it after the linger. A peer
        // sees an answer byte, then that code, or the code alone, unless it
        // closed first and so sees its own close, or the close's frames are
        // lost, which it reads as an idle timeout, or as a reset if it sends
        // again. The decision stays counted; a submitter that never read it
        // lost nothing it lacked.
        let delivered = tokio::time::timeout(self.bounds.answer_deadline, async {
            stream.write_all(&[answer]).await?;
            stream.shutdown().await
        })
        .await;
        if !matches!(delivered, Ok(Ok(()))) {
            unclosed.disarm();
            conn.close(REFUSAL_CODE, b"");
            return;
        }
        let _ = tokio::time::timeout(self.bounds.answer_linger, conn.closed()).await;
        unclosed.disarm();
        conn.close(REFUSAL_CODE, b"");
    }

    /// The count comes first, so a reader that sees the close sees it
    /// counted; the close comes before the event, so a slow event sink never
    /// delays it.
    fn refuse(&self, conn: &dyn MeshConn, slot: Option<[u8; 32]>, step: DoorRefusal) {
        self.counters.refuse(step);
        conn.close(REFUSAL_CODE, b"");
        self.events.emit_slot(
            "door_refused",
            Some(conn.peer_id()),
            None,
            slot,
            Some(step.as_str().to_string()),
        );
    }

    /// Steps 2 to 9 on a complete, capped request; the answer byte or the
    /// refusing step.
    pub fn decide(&self, submitter: [u8; 32], body: &[u8]) -> Result<u8, DoorRefusal> {
        self.decide_attributed(submitter, body).1
    }

    /// [`decide`](Self::decide) as the door serves it: whatever the steps before
    /// the certificate pass can answer is answered here; for the rest the offer
    /// waits for its turn, and then the whole decision runs beside the runtime's
    /// workers, every step again (owed t9/95). The turn is moved into it, so a
    /// submitter who goes away does not give it back early.
    pub(crate) async fn decide_in_turn(
        self: Arc<Self>,
        submitter: [u8; 32],
        body: Vec<u8>,
    ) -> (Option<[u8; 32]>, Result<u8, DoorRefusal>) {
        let now = (self.clock)();
        let slot = match self.reach(&body, now) {
            Ok((slot, snapshot)) => match slot.door_early(snapshot, submitter, now) {
                Some(decided) => return self.answer(&slot, submitter, decided),
                None => slot,
            },
            Err(step) => return (None, Err(step)),
        };
        let Some(turn) = slot.turn(body.len()).await else {
            return (Some(slot.root_pub_hash()), Err(DoorRefusal::Busy));
        };
        // The turn is this slot's. Prune takes it to drop the slot, so a slot that
        // is registered here stays so until the pass has ended.
        if slot.detached() {
            return (Some(slot.root_pub_hash()), Err(DoorRefusal::SlotDetached));
        }
        let pass = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            self.decide_attributed(submitter, &body)
        });
        crate::passes::ran(pass.await)
            .unwrap_or((Some(slot.root_pub_hash()), Err(DoorRefusal::Busy)))
    }

    /// [`decide`](Self::decide), with the slot it reached (for the event
    /// line), and the `door_installed` event on an install.
    fn decide_attributed(
        &self,
        submitter: [u8; 32],
        body: &[u8],
    ) -> (Option<[u8; 32]>, Result<u8, DoorRefusal>) {
        let now = (self.clock)();
        match self.reach(body, now) {
            Ok((slot, snapshot)) => {
                let decided = slot.door_offer(snapshot, submitter, now);
                self.answer(&slot, submitter, decided)
            }
            Err(step) => (None, Err(step)),
        }
    }

    /// Steps 2 to 4: the registered slot that the request's voucher names, and
    /// the snapshot it carries.
    fn reach<'b>(
        &self,
        body: &'b [u8],
        now: u64,
    ) -> Result<(Arc<crate::slots::MeshSlot>, &'b [u8]), DoorRefusal> {
        let (voucher, snapshot) = split_request(body).ok_or(DoorRefusal::Malformed)?;
        let Some(voucher) = std::str::from_utf8(voucher)
            .ok()
            .and_then(|token| decode_token(token).ok())
        else {
            return Err(DoorRefusal::Voucher);
        };
        let issuers: Vec<&[u8]> = self.issuers.iter().map(Vec::as_slice).collect();
        let Ok(verified) = verify_voucher(&voucher, &issuers, now) else {
            return Err(DoorRefusal::Voucher);
        };
        self.registry
            .resolve_by_authority(verified.root_pub_sec1())
            .map(|slot| (slot, snapshot))
            .ok_or(DoorRefusal::NoSlot)
    }

    /// The answer byte or the refusal of a decision on `slot`, counted and on the
    /// event stream.
    fn answer(
        &self,
        slot: &crate::slots::MeshSlot,
        submitter: [u8; 32],
        decided: DoorDecision,
    ) -> (Option<[u8; 32]>, Result<u8, DoorRefusal>) {
        let key = Some(slot.root_pub_hash());
        let answer = match decided {
            DoorDecision::Installed { .. } => {
                self.counters.installed.fetch_add(1, Ordering::Relaxed);
                self.events
                    .emit_slot("door_installed", Some(submitter), None, key, None);
                Ok(ANSWER_INSTALLED)
            }
            DoorDecision::AlreadyCurrent => {
                self.counters
                    .already_current
                    .fetch_add(1, Ordering::Relaxed);
                self.events
                    .emit_slot("door_already_current", Some(submitter), None, key, None);
                Ok(ANSWER_ALREADY_CURRENT)
            }
            DoorDecision::Refused(step) => Err(step),
        };
        (key, answer)
    }
}

/// Awaits `close` for at most `bound`, then returns whether or not it
/// finished: an endpoint's close, whose own wait has no bound.
pub(crate) async fn close_within(bound: Duration, close: impl std::future::Future<Output = ()>) {
    let _ = tokio::time::timeout(bound, close).await;
}

/// A handler's connection, closed with [`REFUSAL_CODE`] if the handler ends
/// without closing it itself: the door's shutdown aborts its handlers
/// (`abort_all`), and the last handle on a connection dropped unclosed
/// closes it with code 0, which is neither of a submitter's two outcomes.
struct RefuseOnDrop(Option<Arc<dyn MeshConn>>);

impl RefuseOnDrop {
    /// The handler closes the connection itself from here.
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for RefuseOnDrop {
    fn drop(&mut self) {
        if let Some(conn) = self.0.take() {
            conn.close(REFUSAL_CODE, b"");
        }
    }
}

/// The request: a big-endian `u16` voucher-token length, the token's bytes,
/// then the snapshot's bytes to the end (the wire, permanent).
fn split_request(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = body.split_first_chunk::<2>()?;
    let len = usize::from(u16::from_be_bytes(*len));
    (rest.len() >= len).then(|| rest.split_at(len))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use std::pin::Pin;
    use std::task::{Context, Poll};

    use proxenos_ipc::{
        CloseCause, MembershipView as _, MeshConn, MeshError, MeshId, MeshStream, PathMetrics,
        PlainMeshStream,
    };
    use proxenos_mesh_cert::VerifierPolicy;
    use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _, ReadBuf};

    use super::{
        AdmitAny, DoorBounds, DoorCounters, DoorRefusal, ENDPOINT_CLOSE_BOUND, REFUSAL_CODE,
        SnapshotDoor, close_within,
    };
    use crate::events::EventLog;
    use crate::slots::SlotRegistry;

    /// A connection that never opens a stream and records its closes, and,
    /// given `counters`, the refusals counted when each close came; `asked`
    /// is set once a handler asks it for a stream.
    #[derive(Default)]
    struct SilentConn {
        closes: Mutex<Vec<u32>>,
        counters: Option<Arc<DoorCounters>>,
        counted: Mutex<Vec<u64>>,
        asked: AtomicBool,
    }

    #[async_trait::async_trait]
    impl MeshConn for SilentConn {
        fn peer_id(&self) -> MeshId {
            [7; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            proxenos_mesh::SUBMIT_ALPN.to_vec()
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
            self.asked.store(true, Ordering::Relaxed);
            std::future::pending().await
        }
        fn close(&self, code: u32, _reason: &[u8]) {
            self.closes.lock().unwrap().push(code);
            if let Some(counters) = &self.counters {
                self.counted.lock().unwrap().push(counters.refused_total());
            }
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// The read deadline runs from the accept, where the permit is taken,
    /// not from the handler's first poll. On the paused clock, a handler
    /// first polled 1.8 s after its accept, under a 2 s deadline, closes at
    /// the 0.2 s left, not at a whole deadline after its first poll.
    #[tokio::test(start_paused = true)]
    async fn the_read_deadline_runs_from_the_accept_not_the_first_poll() {
        let registry = Arc::new(SlotRegistry::new(
            VerifierPolicy::AllowDevSoftware,
            120,
            86_400,
            Arc::new(EventLog::new(None)),
        ));
        let bounds = DoorBounds {
            read_deadline: Duration::from_secs(2),
            ..DoorBounds::PROVISIONAL
        };
        let door = SnapshotDoor::new(registry, Vec::new(), bounds, Arc::new(|| 0));
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let conn = Arc::new(SilentConn::default());
        let first_poll = tokio::time::Instant::now();
        let accepted = first_poll - Duration::from_millis(1800);
        door.clone().handle(conn.clone(), permit, accepted).await;
        let took = first_poll.elapsed();
        assert!(
            took >= Duration::from_millis(200) && took <= Duration::from_millis(201),
            "the read deadline ran from the first poll: closed {took:?} after it"
        );
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        assert_eq!(door.counters().refused(DoorRefusal::Unread), 1);
    }

    /// The door lets anybody in and knows nobody.
    #[test]
    fn the_doors_view_admits_everybody_and_knows_no_member() {
        assert!(AdmitAny.admits(&[7; 32]));
        assert!(!AdmitAny.is_member(&[7; 32]));
    }

    /// Every refusal step has its fixed name on the event line (the table is
    /// the mapping's pin: a changed or swapped string fails here), and the
    /// names are distinct.
    #[test]
    fn every_refusal_step_has_its_fixed_event_name() {
        let want = [
            "over_bound",
            "unread",
            "oversize",
            "malformed",
            "voucher",
            "no_slot",
            "empty_slot",
            "slot_detached",
            "current_not_named",
            "decode",
            "signature",
            "early_epoch",
            "verify",
            "not_named",
            "final_detached",
            "final_empty",
            "final_current_not_named",
            "final_epoch",
            "busy",
        ];
        let got: Vec<&str> = DoorRefusal::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(got, want);
        let distinct: std::collections::HashSet<&str> = got.iter().copied().collect();
        assert_eq!(distinct.len(), DoorRefusal::ALL.len());
    }

    /// A connection that offers one stream, then none, and records its
    /// closes, each also as "close" in `log`.
    struct StreamConn {
        stream: Mutex<Option<Box<dyn MeshStream>>>,
        closes: Mutex<Vec<u32>>,
        log: Log,
    }

    /// The order of a connection's close and its stream's drop.
    type Log = Arc<Mutex<Vec<&'static str>>>;

    impl StreamConn {
        fn new(stream: impl MeshStream + 'static) -> Arc<Self> {
            Self::logged(stream, Log::default())
        }

        fn logged(stream: impl MeshStream + 'static, log: Log) -> Arc<Self> {
            Arc::new(Self {
                stream: Mutex::new(Some(Box::new(stream))),
                closes: Mutex::new(Vec::new()),
                log,
            })
        }
    }

    /// A stream that records "drop" in `log` when it is dropped.
    struct DropLogged<S> {
        inner: S,
        log: Log,
    }

    impl<S> Drop for DropLogged<S> {
        fn drop(&mut self) {
            self.log.lock().unwrap().push("drop");
        }
    }

    impl<S: AsyncRead + Unpin> AsyncRead for DropLogged<S> {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_read(cx, buf)
        }
    }

    impl<S: AsyncWrite + Unpin> AsyncWrite for DropLogged<S> {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            Pin::new(&mut self.inner).poll_write(cx, buf)
        }
        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    impl<S: MeshStream> MeshStream for DropLogged<S> {
        fn reset(&mut self) {
            self.inner.reset();
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for StreamConn {
        fn peer_id(&self) -> MeshId {
            [7; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            proxenos_mesh::SUBMIT_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("one stream only".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            let next = self.stream.lock().unwrap().take();
            match next {
                Some(stream) => Ok(stream),
                None => std::future::pending().await,
            }
        }
        fn close(&self, code: u32, _reason: &[u8]) {
            self.closes.lock().unwrap().push(code);
            self.log.lock().unwrap().push("close");
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// A stream that gives ten bytes and then a read error, as a stream
    /// reset in the middle of its body does.
    #[derive(Default)]
    struct BreaksMidBody {
        gave: bool,
    }

    impl AsyncRead for BreaksMidBody {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            if self.gave {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "reset mid-body",
                )));
            }
            self.gave = true;
            buf.put_slice(&[0; 10]);
            Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for BreaksMidBody {
        fn poll_write(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            Poll::Ready(Ok(buf.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    impl MeshStream for BreaksMidBody {
        fn reset(&mut self) {}
    }

    /// A door over an empty registry under `bounds`.
    fn door_with(bounds: DoorBounds) -> Arc<SnapshotDoor> {
        let registry = Arc::new(SlotRegistry::new(
            VerifierPolicy::AllowDevSoftware,
            120,
            86_400,
            Arc::new(EventLog::new(None)),
        ));
        SnapshotDoor::new(registry, Vec::new(), bounds, Arc::new(|| 0))
    }

    /// A body that never finishes is refused at the read deadline: the
    /// deadline covers the whole read, not only the stream's arrival.
    #[tokio::test(start_paused = true)]
    async fn a_body_never_finished_is_refused_at_the_read_deadline() {
        let door = door_with(DoorBounds {
            read_deadline: Duration::from_secs(2),
            ..DoorBounds::PROVISIONAL
        });
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        client.write_all(&[0; 10]).await.unwrap();
        let conn = StreamConn::new(PlainMeshStream::new(server));
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let accepted = tokio::time::Instant::now();
        let handled = tokio::time::timeout(
            Duration::from_secs(60),
            door.clone().handle(conn.clone(), permit, accepted),
        )
        .await;
        assert!(
            handled.is_ok(),
            "a body never finished held its handler past the read deadline"
        );
        let took = accepted.elapsed();
        assert!(
            took >= Duration::from_secs(2) && took <= Duration::from_millis(2001),
            "refused {took:?} after the accept, not at the 2 s deadline"
        );
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        assert_eq!(door.counters().refused(DoorRefusal::Unread), 1);
        assert_eq!(door.available_permits(), DoorBounds::PROVISIONAL.max_conns);
        drop(client);
    }

    /// A request over the cap is refused as oversize once the cap and one
    /// byte are read, without waiting for the rest or for its end.
    #[tokio::test(start_paused = true)]
    async fn a_request_over_the_cap_is_refused_without_waiting_for_its_end() {
        let door = door_with(DoorBounds {
            request_cap: 16,
            read_deadline: Duration::from_secs(2),
            ..DoorBounds::PROVISIONAL
        });
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        client.write_all(&[0; 64]).await.unwrap();
        let conn = StreamConn::new(PlainMeshStream::new(server));
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let accepted = tokio::time::Instant::now();
        door.clone().handle(conn.clone(), permit, accepted).await;
        assert_eq!(
            accepted.elapsed(),
            Duration::ZERO,
            "the oversize refusal waited"
        );
        assert_eq!(door.counters().refused(DoorRefusal::Oversize), 1);
        assert_eq!(door.counters().refused(DoorRefusal::Unread), 0);
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        drop(client);
    }

    /// A refusal closes the connection BEFORE the request's stream drops
    /// (#867's first review round, 72676962; its first delta review): the
    /// handler holds the stream until it returns, so a stream dropped first
    /// cannot queue its own FIN or STOP_SENDING ahead of the refusal. Pinned
    /// for a request read whole and refused at a later step (its framing,
    /// Malformed) and for one refused as it is read (Oversize). Frame order
    /// is not observable on loopback, so the order is read off the mock.
    #[tokio::test(start_paused = true)]
    async fn a_refusal_closes_the_connection_before_its_stream_drops() {
        for (what, body, step) in [
            ("read whole", vec![0xff], DoorRefusal::Malformed),
            ("over the cap", vec![0; 64], DoorRefusal::Oversize),
        ] {
            let door = door_with(DoorBounds {
                request_cap: 16,
                ..DoorBounds::PROVISIONAL
            });
            let (mut client, server) = tokio::io::duplex(64 * 1024);
            client.write_all(&body).await.unwrap();
            client.shutdown().await.unwrap();
            let log = Log::default();
            let stream = DropLogged {
                inner: PlainMeshStream::new(server),
                log: log.clone(),
            };
            let conn = StreamConn::logged(stream, log.clone());
            let permit = door.permits.clone().try_acquire_owned().unwrap();
            door.clone()
                .handle(conn.clone(), permit, tokio::time::Instant::now())
                .await;
            assert_eq!(door.counters().refused(step), 1, "{what}");
            assert_eq!(*log.lock().unwrap(), vec!["close", "drop"], "{what}");
        }
    }

    /// A read error in the middle of the body is refused at once, and the
    /// handler's permit is free again.
    #[tokio::test(start_paused = true)]
    async fn a_read_error_mid_body_is_refused_at_once_and_frees_its_permit() {
        let door = door_with(DoorBounds::PROVISIONAL);
        let conn = StreamConn::new(BreaksMidBody::default());
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let accepted = tokio::time::Instant::now();
        door.clone().handle(conn.clone(), permit, accepted).await;
        assert_eq!(
            accepted.elapsed(),
            Duration::ZERO,
            "the read error's refusal waited"
        );
        assert_eq!(door.counters().refused(DoorRefusal::Unread), 1);
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        assert_eq!(
            door.available_permits(),
            DoorBounds::PROVISIONAL.max_conns,
            "the read error's refusal kept its permit"
        );
    }

    /// A refusal is counted before its close: a
    /// reader that sees the close, as a submitter does, sees it counted.
    #[tokio::test(start_paused = true)]
    async fn a_refusal_is_counted_before_its_close() {
        let door = door_with(DoorBounds {
            read_deadline: Duration::from_secs(2),
            ..DoorBounds::PROVISIONAL
        });
        let conn = Arc::new(SilentConn {
            counters: Some(door.counters.clone()),
            ..SilentConn::default()
        });
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        door.clone()
            .handle(conn.clone(), permit, tokio::time::Instant::now())
            .await;
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        assert_eq!(
            *conn.counted.lock().unwrap(),
            vec![1],
            "the refusal was not counted when its close came"
        );
    }

    /// A handler dropped mid-read, as the door's shutdown aborts its
    /// handlers, closes its connection with the refusal code, once, before
    /// its stream drops, not with the code 0 of
    /// a connection's last handle dropped unclosed. Nothing is counted, and
    /// the permit is back.
    #[tokio::test(start_paused = true)]
    async fn a_handler_dropped_mid_read_closes_with_the_refusal_code_before_its_stream_drops() {
        let door = door_with(DoorBounds {
            read_deadline: Duration::from_secs(600),
            ..DoorBounds::PROVISIONAL
        });
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        client.write_all(b"part of a body").await.unwrap();
        let log = Log::default();
        let stream = DropLogged {
            inner: PlainMeshStream::new(server),
            log: log.clone(),
        };
        let conn = StreamConn::logged(stream, log.clone());
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let handled = tokio::time::timeout(
            Duration::from_secs(1),
            door.clone()
                .handle(conn.clone(), permit, tokio::time::Instant::now()),
        )
        .await;
        assert!(handled.is_err(), "the handler ended before it was dropped");
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        assert_eq!(*log.lock().unwrap(), vec!["close", "drop"]);
        assert_eq!(door.counters().refused_total(), 0);
        assert_eq!(door.available_permits(), DoorBounds::PROVISIONAL.max_conns);
        drop(client);
    }

    /// A handler the door's shutdown aborts before its first poll still
    /// closes its connection with the refusal code: `serve`'s spawn and
    /// abort, on a current-thread runtime that never yields between them, so
    /// the task is dropped unpolled. Nothing is counted, and the permit is
    /// back.
    #[tokio::test]
    async fn a_handler_aborted_before_its_first_poll_closes_with_the_refusal_code() {
        let door = door_with(DoorBounds::PROVISIONAL);
        let conn = Arc::new(SilentConn::default());
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let mut tasks = tokio::task::JoinSet::new();
        tasks.spawn(
            door.clone()
                .handle(conn.clone(), permit, tokio::time::Instant::now()),
        );
        tasks.abort_all();
        let ended = tasks.join_next().await.expect("one task");
        assert!(ended.is_err_and(|e| e.is_cancelled()));
        assert!(
            !conn.asked.load(Ordering::Relaxed),
            "the handler ran before the abort, so this did not test an unpolled one"
        );
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
        assert_eq!(door.counters().refused_total(), 0);
        assert_eq!(door.available_permits(), DoorBounds::PROVISIONAL.max_conns);
    }

    /// A request cap of `usize::MAX` still reads and decides a small body
    /// (#867's second outside review): the read's limit, the cap and one byte,
    /// saturates instead of overflowing. The body is well formed and its
    /// voucher fails, so a read that took nothing (refused as malformed)
    /// differs from one that took the body (#867's third outside review). Its
    /// length prefix names every byte after it, so a read that took only part
    /// of the body is refused as malformed too (#867's fourth outside review).
    #[tokio::test(start_paused = true)]
    async fn a_request_cap_of_usize_max_still_reads_and_decides_a_small_body() {
        let door = door_with(DoorBounds {
            request_cap: usize::MAX,
            ..DoorBounds::PROVISIONAL
        });
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        // A two-byte token, "!!", outside the token's alphabet, and an empty
        // snapshot.
        client.write_all(&[0x00, 0x02, b'!', b'!']).await.unwrap();
        client.shutdown().await.unwrap();
        let conn = StreamConn::new(PlainMeshStream::new(server));
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        door.clone()
            .handle(conn.clone(), permit, tokio::time::Instant::now())
            .await;
        assert_eq!(door.counters().refused(DoorRefusal::Voucher), 1);
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
    }

    /// A read deadline of `Duration::MAX` still reads and decides a small
    /// body (#867's third outside review): its sum with the accept's instant
    /// is not formed with `+`, which would panic.
    #[tokio::test(start_paused = true)]
    async fn a_read_deadline_of_duration_max_still_reads_and_decides_a_small_body() {
        let door = door_with(DoorBounds {
            read_deadline: Duration::MAX,
            ..DoorBounds::PROVISIONAL
        });
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        client.write_all(&[0x00, 0x01, b'x', 0xff]).await.unwrap();
        client.shutdown().await.unwrap();
        let conn = StreamConn::new(PlainMeshStream::new(server));
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        door.clone()
            .handle(conn.clone(), permit, tokio::time::Instant::now())
            .await;
        assert_eq!(door.counters().refused(DoorRefusal::Voucher), 1);
        assert_eq!(*conn.closes.lock().unwrap(), vec![REFUSAL_CODE]);
    }

    /// A read deadline whose sum with the accept's instant the clock cannot
    /// represent is no deadline (#867's fourth outside review): a body never
    /// finished is still being read after 31 years of the paused clock, so
    /// neither a zero deadline nor the timer library's 30-year fallback
    /// stands in for it.
    #[tokio::test(start_paused = true)]
    async fn a_read_deadline_past_the_clocks_last_instant_is_no_deadline() {
        let door = door_with(DoorBounds {
            read_deadline: Duration::MAX,
            ..DoorBounds::PROVISIONAL
        });
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        // Part of a body, never finished: the client's half stays open.
        client.write_all(&[0x00, 0x02, b'!']).await.unwrap();
        let conn = StreamConn::new(PlainMeshStream::new(server));
        let permit = door.permits.clone().try_acquire_owned().unwrap();
        let handling = tokio::spawn(door.clone().handle(
            conn.clone(),
            permit,
            tokio::time::Instant::now(),
        ));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        tokio::time::advance(Duration::from_secs(31 * 365 * 86_400)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert!(
            !handling.is_finished(),
            "the read ended although its deadline is unrepresentable"
        );
        assert_eq!(door.counters().refused_total(), 0);
        assert!(conn.closes.lock().unwrap().is_empty());
        handling.abort();
        drop(client);
    }

    /// The endpoint's close is bounded (#867's security review): the
    /// library's own wait for its peers has no bound, so a close that never
    /// finishes still lets `serve` return at [`ENDPOINT_CLOSE_BOUND`]. The pin
    /// is on the bounding fn; `serve`'s one call of it goes unobserved here.
    #[tokio::test(start_paused = true)]
    async fn an_endpoint_close_that_never_finishes_returns_at_the_bound() {
        let started = tokio::time::Instant::now();
        let bounded = tokio::time::timeout(
            ENDPOINT_CLOSE_BOUND * 2,
            close_within(ENDPOINT_CLOSE_BOUND, std::future::pending::<()>()),
        )
        .await;
        assert!(bounded.is_ok(), "the close outlived its bound");
        assert_eq!(started.elapsed(), ENDPOINT_CLOSE_BOUND);
    }

    /// `serve` closes its endpoint through the bound (#867's security review,
    /// its local round), the call the pin above leaves unobserved. Scraped:
    /// no test rig serves a transport whose close never finishes. Comment
    /// lines are dropped first.
    #[test]
    fn serve_closes_its_endpoint_through_the_bound() {
        let code: String = include_str!("door.rs")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let start = code
            .find(concat!("pub async fn ", "serve("))
            .expect("serve");
        let f = &code[start..];
        let f = &f[..f.find("\n    }\n").expect("serve closes")];
        assert!(
            f.contains(concat!(
                "close_within(ENDPOINT_CLOSE_BOUND, ",
                "transport.transport().close())"
            )),
            "serve does not close its endpoint through the bound"
        );
        assert!(
            !f.contains(concat!("transport().close()", ".await")),
            "serve awaits its endpoint's close with no bound"
        );
    }
}
