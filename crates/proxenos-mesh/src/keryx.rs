// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/keryx/1` protocol (`future/0102`): two seats prove their
//! capability keys to each other and then say what they have. One exchange on
//! one stream of one connection:
//!
//! | Step | Dialer | Accepting seat |
//! |---|---|---|
//! | 1 | `Hello`: its proof | |
//! | 2 | | judges it: `Hello` with its own proof, or `Refused` and the end |
//! | 3 | judges that: `State`, or `Refused` and the end | |
//! | 4 | | `State`, and the end |
//!
//! So neither side says anything about itself before it has judged the other's
//! proof. The compiler holds the order: a `State` goes out only with a
//! `ProvedKey`, which only a judgement makes.
//!
//! **A proof counts for the key that made it.** Once it is accepted, each send, and
//! the use of the peer's own state, asks the installed set, on a dialed connection
//! too, whether the peer is still a member with that key (`crate::carrier`).
//!
//! This crate carries the wire and stays grant-blind and audit-free, as with
//! stoa: the injected [`KeryxHandler`] judges a proof and writes the row.
//!
//! **The last word must arrive.** Closing a connection may discard what the peer
//! has not read yet, so the side that says it ends its stream and waits for the
//! other side's close, five seconds at most.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use prost::Message;
use proxenos_ipc::{IrohTransport, MeshConn, MeshError, MeshId, MeshStream, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, CapabilityEnvelope};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::codec::{Framed, LengthDelimitedCodec};

use crate::carrier::{Gated, ProvedKey, SendAdmission};
use crate::outbound::{self, RequestConn};
use crate::supervisor::{Event, hex};
use crate::{CLOSE_PROTOCOL_ERROR, CLOSE_SHUTDOWN, KERYX_ALPN, MeshCallError};

/// The most that one frame carries. The codec refuses a longer one by its length,
/// before it makes room.
const MAX_FRAME_LEN: usize = 4 * 1024;

/// The accepting side's limit on the dialer's first frame, from the moment the
/// exchange has its places.
const FIRST_FRAME_DEADLINE: Duration = Duration::from_secs(5);

/// The limit on one exchange: here from the moment it has its places, on the
/// dialing side from the opening of its stream. The dialer's runs while its
/// exchange is queued at the other seat.
const EXCHANGE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a member's exchange waits here for the one before it.
const QUEUE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the side with the last word waits for the other side's close.
const LAST_WORD_LINGER: Duration = Duration::from_secs(5);

/// The limit on a dial, as for a stoa call.
const DIAL_DEADLINE: Duration = Duration::from_secs(30);
// A dial under this bound must not outlast the accept side's handshake deadline.
const _: () =
    assert!(DIAL_DEADLINE.as_nanos() <= proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE.as_nanos());

/// Accepted exchanges under way at a time, of all members together.
const EXCHANGES: usize = 16;

/// A proof is dated this far back and is good for this long after now, so that a
/// seat whose clock is off by less can still hear of a revocation.
pub(crate) const PROOF_SKEW_SECS: u64 = 24 * 3600;

const DONE: &[u8] = b"keryx-done";
const BUSY: &[u8] = b"keryx-busy";

/// Every reason a seat gives for refusing a proof: those of
/// [`proxenos_mesh_cert::EnvelopeError::reason`], the kernel's two for the grant
/// inside, and this protocol's own. A peer's word is one of these or it is unknown.
const REFUSAL_REASONS: [&str; 12] = [
    "unsupported_version",
    "malformed",
    "unknown_issuer",
    "issuer_has_no_capability_key",
    "bad_signature",
    "audience_mismatch",
    "not_yet_valid",
    "expired",
    "validity_window_exceeds_max",
    "refused_grant_kind",
    "insufficient_grant",
    "issuer_not_peer",
];

/// One frame. Tags append-only.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Frame {
    #[prost(oneof = "Body", tags = "1, 2, 3")]
    pub(crate) body: Option<Body>,
}

/// What a frame says. Tags append-only.
#[derive(Clone, PartialEq, ::prost::Oneof)]
pub(crate) enum Body {
    #[prost(message, tag = "1")]
    Hello(Hello),
    #[prost(message, tag = "2")]
    Refused(Refused),
    #[prost(message, tag = "3")]
    State(State),
}

/// A seat's proof.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Hello {
    /// Absent reads as an empty envelope, which the handler refuses.
    #[prost(message, optional, tag = "1")]
    pub(crate) envelope: Option<CapabilityEnvelope>,
}

/// The other side's proof was refused.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Refused {
    /// The peer's word: only [`known_reason`] reads it.
    #[prost(string, tag = "1")]
    pub(crate) reason: String,
}

/// What a seat says it has. Tags append-only.
#[derive(Clone, PartialEq, Message)]
pub struct State {
    /// SHA-256 of the mesh root's public key.
    #[prost(bytes = "vec", tag = "1")]
    pub root_sha256: Vec<u8>,
    /// The member list; its `seq` is the list's epoch. Absent = none.
    #[prost(message, optional, tag = "2")]
    pub list: Option<Artifact>,
    /// The grant set. Absent = none.
    #[prost(message, optional, tag = "3")]
    pub set: Option<Artifact>,
    /// What the seat enforces.
    #[prost(enumeration = "Posture", tag = "4")]
    pub posture: i32,
    /// Whether the seat serves mesh SSH.
    #[prost(bool, optional, tag = "5")]
    pub serves_ssh: Option<bool>,
    /// Whether the seat signs for other seats.
    #[prost(bool, optional, tag = "6")]
    pub serves_ssh_agent: Option<bool>,
    /// Whether the seat gives its list and its set to others.
    #[prost(bool, optional, tag = "7")]
    pub serves_signed_state: Option<bool>,
}

/// A signed list or set, as the seat that has it describes it.
#[derive(Clone, PartialEq, Message)]
pub struct Artifact {
    /// How it stands there.
    #[prost(enumeration = "Standing", tag = "1")]
    pub standing: i32,
    /// Its number.
    #[prost(uint64, optional, tag = "2")]
    pub seq: Option<u64>,
    /// SHA-256 of the signed payload, without its wrapper: another seat could change
    /// the wrapper and leave the signature good.
    #[prost(bytes = "vec", tag = "3")]
    pub payload_sha256: Vec<u8>,
    /// Why it was refused. The peer's word: compare it with the known ones, and show
    /// or log no other.
    #[prost(string, tag = "4")]
    pub reason: String,
}

/// How a list or a set stands at the seat that has it. Numbers append-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ::prost::Enumeration)]
#[repr(i32)]
pub enum Standing {
    /// Not said, or a number this build does not know.
    Unspecified = 0,
    /// It decides there.
    InForce = 1,
    /// It is there and refuses everything: too old, or dated ahead of the clock.
    Stale = 2,
    /// It decides there and proxd's own copy does not hold it: a restart may lose it.
    NotSaved = 3,
    /// The seat refused it.
    Refused = 4,
    /// It waits for a member list that names the seat.
    Waiting = 5,
}

/// A seat's enforcement posture. Numbers append-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ::prost::Enumeration)]
#[repr(i32)]
pub enum Posture {
    /// Not said, or a number this build does not know.
    Unspecified = 0,
    /// `off`
    Off = 1,
    /// `audit`
    Audit = 2,
    /// `on`
    On = 3,
}

/// What the dialer said to the accepting side, after both proofs.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// Its state.
    State(State),
    /// It refused this seat's proof. `None` is a reason this build does not know.
    Refused(Option<&'static str>),
}

/// The daemon's half, injected through
/// [`MeshConfig::keryx_handler`](crate::MeshConfig). The protocol is offered only
/// with a handler and a capability key.
#[async_trait::async_trait]
pub trait KeryxHandler: Send + Sync {
    /// The encoded grant that this seat's own proof carries.
    fn grant(&self) -> Vec<u8>;

    /// Judge `peer`'s proof against `set`, and write the row if it is refused. The
    /// reason goes to the peer. The envelope's own check does not ask who shows it, so
    /// this must: a proof that another member issued is no proof of `peer`'s.
    async fn judge(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        envelope: CapabilityEnvelope,
    ) -> Result<(), &'static str>;

    /// What this seat tells `peer` about itself, now.
    async fn state(&self, peer: MeshId, set: AuthorizedSet) -> State;

    /// What `peer` said on a connection that it dialed. What it says on one that this
    /// seat dialed is [`KeryxClient::exchange`]'s answer.
    async fn heard(&self, peer: MeshId, heard: Heard);
}

/// Why an exchange that this seat dialed brought no state.
#[derive(Debug, thiserror::Error)]
pub enum KeryxError {
    /// The peer does not offer the protocol. Not proven: somebody on the way can
    /// forge that answer.
    #[error("the peer does not offer this protocol")]
    NotOffered,
    /// The peer refused this seat's proof. `None` is a reason this build does not know.
    #[error("the peer refused this seat's proof: {}", .0.unwrap_or(UNKNOWN_REASON))]
    Refused(Option<&'static str>),
    /// This seat refused the peer's proof.
    #[error("the peer's proof was refused: {0}")]
    ProofRefused(&'static str),
    /// The peer is no longer a member with the key it proved.
    #[error("the peer left the installed set, or got another key, during the exchange")]
    NotAdmitted,
    /// No answer, or none that this protocol has.
    #[error(transparent)]
    Call(#[from] MeshCallError),
}

const UNKNOWN_REASON: &str = "a reason this version does not know";

/// The peer's word if it is one of ours. Nothing else of it is kept.
fn known_reason(word: &str) -> Option<&'static str> {
    REFUSAL_REASONS.into_iter().find(|known| *known == word)
}

type Wire = Framed<Box<dyn MeshStream>, LengthDelimitedCodec>;

fn wire(stream: Box<dyn MeshStream>) -> Wire {
    LengthDelimitedCodec::builder()
        .max_frame_length(MAX_FRAME_LEN)
        .new_framed(stream)
}

/// Why an exchange ended early.
#[derive(Debug, thiserror::Error)]
enum Fault {
    #[error("the connection is gone")]
    Gone,
    #[error("bad frame")]
    BadFrame,
    #[error("deadline")]
    Deadline,
    #[error("the frame could not be sent")]
    NotSent,
    /// The installed set no longer admits the peer, or not with the key it proved.
    #[error("the peer is not admitted")]
    NotAdmitted,
    /// The loop gave this seat no proof of its own: it stops, or the peer or this
    /// seat has just left the set.
    #[error("no proof of this seat's own")]
    NoProof,
}

async fn hear(wire: &mut Wire) -> Result<Body, Fault> {
    let frame = match wire.next().await {
        Some(Ok(frame)) => frame,
        // The codec's own refusal, of a frame over the cap. Any other error, and an end
        // where a frame belongs, is a peer that has gone or closed.
        Some(Err(e)) if e.kind() == std::io::ErrorKind::InvalidData => return Err(Fault::BadFrame),
        Some(Err(_)) | None => return Err(Fault::Gone),
    };
    Frame::decode(frame)
        .ok()
        .and_then(|frame| frame.body)
        .ok_or(Fault::BadFrame)
}

/// Send one frame. `by` is asked for in the call, so nothing lies between the
/// installed set's answer and the write.
async fn say(wire: &mut Wire, body: Body, by: Option<SendAdmission>) -> Result<(), Fault> {
    let _by = by.ok_or(Fault::NotAdmitted)?;
    let frame = Frame { body: Some(body) }.encode_to_vec();
    wire.send(frame.into()).await.map_err(|_| Fault::NotSent)
}

/// End the stream after the last word, and wait until the other side has read it and
/// closes.
async fn linger(wire: &mut Wire, closed: impl Future) {
    let _ = timeout(LAST_WORD_LINGER, async {
        let _ = wire.close().await;
        closed.await;
    })
    .await;
}

/// Judge the peer's proof; the word for the peer if it is refused.
async fn judge(
    handler: &Gated<dyn KeryxHandler>,
    hello: Hello,
) -> Result<Result<ProvedKey, &'static str>, Fault> {
    let by = handler
        .gate()
        .admit("keryx proof")
        .ok_or(Fault::NotAdmitted)?;
    Ok(handler.judge(by, hello.envelope.unwrap_or_default()).await)
}

/// What a peer says about itself counts only while the peer is a member with the key
/// it proved, as what this seat says to it does.
fn still_proved(handler: &Gated<dyn KeryxHandler>, key: &ProvedKey) -> Result<(), Fault> {
    let still = handler.gate().admit_send_to("keryx state heard", key);
    still.map(|_| ()).ok_or(Fault::NotAdmitted)
}

async fn say_refused(
    wire: &mut Wire,
    handler: &Gated<dyn KeryxHandler>,
    reason: &'static str,
) -> Result<(), Fault> {
    let refused = Body::Refused(Refused {
        reason: reason.to_owned(),
    });
    let by = handler.gate().admit_send("keryx refusal");
    say(wire, refused, by).await
}

async fn say_state(
    wire: &mut Wire,
    handler: &Gated<dyn KeryxHandler>,
    key: &ProvedKey,
) -> Result<(), Fault> {
    let by = handler
        .gate()
        .admit("keryx state")
        .ok_or(Fault::NotAdmitted)?;
    let state = handler.state(by).await;
    let by = handler.gate().admit_send_to("keryx state", key);
    say(wire, Body::State(state), by).await
}

// =============================================================================
// The accepting side
// =============================================================================

/// The places of accepted exchanges. A dialed one takes none: two seats that dial
/// each other at once would wait for each other.
pub(crate) struct Places {
    all: Arc<Semaphore>,
    members: HashMap<MeshId, Weak<Semaphore>>,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            all: Arc::new(Semaphore::new(EXCHANGES)),
            members: HashMap::new(),
        }
    }
}

impl Places {
    /// What `peer`'s next exchange waits for. A member that comes back while an old
    /// exchange of its still runs finds the same place.
    pub(crate) fn of(&mut self, peer: MeshId) -> MemberPlaces {
        let known = self.members.get(&peer).and_then(Weak::upgrade);
        let member = known.unwrap_or_else(|| {
            self.members.retain(|_, place| place.strong_count() > 0);
            let place = Arc::new(Semaphore::new(1));
            self.members.insert(peer, Arc::downgrade(&place));
            place
        });
        MemberPlaces {
            member,
            all: self.all.clone(),
        }
    }
}

pub(crate) struct MemberPlaces {
    member: Arc<Semaphore>,
    all: Arc<Semaphore>,
}

impl MemberPlaces {
    /// The member's own place first, then one of all: one that waits for its member's
    /// other exchange takes nothing from other members. The reason for the close if
    /// there is none.
    async fn take(self) -> Result<[OwnedSemaphorePermit; 2], &'static [u8]> {
        let member = match timeout(QUEUE_DEADLINE, self.member.acquire_owned()).await {
            Ok(Ok(place)) => place,
            Ok(Err(_)) | Err(_) => return Err(b"request-deadline"),
        };
        let one = self.all.try_acquire_owned().map_err(|_| BUSY)?;
        Ok([member, one])
    }
}

/// Serve the one exchange of an accepted connection, and close it. The places are
/// this task's, so they are free again however it ends.
pub(crate) async fn serve_conn(
    conn: Arc<dyn MeshConn>,
    handler: Gated<dyn KeryxHandler>,
    places: MemberPlaces,
    loop_tx: mpsc::Sender<Event>,
) {
    let peer = conn.peer_id();
    let _places = tokio::select! {
        _ = conn.closed() => return,
        taken = places.take() => match taken {
            Ok(places) => places,
            Err(reason) => {
                let why = String::from_utf8_lossy(reason);
                tracing::debug!(target: "mesh", peer = %hex(&peer), %why, "no place for a keryx exchange");
                conn.close(CLOSE_PROTOCOL_ERROR, reason);
                return;
            }
        },
    };
    // Not raced against the connection's end: a judgement under way writes its row
    // even if the peer has gone, and every read and write fails by itself then.
    let ended = timeout(EXCHANGE_DEADLINE, answer(&*conn, &handler, &loop_tx))
        .await
        .unwrap_or(Err(Fault::Deadline));
    if let Err(fault) = &ended {
        tracing::debug!(target: "mesh", peer = %hex(&peer), %fault, "keryx exchange ended early");
    }
    let (code, reason): (u32, &[u8]) = match ended {
        Ok(()) | Err(Fault::Gone | Fault::NotAdmitted | Fault::NoProof) => (CLOSE_SHUTDOWN, DONE),
        Err(Fault::BadFrame) => (CLOSE_PROTOCOL_ERROR, b"bad-frame"),
        Err(Fault::Deadline) => (CLOSE_PROTOCOL_ERROR, b"request-deadline"),
        Err(Fault::NotSent) => (CLOSE_PROTOCOL_ERROR, b"answer-failed"),
    };
    conn.close(code, reason);
}

async fn answer(
    conn: &dyn MeshConn,
    handler: &Gated<dyn KeryxHandler>,
    loop_tx: &mpsc::Sender<Event>,
) -> Result<(), Fault> {
    let peer = conn.peer_id();
    let first = timeout(FIRST_FRAME_DEADLINE, async {
        let stream = conn.accept_stream().await.map_err(|_| Fault::Gone)?;
        let mut wire = wire(stream);
        let first = hear(&mut wire).await?;
        Ok((wire, first))
    });
    let (mut wire, first) = first.await.map_err(|_| Fault::Deadline)??;
    let Body::Hello(hello) = first else {
        return Err(Fault::BadFrame);
    };
    let key = match judge(handler, hello).await? {
        Ok(key) => key,
        Err(reason) => {
            say_refused(&mut wire, handler, reason).await?;
            linger(&mut wire, conn.closed()).await;
            return Ok(());
        }
    };
    let envelope = Some(own_proof(peer, handler.grant(), loop_tx).await?);
    let by = handler.gate().admit_send_to("keryx proof", &key);
    say(&mut wire, Body::Hello(Hello { envelope }), by).await?;
    match hear(&mut wire).await? {
        Body::State(state) => {
            still_proved(handler, &key)?;
            handler.heard(Heard::State(state)).await;
        }
        Body::Refused(refused) => {
            let reason = known_reason(&refused.reason);
            handler.heard(Heard::Refused(reason)).await;
            return Ok(());
        }
        Body::Hello(_) => return Err(Fault::BadFrame),
    }
    say_state(&mut wire, handler, &key).await?;
    linger(&mut wire, conn.closed()).await;
    Ok(())
}

/// This seat's own proof for `peer`, from the loop: the capability key never leaves it.
async fn own_proof(
    peer: MeshId,
    grant: Vec<u8>,
    loop_tx: &mpsc::Sender<Event>,
) -> Result<CapabilityEnvelope, Fault> {
    let (reply, proof) = oneshot::channel();
    let asked = loop_tx.send(Event::KeryxProof { peer, grant, reply }).await;
    asked.map_err(|_| Fault::NoProof)?;
    tokio::select! {
        proof = proof => proof.ok().flatten().ok_or(Fault::NoProof),
        // `run()` closes the receiver before it drains the leaf tasks, so an event
        // still queued cannot hold the drain.
        _ = loop_tx.closed() => Err(Fault::NoProof),
    }
}

// =============================================================================
// The dialing side
// =============================================================================

/// The daemon's outbound handle, obtained from
/// [`MeshSupervisor::keryx_client`](crate::MeshSupervisor::keryx_client).
#[derive(Clone)]
pub struct KeryxClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl KeryxClient {
    /// One exchange with `peer_device_uuid`: what that seat has, after each has judged
    /// the other's proof.
    pub async fn exchange(&self, peer_device_uuid: String) -> Result<State, KeryxError> {
        let (reply, answer) = oneshot::channel();
        let call = Event::KeryxCall {
            peer_device_uuid,
            reply,
        };
        let stopped = || KeryxError::Call(MeshCallError::SupervisorStopped);
        self.tx.send(call).await.map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }
}

/// Where the loop resolved the peer to be.
pub(crate) struct Target {
    pub(crate) peer: MeshId,
    pub(crate) relay_url: Option<String>,
    pub(crate) hints: Vec<SocketAddr>,
}

/// The outbound leg: dial, register, one exchange, close.
pub(crate) async fn call(
    transport: Arc<IrohTransport>,
    target: Target,
    proof: CapabilityEnvelope,
    handler: Gated<dyn KeryxHandler>,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<Result<State, KeryxError>>,
) {
    let _ = reply.send(call_inner(&transport, target, proof, &handler, &loop_tx).await);
}

async fn call_inner(
    transport: &IrohTransport,
    target: Target,
    proof: CapabilityEnvelope,
    handler: &Gated<dyn KeryxHandler>,
    loop_tx: &mpsc::Sender<Event>,
) -> Result<State, KeryxError> {
    let Target {
        peer,
        relay_url,
        hints,
    } = target;
    let dial = async {
        match &relay_url {
            Some(url) => {
                transport
                    .dial_with_relay(peer, url, &hints, KERYX_ALPN)
                    .await
            }
            None => transport.dial(peer, &hints, KERYX_ALPN).await,
        }
    };
    let conn = match timeout(DIAL_DEADLINE, dial).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(MeshError::ProtocolRefused)) => return Err(KeryxError::NotOffered),
        Ok(Err(e)) => return Err(MeshCallError::Unreachable(e.to_string()).into()),
        Err(_) => return Err(MeshCallError::Unreachable("dial timed out".into()).into()),
    };
    // Closes the connection when it drops, on every way out.
    let conn = outbound::register(conn, DONE, loop_tx).await?;
    exchange(&conn, proof, handler).await
}

async fn exchange(
    conn: &RequestConn,
    proof: CapabilityEnvelope,
    handler: &Gated<dyn KeryxHandler>,
) -> Result<State, KeryxError> {
    timeout(EXCHANGE_DEADLINE, ask(conn, proof, handler))
        .await
        .map_err(|_| MeshCallError::Unreachable("the exchange timed out".into()))?
}

impl From<Fault> for KeryxError {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::NotAdmitted => Self::NotAdmitted,
            Fault::BadFrame => MeshCallError::Protocol(fault.to_string()).into(),
            _ => MeshCallError::Unreachable(fault.to_string()).into(),
        }
    }
}

async fn ask(
    conn: &RequestConn,
    proof: CapabilityEnvelope,
    handler: &Gated<dyn KeryxHandler>,
) -> Result<State, KeryxError> {
    let mut wire = wire(conn.open_stream().await?);
    let envelope = Some(proof);
    let by = handler.gate().admit_send("keryx proof");
    say(&mut wire, Body::Hello(Hello { envelope }), by).await?;
    let hello = match hear(&mut wire).await? {
        Body::Hello(hello) => hello,
        Body::Refused(refused) => return Err(KeryxError::Refused(known_reason(&refused.reason))),
        Body::State(_) => return Err(Fault::BadFrame.into()),
    };
    let key = match judge(handler, hello).await? {
        Ok(key) => key,
        Err(reason) => {
            say_refused(&mut wire, handler, reason).await?;
            linger(&mut wire, conn.closed()).await;
            return Err(KeryxError::ProofRefused(reason));
        }
    };
    say_state(&mut wire, handler, &key).await?;
    match hear(&mut wire).await? {
        Body::State(state) => {
            still_proved(handler, &key)?;
            Ok(state)
        }
        Body::Hello(_) | Body::Refused(_) => Err(Fault::BadFrame.into()),
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use proxenos_ipc::{CloseCause, PathMetrics};
    use tokio_util::sync::CancellationToken;

    use super::*;

    /// A connection on which the peer opens no stream. A close ends it, as it ends a
    /// real one.
    pub(crate) struct Idle(MeshId, CancellationToken);

    impl Idle {
        pub(crate) fn new(peer: MeshId) -> Arc<Self> {
            Arc::new(Self(peer, CancellationToken::new()))
        }

        pub(crate) fn ended(&self) -> bool {
            self.1.is_cancelled()
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for Idle {
        fn peer_id(&self) -> MeshId {
            self.0
        }
        fn alpn(&self) -> Vec<u8> {
            KERYX_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            self.accept_stream().await
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            self.1.cancelled().await;
            Err(MeshError::Stream("over".into()))
        }
        fn close(&self, _: u32, _: &[u8]) {
            self.1.cancel();
        }
        async fn closed(&self) -> CloseCause {
            self.1.cancelled().await;
            CloseCause::Transport("over".into())
        }
    }

    /// Wait until `free` of all places are free, and `peer`'s own with them if they all
    /// are. Well under [`FIRST_FRAME_DEADLINE`], which would free them too.
    pub(crate) async fn settled(places: &mut Places, peer: MeshId, free: usize) {
        let own = usize::from(free == EXCHANGES);
        let settled = timeout(FIRST_FRAME_DEADLINE / 2, async {
            while places.all.available_permits() != free
                || places.of(peer).member.available_permits() != own
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        settled.await.expect("the places do not settle");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, RwLock};

    use proxenos_ipc::PlainMeshStream;
    use proxenos_mesh_cert::EnvelopeError;
    use tokio::io::AsyncWriteExt;
    use tokio::task::JoinHandle;
    use tokio::time::Instant;

    use super::*;
    use crate::carrier::{Served, testing};
    use crate::outbound::testing::{Stalling, registered};

    const PEER: MeshId = [9; 32];

    type Hook = Box<dyn Fn() + Send + Sync>;

    /// A handler that a test scripts, and the order in which it was asked.
    #[derive(Default)]
    struct Script {
        refuse: Option<&'static str>,
        asked: Arc<Mutex<Vec<String>>>,
        /// Run while a proof is judged, while the state is made, and when the peer's
        /// word is handed over.
        on_judge: Option<Hook>,
        on_state: Option<Hook>,
        on_heard: Option<Hook>,
    }

    impl Script {
        fn note(&self, what: impl Into<String>, hook: &Option<Hook>) {
            self.asked.lock().unwrap().push(what.into());
            if let Some(hook) = hook {
                hook();
            }
        }
    }

    #[async_trait::async_trait]
    impl KeryxHandler for Script {
        fn grant(&self) -> Vec<u8> {
            b"grant".to_vec()
        }
        async fn judge(
            &self,
            _: MeshId,
            _: AuthorizedSet,
            _: CapabilityEnvelope,
        ) -> Result<(), &'static str> {
            self.note("judge", &self.on_judge);
            self.refuse.map_or(Ok(()), Err)
        }
        async fn state(&self, _: MeshId, _: AuthorizedSet) -> State {
            self.note("state", &self.on_state);
            state(1)
        }
        async fn heard(&self, _: MeshId, heard: Heard) {
            let what = match heard {
                Heard::State(_) => "heard state".to_owned(),
                Heard::Refused(reason) => format!("heard refused {reason:?}"),
            };
            self.note(what, &self.on_heard);
        }
    }

    fn proof() -> CapabilityEnvelope {
        CapabilityEnvelope {
            payload: vec![1, 2, 3],
            sig: vec![4; 64],
        }
    }

    fn hello() -> Body {
        let envelope = Some(proof());
        Body::Hello(Hello { envelope })
    }

    fn refused(reason: &str) -> Body {
        let reason = reason.to_owned();
        Body::Refused(Refused { reason })
    }

    fn state(seq: u64) -> State {
        let artifact = |standing: Standing| Artifact {
            standing: standing as i32,
            seq: Some(seq),
            payload_sha256: vec![7; 32],
            reason: String::new(),
        };
        State {
            root_sha256: vec![6; 32],
            list: Some(artifact(Standing::InForce)),
            set: Some(artifact(Standing::Stale)),
            posture: Posture::Audit as i32,
            serves_ssh: Some(true),
            serves_ssh_agent: Some(false),
            serves_signed_state: Some(false),
        }
    }

    /// One side under test, and the test's end of its stream.
    struct Side<T> {
        far: Wire,
        conn: Arc<Stalling>,
        asked: Arc<Mutex<Vec<String>>>,
        task: JoinHandle<T>,
    }

    impl<T> Side<T> {
        async fn send(&mut self, body: Body) {
            let frame = Frame { body: Some(body) }.encode_to_vec();
            self.far.send(frame.into()).await.unwrap();
        }

        /// The next frame, or `None` when the side has ended its stream.
        async fn next(&mut self) -> Option<Body> {
            let next = timeout(EXCHANGE_DEADLINE * 3, self.far.next()).await;
            let frame = next.expect("neither a frame nor an end")?.unwrap();
            Frame::decode(frame).unwrap().body
        }

        /// Nothing comes for a second of the paused clock.
        async fn quiet(&mut self) {
            let next = timeout(Duration::from_secs(1), self.far.next()).await;
            assert!(next.is_err(), "{next:?}");
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }

        async fn ended(&mut self) -> T {
            let limit = EXCHANGE_DEADLINE * 3;
            let ended = timeout(limit, &mut self.task).await;
            ended.expect("the side still waits").unwrap()
        }
    }

    fn ends() -> (Box<dyn MeshStream>, Box<dyn MeshStream>) {
        let (far, near) = tokio::io::duplex(64 * 1024);
        let boxed = |end| -> Box<dyn MeshStream> { Box::new(PlainMeshStream::new(end)) };
        (boxed(far), boxed(near))
    }

    type Installed = Arc<RwLock<AuthorizedSet>>;

    fn installed() -> Installed {
        Arc::new(RwLock::new(testing::keyed_set(PEER)))
    }

    fn gated(script: Script, set: &Installed) -> Gated<dyn KeryxHandler> {
        let handler: Arc<dyn KeryxHandler> = Arc::new(script);
        Served::new(handler).behind(testing::gate(PEER, set.clone()))
    }

    /// A loop that gives every proof it is asked for, and notes it.
    fn giving_loop(asked: Arc<Mutex<Vec<String>>>) -> mpsc::Sender<Event> {
        let (tx, mut rx) = mpsc::channel(8);
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                if let Event::KeryxProof { reply, .. } = event {
                    asked.lock().unwrap().push("proof".into());
                    let _ = reply.send(Some(proof()));
                }
            }
        });
        tx
    }

    fn accepting(script: Script, set: &Installed, places: MemberPlaces) -> Side<()> {
        let (far, near) = ends();
        let conn = Stalling::after(vec![near]);
        let asked = script.asked.clone();
        let handler = gated(script, set);
        let loop_tx = giving_loop(asked.clone());
        Side {
            far: wire(far),
            task: tokio::spawn(serve_conn(conn.clone(), handler, places, loop_tx)),
            conn,
            asked,
        }
    }

    fn accept(script: Script) -> Side<()> {
        accepting(script, &installed(), Places::default().of(PEER))
    }

    fn dialing(script: Script, set: &Installed) -> Side<Result<State, KeryxError>> {
        let (far, near) = ends();
        let conn = Stalling::after(vec![near]);
        let asked = script.asked.clone();
        let handler = gated(script, set);
        let dialed = registered(conn.clone(), DONE);
        Side {
            far: wire(far),
            task: tokio::spawn(async move { exchange(&dialed, proof(), &handler).await }),
            conn,
            asked,
        }
    }

    fn done() -> Vec<(u32, Vec<u8>)> {
        vec![(CLOSE_SHUTDOWN, DONE.to_vec())]
    }

    fn fault(reason: &[u8]) -> Vec<(u32, Vec<u8>)> {
        vec![(CLOSE_PROTOCOL_ERROR, reason.to_vec())]
    }

    /// Test 1. The four steps in order: neither side says its state before both proofs
    /// are judged, and the accepting side not before it has the dialer's.
    #[tokio::test(start_paused = true)]
    async fn neither_side_says_its_state_before_both_proofs_are_judged() {
        let mut side = accept(Script::default());
        side.quiet().await;
        side.send(hello()).await;
        assert_eq!(side.next().await, Some(hello()));
        side.quiet().await;
        assert_eq!(side.asked(), ["judge", "proof"]);
        side.send(Body::State(state(2))).await;
        assert_eq!(side.next().await, Some(Body::State(state(1))));
        assert_eq!(side.next().await, None);
        side.conn.over.cancel();
        side.ended().await;
        assert_eq!(side.asked(), ["judge", "proof", "heard state", "state"]);
        assert_eq!(side.conn.closes(), done());

        let mut side = dialing(Script::default(), &installed());
        assert_eq!(side.next().await, Some(hello()));
        side.quiet().await;
        assert!(side.asked().is_empty());
        side.send(hello()).await;
        assert_eq!(side.next().await, Some(Body::State(state(1))));
        side.quiet().await;
        side.send(Body::State(state(2))).await;
        assert_eq!(side.ended().await.unwrap(), state(2));
        assert_eq!(side.asked(), ["judge", "state"]);
        assert_eq!(side.conn.closes(), done());
    }

    /// Test 2. An accepting side that refuses says one word and nothing about itself,
    /// its own proof included.
    #[tokio::test(start_paused = true)]
    async fn an_accepting_side_that_refuses_says_one_word_and_nothing_of_itself() {
        let mut side = accept(Script {
            refuse: Some("expired"),
            ..Default::default()
        });
        side.send(hello()).await;
        assert_eq!(side.next().await, Some(refused("expired")));
        assert_eq!(side.next().await, None);
        side.conn.over.cancel();
        side.ended().await;
        assert_eq!(side.asked(), ["judge"]);
        assert_eq!(side.conn.closes(), done());
    }

    /// Test 3. A dialer that refuses the answer's proof says one word; no state is said
    /// either way.
    #[tokio::test(start_paused = true)]
    async fn a_dialer_that_refuses_the_answer_says_no_state_and_hears_none() {
        let mut side = dialing(
            Script {
                refuse: Some("issuer_not_peer"),
                ..Default::default()
            },
            &installed(),
        );
        assert_eq!(side.next().await, Some(hello()));
        side.send(hello()).await;
        assert_eq!(side.next().await, Some(refused("issuer_not_peer")));
        assert_eq!(side.next().await, None);
        side.conn.over.cancel();
        let ended = side.ended().await;
        assert!(
            matches!(ended, Err(KeryxError::ProofRefused("issuer_not_peer"))),
            "{ended:?}"
        );
        assert_eq!(side.asked(), ["judge"]);

        let mut side = accept(Script::default());
        side.send(hello()).await;
        assert_eq!(side.next().await, Some(hello()));
        side.send(refused("issuer_not_peer")).await;
        assert_eq!(side.next().await, None);
        side.ended().await;
        let heard = r#"heard refused Some("issuer_not_peer")"#;
        assert_eq!(side.asked(), ["judge", "proof", heard]);
    }

    /// A whole `Hello` of exactly `len` bytes.
    fn hello_of(len: usize) -> Vec<u8> {
        let of = |filler| {
            let envelope = CapabilityEnvelope {
                payload: vec![1; filler],
                sig: vec![4; 64],
            };
            let body = Some(Body::Hello(Hello {
                envelope: Some(envelope),
            }));
            Frame { body }.encode_to_vec()
        };
        // Every length prefix in it is as long as it will be at `len`.
        let around = of(3000).len() - 3000;
        let frame = of(len - around);
        assert_eq!(frame.len(), len, "INSTRUMENT: the frame's length");
        frame
    }

    /// Test 4. The cap itself, and a claim far above it, which is refused by the length
    /// alone.
    #[tokio::test(start_paused = true)]
    async fn a_frame_over_four_kib_is_refused_by_its_length() {
        for (len, taken) in [(4096, true), (4097, false)] {
            let mut side = accept(Script::default());
            let frame = hello_of(len);
            let far = side.far.get_mut();
            far.write_all(&(len as u32).to_be_bytes()).await.unwrap();
            far.write_all(&frame).await.unwrap();
            if taken {
                assert_eq!(side.next().await, Some(hello()), "{len}");
                assert_eq!(side.asked(), ["judge", "proof"], "{len}");
            } else {
                side.ended().await;
                assert!(side.asked().is_empty(), "{len}");
                assert_eq!(side.conn.closes(), fault(b"bad-frame"), "{len}");
            }
        }

        let mut side = accept(Script::default());
        let started = Instant::now();
        let claim = (8 * 1024 * 1024u32).to_be_bytes();
        side.far.get_mut().write_all(&claim).await.unwrap();
        side.ended().await;
        assert_eq!(started.elapsed(), Duration::ZERO, "a body was awaited");
        assert_eq!(side.conn.closes(), fault(b"bad-frame"));
    }

    /// Test 5. What a silent peer costs: the accepting side 5 s before the first frame
    /// and 60 s in all, the dialing side 60 s in all wherever the silence is.
    #[tokio::test(start_paused = true)]
    async fn a_silent_peer_is_given_up_at_the_deadline() {
        for (at, stream, sent, after) in [
            ("no stream", false, 0, FIRST_FRAME_DEADLINE),
            ("no first frame", true, 0, FIRST_FRAME_DEADLINE),
            ("no state", true, 1, EXCHANGE_DEADLINE),
        ] {
            let started = Instant::now();
            let mut side = if stream {
                accept(Script::default())
            } else {
                let (far, _) = ends();
                let conn = Stalling::after(vec![]);
                let handler = gated(Script::default(), &installed());
                let places = Places::default().of(PEER);
                let loop_tx = giving_loop(Arc::default());
                Side {
                    far: wire(far),
                    task: tokio::spawn(serve_conn(conn.clone(), handler, places, loop_tx)),
                    conn,
                    asked: Arc::default(),
                }
            };
            if sent == 1 {
                side.send(hello()).await;
            }
            side.ended().await;
            assert_eq!(started.elapsed(), after, "{at}");
            assert_eq!(side.conn.closes(), fault(b"request-deadline"), "{at}");
        }

        for (at, stream, sent) in [
            ("no stream", false, 0),
            ("no answer", true, 0),
            ("no state", true, 1),
        ] {
            let started = Instant::now();
            let mut side = dialing(Script::default(), &installed());
            if !stream {
                let conn = Stalling::after(vec![]);
                let dialed = registered(conn.clone(), DONE);
                let handler = gated(Script::default(), &installed());
                side.task = tokio::spawn(async move { exchange(&dialed, proof(), &handler).await });
                side.conn = conn;
            }
            if sent == 1 {
                side.send(hello()).await;
            }
            let ended = side.ended().await;
            assert_eq!(started.elapsed(), EXCHANGE_DEADLINE, "{at}");
            assert!(
                matches!(&ended, Err(KeryxError::Call(MeshCallError::Unreachable(_)))),
                "{at}: {ended:?}"
            );
            assert_eq!(side.conn.closes(), done(), "{at}");
        }
    }

    fn free(places: &Places) -> usize {
        places.all.available_permits()
    }

    /// Whether `peer`'s next exchange could start at once.
    fn member_free(places: &mut Places, peer: MeshId) -> bool {
        places.of(peer).member.available_permits() == 1
    }

    /// Test 6. Sixteen exchanges of as many members run; the next is closed at once and
    /// the others stand.
    #[tokio::test(start_paused = true)]
    async fn a_seventeenth_exchange_is_closed_as_busy() {
        let mut places = Places::default();
        let set = installed();
        let mut sides = Vec::new();
        for member in 0..16 {
            let mut side = accepting(Script::default(), &set, places.of([member; 32]));
            side.send(hello()).await;
            assert_eq!(side.next().await, Some(hello()));
            sides.push(side);
        }
        assert_eq!(free(&places), 0);
        let started = Instant::now();
        let mut over = accepting(Script::default(), &set, places.of([16; 32]));
        over.ended().await;
        assert_eq!(started.elapsed(), Duration::ZERO);
        assert_eq!(over.conn.closes(), fault(b"keryx-busy"));
        assert!(over.asked().is_empty());
        assert!(sides.iter().all(|side| side.conn.closes().is_empty()));
        // One that ends makes room.
        drop(sides.pop());
        let mut next = accepting(Script::default(), &set, places.of([16; 32]));
        next.send(hello()).await;
        assert_eq!(next.next().await, Some(hello()));
    }

    /// Test 7, the ways out that the exchange itself has; the sweep's and the stop's are
    /// in the supervisor's tests. After each both places are free.
    #[tokio::test(start_paused = true)]
    async fn an_exchange_gives_its_places_back_however_it_ends() {
        for way in ["done", "refused", "stalled", "peer gone"] {
            let mut places = Places::default();
            let refuse = (way == "refused").then_some("expired");
            let script = Script {
                refuse,
                ..Default::default()
            };
            let mut side = accepting(script, &installed(), places.of(PEER));
            side.send(hello()).await;
            side.next().await;
            assert_eq!(free(&places), 15, "{way}");
            assert!(!member_free(&mut places, PEER), "{way}");
            match way {
                "done" => {
                    side.send(Body::State(state(2))).await;
                    side.next().await;
                    side.conn.over.cancel();
                }
                "refused" => side.conn.over.cancel(),
                "stalled" => {}
                _ => side.far = wire(ends().0),
            }
            side.ended().await;
            assert_eq!(free(&places), 16, "{way}");
            assert!(member_free(&mut places, PEER), "{way}");
        }
    }

    /// Test 8. A member's second exchange waits for its first and holds none of the
    /// sixteen meanwhile. It runs when the first ends, leaves at once if its dialer
    /// closes, and is given up after a minute.
    #[tokio::test(start_paused = true)]
    async fn a_member_s_second_exchange_waits_for_its_first() {
        let mut places = Places::default();
        let set = installed();
        let mut first = accepting(Script::default(), &set, places.of(PEER));
        first.send(hello()).await;
        first.next().await;

        let mut second = accepting(Script::default(), &set, places.of(PEER));
        second.send(hello()).await;
        second.quiet().await;
        assert!(second.asked().is_empty());
        assert_eq!(free(&places), 15, "the one that waits holds a place of all");

        let mut gone = accepting(Script::default(), &set, places.of(PEER));
        gone.quiet().await;
        let started = Instant::now();
        gone.conn.over.cancel();
        gone.ended().await;
        assert_eq!(started.elapsed(), Duration::ZERO, "it stayed in the queue");

        first.conn.over.cancel();
        first.send(Body::State(state(2))).await;
        first.ended().await;
        assert_eq!(second.next().await, Some(hello()));

        // With the member's place held for good, the one that waits is given up.
        let member = [7; 32];
        let _held = places.of(member).member.acquire_owned().await.unwrap();
        let started = Instant::now();
        let mut late = accepting(Script::default(), &set, places.of(member));
        late.ended().await;
        assert_eq!(started.elapsed(), QUEUE_DEADLINE);
        assert_eq!(late.conn.closes(), fault(b"request-deadline"));
    }

    /// Test 10. A peer that is removed, or gets another key, after its proof and before
    /// the state is said hears no state: on both kinds of connection, and also when it
    /// happens while the state is being made.
    #[tokio::test(start_paused = true)]
    async fn a_peer_that_lost_its_membership_or_its_key_after_the_proof_hears_no_state() {
        for removed in [true, false] {
            for in_state in [true, false] {
                let at = format!("removed={removed} in_state={in_state}");
                let changing = |set: &Installed| -> Option<Hook> {
                    let set = set.clone();
                    Some(Box::new(move || {
                        *set.write().unwrap() = match removed {
                            true => AuthorizedSet::default(),
                            false => testing::keyed_set(PEER),
                        };
                    }))
                };

                let set = installed();
                let mut script = Script::default();
                match in_state {
                    true => script.on_state = changing(&set),
                    false => script.on_heard = changing(&set),
                }
                let mut side = accepting(script, &set, Places::default().of(PEER));
                side.send(hello()).await;
                assert_eq!(side.next().await, Some(hello()), "{at}");
                side.send(Body::State(state(2))).await;
                assert_eq!(side.next().await, None, "{at}: accepted");
                side.ended().await;
                assert_eq!(side.conn.closes(), done(), "{at}: accepted");

                let set = installed();
                let mut script = Script::default();
                match in_state {
                    true => script.on_state = changing(&set),
                    false => script.on_judge = changing(&set),
                }
                let mut side = dialing(script, &set);
                assert_eq!(side.next().await, Some(hello()), "{at}");
                side.send(hello()).await;
                assert_eq!(side.next().await, None, "{at}: dialed");
                let ended = side.ended().await;
                assert!(
                    matches!(ended, Err(KeryxError::NotAdmitted)),
                    "{at}: {ended:?}"
                );
                assert_eq!(side.conn.closes(), done(), "{at}: dialed");
            }
        }
    }

    /// A peer that lost its membership or its key while its own state was awaited: that
    /// state is not handed on, on either kind of connection.
    #[tokio::test(start_paused = true)]
    async fn a_state_from_a_peer_that_is_no_longer_proved_is_not_handed_on() {
        for next in [AuthorizedSet::default(), testing::keyed_set(PEER)] {
            let set = installed();
            let mut side = accepting(Script::default(), &set, Places::default().of(PEER));
            side.send(hello()).await;
            assert_eq!(side.next().await, Some(hello()));
            *set.write().unwrap() = next.clone();
            side.send(Body::State(state(2))).await;
            assert_eq!(side.next().await, None);
            side.ended().await;
            assert_eq!(side.asked(), ["judge", "proof"]);
            assert_eq!(side.conn.closes(), done());

            let set = installed();
            let mut side = dialing(Script::default(), &set);
            side.next().await;
            side.send(hello()).await;
            assert_eq!(side.next().await, Some(Body::State(state(1))));
            *set.write().unwrap() = next;
            side.send(Body::State(state(2))).await;
            let ended = side.ended().await;
            assert!(matches!(ended, Err(KeryxError::NotAdmitted)), "{ended:?}");
        }
    }

    /// Test 14. Every arm of the frame goes through the codec and back, under its tag.
    #[tokio::test]
    async fn every_arm_goes_through_the_codec_and_back() {
        let (far, near) = ends();
        let (mut far, mut near) = (wire(far), wire(near));
        for (tag, body) in [
            (1u8, hello()),
            (2, refused("expired")),
            (3, Body::State(state(u64::MAX))),
        ] {
            let frame = Frame {
                body: Some(body.clone()),
            }
            .encode_to_vec();
            assert_eq!(frame[0] >> 3, tag, "a tag moved");
            far.send(frame.into()).await.unwrap();
            assert_eq!(hear(&mut near).await.unwrap(), body);
        }
    }

    /// Test 16. The side with the last word ends its stream and does not close before
    /// the other side does, or five seconds have passed.
    #[tokio::test(start_paused = true)]
    async fn the_side_with_the_last_word_lets_the_other_side_close() {
        let refusing = || Script {
            refuse: Some("expired"),
            ..Default::default()
        };
        for answers in [true, false] {
            let after = match answers {
                true => Duration::from_secs(1),
                false => LAST_WORD_LINGER,
            };

            for last in ["state", "refused"] {
                let mut side = match last {
                    "state" => accept(Script::default()),
                    _ => accept(refusing()),
                };
                side.send(hello()).await;
                side.next().await;
                if last == "state" {
                    side.send(Body::State(state(2))).await;
                    assert_eq!(side.next().await, Some(Body::State(state(1))));
                }
                assert_eq!(side.next().await, None, "{last}: the stream ends");
                let started = Instant::now();
                tokio::time::sleep(Duration::from_secs(1)).await;
                assert!(side.conn.closes().is_empty(), "{last}: closed too soon");
                if answers {
                    side.conn.over.cancel();
                }
                side.ended().await;
                assert_eq!(started.elapsed(), after, "{last} {answers}");
                assert_eq!(side.conn.closes(), done(), "{last} {answers}");
            }

            let mut side = dialing(refusing(), &installed());
            side.next().await;
            side.send(hello()).await;
            assert_eq!(side.next().await, Some(refused("expired")));
            assert_eq!(side.next().await, None);
            let started = Instant::now();
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert!(side.conn.closes().is_empty(), "dialed: closed too soon");
            if answers {
                side.conn.over.cancel();
            }
            assert!(side.ended().await.is_err());
            assert_eq!(started.elapsed(), after, "dialed {answers}");
            assert_eq!(side.conn.closes(), done(), "dialed {answers}");
        }
    }

    /// Test 17. A frame that does not belong to its step ends the exchange, and no state
    /// is said after it.
    #[tokio::test(start_paused = true)]
    async fn a_frame_out_of_its_step_ends_the_exchange() {
        let state_frame = || Some(Body::State(state(2)));
        for (at, good, wrong) in [
            ("state first", 0, state_frame()),
            ("refused first", 0, Some(refused("expired"))),
            ("nothing first", 0, None),
            ("a second hello", 1, Some(hello())),
            ("nothing second", 1, None),
        ] {
            let mut side = accept(Script::default());
            if good == 1 {
                side.send(hello()).await;
                assert_eq!(side.next().await, Some(hello()), "{at}");
            }
            let frame = Frame { body: wrong }.encode_to_vec();
            side.far.send(frame.into()).await.unwrap();
            assert_eq!(side.next().await, None, "{at}: something was said");
            side.ended().await;
            assert_eq!(side.conn.closes(), fault(b"bad-frame"), "{at}");
        }

        for (at, good, wrong) in [
            ("state first", 0, state_frame()),
            ("nothing first", 0, None),
            ("a second hello", 1, Some(hello())),
            ("a late refusal", 1, Some(refused("expired"))),
        ] {
            let mut side = dialing(Script::default(), &installed());
            assert_eq!(side.next().await, Some(hello()), "{at}");
            if good == 1 {
                side.send(hello()).await;
                assert_eq!(side.next().await, Some(Body::State(state(1))), "{at}");
            }
            let frame = Frame { body: wrong }.encode_to_vec();
            side.far.send(frame.into()).await.unwrap();
            assert_eq!(side.next().await, None, "{at}: something was said");
            let ended = side.ended().await;
            assert!(
                matches!(&ended, Err(KeryxError::Call(MeshCallError::Protocol(_)))),
                "{at}: {ended:?}"
            );
        }
    }

    /// A peer that goes away where a frame belongs, a busy one that closes among them,
    /// broke no rule: the dialer hears that it is unreachable, not of a bad frame.
    #[tokio::test(start_paused = true)]
    async fn a_peer_that_goes_away_is_not_reported_as_a_bad_frame() {
        for frames in 0..2 {
            let mut side = dialing(Script::default(), &installed());
            side.next().await;
            if frames == 1 {
                side.send(hello()).await;
                side.next().await;
            }
            side.far = wire(ends().0);
            let ended = side.ended().await;
            assert!(
                matches!(&ended, Err(KeryxError::Call(MeshCallError::Unreachable(_)))),
                "after {frames}: {ended:?}"
            );

            let mut side = accept(Script::default());
            if frames == 1 {
                side.send(hello()).await;
                side.next().await;
            }
            side.far = wire(ends().0);
            side.ended().await;
            assert_eq!(side.conn.closes(), done(), "after {frames}");
        }
    }

    /// A subscriber that keeps every field of every event, at any level.
    #[derive(Clone, Default)]
    struct Said(Arc<Mutex<String>>);

    impl tracing::field::Visit for Said {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            use std::fmt::Write;
            writeln!(self.0.lock().unwrap(), "{field}={value:?}").unwrap();
        }
    }

    impl tracing::Subscriber for Said {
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

    /// Test 19. A peer's word for its refusal is one of ours or it is unknown, and
    /// nothing it sent goes on from there: not to the daemon, not into an error's text,
    /// not into the log.
    #[tokio::test(start_paused = true)]
    async fn a_peer_s_unknown_word_goes_no_further() {
        for (word, known) in [
            ("expired", Some("expired")),
            ("no-such-word", None),
            ("expired\u{1b}[2Jno-such-word", None),
            ("", None),
        ] {
            let said = Said::default();
            let _log = tracing::subscriber::set_default(said.clone());
            let mut side = dialing(Script::default(), &installed());
            side.next().await;
            side.send(refused(word)).await;
            let error = side.ended().await.unwrap_err();
            assert!(
                matches!(&error, KeryxError::Refused(r) if *r == known),
                "{error:?}"
            );
            assert!(!format!("{error} {error:?}").contains("no-such-word"));

            let mut side = accept(Script::default());
            side.send(hello()).await;
            side.next().await;
            side.send(refused(word)).await;
            side.ended().await;
            let heard = format!("heard refused {known:?}");
            assert_eq!(side.asked(), ["judge", "proof", heard.as_str()]);
            // The recorder's own control: an exchange that ends early leaves a line.
            let mut side = accept(Script::default());
            side.send(refused(word)).await;
            side.ended().await;
            let said = said.0.lock().unwrap().clone();
            assert!(said.contains("keryx exchange ended early"), "{said}");
            assert!(!said.contains("no-such-word"), "{said}");
        }
    }

    /// Every reason the envelope's own check gives is one that a peer's word is read as.
    #[test]
    fn every_envelope_reason_is_a_known_word() {
        use EnvelopeError::*;
        for error in [
            UnsupportedVersion,
            Malformed,
            UnknownIssuer,
            IssuerHasNoCapabilityKey,
            BadSignature,
            AudienceMismatch,
            NotYetValid,
            Expired,
            ValidityWindowExceedsMax,
        ] {
            assert_eq!(known_reason(error.reason()), Some(error.reason()));
        }
    }
}
