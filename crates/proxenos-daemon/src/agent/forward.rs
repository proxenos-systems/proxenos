// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The FORWARDING door (gortyn/4.3): a sandbox's agent socket whose keys are
//! another seat's. The DIALING seat's half of `proxenos/ssh-agent/1`; the
//! key-holding half is `crate::mesh_ssh_agent`.
//!
//! # What this door decides, and what it must not
//!
//! Grants are scoped to the ENFORCING seat, so this door runs NO grant verdict
//! and never reads its own seat's enforcement mode: it drives the pure driver
//! with one constant pass-through coverage ([`PASS_THROUGH`]). Its filter is
//! the two engine-plane capabilities, checked per request at the broker's ONE
//! capability site, and then phase 3's protocol hygiene unchanged — so a
//! forbidden, malformed or tainted message never leaves the seat. Either side
//! may refuse; only the key-holding seat can allow.
//!
//! # Raw frames before the driver
//!
//! Only raw agent-protocol messages cross, and the key-holding seat is the
//! sole authority parser. The pure driver owns its decoder and answers a
//! session-bind itself, so the door runs its OWN [`FrameDecoder`], keeps each
//! raw frame, and feeds the driver exactly one re-encoded frame per `next()` —
//! the key-holding seat's re-framing, mirrored. What crosses is `[type] ++
//! payload`: the wire carries one length, not two.
//!
//! # One local connection, one stream, for life
//!
//! The stream opens at the connection's first CROSSING message and is never
//! re-opened: a fresh stream would reach the key-holding seat without this
//! connection's verified bind, and a request bound to a refused destination
//! would be judged as unbound. A failed open, a lost stream and a wire
//! violation each answer FAILURE and close the local connection; a per-request
//! refusal is final for that request and leaves both up. Nothing here ever
//! falls back to this seat's own agent.
//!
//! # The seam
//!
//! [`AgentForwarder`] is the door's whole view of the mesh, so this module
//! names no mesh type and its tests run on the mesh-less build. It is
//! late-bound ([`ForwarderSlot`]) because the broker is built before the
//! supervisor starts; unset at request time is `peer_unreachable`.

use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};

use proxenos_audit::{AGENT_REQUEST_REASONS, AuditLogExt as _, LOCAL_ONLY_REASONS};
use proxenos_kernel::EnforcePosture;
use proxenos_proto::audit::{AgentConnectionClosedPayload, AgentRequestPayload};
#[cfg(unix)]
use proxenos_sandbox::agent::{AgentChannelHandle, AgentConnectionSink, RefusalNotice};
use proxenos_sandbox::agent::{AgentForwardScope, AgentScope};
use proxenos_ssh_agent_broker::connection::{Connection, Outcome, Step};
use proxenos_ssh_agent_broker::framing::{Frame, FrameDecoder, encode_frame};
use proxenos_ssh_agent_broker::identities::Coverage;
use proxenos_ssh_agent_broker::message::{failure, reply};
use proxenos_ssh_agent_broker::session_bind::{BindOutcome, BindRefusal, BoundBy};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

#[cfg(unix)]
use super::open_door;
use super::{AgentBroker, Ask, CoverageCheck, micros, request_row, stamp_connection, wall_micros};

/// `direction` on every row this door writes (the `ssh.stream_closed`
/// vocabulary); `peer_device_uuid` then names the KEY-HOLDING seat.
const DIRECTION_DIALED: &str = "dialed";

/// The pass-through coverage, a CONSTANT. Under `advisory` the core's sign
/// pre-check never refuses for coverage and its identities filter lists every
/// plain key, so nothing about this seat's grant set reaches a forwarded
/// request. (The filter still withholds certificates and rewrites comments to
/// fingerprints — hygiene the key-holding seat already applied, so over an
/// honest reply it is the identity.)
const PASS_THROUGH: Coverage<'static> = Coverage {
    keys: &[],
    advisory: true,
    approval: None,
};

/// The attestation slot a sandbox door ALWAYS sends, so that on an honest
/// seat an absent slot means a host-side request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForwardSlot {
    pub sandbox_id: String,
    /// Empty for a raw create, which has no recipe.
    pub recipe_content_hash: String,
}

/// Why a stream could not be opened.
#[derive(Debug)]
#[cfg_attr(
    not(feature = "mesh"),
    allow(
        dead_code,
        reason = "constructed only behind the seam, and a mesh-less build has no implementer"
    )
)]
pub(crate) enum ForwardOpenError {
    /// The key-holding seat refused the open, with ITS reason — remote text,
    /// to be passed through [`relayed_reason`] before it is recorded or logged.
    Refused(String),
    /// The dial or the handshake failed on the PATH. The detail is NOT
    /// wholly locally authored: a transport error's text can carry the
    /// bytes of a peer's QUIC close reason, unescaped. It is never recorded,
    /// and it is logged with `?` (escaped, one line), never `%`.
    Unreachable(String),
    /// The key-holding seat violated the wire on its decision frame; the
    /// stream is already RESET. The detail is locally authored.
    Violation(String),
}

/// Why a forwarded request produced no reply.
#[derive(Debug)]
#[cfg_attr(
    not(feature = "mesh"),
    allow(
        dead_code,
        reason = "constructed only behind the seam, and a mesh-less build has no implementer"
    )
)]
pub(crate) enum ForwardError {
    /// Refused for this request only; the stream stays up. Remote text.
    Refused(String),
    Gone(StreamGone),
}

/// A stream that is over. The details are locally authored.
#[derive(Debug)]
#[cfg_attr(
    not(feature = "mesh"),
    allow(
        dead_code,
        reason = "constructed only behind the seam, and a mesh-less build has no implementer"
    )
)]
pub(crate) enum StreamGone {
    /// It died, its gap timeout fired, or a write failed.
    Lost(String),
    /// The key-holding seat violated the wire; the stream is already RESET.
    Violation(String),
}

#[async_trait::async_trait]
pub(crate) trait AgentForwarder: Send + Sync {
    /// Open one accepted stream on `target_device_uuid`. `correlation_id` is
    /// a canonical uuid this door asserts for the audit join.
    async fn open(
        &self,
        target_device_uuid: &str,
        correlation_id: &str,
        slot: Option<ForwardSlot>,
    ) -> Result<Box<dyn ForwardStream>, ForwardOpenError>;
}

#[async_trait::async_trait]
pub(crate) trait ForwardStream: Send {
    /// Round-trip one message (`[type] ++ payload`).
    async fn request(
        &mut self,
        message: Zeroizing<Vec<u8>>,
    ) -> Result<Zeroizing<Vec<u8>>, ForwardError>;
    /// Watch the stream while nothing is pending; returns only when it is
    /// gone. MUST be cancel-safe: the door drops it whenever its client
    /// speaks.
    async fn idle(&mut self) -> StreamGone;
    /// End the stream so the key-holding seat observes a RESET — for a
    /// violation only this door can see (a reply of the wrong type).
    fn reset(&mut self);
}

/// Where the mesh adapter lands once the supervisor is up.
pub(crate) type ForwarderSlot = Arc<OnceLock<Arc<dyn AgentForwarder>>>;

/// The registered reasons THIS door authors itself, which a remote therefore
/// may never write into this seat's chain (gortyn/4.4, the amended P4-41).
///
/// Four are this door's own account of the PATH and of its own verdict —
/// `capability_denied` is single-sited at the capability site both doors
/// share (`agent.rs`), and `self_dial`, `peer_unreachable` and `stream_lost`
/// are decided here. The fifth is the gate's own fallback, which a remote
/// asserting it would be indistinguishable from version skew.
///
/// This is the ONE list. `the_relay_gate_excludes_exactly_the_reasons_this_door_authors`
/// proves it equals what the door's sources actually author, so a sixth
/// producer cannot be added without classifying it.
pub(crate) const DOOR_AUTHORED_REASONS: &[&str] = &[
    "capability_denied",
    "peer_unreachable",
    "self_dial",
    "stream_lost",
    "unregistered_refusal_reason",
];

/// The relay gate (P4-41 as amended at gortyn/4.4 and gortyn/phase-6): a
/// remote reason is recorded only if it is in this seat's OWN registered
/// vocabulary AND is neither one this door itself authors nor one only a local
/// ask can author, and then as the LOCAL string, so no remote-authored byte
/// enters the chain or a log line. Anything else is the one fixed string,
/// which keeps version skew visible.
///
/// `GRANT_DENIAL_REASONS` is a strict subset of `AGENT_REQUEST_REASONS`, so it
/// is not consulted separately — chaining it was a no-op.
///
/// # Why the door's own five are refused (RULED 2026-09-19)
///
/// A buggy or hostile key-holding seat could otherwise choose a refusal string
/// that reads, on this seat's chain, as this seat's own local verdict or its
/// own account of the path. The rows are metadata and never authority, and the
/// join is candidate-based, so nothing was ever authorized differently — but
/// 4.4 raises the stakes: host-door rows carry the OWNER USER as actor, so a
/// forged `capability_denied` would read as a verdict about a human's own
/// capability. Refusing them completes decision 8's own sentence ("a failure of
/// the PATH is recorded as such … never as a fault of the key-holding seat's
/// upstream agent") in the mirror direction.
///
/// # Why the four approval outcomes are refused (gortyn/phase-6, PRD decision 3)
///
/// `approval_timeout`, `approval_declined`, `approval_failed` and
/// `approval_withdrawn` are [`LOCAL_ONLY_REASONS`]: only an ask on a seat's own
/// local door writes one, and the key-holding seat's tenant never prompts, so
/// no peer can honestly author one. Accepted, a forged `approval_declined`
/// would read on this seat's chain as a HUMAN's decision about a request no
/// human was ever asked about. They become the fixed string like the door's
/// own five, by the same one-list, scraped discipline (the list and its proof
/// live in `proxenos-audit`, beside the vocabulary they classify).
///
/// The accepted set is therefore the broker crate's own 40 refusal reasons,
/// less those four, plus the 2 only the KEY-HOLDING seat's serve loop authors
/// (`peer_stream_limit`, `sign_capacity`) — **38**, of the 47 registered. It is
/// stated by construction, not hand-picked: [`DOOR_AUTHORED_REASONS`] is
/// scraped against the door's sources, [`LOCAL_ONLY_REASONS`] against the
/// verdict's own vocabulary, and
/// `the_two_key_holding_reasons_are_authored_by_the_serving_seat` pins the two.
///
/// `self_dial` is refused with the rest although K can essentially never author
/// it honestly (`AuthorizedSet::sole_device_uuid_of` is injective on v3, so the
/// peer would have to BE this endpoint, and then this seat's own refusal fires
/// first and nothing is dialed). Keeping it would have made the accept set a
/// hand-carved exception to a partition that is otherwise computed.
pub(crate) fn relayed_reason(remote: &str) -> &'static str {
    AGENT_REQUEST_REASONS
        .iter()
        .copied()
        .find(|registered| *registered == remote)
        .filter(|registered| {
            !DOOR_AUTHORED_REASONS.contains(registered) && !LOCAL_ONLY_REASONS.contains(registered)
        })
        .unwrap_or("unregistered_refusal_reason")
}

/// Whether the core's step for one frame CROSSES, and the reply type the
/// key-holding seat must answer it with. A `Reply` crosses iff it is a SERVED
/// session-bind — the bind the local driver would have answered itself, which
/// the key-holding seat must see to prove destinations on its own state.
/// Every other `Reply` (`query`, every local refusal) stays on this seat.
pub(super) fn crossing_reply(step: &Step<'_>) -> Option<u8> {
    match step {
        Step::Identities(_) => Some(reply::IDENTITIES_ANSWER),
        Step::Sign(_) => Some(reply::SIGN_RESPONSE),
        Step::Reply { record, .. } => {
            (record.bind == Some(BindOutcome::Verified)).then_some(reply::SUCCESS)
        }
    }
}

/// The sink the daemon installs: the local door and the forwarding door over
/// one broker. The forwarding half lives here rather than as a field on
/// [`AgentBroker`] so the local door's type — and phase 3's tests, which
/// build it by literal — stay byte-unchanged.
#[derive(Clone)]
pub(crate) struct AgentDoors {
    pub broker: AgentBroker,
    pub forwarder: ForwarderSlot,
}

// The SANDBOX sink: its local half is the Unix-only per-sandbox door
// (gortyn/8.1, P8-6). The forwarding driver it hands connections to
// (`serve_forward`) compiles everywhere.
#[cfg(unix)]
impl AgentConnectionSink for AgentDoors {
    fn available(&self, forward_target: Option<&str>) -> bool {
        self.broker.available(forward_target)
    }

    fn open(&self, scope: AgentScope, notice: RefusalNotice) -> AgentChannelHandle {
        self.broker.open(scope, notice)
    }

    /// The local door's accept loop, verbatim ([`open_door`]): this door
    /// DRIVES at most `AGENT_DRIVEN_LIMIT` connections, a queued connection
    /// holds no stream, and the map is 1:1 — which is the per-door stream cap
    /// (P4-45), structurally.
    fn open_forward(&self, scope: AgentScope, forward: AgentForwardScope) -> AgentChannelHandle {
        let doors = self.clone();
        open_door(
            &self.broker.shutdown,
            &self.broker.work,
            move |socket, stop| {
                let doors = doors.clone();
                let forward = forward.clone();
                async move { doors.serve_forward(scope, &forward, socket, stop).await }
            },
        )
    }
}

/// One local connection's stream, for life.
enum Stream {
    Unopened,
    Open(Box<dyn ForwardStream>),
    /// Over — lost, refused at open, or closed by a local taint. Never
    /// re-opened.
    Closed,
}

struct Link {
    stream: Stream,
    /// Set when an open is ATTEMPTED, so a refused open's rows carry what the
    /// key-holding seat's refusal row carries.
    correlation_id: Option<String>,
    /// Crossings ATTEMPTED so far; the next one's `request_index`.
    forwarded: u64,
    /// gortyn/4.4: the HOST door's owner, so the close row names the principal
    /// its request rows named. SEEDED at the connection's entry and then
    /// refreshed by each request's own read, never erased by one: a
    /// connect-and-close with no request would otherwise write a close row
    /// whose four actor columns are all `None` — the shape decision 8 reserves
    /// for the key-holding seat's authority record — and any same-uid process
    /// could append those without bound, anonymously. Always `None` on a
    /// sandbox door, and on a seat that has no owner user yet.
    owner: Option<proxenos_types::UserId>,
}

/// How one crossing ended.
enum Crossed {
    /// The key-holding seat's reply, of the expected type.
    Reply(Frame),
    /// The client gets FAILURE and the row gets `reason`. `close` is the local
    /// connection's close reason when the failure is terminal for it.
    Failed {
        reason: &'static str,
        close: Option<&'static str>,
    },
}

struct Crossing {
    outcome: Crossed,
    /// Present iff the message was handed to the STREAM — i.e. the crossing
    /// was attempted, which is what "forwarded" means here and what the PRD's
    /// "only a forwarded request has an index" excludes: a request refused
    /// BEFORE forwarding (a capability denial, a self-target, an unopened
    /// stream) has none.
    ///
    /// Deliberately not "iff the far end read it", which this seam cannot
    /// know (gortyn/4.3 review). A stream that dies has almost always carried
    /// the message already — that is the case
    /// `a_lost_or_violating_stream_fails_the_request_and_closes_the_connection`
    /// pins at `Some(1)` — and withholding the index there would lose a
    /// legitimate join candidate to protect against the rarer case of a write
    /// that failed before any byte left. Stated residual: in that rarer case
    /// the dialed row carries an index the key-holding seat never counted. It
    /// is audit metadata and never authority, and decision 8 already makes the
    /// join candidate-based rather than guaranteed-unique.
    request_index: Option<u64>,
}

/// K's `[type] ++ payload` as a core [`Frame`], via the core's own encoder
/// and a throwaway decoder — no public `Frame` constructor exists or is
/// needed.
fn reply_frame(message: &[u8]) -> Option<Frame> {
    let (kind, payload) = message.split_first()?;
    let framed = Zeroizing::new(encode_frame(*kind, payload).ok()?);
    let mut decoder = FrameDecoder::new();
    decoder.push(&framed).ok()?;
    decoder.next_frame().ok()?
}

impl AgentDoors {
    /// gortyn/4.3's entry, byte-unchanged for its two callers: a sandbox's
    /// forwarding mount is one ASKER of the driver below. No Windows caller
    /// (no Windows tier has a sandbox agent socket yet; see `AgentBroker`).
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) async fn serve_forward<S>(
        &self,
        scope: AgentScope,
        forward: &AgentForwardScope,
        socket: S,
        stop: CancellationToken,
    ) where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let ask = Ask::Sandbox { scope, forward };
        self.serve_ask(&ask, SystemTime::now(), socket, stop).await;
    }

    /// gortyn/4.4's entry: the seat's own HOST door. The same driver, the
    /// same hygiene, the same capability site — a different asker, and that
    /// is deliberately the whole difference. A second copy of the crossing
    /// loop would fork the relay gate, the reply validation and the
    /// one-stream-for-life rule, and the two doors would report differently.
    pub(crate) async fn serve_host<S>(
        &self,
        door: &super::host_door::HostDoor,
        socket: S,
        stop: CancellationToken,
    ) where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let ask = Ask::Host { door };
        self.serve_ask(&ask, SystemTime::now(), socket, stop).await;
    }

    /// `started_at` is when serving the connection started, for its close row.
    pub(super) async fn serve_ask<S>(
        &self,
        ask: &Ask<'_>,
        started_at: SystemTime,
        mut socket: S,
        stop: CancellationToken,
    ) where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let connection = uuid::Uuid::new_v4().to_string();
        let mut requests = 0;
        let mut link = Link {
            stream: Stream::Unopened,
            correlation_id: None,
            forwarded: 0,
            owner: match ask {
                Ask::Host { .. } => super::host_door::HostDoor::owner(&self.broker.plane),
                _ => None,
            },
        };
        let reason = tokio::select! {
            biased;
            () = stop.cancelled() => ask.closed(),
            reason = self.drive_forward(
                ask, &connection, &mut socket, &mut requests, &mut link,
            ) => reason,
        };
        // Both ends go before the final audit await: teardown revokes access
        // promptly, and the key-holding seat sees the stream end (a FIN)
        // rather than an idle stream held across a busy audit store.
        drop(socket);
        link.stream = Stream::Closed;
        let (user, session, task, sandbox) = ask.row_actor(link.owner).actors();
        self.broker
            .audit
            .append_or_log(proxenos_audit::build_event(
                AgentConnectionClosedPayload {
                    sandbox_id: ask.sandbox_id(),
                    connection_id: connection,
                    reason: reason.to_owned(),
                    requests,
                    duration_us: wall_micros(started_at),
                    peer_device_uuid: ask.target().unwrap_or_default().to_owned(),
                    direction: DIRECTION_DIALED.into(),
                    // The peer is named by uuid; this seat presented nothing.
                    presenting_endpoint_id: String::new(),
                    correlation_id: link.correlation_id.unwrap_or_default(),
                },
                user,
                session,
                task,
                sandbox,
            ))
            .await;
    }

    async fn drive_forward<S>(
        &self,
        ask: &Ask<'_>,
        connection: &str,
        socket: &mut S,
        requests: &mut u64,
        link: &mut Link,
    ) -> &'static str
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut decoder = FrameDecoder::new();
        let mut driver = Connection::new();
        let mut bind_attempt = None;
        let mut tainted = false;
        // The key-holding seat did NOT record the connection's crossing bind
        // (it refused it, or the path failed first) while the local driver
        // verified it and keeps it. From then on this seat's rows state K's
        // view of the destination, never the driver's (review F-23).
        //
        // Set once and never cleared, because nothing can clear it: the local
        // driver verifies at most ONE bind per connection (a second is refused
        // `already_bound` here and never crosses), so no later bind can reach
        // K to be recorded.
        let mut bind_unrecorded = false;
        let mut buffer = Zeroizing::new([0u8; 8192]);
        loop {
            // Drain complete frames before reading again, one frame into the
            // driver per `next()`, so the raw bytes of the frame a step came
            // from are always the ones in hand.
            loop {
                let frame = match decoder.next_frame() {
                    Ok(Some(frame)) => frame,
                    Ok(None) => break,
                    Err(_) => return "framing",
                };
                let mut message = Zeroizing::new(Vec::with_capacity(1 + frame.payload().len()));
                message.push(frame.kind());
                message.extend_from_slice(frame.payload());
                let Ok(framed) = encode_frame(frame.kind(), frame.payload()) else {
                    return "framing";
                };
                let framed = Zeroizing::new(framed);
                drop(frame);
                if driver.push(&framed).is_err() {
                    return "framing";
                }
                let step = match driver.next(&PASS_THROUGH) {
                    Ok(Some(step)) => step,
                    Ok(None) | Err(_) => return "framing",
                };
                *requests += 1;
                let started = Instant::now();
                let checked = match self
                    .broker
                    .check_request_capabilities(ask, connection, &step, tainted, started)
                    .await
                {
                    Ok(checked) => checked,
                    Err(mut denied) => {
                        drop(step); // Any unresolved effect poisons the connection; close below.
                        // The site already named WHICH capability refused (or
                        // neither, on an unarmed host door); the stamp adds
                        // only what is true of every row here.
                        stamp(&mut denied.row, ask, link);
                        // A refusal that read an owner names it on the CLOSE
                        // row too, so the connection's two rows agree.
                        if let super::RowActor::Owner(owner) = denied.actor {
                            link.owner = owner.or(link.owner);
                        }
                        self.broker
                            .record_request(denied.actor, denied.row, started)
                            .await;
                        let _ = socket.write_all(&failure()).await;
                        return denied.close_reason;
                    }
                };
                link.owner = checked.owner.or(link.owner);

                // Hygiene first: a step the core answered itself never
                // reaches `cross`, so it puts ZERO frames on the mesh.
                let crossing = match crossing_reply(&step) {
                    Some(expect) => Some(self.cross(ask, link, message, expect).await),
                    None => None,
                };
                let request_index = crossing.as_ref().and_then(|c| c.request_index);
                let mut failed = None;
                let (reply, mut record) = match (step, crossing.map(|c| c.outcome)) {
                    // Local answers: hygiene refusals, `query`, a refused bind.
                    (Step::Reply { frame, record }, None) => (frame, record),
                    // A bind the local driver served crosses, and the client
                    // receives the KEY-HOLDING seat's answer to it.
                    (Step::Reply { record, .. }, Some(Crossed::Reply(answer))) => (
                        encode_frame(answer.kind(), answer.payload())
                            .expect("a reply that framed re-frames"),
                        record,
                    ),
                    // K never recorded it, so its row names no destination.
                    (Step::Reply { mut record, .. }, Some(Crossed::Failed { reason, close })) => {
                        failed = Some((reason, close));
                        bind_unrecorded = true;
                        record.bind_hostkey_fp = None;
                        (failure(), record)
                    }
                    (Step::Identities(pending), Some(Crossed::Reply(answer))) => {
                        let (frame, record) = pending.answer(&answer, &PASS_THROUGH);
                        if record.outcome != Outcome::Served {
                            // The right type and an unparsable body: a reply
                            // this side cannot decode is a wire violation.
                            failed = Some(violation(link, ask, "identities answer"));
                        }
                        (frame, record)
                    }
                    (Step::Sign(pending), Some(Crossed::Reply(answer))) => {
                        pending.allow().relay(&answer)
                    }
                    // The pendings are resolved through the core's own
                    // terminals — a dropped pending poisons the connection —
                    // and the row's reason is overridden below: a tenant or
                    // path reason is not one the core can name.
                    (Step::Identities(pending), Some(Crossed::Failed { reason, close })) => {
                        failed = Some((reason, close));
                        pending.unavailable()
                    }
                    (Step::Sign(pending), Some(Crossed::Failed { reason, close })) => {
                        failed = Some((reason, close));
                        pending.allow().unavailable()
                    }
                    (Step::Identities(_) | Step::Sign(_), None) => {
                        unreachable!("`crossing` answers Some for both pendings")
                    }
                };
                let reply = Zeroizing::new(reply);
                // K resolves a sign on a connection with no bind of its own:
                // the hostbound blob's key alone, or nothing — exactly
                // `resolve_destination`'s unbound arm.
                if bind_unrecorded
                    && let Some(context) = record.context.as_mut()
                    && matches!(context.bound_by, Some(BoundBy::SessionBind | BoundBy::Both))
                {
                    context.dest_hostkey_fp = context.hostbound_fp.clone();
                    context.bound_by = Some(if context.hostbound_fp.is_some() {
                        BoundBy::Hostbound
                    } else {
                        BoundBy::None
                    });
                }
                if let Some(bind) = record.bind {
                    bind_attempt = Some(bind);
                    tainted |= bind == BindOutcome::Refused(BindRefusal::Forwarding);
                    if tainted {
                        // A local taint closes the stream — a FIN, since a
                        // taint is not a wire violation — and a connection
                        // tainted before it ever crossed never opens one.
                        // The connection itself stays up answering `tainted`,
                        // exactly as the local door's does. The core already
                        // refuses everything on it before it could cross, so
                        // the unopened half is belt and braces.
                        link.stream = Stream::Closed;
                    }
                }
                // The ONE `Record` mapping. The mode handed to it is a
                // constant, not a read: no local grant verdict ran.
                let mut row = request_row(
                    &ask.sandbox_id(),
                    connection,
                    record,
                    EnforcePosture::Off,
                    CoverageCheck::NotRun,
                    None,
                    None,
                    micros(started),
                );
                if let Some((reason, _)) = failed {
                    // The door's own mapping: a tenant or path reason in
                    // place of the core terminal's `upstream_*`.
                    row.outcome = "refused".into();
                    row.reason = reason.into();
                    row.detail = String::new();
                }
                stamp(&mut row, ask, link);
                // Both capabilities passed the site for this request — the
                // ids the site actually judged, which on the host door are
                // the pair it selected for THIS request.
                row.presence_capability = checked.presence.0.to_string();
                row.forward_capability = checked
                    .forward
                    .map(|id| id.0.to_string())
                    .unwrap_or_default();
                row.request_index = request_index;
                stamp_connection(&mut row, bind_attempt, tainted);
                if bind_unrecorded && bind_attempt == Some(BindOutcome::Verified) {
                    // The key-holding seat refused the bind this driver
                    // verified; the row reports what K holds (F-23).
                    row.bind_attempt = "refused".into();
                }
                self.broker
                    .record_request(ask.row_actor(link.owner), row, started)
                    .await;
                if socket.write_all(&reply).await.is_err() {
                    return "io";
                }
                if let Some((_, Some(close))) = failed {
                    return close;
                }
            }
            let woke = match &mut link.stream {
                Stream::Open(stream) => tokio::select! {
                    biased;
                    read = socket.read(&mut buffer[..]) => Woke::Client(read),
                    gone = stream.idle() => Woke::Stream(gone),
                },
                Stream::Unopened | Stream::Closed => {
                    Woke::Client(socket.read(&mut buffer[..]).await)
                }
            };
            match woke {
                // Accepted-idle liveness is this door's: a stream that dies
                // between requests closes the local connection now, not at
                // the client's next sign. No request was pending, so no row.
                Woke::Stream(gone) => {
                    link.stream = Stream::Closed;
                    return lost(ask, gone);
                }
                Woke::Client(Ok(0)) => {
                    return if decoder.finish().is_ok() {
                        "eof"
                    } else {
                        "framing"
                    };
                }
                Woke::Client(Ok(n)) => {
                    if decoder.push(&buffer[..n]).is_err() {
                        return "framing";
                    }
                }
                Woke::Client(Err(_)) => return "io",
            }
        }
    }

    /// Forward one message: the self-target refusal, the stream's one open,
    /// the round trip, and the reply's type check. Touches no driver state.
    async fn cross(
        &self,
        ask: &Ask<'_>,
        link: &mut Link,
        message: Zeroizing<Vec<u8>>,
        expect: u8,
    ) -> Crossing {
        let target = ask.target().unwrap_or_default();
        let refused = |reason, close| Crossing {
            outcome: Crossed::Failed { reason, close },
            request_index: None,
        };
        // A seat never dials itself (P4-43): only proxd holds the seat's
        // transport key, and the local door is strictly better for a local
        // ask. The seat is named by the key-holding seat's own rule — the
        // SOLE binding of this endpoint — so the two ends agree.
        //
        // The HOST door is refused here as well as at startup: the startup
        // check reads a uuid a later snapshot install can change, so this is
        // the one that holds for the daemon's whole life.
        if self.broker.plane.seat_device_uuid().as_deref() == Some(target) {
            tracing::warn!(
                target: "mesh",
                sandbox_id = %ask.sandbox_id(),
                "agent forwarding target is this seat; refusing without dialing"
            );
            return refused("self_dial", Some("mesh_closed"));
        }
        if matches!(link.stream, Stream::Unopened) {
            let Some(forwarder) = self.forwarder.get() else {
                link.stream = Stream::Closed;
                return refused("peer_unreachable", Some("mesh_closed"));
            };
            let correlation_id = uuid::Uuid::new_v4().to_string();
            link.correlation_id = Some(correlation_id.clone());
            match forwarder.open(target, &correlation_id, ask.slot()).await {
                Ok(stream) => link.stream = Stream::Open(stream),
                Err(error) => {
                    // A refusal is final: this connection never opens again.
                    link.stream = Stream::Closed;
                    let (reason, close) = match error {
                        ForwardOpenError::Refused(remote) => {
                            let reason = relayed_reason(&remote);
                            // An open refusal is TERMINAL for this connection
                            // and the sandbox sees only a FAILURE byte, so
                            // without this line the only trace on the seat the
                            // operator is actually sitting at is an audit row
                            // nobody queries — the key-holding seat's own WARN
                            // is on another machine. Per-REQUEST refusals stay
                            // unlogged here on purpose: those are ordinary (a
                            // client walking its keys) and would drown this.
                            //
                            // `reason` is the RELAYED local string, never the
                            // remote's bytes (P4-41), so this cannot put
                            // peer-authored text in the log.
                            tracing::warn!(
                                target: "mesh",
                                sandbox_id = %ask.sandbox_id(),
                                peer_device_uuid = %target,
                                %reason,
                                "the key-holding seat refused this seat's agent stream; \
                                 the connection is closed and will not be re-opened"
                            );
                            (reason, "mesh_closed")
                        }
                        // `?detail`, never `%`: the text may carry a peer's
                        // QUIC close-reason bytes, and escaped they cannot
                        // forge a line or reach a terminal (the precedent is
                        // presence.rs's `{reason:?}`).
                        ForwardOpenError::Unreachable(detail) => {
                            tracing::warn!(
                                target: "mesh",
                                sandbox_id = %ask.sandbox_id(),
                                peer_device_uuid = %target,
                                ?detail,
                                "agent forwarding stream could not be opened"
                            );
                            ("peer_unreachable", "mesh_closed")
                        }
                        // The row reason stays the path's; the close says
                        // what happened to the wire (ruled 2026-09-23).
                        ForwardOpenError::Violation(detail) => {
                            tracing::warn!(
                                target: "mesh",
                                sandbox_id = %ask.sandbox_id(),
                                peer_device_uuid = %target,
                                ?detail,
                                "the key-holding seat violated the wire on its agent \
                                 decision; the connection is closed"
                            );
                            ("peer_unreachable", "framing")
                        }
                    };
                    return refused(reason, Some(close));
                }
            }
        }
        let Stream::Open(stream) = &mut link.stream else {
            // The stream is over and is never re-opened.
            return refused("stream_lost", Some("mesh_closed"));
        };
        let request_index = Some(link.forwarded);
        link.forwarded = link.forwarded.saturating_add(1);
        let outcome = match stream.request(message).await {
            Ok(answer) => match reply_frame(&answer).filter(|frame| frame.kind() == expect) {
                Some(frame) => Crossed::Reply(frame),
                None => {
                    let (reason, close) = violation(link, ask, "reply type");
                    Crossed::Failed { reason, close }
                }
            },
            Err(ForwardError::Refused(remote)) => Crossed::Failed {
                reason: relayed_reason(&remote),
                close: None,
            },
            Err(ForwardError::Gone(gone)) => {
                link.stream = Stream::Closed;
                Crossed::Failed {
                    reason: "stream_lost",
                    close: Some(lost(ask, gone)),
                }
            }
        };
        Crossing {
            outcome,
            request_index,
        }
    }
}

/// What woke an idle connection.
enum Woke {
    Client(std::io::Result<usize>),
    Stream(StreamGone),
}

/// A violation only this door can see: RESET the stream, never FIN it.
fn violation(
    link: &mut Link,
    ask: &Ask<'_>,
    what: &'static str,
) -> (&'static str, Option<&'static str>) {
    if let Stream::Open(stream) = &mut link.stream {
        stream.reset();
    }
    link.stream = Stream::Closed;
    let close = lost(ask, StreamGone::Violation(what.into()));
    ("stream_lost", Some(close))
}

/// The local connection's close reason for a stream that is over.
fn lost(ask: &Ask<'_>, gone: StreamGone) -> &'static str {
    let (close, detail) = match gone {
        StreamGone::Lost(detail) => ("mesh_closed", detail),
        StreamGone::Violation(detail) => ("framing", detail),
    };
    tracing::warn!(
        target: "mesh",
        peer_device_uuid = %ask.target().unwrap_or_default(),
        close,
        %detail,
        "agent forwarding stream ended; closing the local connection"
    );
    close
}

/// What EVERY row of this door carries, a capability denial included: the
/// direction, the key-holding seat, the stream's correlation id once an open
/// was attempted — and three fields left EMPTY, because no local grant
/// verdict ran: there is no enforcement mode, no coverage answer and no
/// advisory denial to report.
fn stamp(row: &mut AgentRequestPayload, ask: &Ask<'_>, link: &Link) {
    row.direction = DIRECTION_DIALED.into();
    row.peer_device_uuid = ask.target().unwrap_or_default().to_owned();
    row.correlation_id = link.correlation_id.clone().unwrap_or_default();
    row.posture = String::new();
    row.key_covered = None;
    row.advisory_denial = String::new();
}
