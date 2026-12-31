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
//! | 4 | | `State` |
//! | 5 | the seat with the lower list: `Want`, or `Pass` instead of 5 to 7 | |
//! | 6 | the other one: `Give`, or `Pass` instead of 6 and 7 | |
//! | 7 | the first: its `State` as it is now | |
//! | 8 to 10 | the same for the grant set, by the states said last | |
//!
//! Steps 5 to 7 hand the member list over. Which seat has which part follows from the
//! two states (the module `taking`); if the lists have the same number, or the seat with the
//! higher one does not give it, they fall away. So do steps 8 to 10 by the sets. A set is
//! taken only by a seat whose list is not behind the other one's: a removal that belongs
//! to the set would be missing.
//!
//! So neither side says anything about itself before it has judged the other's
//! proof. The compiler holds the order: a `State` goes out only with a
//! `ProvedKey`, which only a judgement makes.
//!
//! **A proof counts for the key that made it.** Once it is accepted, each send, and
//! the use of the peer's own state, asks the installed set, on a dialed connection
//! too, whether the peer is still a member with that key (`crate::carrier`).
//!
//! **The seat that takes asks first.** It has its one place for a file before a byte of
//! it is on the way, and only the frame that follows its own `Want` may be long. The
//! file goes through the seat's one install gate, as one from every other source: a list
//! through the supervisor's, a set through the daemon's.
//!
//! This crate carries the wire and stays grant-blind and audit-free, as with
//! stoa: the injected [`KeryxHandler`] judges a proof and writes the row.
//!
//! **The last word must arrive.** Closing a connection may discard what the peer
//! has not read yet, so the side that says it ends its stream and waits for the
//! other side's close, five seconds at most.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, PoisonError, Weak};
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

mod taking;

pub(crate) use taking::{File, Seat, Shares, Transfer, was_polled_after};
pub use taking::{HandedSet, MAX_GIFT_LEN, SetToGive};
use taking::{MAX_GIFT_FRAME_LEN, NoGift, NoPlace, Side};

/// The most that one frame carries, but for a [`Give`]. The codec refuses a longer one
/// by its length, before it makes room.
const MAX_FRAME_LEN: usize = 4 * 1024;

/// The accepting side's limit on the dialer's first frame, from the moment the
/// exchange has its places.
const FIRST_FRAME_DEADLINE: Duration = Duration::from_secs(5);

/// The limit on one exchange: here from the moment it has its places, on the
/// dialing side from the opening of its stream. The dialer's runs while its
/// exchange is queued at the other seat.
const EXCHANGE_DEADLINE: Duration = Duration::from_secs(60);
// A taker that waits for its place for all of the queue's time still has room for two files.
const _: () = assert!(
    taking::QUEUE.as_secs() + 2 * TRANSFER_DEADLINE.as_secs() < EXCHANGE_DEADLINE.as_secs()
);

/// The limit on one file, from the `Want` to the end of the `Give`.
const TRANSFER_DEADLINE: Duration = Duration::from_secs(20);

/// How long a member's exchange waits here for the one before it.
const QUEUE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the side with the last word waits for the other side's close.
const LAST_WORD_LINGER: Duration = Duration::from_secs(5);

/// The limit on a dial, as for a stoa call.
const DIAL_DEADLINE: Duration = Duration::from_secs(30);
// A dial under this bound must not outlast the accept side's handshake deadline;
// by relay to a seat it can (`SEAT_RELAYED_HANDSHAKE_DEADLINE`).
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
    #[prost(oneof = "Body", tags = "1, 2, 3, 4, 5, 6")]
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
    #[prost(message, tag = "4")]
    Want(Want),
    #[prost(message, tag = "5")]
    Give(Give),
    #[prost(message, tag = "6")]
    Pass(Pass),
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

/// The seat has made room for a file and asks for it.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Want {
    #[prost(enumeration = "File", tag = "1")]
    pub(crate) file: i32,
}

/// The file that was asked for.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Give {
    /// Byte for byte as the root signed it, with its wrapper.
    #[prost(bytes = "vec", tag = "1")]
    pub(crate) bytes: Vec<u8>,
}

/// No file now. It gives no reason: what a person must know is in the states.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Pass {}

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
    /// The seat has not judged it yet.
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

    /// What `peer` said on a connection that it dialed: once more after it was given a
    /// file. What it says on one that this seat dialed is [`KeryxClient::exchange`]'s
    /// answer. `key`: the capability key that it proved.
    async fn heard(&self, peer: MeshId, key: &[u8], heard: Heard);

    /// An exchange with `peer` ended, on whichever side it was dialed, and a difference
    /// between the two is left: another one is due after this time. It is the last word of
    /// an exchange.
    fn ask_again(&self, peer: MeshId, after: Duration);

    /// A list with this payload hash, which a member handed over, is about to be judged.
    fn handed_over(&self, _payload_sha256: [u8; 32]) {}

    /// Whether a grant set from a member can be judged now.
    fn takes_sets(&self) -> bool {
        false
    }

    /// Have `set` judged and installed, by a task that does not end with the exchange.
    /// Dropped, it counts as not taken, and the exchange ends.
    fn take_set(&self, _set: HandedSet) {}

    /// The grant set in force here, if it may be given to other seats.
    fn set_to_give(&self) -> Option<SetToGive> {
        None
    }

    /// `peer` is given the grant set `seq` with this payload hash: said before its first
    /// byte.
    async fn giving_set(&self, _peer: MeshId, _seq: u64, _payload_sha256: [u8; 32]) {}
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
    /// The loop ended before it judged a file.
    #[error("this seat stops")]
    Stopping,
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
) -> Result<State, Fault> {
    let by = handler
        .gate()
        .admit("keryx state")
        .ok_or(Fault::NotAdmitted)?;
    let state = handler.state(by).await;
    let by = handler.gate().admit_send_to("keryx state", key);
    say(wire, Body::State(state.clone()), by).await?;
    Ok(state)
}

impl Seat {
    /// The seat's one gate judges the file, in the loop. An exchange that ends meanwhile
    /// changes nothing there.
    async fn judged(&self, bytes: Vec<u8>, transfer: Transfer) -> Result<(), Fault> {
        let (reply, judged) = oneshot::channel();
        let list = Event::KeryxList {
            bytes,
            transfer,
            reply,
        };
        let sent = self.loop_tx.send(list).await;
        sent.map_err(|_| Fault::Stopping)?;
        tokio::select! {
            judged = judged => judged.map_err(|_| Fault::Stopping),
            _ = self.loop_tx.closed() => Err(Fault::Stopping),
        }
    }
}

/// An exchange once both states are said.
struct HandOver<'a> {
    wire: &'a mut Wire,
    handler: &'a Gated<dyn KeryxHandler>,
    key: &'a ProvedKey,
    seat: &'a Seat,
    /// The peer dialed, so the handler hears from here what it says.
    accepted: bool,
    /// What each side said last about itself.
    here: State,
    there: &'a mut State,
    /// What this seat has, as far as this exchange knows: newer than `here` if it got a
    /// file elsewhere while it waited.
    has: State,
    /// What is left of the time to wait for the place for taking.
    queue: Duration,
    /// When to ask the member again, if this seat's own places were the cause.
    soon: Option<Duration>,
    /// Who spoke last.
    last: Side,
}

impl Drop for HandOver<'_> {
    /// However the exchange ended: if one side still lacks a file of the other's, this
    /// seat asks again by itself. The other side does so too, but perhaps only one of the
    /// two can dial.
    fn drop(&mut self) {
        let differ = |file| taking::taker(file, &self.has, self.there).is_some();
        let peer = self.handler.peer();
        let list = self.seat.authorized.read();
        // Nothing is remembered of a member that left meanwhile.
        let is_member = list.is_ok_and(|list| list.contains(&peer));
        if is_member && (differ(File::List) || differ(File::Set)) {
            let grown = || self.seat.shares.again(peer, &self.has);
            self.handler.ask_again(self.soon.unwrap_or_else(grown));
        }
    }
}

impl<'a> HandOver<'a> {
    fn new(
        wire: &'a mut Wire,
        handler: &'a Gated<dyn KeryxHandler>,
        key: &'a ProvedKey,
        seat: &'a Seat,
        accepted: bool,
        here: State,
        there: &'a mut State,
    ) -> Self {
        Self {
            wire,
            handler,
            key,
            seat,
            accepted,
            has: here.clone(),
            here,
            there,
            queue: taking::QUEUE,
            soon: None,
            // The accepting side says its state last.
            last: if accepted { Side::Here } else { Side::There },
        }
    }

    /// Hand the member list over if one side's is newer, then the grant set. The side
    /// that spoke last is the one that waits for the other's close.
    async fn run(mut self) -> Result<Side, Fault> {
        for file in [File::List, File::Set] {
            match taking::taker(file, &self.here, self.there) {
                Some(Side::Here) => self.take(file).await?,
                Some(Side::There) => self.give(file).await?,
                None => {}
            }
        }
        Ok(self.last)
    }

    async fn send(&mut self, body: Body) -> Result<(), Fault> {
        let by = self
            .handler
            .gate()
            .admit_send_to("keryx hand-over", self.key);
        say(self.wire, body, by).await?;
        self.last = Side::Here;
        Ok(())
    }

    async fn hear(&mut self) -> Result<Body, Fault> {
        let body = hear(self.wire).await?;
        self.last = Side::There;
        Ok(body)
    }

    /// A set is taken only with the list that belongs to it: this seat decides that by
    /// what it has itself.
    fn may_take(&self, file: File) -> bool {
        file != File::Set
            || self.seat.is_settled(self.there.list.as_ref()) && self.handler.takes_sets()
    }

    /// This seat's place for taking. The peer has nothing to say meanwhile: a word, or the
    /// end of its connection, ends the wait.
    async fn place(&mut self, file: File) -> Result<Result<OwnedSemaphorePermit, NoPlace>, Fault> {
        let peer = self.handler.peer();
        tokio::select! {
            biased;
            place = self.seat.shares.place(&peer, file, &mut self.queue) => Ok(place),
            heard = hear(self.wire) => Err(heard.err().unwrap_or(Fault::BadFrame)),
        }
    }

    async fn take(&mut self, file: File) -> Result<(), Fault> {
        if !self.may_take(file) {
            return self.send(Body::Pass(Pass {})).await;
        }
        let queue = self.queue;
        let place = match self.place(file).await? {
            Ok(place) => place,
            Err(why) => {
                if why == NoPlace::Taken {
                    self.soon = Some(taking::PLACE_TAKEN);
                }
                return self.send(Body::Pass(Pass {})).await;
            }
        };
        if self.queue != queue {
            // It waited, and may have got the file elsewhere meanwhile, or a newer list.
            let by = self.handler.gate().admit("keryx state");
            self.has = self.handler.state(by.ok_or(Fault::NotAdmitted)?).await;
            let still = taking::taker(file, &self.has, self.there) == Some(Side::Here);
            if !still || !self.may_take(file) {
                drop(place);
                return self.send(Body::Pass(Pass {})).await;
            }
        }
        // Not the transfer's end: that would cost the member a pause.
        still_proved(self.handler, self.key)?;
        let theirs = match file {
            File::Set => self.there.set.as_ref(),
            File::List | File::Unspecified => self.there.list.as_ref(),
        };
        let said = theirs.and_then(|theirs| theirs.seq);
        let said_sha256 = theirs.map_or_else(Vec::new, |theirs| theirs.payload_sha256.clone());
        // From here on the member's time runs, also while it does not read the request.
        let mut transfer = Transfer::new(
            place,
            self.handler.clone(),
            self.seat.shares.clone(),
            file,
            said.unwrap_or_default(),
        );
        self.wire
            .codec_mut()
            .set_max_frame_length(MAX_GIFT_FRAME_LEN);
        let answer = timeout(TRANSFER_DEADLINE, async {
            self.send(Body::Want(Want { file: file.into() })).await?;
            self.hear().await
        })
        .await;
        self.wire.codec_mut().set_max_frame_length(MAX_FRAME_LEN);
        let answer = answer.map_err(|_| Fault::Deadline)??;
        transfer.answered();
        let bytes = match answer {
            Body::Give(give) => give.bytes,
            Body::Pass(_) => {
                transfer.passed();
                return Ok(());
            }
            _ => return Err(Fault::BadFrame),
        };
        if let Err(fault) = still_proved(self.handler, self.key) {
            transfer.left();
            return Err(fault);
        }
        if file == File::Set {
            let (done, judged) = oneshot::channel();
            self.handler.take_set(HandedSet {
                bytes,
                said_sha256,
                transfer,
                done,
            });
            judged.await.map_err(|_| Fault::Stopping)?;
        } else {
            self.seat.judged(bytes, transfer).await?;
        }
        self.here = say_state(self.wire, self.handler, self.key).await?;
        self.has = self.here.clone();
        self.last = Side::Here;
        Ok(())
    }

    /// Whether `set` and the list in force are the ones that this seat said in this
    /// exchange. The other side decided on those: a newer set may belong to a newer list,
    /// of which it knows nothing.
    fn is_what_was_said(&self, set: &SetToGive) -> bool {
        let list = self.seat.authorized.read();
        let list = list.unwrap_or_else(PoisonError::into_inner);
        let list = list.hashes().map(|hashes| hashes.payload);
        let said = self.here.set.as_ref();
        said.is_some_and(|said| said.payload_sha256 == set.payload_sha256)
            && taking::list_hash(&self.here) == list.as_ref().map_or(&[][..], |hash| &hash[..])
    }

    /// The set to give in this exchange, if all that it depends on holds now: the member
    /// gets a set only with the list that belongs to it.
    fn set_to_give(&self) -> Option<SetToGive> {
        let set = self.handler.set_to_give()?;
        (self.is_what_was_said(&set) && self.seat.may_give(&set)).then_some(set)
    }

    async fn give(&mut self, file: File) -> Result<(), Fault> {
        match self.hear().await? {
            Body::Want(want) if want.file() == file => {}
            Body::Pass(_) => return Ok(()),
            _ => return Err(Fault::BadFrame),
        }
        // Before there is a gift: its end counts as given.
        still_proved(self.handler, self.key)?;
        let peer = self.handler.peer();
        let its_list = taking::list_hash(self.there);
        let gift = if file == File::Set {
            let set = self.set_to_give();
            let gift = match &set {
                Some(set) => self.seat.gift_of(&peer, its_list, set),
                None => Err(NoGift::NotNow),
            };
            if let (Ok(gift), Some(set)) = (&gift, &set) {
                self.handler.giving_set(set.seq, gift.payload_sha256).await;
            }
            match gift {
                // The row can take its time, and a newer list may have come meanwhile.
                Ok(gift) if self.set_to_give().is_none() => {
                    gift.not_given();
                    Err(NoGift::NotNow)
                }
                gift => gift,
            }
        } else {
            self.seat.gift(&peer, its_list)
        };
        let mut gift = match gift {
            Ok(gift) => gift,
            Err(why) => {
                if why == NoGift::NoPlace {
                    self.soon = Some(taking::NO_GIFT_PLACE);
                }
                return self.send(Body::Pass(Pass {})).await;
            }
        };
        let hash = gift.payload_sha256;
        // The codec holds what is sent to the same limit.
        self.wire
            .codec_mut()
            .set_max_frame_length(MAX_GIFT_FRAME_LEN);
        let give = Body::Give(Give {
            bytes: std::mem::take(&mut gift.bytes),
        });
        let given = timeout(TRANSFER_DEADLINE, self.send(give)).await;
        self.wire.codec_mut().set_max_frame_length(MAX_FRAME_LEN);
        drop(gift);
        given.map_err(|_| Fault::Deadline)??;
        let Body::State(state) = self.hear().await? else {
            return Err(Fault::BadFrame);
        };
        still_proved(self.handler, self.key)?;
        *self.there = state;
        let its_list = taking::list_hash(self.there).to_vec();
        let has = match file {
            File::Set => self.there.set.as_ref(),
            File::List | File::Unspecified => self.there.list.as_ref(),
        };
        if has.is_none_or(|has| has.payload_sha256 != hash) {
            self.seat.shares.not_taken(peer, file, hash, its_list);
        }
        if self.accepted {
            let state = Heard::State(self.there.clone());
            self.handler.heard(self.key, state).await;
        }
        Ok(())
    }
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
    seat: Seat,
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
    let ended = timeout(EXCHANGE_DEADLINE, answer(&*conn, &handler, &seat))
        .await
        .unwrap_or(Err(Fault::Deadline));
    if let Err(fault) = &ended {
        tracing::debug!(target: "mesh", peer = %hex(&peer), %fault, "keryx exchange ended early");
    }
    let (code, reason): (u32, &[u8]) = match ended {
        Ok(()) | Err(Fault::Gone | Fault::NotAdmitted | Fault::NoProof | Fault::Stopping) => {
            (CLOSE_SHUTDOWN, DONE)
        }
        Err(Fault::BadFrame) => (CLOSE_PROTOCOL_ERROR, b"bad-frame"),
        Err(Fault::Deadline) => (CLOSE_PROTOCOL_ERROR, b"request-deadline"),
        Err(Fault::NotSent) => (CLOSE_PROTOCOL_ERROR, b"answer-failed"),
    };
    conn.close(code, reason);
}

async fn answer(
    conn: &dyn MeshConn,
    handler: &Gated<dyn KeryxHandler>,
    seat: &Seat,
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
    let envelope = Some(own_proof(peer, handler.grant(), &seat.loop_tx).await?);
    let by = handler.gate().admit_send_to("keryx proof", &key);
    say(&mut wire, Body::Hello(Hello { envelope }), by).await?;
    let mut there = match hear(&mut wire).await? {
        Body::State(state) => {
            still_proved(handler, &key)?;
            handler.heard(&key, Heard::State(state.clone())).await;
            state
        }
        Body::Refused(refused) => {
            still_proved(handler, &key)?;
            let reason = known_reason(&refused.reason);
            handler.heard(&key, Heard::Refused(reason)).await;
            return Ok(());
        }
        _ => return Err(Fault::BadFrame),
    };
    let here = say_state(&mut wire, handler, &key).await?;
    let hand_over = HandOver::new(&mut wire, handler, &key, seat, true, here, &mut there);
    if hand_over.run().await? == Side::Here {
        linger(&mut wire, conn.closed()).await;
    }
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
    /// the other's proof, and after a file that was handed over.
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
    seat: Seat,
    reply: oneshot::Sender<Result<State, KeryxError>>,
) {
    let _ = reply.send(call_inner(&transport, target, proof, &handler, &seat).await);
}

async fn call_inner(
    transport: &IrohTransport,
    target: Target,
    proof: CapabilityEnvelope,
    handler: &Gated<dyn KeryxHandler>,
    seat: &Seat,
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
    let conn = outbound::register(conn, DONE, &seat.loop_tx).await?;
    exchange(&conn, proof, handler, seat).await
}

async fn exchange(
    conn: &RequestConn,
    proof: CapabilityEnvelope,
    handler: &Gated<dyn KeryxHandler>,
    seat: &Seat,
) -> Result<State, KeryxError> {
    let mut there = None;
    let asked = ask(conn, proof, handler, seat, &mut there);
    let ended = timeout(EXCHANGE_DEADLINE, asked).await.unwrap_or_else(|_| {
        Err(MeshCallError::Unreachable("the exchange timed out".into()).into())
    });
    match (ended, there) {
        // The peer has said what it has; only the file after it did not come through.
        (Ok(()) | Err(KeryxError::Call(MeshCallError::Unreachable(_))), Some(state)) => Ok(state),
        (Ok(()), None) => Err(Fault::Gone.into()),
        (Err(e), _) => Err(e),
    }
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
    seat: &Seat,
    there: &mut Option<State>,
) -> Result<(), KeryxError> {
    let mut wire = wire(conn.open_stream().await?);
    let envelope = Some(proof);
    let by = handler.gate().admit_send("keryx proof");
    say(&mut wire, Body::Hello(Hello { envelope }), by).await?;
    let hello = match hear(&mut wire).await? {
        Body::Hello(hello) => hello,
        Body::Refused(refused) => return Err(KeryxError::Refused(known_reason(&refused.reason))),
        _ => return Err(Fault::BadFrame.into()),
    };
    let key = match judge(handler, hello).await? {
        Ok(key) => key,
        Err(reason) => {
            say_refused(&mut wire, handler, reason).await?;
            linger(&mut wire, conn.closed()).await;
            return Err(KeryxError::ProofRefused(reason));
        }
    };
    let here = say_state(&mut wire, handler, &key).await?;
    let Body::State(state) = hear(&mut wire).await? else {
        return Err(Fault::BadFrame.into());
    };
    still_proved(handler, &key)?;
    let there = there.insert(state);
    let hand_over = HandOver::new(&mut wire, handler, &key, seat, false, here, there);
    if hand_over.run().await? == Side::Here {
        linger(&mut wire, conn.closed()).await;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testing {
    use proxenos_ipc::{CloseCause, PathMetrics, PlainMeshStream};
    use tokio_util::sync::CancellationToken;

    pub(crate) use super::taking::testing::padded;
    use super::*;

    /// A connection on which the peer opens no stream, or one. A close ends it, as it
    /// ends a real one.
    pub(crate) struct Idle(
        MeshId,
        CancellationToken,
        std::sync::Mutex<Option<Box<dyn MeshStream>>>,
    );

    /// The peer's end of [`Idle`]'s one stream.
    pub(crate) struct Far(Wire);

    impl Far {
        pub(crate) async fn send(&mut self, body: Body) {
            let frame = Frame { body: Some(body) }.encode_to_vec();
            self.0.send(frame.into()).await.unwrap();
        }

        /// The next frame, or `None` when the stream has ended.
        pub(crate) async fn next(&mut self) -> Option<Body> {
            hear(&mut self.0).await.ok()
        }
    }

    impl Idle {
        pub(crate) fn new(peer: MeshId) -> Arc<Self> {
            Arc::new(Self(peer, CancellationToken::new(), Default::default()))
        }

        pub(crate) fn with_stream(peer: MeshId) -> (Arc<Self>, Far) {
            let conn = Self::new(peer);
            let (far, mut from_far) = tokio::io::duplex(64 * 1024);
            let (mut to_near, near) = tokio::io::duplex(64 * 1024);
            let over = conn.1.clone();
            tokio::spawn(async move {
                // Dropping both ends when the connection is over ends the stream.
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut from_far, &mut to_near) => {}
                    () = over.cancelled() => {}
                }
            });
            let boxed = |end| -> Box<dyn MeshStream> { Box::new(PlainMeshStream::new(end)) };
            *conn.2.lock().unwrap() = Some(boxed(near));
            (conn, Far(wire(boxed(far))))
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
            let stream = self.2.lock().unwrap().take();
            if let Some(stream) = stream {
                return Ok(stream);
            }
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
    use std::collections::VecDeque;
    use std::sync::{Mutex, RwLock};

    use proxenos_ipc::PlainMeshStream;
    use proxenos_mesh_cert::EnvelopeError;
    use tokio::io::AsyncWriteExt;
    use tokio::task::JoinHandle;
    use tokio::time::Instant;

    use super::taking::Verdict;
    use super::*;
    use crate::carrier::{Served, testing};
    use crate::outbound::testing::{Stalling, registered};

    const PEER: MeshId = [9; 32];

    type Hook = Box<dyn Fn() + Send + Sync>;
    type GateHook = Box<dyn Fn(&[u8]) -> Verdict + Send + Sync>;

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
        /// Run while the row of a gift is written.
        on_giving: Option<Hook>,
        /// What it says of itself, one after the other, and then always the last.
        says: Mutex<VecDeque<State>>,
        /// The gate for a list; without one every list is good.
        gate: Option<GateHook>,
        /// It takes sets, and this is its gate's word on each.
        takes: Option<(Option<u64>, bool)>,
        gives: Option<SetToGive>,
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
            let mut says = self.says.lock().unwrap();
            let next = match says.len() {
                0 | 1 => says.front().cloned(),
                _ => says.pop_front(),
            };
            next.unwrap_or_else(|| state(1))
        }
        async fn heard(&self, _: MeshId, _: &[u8], heard: Heard) {
            let what = match heard {
                Heard::State(_) => "heard state".to_owned(),
                Heard::Refused(reason) => format!("heard refused {reason:?}"),
            };
            self.note(what, &self.on_heard);
        }
        fn ask_again(&self, _: MeshId, after: Duration) {
            self.note(format!("again {}", after.as_secs()), &None);
        }
        fn takes_sets(&self) -> bool {
            self.takes.is_some()
        }
        fn take_set(&self, set: HandedSet) {
            self.note(format!("set {}", set.bytes.len()), &None);
            let (number, of_use) = self.takes.unwrap();
            set.judged(number, of_use);
        }
        fn set_to_give(&self) -> Option<SetToGive> {
            self.gives.clone()
        }
        async fn giving_set(&self, _: MeshId, seq: u64, _: [u8; 32]) {
            self.note(format!("giving {seq}"), &self.on_giving);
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

    /// A seat with `set`, whose loop gives every proof it is asked for, has the script's
    /// gate judge each list, and notes both.
    fn seat(script: &mut Script, set: &Installed) -> Seat {
        let (loop_tx, mut rx) = mpsc::channel(8);
        let (asked, gate) = (script.asked.clone(), script.gate.take());
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                match event {
                    Event::KeryxProof { reply, .. } => {
                        asked.lock().unwrap().push("proof".into());
                        let _ = reply.send(Some(proof()));
                    }
                    Event::KeryxList {
                        bytes,
                        transfer,
                        reply,
                    } => {
                        asked.lock().unwrap().push(format!("gate {}", bytes.len()));
                        let verdict = gate.as_ref().map(|gate| gate(&bytes));
                        transfer.judged(verdict.unwrap_or(Verdict::Good));
                        let _ = reply.send(());
                    }
                    _ => {}
                }
            }
        });
        Seat {
            loop_tx,
            authorized: set.clone(),
            installed: Arc::default(),
            shares: Arc::default(),
            refused_list: Arc::default(),
            list_polled: Arc::default(),
        }
    }

    /// The test's end takes and sends a file at every step.
    fn far_wire(far: Box<dyn MeshStream>) -> Wire {
        let mut far = wire(far);
        far.codec_mut().set_max_frame_length(MAX_GIFT_FRAME_LEN);
        far
    }

    fn accepting(mut script: Script, set: &Installed, places: MemberPlaces) -> Side<()> {
        let seat = seat(&mut script, set);
        accepting_on(seat, script, places)
    }

    fn accepting_on(seat: Seat, script: Script, places: MemberPlaces) -> Side<()> {
        let (far, near) = ends();
        let conn = Stalling::after(vec![near]);
        let asked = script.asked.clone();
        let handler = gated(script, &seat.authorized);
        Side {
            far: far_wire(far),
            task: tokio::spawn(serve_conn(conn.clone(), handler, places, seat)),
            conn,
            asked,
        }
    }

    fn accept(script: Script) -> Side<()> {
        accepting(script, &installed(), Places::default().of(PEER))
    }

    fn dialing(mut script: Script, set: &Installed) -> Side<Result<State, KeryxError>> {
        let seat = seat(&mut script, set);
        dialing_on(seat, script)
    }

    fn dialing_on(seat: Seat, script: Script) -> Side<Result<State, KeryxError>> {
        let (far, near) = ends();
        let conn = Stalling::after(vec![near]);
        let asked = script.asked.clone();
        let handler = gated(script, &seat.authorized);
        let dialed = registered(conn.clone(), DONE);
        Side {
            far: far_wire(far),
            task: tokio::spawn(async move { exchange(&dialed, proof(), &handler, &seat).await }),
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
        // Written out: the invariant names both.
        const FIRST: Duration = Duration::from_secs(5);
        const IN_ALL: Duration = Duration::from_secs(60);
        for (at, stream, sent, after) in [
            ("no stream", false, 0, FIRST),
            ("no first frame", true, 0, FIRST),
            ("no state", true, 1, IN_ALL),
        ] {
            let started = Instant::now();
            let mut side = if stream {
                accept(Script::default())
            } else {
                let (far, _) = ends();
                let conn = Stalling::after(vec![]);
                let set = installed();
                let handler = gated(Script::default(), &set);
                let places = Places::default().of(PEER);
                let seat = seat(&mut Script::default(), &set);
                Side {
                    far: wire(far),
                    task: tokio::spawn(serve_conn(conn.clone(), handler, places, seat)),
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
                let set = installed();
                let handler = gated(Script::default(), &set);
                let seat = seat(&mut Script::default(), &set);
                side.task =
                    tokio::spawn(async move { exchange(&dialed, proof(), &handler, &seat).await });
                side.conn = conn;
            }
            if sent == 1 {
                side.send(hello()).await;
            }
            let ended = side.ended().await;
            assert_eq!(started.elapsed(), IN_ALL, "{at}");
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
            (4, want(File::Set)),
            (5, give(b"a file")),
            (6, Body::Pass(Pass {})),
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
            let level = event.metadata().level();
            self.0.lock().unwrap().push_str(&format!("level={level}\n"));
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

    // -------------------------------------------------------------------------
    // The hand-over (`future/0102`, commit 6)
    // -------------------------------------------------------------------------

    fn want(file: File) -> Body {
        Body::Want(Want { file: file.into() })
    }

    fn give(bytes: &[u8]) -> Body {
        let bytes = bytes.to_vec();
        Body::Give(Give { bytes })
    }

    fn pass() -> Body {
        Body::Pass(Pass {})
    }

    /// A seat that gives, with list `epoch`.
    fn with_list(epoch: u64, payload_sha256: &[u8]) -> State {
        let mut state = state(epoch);
        let list = state.list.as_mut().unwrap();
        list.payload_sha256 = payload_sha256.to_vec();
        state.set = None;
        state.serves_signed_state = Some(true);
        state
    }

    fn saying(states: impl IntoIterator<Item = State>) -> Script {
        Script {
            says: Mutex::new(states.into_iter().collect()),
            ..Default::default()
        }
    }

    /// How an exchange ended: `None` on the accepting side, which only closes.
    type Ended = Option<Result<State, KeryxError>>;

    /// `seat`'s side of an exchange in which both states are said, dialed or accepted.
    async fn opened(dialed: bool, seat: &Seat, script: Script, theirs: State) -> Side<Ended> {
        let mut side = if dialed {
            let side = dialing_on(seat.clone(), script);
            let task = side.task;
            Side {
                task: tokio::spawn(async move { Some(task.await.unwrap()) }),
                far: side.far,
                conn: side.conn,
                asked: side.asked,
            }
        } else {
            let side = accepting_on(seat.clone(), script, Places::default().of(PEER));
            let task = side.task;
            Side {
                task: tokio::spawn(async move {
                    task.await.unwrap();
                    None
                }),
                far: side.far,
                conn: side.conn,
                asked: side.asked,
            }
        };
        if dialed {
            assert_eq!(side.next().await, Some(hello()));
            side.send(hello()).await;
            assert!(matches!(side.next().await, Some(Body::State(_))));
            side.send(Body::State(theirs)).await;
        } else {
            side.send(hello()).await;
            assert_eq!(side.next().await, Some(hello()));
            side.send(Body::State(theirs)).await;
            assert!(matches!(side.next().await, Some(Body::State(_))));
        }
        side
    }

    impl Side<Ended> {
        /// The side called the peer's last frame a bad one, and said nothing more.
        async fn ended_as_bad(&mut self, at: &str) {
            assert_eq!(self.next().await, None, "{at}: something was said");
            match self.ended().await {
                None => assert_eq!(self.conn.closes(), fault(b"bad-frame"), "{at}"),
                Some(ended) => assert!(
                    matches!(&ended, Err(KeryxError::Call(MeshCallError::Protocol(_)))),
                    "{at}: {ended:?}"
                ),
            }
        }

        /// The length of a frame whose body never comes. It is refused by that alone.
        async fn refuses_a_head_of(&mut self, len: usize, at: &str) {
            let started = Instant::now();
            let head = (len as u32).to_be_bytes();
            self.far.get_mut().write_all(&head).await.unwrap();
            self.ended_as_bad(at).await;
            assert_eq!(
                started.elapsed(),
                Duration::ZERO,
                "{at}: a body was awaited"
            );
        }

        fn count(&self, what: &str) -> usize {
            let asked = self.asked();
            asked.iter().filter(|a| a.starts_with(what)).count()
        }
    }

    /// A seat in whose list `epoch` the peer is a member, with the list's bytes, and the
    /// hash that it says.
    fn giver(epoch: u64) -> (Seat, Vec<u8>, Vec<u8>) {
        let (bytes, set) = taking::testing::list(epoch, &[PEER]);
        let hash = set.hashes().unwrap().payload.to_vec();
        let seat = seat(&mut Script::default(), &Arc::new(RwLock::new(set)));
        *seat.installed.write().unwrap() = crate::supervisor::InstalledSnapshot {
            bytes: Some(bytes.clone()),
            epoch,
        };
        (seat, bytes, hash)
    }

    /// Test 1, the part of the exchange: the turn goes by what a seat said, not by what
    /// it has a moment later.
    #[tokio::test(start_paused = true)]
    async fn the_turn_goes_by_what_was_said() {
        for dialed in [false, true] {
            let mut script = saying([with_list(6, b"6"), with_list(7, b"7")]);
            let seat = seat(&mut script, &installed());
            let mut side = opened(dialed, &seat, script, with_list(7, b"7")).await;
            assert_eq!(side.next().await, Some(want(File::List)), "{dialed}");
        }
    }

    /// The whole hand-over, on either side and in either direction: who speaks last ends
    /// its stream, and what the peer says after it took the list is what counts.
    #[tokio::test(start_paused = true)]
    async fn the_newer_list_goes_over_and_the_taker_says_what_it_has_then() {
        for dialed in [false, true] {
            let mut script = saying([with_list(6, b"6"), with_list(7, b"7")]);
            let taker = seat(&mut script, &installed());
            let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
            assert_eq!(side.next().await, Some(want(File::List)));
            side.quiet().await;
            assert_eq!(side.count("gate"), 0);
            side.send(give(b"the list")).await;
            let now = Some(Body::State(with_list(7, b"7")));
            assert_eq!(side.next().await, now, "{dialed}");
            assert_eq!(side.next().await, None, "{dialed}: the last word");
            side.conn.over.cancel();
            let said = side.ended().await.map(Result::unwrap);
            assert_eq!(said, dialed.then(|| with_list(7, b"7")));
            assert_eq!(side.count("gate 8"), 1);
            assert_eq!(side.count("again"), 0);
            assert!(taker.shares.is_free());

            let (seat, bytes, hash) = giver(7);
            let script = saying([with_list(7, &hash)]);
            let mut side = opened(dialed, &seat, script, with_list(6, b"6")).await;
            side.quiet().await;
            side.send(want(File::List)).await;
            assert_eq!(side.next().await, Some(give(&bytes)), "{dialed}");
            side.send(Body::State(with_list(7, &hash))).await;
            let said = side.ended().await.map(Result::unwrap);
            assert_eq!(said, dialed.then(|| with_list(7, &hash)));
            // On a dialed connection the answer is what the exchange returns.
            assert_eq!(side.count("heard state"), if dialed { 0 } else { 2 });
            assert_eq!(side.conn.closes(), done());
        }
    }

    /// Test 3. A frame over 4 KiB is refused by its length at every step but the one
    /// after this side's own `Want`; there 8 MiB is the limit. After a file it is 4 KiB
    /// again, on both sides.
    #[tokio::test(start_paused = true)]
    async fn only_the_frame_after_an_own_want_may_be_long() {
        const OVER: usize = MAX_FRAME_LEN + 1;
        let mut side = accept(Script::default());
        side.send(hello()).await;
        side.next().await;
        let head = (OVER as u32).to_be_bytes();
        side.far.get_mut().write_all(&head).await.unwrap();
        side.ended().await;
        assert_eq!(side.conn.closes(), fault(b"bad-frame"), "for a state");
        for frames in 0..2 {
            let mut side = dialing(Script::default(), &installed());
            side.next().await;
            if frames == 1 {
                side.send(hello()).await;
                side.next().await;
            }
            side.far.get_mut().write_all(&head).await.unwrap();
            let ended = side.ended().await;
            assert!(
                matches!(&ended, Err(KeryxError::Call(MeshCallError::Protocol(_)))),
                "dialed, after {frames}: {ended:?}"
            );
        }

        for dialed in [false, true] {
            let (seat, _, hash) = giver(7);
            let giving = || saying([with_list(7, &hash)]);
            let mut side = opened(dialed, &seat, giving(), with_list(6, b"6")).await;
            side.refuses_a_head_of(OVER, "for a want").await;
            let mut side = opened(dialed, &seat, giving(), with_list(6, b"6")).await;
            side.send(want(File::List)).await;
            assert!(matches!(side.next().await, Some(Body::Give(_))));
            side.refuses_a_head_of(OVER, "after the giver's file").await;

            let mut script = saying([with_list(6, b"6")]);
            let taker = self::seat(&mut script, &installed());
            let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
            assert_eq!(side.next().await, Some(want(File::List)));
            side.refuses_a_head_of(MAX_GIFT_FRAME_LEN + 1, "for a file")
                .await;

            // The largest file goes through; the frame's own fields take 10 bytes.
            let mut script = saying([with_list(6, b"6")]);
            let taker = self::seat(&mut script, &installed());
            let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
            side.next().await;
            let largest = MAX_GIFT_FRAME_LEN - 10;
            side.send(give(&vec![1; largest])).await;
            assert!(matches!(side.next().await, Some(Body::State(_))));
            assert_eq!(side.count(&format!("gate {largest}")), 1);
        }

        // The taker has the last word, so no exchange shows what it would read next.
        let mut script = saying([with_list(7, b"7")]);
        let taker = seat(&mut script, &installed());
        let handler = gated(script, &taker.authorized);
        let by = handler.gate().admit("test").unwrap();
        let key = handler.judge(by, proof()).await.unwrap();
        let (far, near) = ends();
        let (mut far, mut near) = (far_wire(far), wire(near));
        let frame = Frame {
            body: Some(give(b"the list")),
        };
        far.send(frame.encode_to_vec().into()).await.unwrap();
        let (here, mut there) = (with_list(6, b"6"), with_list(7, b"7"));
        let hand_over = HandOver::new(&mut near, &handler, &key, &taker, true, here, &mut there);
        assert_eq!(hand_over.run().await.unwrap(), super::Side::Here);
        far.get_mut().write_all(&head).await.unwrap();
        let next = timeout(Duration::from_secs(1), hear(&mut near)).await;
        assert!(matches!(next, Ok(Err(Fault::BadFrame))), "{next:?}");
    }

    /// Test 4. A frame of the hand-over that does not belong to its step ends the
    /// exchange, and no gate sees anything.
    #[tokio::test(start_paused = true)]
    async fn a_hand_over_frame_out_of_its_step_reaches_no_gate() {
        for dialed in [false, true] {
            for (at, frame) in [
                ("a file that nobody wanted", give(b"the list")),
                ("the other file", want(File::Set)),
                ("no file", want(File::Unspecified)),
                ("a state", Body::State(with_list(6, b"6"))),
                ("a hello", hello()),
            ] {
                let (seat, _, hash) = giver(7);
                let script = saying([with_list(7, &hash)]);
                let mut side = opened(dialed, &seat, script, with_list(6, b"6")).await;
                side.send(frame).await;
                side.ended_as_bad(at).await;
                assert_eq!(side.count("gate"), 0, "{at}");
            }

            let (seat, _, hash) = giver(7);
            let script = saying([with_list(7, &hash)]);
            let mut side = opened(dialed, &seat, script, with_list(6, b"6")).await;
            side.send(want(File::List)).await;
            assert!(matches!(side.next().await, Some(Body::Give(_))));
            side.send(want(File::List)).await;
            side.ended_as_bad("a second want").await;

            for (at, frame) in [
                ("a want", want(File::List)),
                ("a state", Body::State(with_list(7, b"7"))),
                ("a hello", hello()),
            ] {
                let mut script = saying([with_list(6, b"6")]);
                let taker = self::seat(&mut script, &installed());
                let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
                assert_eq!(side.next().await, Some(want(File::List)));
                side.send(frame).await;
                side.ended_as_bad(at).await;
                assert_eq!(side.count("gate"), 0, "{at}");
                assert_eq!(side.count("again 32"), 1, "{at}");
                assert!(taker.shares.is_free(), "{at}");
            }
        }
    }

    /// Test 6. The list in force no longer has the peer, or has another key for it: from
    /// then on nothing is sent to it, and nothing of it is judged.
    #[tokio::test(start_paused = true)]
    async fn a_peer_that_left_or_has_another_key_gets_no_file_and_no_state() {
        for dialed in [false, true] {
            for removed in [false, true] {
                let at = format!("dialed={dialed} removed={removed}");
                let change = move |seat: &Seat| {
                    let members: &[MeshId] = if removed { &[[1; 32]] } else { &[PEER] };
                    let (bytes, set) = taking::testing::list(8, members);
                    *seat.authorized.write().unwrap() = set;
                    seat.installed.write().unwrap().bytes = Some(bytes);
                };
                let not_admitted = |side: &Side<Ended>, ended: Ended| match ended {
                    None => assert_eq!(side.conn.closes(), done(), "{at}"),
                    Some(ended) => {
                        assert!(matches!(ended, Err(KeryxError::NotAdmitted)), "{at}")
                    }
                };

                // Before the file is given.
                let (seat, _, hash) = giver(7);
                let script = saying([with_list(7, &hash)]);
                let mut side = opened(dialed, &seat, script, with_list(6, b"6")).await;
                change(&seat);
                side.send(want(File::List)).await;
                assert_eq!(side.next().await, None, "{at}: something was sent");
                let ended = side.ended().await;
                not_admitted(&side, ended);
                assert!(seat.gift(&PEER, &[]).is_ok(), "{at}: nothing was given");

                // While this seat waits for its place: no request, and no pause for the
                // member.
                let mut script = saying([with_list(6, b"6")]);
                let taker = self::seat(&mut script, &installed());
                let held = taker.shares.place_now(&[8; 32], File::List).await.unwrap();
                let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
                tokio::time::sleep(Duration::from_secs(1)).await;
                change(&taker);
                drop(held);
                assert_eq!(side.next().await, None, "{at}: something was sent");
                let ended = side.ended().await;
                not_admitted(&side, ended);
                assert_eq!(taker.shares.pause_of(&PEER), None, "{at}: in the queue");

                // While its file is awaited: no gate, and no pause for the member.
                let mut script = saying([with_list(6, b"6")]);
                let taker = self::seat(&mut script, &installed());
                let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
                assert_eq!(side.next().await, Some(want(File::List)));
                change(&taker);
                side.send(give(b"the list")).await;
                assert_eq!(side.next().await, None, "{at}: something was sent");
                let ended = side.ended().await;
                not_admitted(&side, ended);
                assert_eq!(side.count("gate"), 0, "{at}");
                assert_eq!(taker.shares.pause_of(&PEER), None, "{at}");

                // By the very list that it handed over.
                let set = installed();
                let mut script = saying([with_list(6, b"6")]);
                let installs = set.clone();
                script.gate = Some(Box::new(move |_| {
                    let members: &[MeshId] = if removed { &[[1; 32]] } else { &[PEER] };
                    *installs.write().unwrap() = taking::testing::list(8, members).1;
                    Verdict::Good
                }));
                let taker = self::seat(&mut script, &set);
                let mut side = opened(dialed, &taker, script, with_list(7, b"7")).await;
                assert_eq!(side.next().await, Some(want(File::List)));
                side.send(give(b"the list")).await;
                assert_eq!(side.next().await, None, "{at}: something was sent");
                let ended = side.ended().await;
                not_admitted(&side, ended);
                assert_eq!(side.count("gate"), 1, "{at}");
            }
        }
    }

    /// Test 7, lines A, B, F and G. When this seat does not take a file, it says so. The
    /// time of its own next question depends on the cause alone: 5 s if its one place
    /// stayed taken for 15 s, else one that grows, whatever the member's pause is.
    #[tokio::test(start_paused = true)]
    async fn a_pass_brings_the_next_question_at_its_own_time() {
        let sleep = |secs| tokio::time::sleep(Duration::from_secs(secs));
        for dialed in [false, true] {
            let taking = async |seat: &Seat| {
                let script = saying([with_list(6, b"6")]);
                opened(dialed, seat, script, with_list(7, b"7")).await
            };
            let ends = async |mut side: Side<Ended>, again: &str| {
                let ended = side.ended().await;
                assert!(ended.is_none_or(|ended| ended.is_ok()), "{again}");
                assert_eq!(side.count("again"), 1, "{again}: {:?}", side.asked());
                assert_eq!(side.count(again), 1, "{again}: {:?}", side.asked());
            };
            let passes = async |seat: &Seat, again: &str| {
                let mut side = taking(seat).await;
                assert_eq!(side.next().await, Some(pass()), "{again}");
                assert_eq!(side.next().await, None, "{again}: the last word");
                side.conn.over.cancel();
                ends(side, again).await;
            };

            let seat = seat(&mut Script::default(), &installed());
            let place = seat.shares.place_now(&[8; 32], File::List).await.unwrap();
            for _ in 0..3 {
                let began = Instant::now();
                passes(&seat, "again 5").await;
                assert_eq!(began.elapsed(), taking::QUEUE, "it does not grow");
            }
            drop(place);

            // A pause of the member's: `Pass` at once.
            let handler = gated(Script::default(), &seat.authorized);
            drop(seat.shares.transfer(handler, 7));
            sleep(29).await;
            let began = Instant::now();
            passes(&seat, "again 32").await;
            assert_eq!(began.elapsed(), Duration::ZERO);
            sleep(1).await;

            // The member's own quick `Pass`es: it is left alone for 30 s, no longer, also
            // after the third one, whichever side dials.
            for (its, ours) in [(62, 122), (242, 482), (602, 602)] {
                let mut side = taking(&seat).await;
                assert_eq!(side.next().await, Some(want(File::List)), "{its}");
                sleep(5).await;
                side.send(pass()).await;
                ends(side, &format!("again {its}")).await;
                assert!(seat.shares.is_free());
                let pause = seat.shares.pause_of(&PEER).filter(|pause| !pause.is_zero());
                assert_eq!(pause, None, "{its}: 5 s are quick");
                sleep(29).await;
                passes(&seat, &format!("again {ours}")).await;
                sleep(1).await;
            }

            // A slow one counts as bad, like the broken transfer above, and so does what
            // comes after 20 s or not at all.
            for (after, pause) in [(6, 60), (19, 120), (60, 240)] {
                let mut side = taking(&seat).await;
                assert_eq!(side.next().await, Some(want(File::List)), "{after}");
                if after < 20 {
                    sleep(after).await;
                    side.send(pass()).await;
                }
                ends(side, "again 602").await;
                assert!(seat.shares.is_free(), "{after}");
                let pause = Duration::from_secs(pause);
                assert_eq!(seat.shares.pause_of(&PEER), Some(pause), "{after}");
                tokio::time::sleep(pause).await;
            }
        }
    }

    /// Line B, the request itself: a member that does not read it holds the place for no
    /// longer than one that does not answer, and pays the same.
    #[tokio::test(start_paused = true)]
    async fn a_member_that_does_not_read_the_request_pays_too() {
        let mut script = saying([with_list(6, b"6")]);
        let taker = seat(&mut script, &installed());
        let handler = gated(script, &taker.authorized);
        let by = handler.gate().admit("test").unwrap();
        let key = handler.judge(by, proof()).await.unwrap();
        // It takes no byte: the smallest pipe, and it is full.
        let (_far, mut near) = tokio::io::duplex(1);
        near.write_all(b"x").await.unwrap();
        let mut near = wire(Box::new(PlainMeshStream::new(near)));
        let (here, mut there) = (with_list(6, b"6"), with_list(7, b"7"));
        let hand_over = HandOver::new(&mut near, &handler, &key, &taker, true, here, &mut there);
        let began = Instant::now();
        assert!(matches!(hand_over.run().await, Err(Fault::Deadline)));
        assert_eq!(began.elapsed(), TRANSFER_DEADLINE);
        assert!(taker.shares.is_free());
        assert!(taker.shares.pause_of(&PEER).is_some());
    }

    /// After a wait in the queue this seat looks at what it has now: if it got the file
    /// elsewhere meanwhile it passes, without a transfer, and that costs nobody anything.
    /// A member whose connection ends while this seat waits leaves the queue at once.
    #[tokio::test(start_paused = true)]
    async fn a_seat_looks_again_after_the_queue() {
        for dialed in [false, true] {
            for (way, now) in [("has it", 7), ("still old", 6), ("gone", 6)] {
                let at = format!("{dialed} {way}");
                let mut script = saying([with_list(6, b"6"), with_list(now, &[now as u8])]);
                let seat = seat(&mut script, &installed());
                let held = seat.shares.place_now(&[8; 32], File::List).await.unwrap();
                let mut side = opened(dialed, &seat, script, with_list(7, &[7])).await;
                tokio::time::sleep(Duration::from_secs(14)).await;
                if way == "gone" {
                    side.far = wire(ends().0);
                    let began = Instant::now();
                    side.ended().await;
                    assert_eq!(began.elapsed(), Duration::ZERO, "{at}");
                    drop(held);
                    assert!(seat.shares.is_free(), "{at}");
                    assert_eq!(side.count("again 32"), 1, "{at}: {:?}", side.asked());
                    continue;
                }
                drop(held);
                let expected = if now == 7 { pass() } else { want(File::List) };
                assert_eq!(side.next().await, Some(expected), "{at}");
                assert_eq!(seat.shares.is_free(), now == 7, "{at}");
                if now == 7 {
                    side.conn.over.cancel();
                    side.ended().await;
                    assert_eq!(side.count("again"), 0, "{at}: nothing is left");
                    assert!(!seat.shares.remembers(&PEER), "{at}");
                }
            }
        }
    }

    /// Both sides together, at the longest that the design allows: the taker waits 15 s in
    /// its queue, and each of the two files comes 19 s after it was wanted. No deadline of
    /// either side runs out.
    #[tokio::test(start_paused = true)]
    async fn the_longest_wait_and_two_slow_files_fit_into_one_exchange() {
        for dialed in [false, true] {
            let (old, hash) = listed(7, &peer_key());
            let old_state = with_set(with_list(7, &hash), 5, b"5");
            let new_state = with_set(with_list(8, b"8"), 6, &[6; 32]);
            let listed_state = with_set(with_list(8, b"8"), 5, b"5");
            let mut script = saying([
                old_state.clone(),
                old_state,
                listed_state,
                new_state.clone(),
            ]);
            script.takes = Some((Some(6), true));
            let installs = old.authorized.clone();
            script.gate = Some(Box::new(move |_| {
                *installs.write().unwrap() =
                    taking::testing::list_keyed(8, &[(PEER, peer_key_of(&installs))]).1;
                Verdict::Good
            }));
            let seat = seat(&mut script, &old.authorized);
            let held = seat.shares.place_now(&[8; 32], File::List).await.unwrap();
            let mut side = opened(dialed, &seat, script, new_state).await;
            let began = Instant::now();
            tokio::time::sleep(Duration::from_millis(14_900)).await;
            drop(held);
            for (file, bytes) in [(File::List, &b"the list"[..]), (File::Set, b"set six")] {
                assert_eq!(side.next().await, Some(want(file)), "{dialed}");
                tokio::time::sleep(Duration::from_secs(19)).await;
                side.send(give(bytes)).await;
                assert!(
                    matches!(side.next().await, Some(Body::State(_))),
                    "{file:?}"
                );
            }
            assert!(began.elapsed() > Duration::from_secs(52));
            side.conn.over.cancel();
            let ended = side.ended().await;
            assert!(ended.is_none_or(|ended| ended.is_ok()), "{dialed}");
            assert_eq!(side.count("again"), 0, "{dialed}: {:?}", side.asked());
            assert_eq!(seat.shares.pause_of(&PEER), None, "slow, but of use");
        }
    }

    /// The key that the peer has in this list.
    fn peer_key_of(list: &Arc<RwLock<AuthorizedSet>>) -> Vec<u8> {
        let list = list.read().unwrap();
        list.capability_pubkey_of(&PEER).unwrap().to_vec()
    }

    /// Line H. All places for giving are taken: `Pass`, and this seat asks again after 30 s
    /// each time, because that says nothing about the member.
    #[tokio::test(start_paused = true)]
    async fn a_seat_with_no_place_for_a_gift_asks_again_itself() {
        for dialed in [false, true] {
            let others: Vec<MeshId> = (1..=4).map(|n| [n; 32]).collect();
            let members: Vec<MeshId> = others.iter().copied().chain([PEER]).collect();
            let (bytes, set) = taking::testing::list(7, &members);
            let hash = set.hashes().unwrap().payload.to_vec();
            let seat = seat(&mut Script::default(), &Arc::new(RwLock::new(set)));
            seat.installed.write().unwrap().bytes = Some(bytes);
            let held: Vec<_> = others.iter().map(|peer| seat.gift(peer, &[])).collect();
            assert!(held.iter().all(Result::is_ok), "INSTRUMENT: four gifts");
            let asks = async || {
                let script = saying([with_list(7, &hash)]);
                let mut side = opened(dialed, &seat, script, with_list(6, b"6")).await;
                side.send(want(File::List)).await;
                side
            };
            for _ in 0..3 {
                let mut side = asks().await;
                assert_eq!(side.next().await, Some(pass()), "{dialed}");
                side.conn.over.cancel();
                side.ended().await;
                assert_eq!(side.count("again 30"), 1, "{dialed}: {:?}", side.asked());
                assert_eq!(side.count("again"), 1, "{dialed}: {:?}", side.asked());
            }
            drop(held);
            assert!(matches!(asks().await.next().await, Some(Body::Give(_))));
        }
    }

    /// P2. A seat gives the set that it said, or none: a newer one that came in the middle
    /// of the exchange may belong to a list of which the other side has heard nothing.
    #[tokio::test(start_paused = true)]
    async fn a_set_that_came_in_the_middle_of_an_exchange_is_not_given() {
        for dialed in [false, true] {
            for (at, set, list, given) in [
                ("both as said", 6, 7, true),
                ("a newer set", 7, 7, false),
                ("a newer list", 6, 8, false),
                ("both newer", 7, 8, false),
            ] {
                let key = peer_key();
                let (seat, hash) = listed(7, &key);
                let mut script = saying([with_set(with_list(7, &hash), 6, &[6; 32])]);
                script.gives = Some(SetToGive {
                    seq: set,
                    payload_sha256: [set as u8; 32],
                    ..set_6()
                });
                let its = with_set(with_list(7, &hash), 5, b"5");
                let mut side = opened(dialed, &seat, script, its).await;
                if list == 8 {
                    let newer = taking::testing::list_keyed(8, &[(PEER, key)]).1;
                    *seat.authorized.write().unwrap() = newer;
                }
                side.send(want(File::Set)).await;
                let expected = if given { give(b"set six") } else { pass() };
                assert_eq!(side.next().await, Some(expected), "{dialed} {at}");
                assert_eq!(side.count("giving"), usize::from(given), "{dialed} {at}");
            }
        }
    }

    /// The row of a gift can take its time. If a newer list comes into force meanwhile, or
    /// this seat's gate refuses one, the set is not given, and that does not count as given.
    #[tokio::test(start_paused = true)]
    async fn a_newer_list_during_the_row_stops_the_gift() {
        for dialed in [false, true] {
            for installed in [true, false] {
                let at = format!("dialed={dialed} installed={installed}");
                let key = peer_key();
                let (seat, hash) = listed(7, &key);
                let newer = taking::testing::list_keyed(8, &[(PEER, key)]).1;
                let newer_hash = newer.hashes().unwrap().payload;
                let opens = async |list: State, on_giving: Option<Hook>| {
                    let mut script = saying([with_set(list.clone(), 6, &[6; 32])]);
                    script.gives = Some(set_6());
                    script.on_giving = on_giving;
                    let mut side = opened(dialed, &seat, script, with_set(list, 5, b"5")).await;
                    side.send(want(File::Set)).await;
                    side
                };
                let (authorized, refused) = (seat.authorized.clone(), seat.refused_list.clone());
                let list = newer.clone();
                let comes: Hook = Box::new(move || {
                    if installed {
                        *authorized.write().unwrap() = list.clone();
                    } else {
                        refused.store(8, std::sync::atomic::Ordering::SeqCst);
                    }
                });
                let mut side = opens(with_list(7, &hash), Some(comes)).await;
                assert_eq!(side.next().await, Some(pass()), "{at}");
                assert_eq!(
                    side.count("giving"),
                    1,
                    "{at}: INSTRUMENT: the row was begun"
                );
                side.conn.over.cancel();
                side.ended().await;
                assert_eq!(side.count("again"), 1, "{at}: the difference is left");

                // The newer list is in force and said, and the same set goes at once.
                *seat.authorized.write().unwrap() = newer;
                let mut side = opens(with_list(8, &newer_hash), None).await;
                assert_eq!(side.next().await, Some(give(b"set six")), "{at}");
            }
        }
    }

    /// Test 7, the ways out that an exchange has; the sweep's and the stop's are in the
    /// supervisor's tests. The seat's place is held through the gate and free after it,
    /// and what the peer said of itself stands.
    #[tokio::test(start_paused = true)]
    async fn the_place_for_a_file_is_held_through_the_gate_and_comes_back() {
        for dialed in [false, true] {
            for (way, again) in [
                ("done", 0),
                ("no use", 1),
                ("bad", 1),
                ("stalled", 1),
                ("peer gone", 1),
            ] {
                let then = if way == "done" { 7 } else { 6 };
                let mut script = saying([with_list(6, b"6"), with_list(then, b"then")]);
                let shares: Arc<std::sync::OnceLock<Arc<Shares>>> = Arc::default();
                let held = shares.clone();
                script.gate = Some(Box::new(move |_| {
                    assert!(!held.get().unwrap().is_free(), "free before the verdict");
                    match way {
                        "done" => Verdict::Good,
                        "no use" => Verdict::NoUse,
                        _ => Verdict::Bad,
                    }
                }));
                let seat = seat(&mut script, &installed());
                let _ = shares.set(seat.shares.clone());
                let mut side = opened(dialed, &seat, script, with_list(7, b"7")).await;
                assert_eq!(side.next().await, Some(want(File::List)), "{way}");
                assert!(!seat.shares.is_free(), "{way}");
                let started = Instant::now();
                match way {
                    "stalled" => {}
                    "peer gone" => side.far = wire(ends().0),
                    _ => {
                        side.send(give(b"the list")).await;
                        assert!(matches!(side.next().await, Some(Body::State(_))), "{way}");
                        side.conn.over.cancel();
                    }
                }
                let ended = side.ended().await;
                assert!(ended.is_none_or(|ended| ended.is_ok()), "{dialed} {way}");
                assert!(seat.shares.is_free(), "{way}");
                assert_eq!(side.count("again"), again, "{way}");
                assert_eq!(side.count("again 32"), again, "{way}");
                let is_bad = !matches!(way, "done" | "no use");
                assert_eq!(seat.shares.pause_of(&PEER).is_some(), is_bad, "{way}");
                if way == "stalled" {
                    assert_eq!(started.elapsed(), TRANSFER_DEADLINE);
                }
            }
        }
    }

    /// Test 10. Lists with one number and other content, and a seat with the newer list
    /// that does not give it: nothing follows the states, whichever side has what.
    #[tokio::test(start_paused = true)]
    async fn a_conflict_and_a_seat_that_does_not_give_bring_no_turn() {
        let off = |mut state: State| {
            state.serves_signed_state = Some(false);
            state
        };
        for dialed in [false, true] {
            for (at, ours, theirs) in [
                ("a conflict", with_list(7, b"a"), with_list(7, b"b")),
                ("theirs is off", with_list(6, b"6"), off(with_list(7, b"7"))),
                ("ours is off", off(with_list(7, b"7")), with_list(6, b"6")),
            ] {
                let mut script = saying([ours]);
                let seat = seat(&mut script, &installed());
                let mut side = opened(dialed, &seat, script, theirs).await;
                assert_eq!(side.next().await, None, "{dialed} {at}");
                side.conn.over.cancel();
                let ended = side.ended().await;
                assert!(ended.is_none_or(|ended| ended.is_ok()), "{at}");
                assert_eq!(side.count("again"), 0, "{at}");
            }
        }
    }

    /// Test 11b, the part of the exchange: a member that still has its old list after it
    /// was given this one gets a `Pass` the next time.
    #[tokio::test(start_paused = true)]
    async fn a_member_that_did_not_take_the_list_is_passed_the_next_time() {
        for dialed in [false, true] {
            let (seat, bytes, hash) = giver(7);
            let asks = async |its_state: State| {
                let script = saying([with_list(7, &hash)]);
                let mut side = opened(dialed, &seat, script, its_state).await;
                side.send(want(File::List)).await;
                side
            };
            let mut side = asks(with_list(6, b"6")).await;
            assert_eq!(side.next().await, Some(give(&bytes)));
            side.send(Body::State(with_list(6, b"6"))).await;
            side.ended().await;
            let mut side = asks(with_list(6, b"6")).await;
            assert_eq!(side.next().await, Some(pass()));
            // One whose connection broke off before it said what it has is given it again,
            // but after a gift's own pause.
            let mut side = asks(with_list(5, b"5")).await;
            assert_eq!(side.next().await, Some(pass()));
            tokio::time::sleep(Duration::from_secs(30)).await;
            let mut side = asks(with_list(5, b"5")).await;
            assert_eq!(side.next().await, Some(give(&bytes)));
            side.far = wire(ends().0);
            side.ended().await;
            tokio::time::sleep(Duration::from_secs(60)).await;
            let mut side = asks(with_list(5, b"5")).await;
            assert_eq!(side.next().await, Some(give(&bytes)));
        }
    }

    // -------------------------------------------------------------------------
    // The grant set, after the list
    // -------------------------------------------------------------------------

    /// `state`, with a set in force too.
    fn with_set(mut state: State, seq: u64, payload_sha256: &[u8]) -> State {
        state.set = Some(Artifact {
            standing: Standing::InForce.into(),
            seq: Some(seq),
            payload_sha256: payload_sha256.to_vec(),
            reason: String::new(),
        });
        state
    }

    fn set_6() -> SetToGive {
        SetToGive {
            bytes: (*b"set six").into(),
            seq: 6,
            payload_sha256: [6; 32],
            installed_at: None,
        }
    }

    /// A seat with list `epoch`, in which the peer has the key `key`.
    fn listed(epoch: u64, key: &[u8]) -> (Seat, Vec<u8>) {
        let (bytes, set) = taking::testing::list_keyed(epoch, &[(PEER, key.to_vec())]);
        let hash = set.hashes().unwrap().payload.to_vec();
        let seat = seat(&mut Script::default(), &Arc::new(RwLock::new(set)));
        *seat.installed.write().unwrap() = crate::supervisor::InstalledSnapshot {
            bytes: Some(bytes),
            epoch,
        };
        (seat, hash)
    }

    fn peer_key() -> Vec<u8> {
        let key = proxenos_mesh_cert::CapabilityKey::generate();
        key.public_bytes().to_vec()
    }

    /// Test 12, the wire. The set goes over after the list and in the same exchange, on
    /// either side and in either direction, and each side says once more what it has.
    #[tokio::test(start_paused = true)]
    async fn the_newer_set_goes_over_after_the_newer_list() {
        for dialed in [false, true] {
            let key = peer_key();
            let (bytes, newer) = taking::testing::list_keyed(8, &[(PEER, key.clone())]);
            let (old, hash) = listed(7, &key);
            let mut script = saying([
                with_set(with_list(7, &hash), 5, b"5"),
                with_set(with_list(8, b"8"), 5, b"5"),
                with_set(with_list(8, b"8"), 6, &[6; 32]),
            ]);
            script.takes = Some((Some(6), true));
            let installs = old.authorized.clone();
            script.gate = Some(Box::new(move |_| {
                *installs.write().unwrap() = newer.clone();
                Verdict::Good
            }));
            let taker = seat(&mut script, &old.authorized);
            let theirs = with_set(with_list(8, b"8"), 6, &[6; 32]);
            let mut side = opened(dialed, &taker, script, theirs.clone()).await;
            assert_eq!(side.next().await, Some(want(File::List)), "{dialed}");
            side.send(give(&bytes)).await;
            let after_the_list = with_set(with_list(8, b"8"), 5, b"5");
            assert_eq!(side.next().await, Some(Body::State(after_the_list)));
            assert_eq!(side.next().await, Some(want(File::Set)), "{dialed}");
            assert!(!taker.shares.is_free());
            side.send(give(b"set six")).await;
            assert_eq!(side.next().await, Some(Body::State(theirs.clone())));
            assert_eq!(side.next().await, None, "{dialed}: the last word");
            side.conn.over.cancel();
            let said = side.ended().await.map(Result::unwrap);
            assert_eq!(said, dialed.then_some(theirs));
            assert_eq!((side.count("set 7"), side.count("again")), (1, 0));
            assert!(taker.shares.is_free());

            // The other direction: a seat that has the same list, and gives the set.
            let (giver, hash) = listed(7, &key);
            let mut script = saying([with_set(with_list(7, &hash), 6, &[6; 32])]);
            script.gives = Some(set_6());
            let its = with_set(with_list(7, &hash), 5, b"5");
            let mut side = opened(dialed, &giver, script, its).await;
            side.quiet().await;
            assert_eq!(side.count("giving"), 0, "nobody has asked yet");
            side.send(want(File::Set)).await;
            assert_eq!(side.next().await, Some(give(b"set six")));
            assert_eq!(side.count("giving 6"), 1);
            let now = with_set(with_list(7, &hash), 6, &[6; 32]);
            side.send(Body::State(now.clone())).await;
            let said = side.ended().await.map(Result::unwrap);
            assert_eq!(said, dialed.then_some(now));
            assert_eq!(side.conn.closes(), done());
        }
    }

    /// Tests 13 and 16a. A set is taken only when this seat can judge one, and only with
    /// its list: whatever kept the newer list away keeps the set away too, in the same
    /// exchange. Two lists with one number, or a list that the root signed and this
    /// seat's own gate refused, do not.
    #[tokio::test(start_paused = true)]
    async fn a_set_is_not_taken_without_its_list() {
        for dialed in [false, true] {
            for (cause, taken) in [
                ("no place", false),
                ("a pause", false),
                ("the giver passes", false),
                ("a bad list", false),
                ("the list waits there", false),
                ("a list without a number", false),
                ("no set can be judged yet", false),
                ("a conflict of lists", true),
                ("the list was refused here", true),
                ("it has no list", true),
            ] {
                let at = format!("{dialed} {cause}");
                let (old, hash) = listed(7, &peer_key());
                let mut script = saying([with_set(with_list(7, &hash), 5, b"5")]);
                script.takes = (cause != "no set can be judged yet").then_some((Some(6), true));
                let mut theirs = with_set(with_list(8, b"8"), 6, &[6; 32]);
                let list = theirs.list.as_mut().unwrap();
                match cause {
                    "a bad list" => script.gate = Some(Box::new(|_| Verdict::Bad)),
                    "the list was refused here" => {
                        script.gate = Some(Box::new(|_| Verdict::NoUse));
                    }
                    "the list waits there" => list.standing = Standing::Waiting.into(),
                    "a list without a number" => list.seq = None,
                    "a conflict of lists" | "no set can be judged yet" => list.seq = Some(7),
                    "it has no list" => theirs.list = None,
                    _ => {}
                }
                let mut taker = seat(&mut script, &old.authorized);
                taker.refused_list = old.refused_list.clone();
                let mut held = None;
                match cause {
                    "no place" => held = taker.shares.place_now(&[8; 32], File::List).await.ok(),
                    "a pause" => {
                        let handler = gated(Script::default(), &taker.authorized);
                        drop(taker.shares.transfer(handler, 7));
                    }
                    "the list was refused here" => {
                        taker
                            .refused_list
                            .store(8, std::sync::atomic::Ordering::SeqCst);
                    }
                    _ => {}
                }
                let mut side = opened(dialed, &taker, script, theirs).await;
                match cause {
                    "no place" | "a pause" => {
                        assert_eq!(side.next().await, Some(pass()), "{at}: the list");
                    }
                    "the giver passes" => {
                        assert_eq!(side.next().await, Some(want(File::List)), "{at}");
                        side.send(pass()).await;
                    }
                    "a bad list" | "the list was refused here" => {
                        assert_eq!(side.next().await, Some(want(File::List)), "{at}");
                        side.send(give(b"the list")).await;
                        assert!(matches!(side.next().await, Some(Body::State(_))), "{at}");
                    }
                    // This seat's list is the newer one then, and goes first.
                    "it has no list" => side.send(pass()).await,
                    _ => {}
                }
                let expected = if taken { want(File::Set) } else { pass() };
                assert_eq!(side.next().await, Some(expected), "{at}: the set");
                assert_eq!(side.count("set"), 0, "{at}");
                drop(held);
            }
        }
    }

    /// Test 26. After a file that the root signed and that is of no use here, this kind of
    /// file is not taken from that member for 30 s, whichever side dials, and however
    /// often it was of no use. A slow one counts as bad.
    #[tokio::test(start_paused = true)]
    async fn after_a_file_of_no_use_its_kind_rests_for_30_s() {
        let sleep = |secs| tokio::time::sleep(Duration::from_secs(secs));
        for dialed in [false, true] {
            for file in [File::List, File::Set] {
                let at = format!("dialed={dialed} {file:?}");
                let (old, hash) = listed(7, &peer_key());
                let mut gate = Script {
                    gate: Some(Box::new(|bytes| match bytes {
                        b"nine" => Verdict::Good,
                        _ => Verdict::NoUse,
                    })),
                    ..Default::default()
                };
                let seat = seat(&mut gate, &old.authorized);
                // The member has this number of the file, and all else is as here.
                let with = async |number: u64| {
                    let mut script = saying([with_set(with_list(7, &hash), 5, b"5")]);
                    script.takes = Some((Some(number), number == 9));
                    let theirs = match file {
                        File::Set => with_set(with_list(7, &hash), number, b"theirs"),
                        _ => with_set(with_list(number, b"theirs"), 5, b"5"),
                    };
                    opened(dialed, &seat, script, theirs).await
                };
                let takes = async |number: u64, bytes: &[u8]| {
                    let mut side = with(number).await;
                    assert_eq!(side.next().await, Some(want(file)), "{at} {number}");
                    side.send(give(bytes)).await;
                    assert!(matches!(side.next().await, Some(Body::State(_))), "{at}");
                    side.conn.over.cancel();
                    side.ended().await;
                    assert!(seat.shares.is_free(), "{at}");
                };
                let passes = async |number: u64| {
                    let mut side = with(number).await;
                    assert_eq!(side.next().await, Some(pass()), "{at} {number}");
                    side.conn.over.cancel();
                    side.ended().await;
                    assert_eq!(side.count("again"), 1, "{at}: {:?}", side.asked());
                };

                // Twice: it does not grow.
                for _ in 0..2 {
                    takes(8, b"eight").await;
                    assert_eq!(seat.shares.pause_of(&PEER), None, "{at}");
                    sleep(29).await;
                    passes(8).await;
                    sleep(1).await;
                }
                // Number 8 is refused, the member has 9 soon after, and dials.
                takes(8, b"eight").await;
                sleep(10).await;
                passes(9).await;
                sleep(20).await;
                takes(9, b"nine").await;
                // A good one leaves no rest.
                takes(9, b"nine").await;
                let mut side = with(8).await;
                assert_eq!(side.next().await, Some(want(file)), "{at}");
                sleep(6).await;
                side.send(give(b"eight")).await;
                assert!(matches!(side.next().await, Some(Body::State(_))), "{at}");
                let slow = seat.shares.pause_of(&PEER);
                assert_eq!(slow, Some(Duration::from_secs(30)), "{at}: slow");
            }
        }
    }

    /// Test 26, the two kinds side by side. A set of no use does not hold up a newer list,
    /// and a list of no use does not hold up a set, in the same exchange or in the next.
    #[tokio::test(start_paused = true)]
    async fn a_file_of_no_use_does_not_hold_up_the_other_kind() {
        for dialed in [false, true] {
            for first in [File::List, File::Set] {
                let at = format!("dialed={dialed} {first:?}");
                let (old, hash) = listed(7, &peer_key());
                let mut gate = Script {
                    gate: Some(Box::new(|_| Verdict::NoUse)),
                    ..Default::default()
                };
                let mut seat = seat(&mut gate, &old.authorized);
                seat.refused_list = old.refused_list.clone();
                let opens = async |theirs: State| {
                    let mut script = saying([with_set(with_list(7, &hash), 5, b"5")]);
                    script.takes = Some((Some(6), false));
                    opened(dialed, &seat, script, theirs).await
                };
                let set_only = with_set(with_list(7, &hash), 6, &[6; 32]);
                let both = with_set(with_list(8, b"8"), 6, &[6; 32]);

                if first == File::Set {
                    let mut side = opens(set_only).await;
                    assert_eq!(side.next().await, Some(want(File::Set)), "{at}");
                    side.send(give(b"set six")).await;
                    assert!(matches!(side.next().await, Some(Body::State(_))), "{at}");
                    side.conn.over.cancel();
                    side.ended().await;
                }
                // The gate has seen that the root signed this list.
                let order = std::sync::atomic::Ordering::SeqCst;
                old.refused_list.store(8, order);
                let mut side = opens(both.clone()).await;
                assert_eq!(side.next().await, Some(want(File::List)), "{at}");
                side.send(give(b"list eight")).await;
                assert!(matches!(side.next().await, Some(Body::State(_))), "{at}");
                let set = side.next().await;
                if first == File::Set {
                    assert_eq!(set, Some(pass()), "{at}: the set rests");
                } else {
                    assert_eq!(set, Some(want(File::Set)), "{at}: the same exchange");
                }
            }
        }
    }

    /// Tests 16, 17 and 23. What a seat asks itself before it gives its set: it is not
    /// behind with its list, by what it has seen itself; its list file was polled after
    /// the set came from its own files; the set is not too large.
    #[tokio::test(start_paused = true)]
    async fn a_set_is_given_only_when_nothing_is_missing_here() {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let now = Instant::now();
        let (before, after) = (now - Duration::from_secs(1), now + Duration::from_secs(1));
        for dialed in [false, true] {
            for (at, refused, installed_at, polled, len, claims, given) in [
                ("nothing is missing", 0, None, None, 7, 7, true),
                ("a newer list was refused here", 8, None, None, 7, 7, false),
                ("that number is in force now", 7, None, None, 7, 7, true),
                ("the peer only claims one", 0, None, None, 7, 99, true),
                ("never polled", 0, Some(now), None, 7, 7, false),
                ("polled before", 0, Some(now), Some(before), 7, 7, false),
                ("a poll began with it", 0, Some(now), Some(now), 7, 7, false),
                ("polled after", 0, Some(now), Some(after), 7, 7, true),
                ("the largest", 0, None, None, MAX_GIFT_LEN, 7, true),
                ("one byte more", 0, None, None, MAX_GIFT_LEN + 1, 7, false),
            ] {
                let at = format!("{dialed} {at}");
                let (seat, hash) = listed(7, &peer_key());
                let order = std::sync::atomic::Ordering::SeqCst;
                seat.refused_list.store(refused, order);
                *seat.list_polled.lock().unwrap() = polled;
                let mut script = saying([with_set(with_list(7, &hash), 6, &[6; 32])]);
                script.gives = Some(SetToGive {
                    bytes: vec![1; len].into(),
                    installed_at,
                    ..set_6()
                });
                let mut its = with_set(with_list(claims, &hash), 5, b"5");
                // So that this seat does not ask for the list that is claimed.
                its.serves_signed_state = Some(false);
                let mut side = opened(dialed, &seat, script, its).await;
                side.send(want(File::Set)).await;
                let answer = side.next().await;
                match answer {
                    Some(Body::Give(file)) if given => assert_eq!(file.bytes.len(), len, "{at}"),
                    Some(Body::Pass(_)) if !given => {}
                    _ => panic!("{at}: another answer"),
                }
                assert_eq!(side.count("giving"), usize::from(given), "{at}");
            }

            // A set for one seat, or none at all: the handler has nothing to give.
            let (seat, hash) = listed(7, &peer_key());
            let script = saying([with_set(with_list(7, &hash), 6, &[6; 32])]);
            let its = with_set(with_list(7, &hash), 5, b"5");
            let mut side = opened(dialed, &seat, script, its).await;
            side.send(want(File::Set)).await;
            assert_eq!(side.next().await, Some(pass()));
        }
    }

    /// Test 21. A set that a member did not take is not given to it again for an hour,
    /// unless its list or the set has changed; and the list that it did not take is
    /// remembered beside it.
    #[tokio::test(start_paused = true)]
    async fn a_set_that_a_member_did_not_take_is_withheld_for_an_hour() {
        const MINUTE: Duration = Duration::from_secs(60);
        for dialed in [false, true] {
            let (seat, hash) = listed(7, &peer_key());
            let asks = async |file: File, set: [u8; 32], its_list: u8| {
                let mut script = saying([with_set(with_list(7, &hash), 6, &set)]);
                script.gives = Some(SetToGive {
                    payload_sha256: set,
                    ..set_6()
                });
                let its = with_set(with_list(6, &[its_list]), 5, b"5");
                let mut side = opened(dialed, &seat, script, its.clone()).await;
                if file == File::Set {
                    side.send(pass()).await;
                }
                side.send(want(file)).await;
                let given = matches!(side.next().await, Some(Body::Give(_)));
                if given {
                    side.send(Body::State(its)).await;
                    if file == File::List {
                        side.send(pass()).await;
                    }
                    side.ended().await;
                }
                given
            };
            assert!(asks(File::List, [6; 32], 1).await);
            assert!(asks(File::Set, [6; 32], 1).await);
            tokio::time::sleep(59 * MINUTE).await;
            assert!(
                !asks(File::List, [6; 32], 1).await,
                "the list, at 59 minutes"
            );
            assert!(!asks(File::Set, [6; 32], 1).await, "the set, at 59 minutes");
            assert!(asks(File::Set, [6; 32], 2).await, "its list has changed");
            assert!(asks(File::Set, [7; 32], 2).await, "the set has changed");
            tokio::time::sleep(61 * MINUTE).await;
            assert!(asks(File::Set, [7; 32], 2).await, "at 61 minutes");
            assert!(asks(File::List, [7; 32], 1).await, "at 61 minutes");
        }
    }

    /// Test 14d. A file with a lower number than its member said gets one line that names
    /// the member and the two numbers. One that is only older than ours gets none.
    #[tokio::test(start_paused = true)]
    async fn a_file_below_the_number_that_was_said_is_logged() {
        let said = Said::default();
        let _guard = tracing::subscriber::set_default(said.clone());
        let set = installed();
        for (file, name) in [(File::List, "a member list"), (File::Set, "a grant set")] {
            for (given, lines) in [(Some(7), 0), (Some(8), 0), (None, 0), (Some(4), 1)] {
                said.0.lock().unwrap().clear();
                let shares = Arc::<Shares>::default();
                let place = shares.place_now(&PEER, File::List).await.unwrap();
                let handler = gated(Script::default(), &set);
                Transfer::new(place, handler, shares.clone(), file, 7).judged_as(given, false);
                let log = said.0.lock().unwrap().clone();
                let at = format!("{name}, {given:?}: {log}");
                assert_eq!(
                    log.matches("lower number than it had said").count(),
                    lines,
                    "{at}"
                );
                if lines == 1 {
                    for part in ["level=WARN", name, &hex(&PEER), "said=7", "given=4"] {
                        assert!(log.contains(part), "{part}: {at}");
                    }
                }
                let is_bad = given.is_none_or(|given| given < 7);
                assert_eq!(shares.pause_of(&PEER).is_some(), is_bad, "{at}");
            }
        }
    }

    /// The task for sets has stopped: the exchange ends, and the place is free.
    #[tokio::test(start_paused = true)]
    async fn a_set_that_nobody_installs_ends_the_exchange() {
        struct Stopped(Script);
        #[async_trait::async_trait]
        impl KeryxHandler for Stopped {
            fn grant(&self) -> Vec<u8> {
                self.0.grant()
            }
            async fn judge(
                &self,
                peer: MeshId,
                set: AuthorizedSet,
                envelope: CapabilityEnvelope,
            ) -> Result<(), &'static str> {
                self.0.judge(peer, set, envelope).await
            }
            async fn state(&self, peer: MeshId, set: AuthorizedSet) -> State {
                self.0.state(peer, set).await
            }
            async fn heard(&self, _: MeshId, _: &[u8], _: Heard) {}
            fn ask_again(&self, _: MeshId, _: Duration) {}
            fn takes_sets(&self) -> bool {
                true
            }
        }
        let (taker, hash) = listed(7, &peer_key());
        let ours = with_set(with_list(7, &hash), 5, b"5");
        let handler: Arc<dyn KeryxHandler> = Arc::new(Stopped(saying([ours.clone()])));
        let gate = testing::gate(PEER, taker.authorized.clone());
        let handler = Served::new(handler).behind(gate);
        let key = handler.judge(handler.gate().admit("test").unwrap(), proof());
        let key = key.await.unwrap();
        let (far, near) = ends();
        let (mut far, mut near) = (far_wire(far), wire(near));
        let body = Some(give(b"set six"));
        let frame = Frame { body }.encode_to_vec();
        far.send(frame.into()).await.unwrap();
        let mut there = with_set(with_list(7, &hash), 6, &[6; 32]);
        let hand_over = HandOver::new(&mut near, &handler, &key, &taker, true, ours, &mut there);
        let ended = timeout(Duration::from_secs(1), hand_over.run()).await;
        assert!(matches!(ended, Ok(Err(Fault::Stopping))));
        assert!(taker.shares.is_free());
    }
}
