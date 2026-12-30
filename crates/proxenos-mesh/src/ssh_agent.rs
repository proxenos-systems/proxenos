// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/ssh-agent/1` mesh agent-forwarding tenant (gortyn/4.1) — the
//! WIRE only. The daemon's `KernelSshAgentHandler` (gortyn/4.2) serves it when
//! `[mesh].serve_ssh_agent` is set, and the daemon's forwarding door
//! (gortyn/4.3) dials it through [`AgentClient`].
//!
//! Like the stoa, inference and ssh modules this crate carries the wire and
//! stays audit-free and grant-blind: the daemon-injected [`SshAgentHandler`]
//! runs the whole gate — the per-request requester resolution, the
//! `ssh-signing` verdict, the identities filter, the audit chain — and this
//! module never learns what a grant is. Binding is FAIL-CLOSED: the
//! supervisor offers the ALPN iff [`MeshConfig::ssh_agent_handler`](crate::MeshConfig::ssh_agent_handler) resolved a
//! handler, so an unconfigured seat is UNREACHABLE on this plane rather than
//! merely refusing on it, and `register()`'s `None` leg closes
//! `agent-not-served` as the refusal a missing handler must produce.
//!
//! # What crosses, and what does not
//!
//! Only raw ssh-agent protocol messages. No frame here carries a parsed or
//! policy-bearing fact — no key fingerprint, sign kind, user, destination,
//! namespace or bind outcome. The key-holding seat is the SOLE authority
//! parser: it runs the broker crate's strict validators over the received
//! bytes and derives every verdict input itself, which is what makes "a
//! compromised dialing seat cannot widen its own scope" true and why version
//! skew between the two seats' broker crates cannot widen authority.
//!
//! The one exception is the open frame's two AUDIT-ONLY assertions — a
//! dialer-chosen `correlation_id` and the attested principal (ADR 0029
//! decision 2's slot). Both are MUST-IGNORE for authorization under every v1
//! grant profile; this module checks only their GRAMMAR (canonical uuid, 64
//! lowercase hex or empty) so a malformed open refuses before the handler is
//! consulted.
//!
//! # Framing, and why this module does not use `coord::read_frame`
//!
//! Length-prefixed prost over one [`MeshStream`]: a `u32` big-endian byte
//! length, then the message. Two reasons the shared `coord` reader is not
//! reused, either of which alone would be sufficient:
//!
//! 1. **Its cap is a fixed 4 MiB** ([`crate::coord::MAX_FRAME_LEN`]), and the
//!    tenants that use it read under that cap; only `ssh.rs` holds one frame,
//!    its open frame, to less, with a `take` around the read. Following "the
//!    shared coord framing" literally would hand this tenant a 16× cap on a
//!    plane ANY member reaches before membership is resolved.
//! 2. **It is not cancellation-safe.** `read_exact` that loses a select race
//!    drops the bytes it already consumed. This tenant's serving loop selects
//!    a frame read against the progress cadence and against a pending
//!    request, so a cancelled partial read has to resume, not corrupt the
//!    stream. [`AgentWire`] keeps the frame in progress in its own buffer and
//!    resumes exactly where it left off.
//!
//! Both caps are enforced on the LENGTH CLAIM, before the body is allocated
//! (the [`crate::coord`] `oversized_frame_claim_is_refused_before_allocation`
//! mould): [`AGENT_OPEN_MAX_LEN`] on the first frame in each direction and
//! [`AGENT_MAX_FRAME_LEN`] thereafter.
//!
//! # The state machine is ENFORCED, not assumed
//!
//! Requests on one stream are strictly sequential. A `request` arriving while
//! one is pending ends the stream BEFORE any verdict, upstream contact or
//! spend for that second request — the broker's bind and taint state is
//! order-dependent, so serving two concurrently would judge one of them
//! against the other's state. Each recognized arm is legal in exactly one
//! direction and set of states, and one arriving elsewhere ends the stream.
//!
//! After acceptance an absent or unrecognized body is IGNORED and resets no
//! timer. That asymmetry is deliberate and load-bearing: with prost an
//! unknown `oneof` arm decodes as ABSENT, so making it fatal would foreclose
//! every future frame type on a forever-wire. On the open and decision frames
//! an absent body IS fatal — those two have a closed shape by definition.
//!
//! # A violation is a RESET, never a FIN
//!
//! The terminal table distinguishes a clean dialer FIN (`eof`) from a wire
//! violation (`io`), so the peer must be able to tell them apart. Dropping a
//! QUIC send half FINISHES it, which the peer reads as EOF — hence
//! [`MeshStream::reset`] (gortyn/4.1, proxenos-ipc) and
//! [`AgentWire::reset`]: every "the stream ends" row that names a violation
//! resets. A fake stream that treats drop as reset proves nothing, which is
//! why that property is pinned over the real iroh adapter in proxenos-ipc.
//!
//! # A refusal ends at most the STREAM
//!
//! At the open or of a request, a refusal leaves the CONNECTION standing.
//! Teardown authority belongs to the sweep, and closing the connection here
//! would hand any peer a way to drop its own live streams by opening one it
//! knows will refuse. Every inner-message fault is likewise a per-request
//! `refused` or a stream end, never a connection close.
//!
//! # Bounds are per PEER, and the supervisor holds them
//!
//! The registry is peer-keyed but `register()` pushes connections uncapped,
//! and a serve loop sees only its OWN connection — so neither a per-stream
//! nor a per-connection counter can express "this peer's concurrent streams".
//! `AgentPeerSlots` is held by the supervisor, shared with every serve loop
//! for that peer, and consulted in the ACCEPT LOOP before a stream task
//! exists (deliberately unlike `serve_ssh_conn`, whose `JoinSet` is
//! unbounded). The connection bound has no stream to refuse on, so an excess
//! connection is closed AT REGISTRATION and never registered.
//!
//! # Key-granular retention, and the write-site guard
//!
//! On a verdict ALLOW the handler reports the key fingerprint through
//! [`AgentKeySink`] BEFORE any upstream contact, and `served()` resolves only
//! once the supervisor has RECORDED it and re-checked it under the current
//! set. The supervisor records it only against a `ConnKind::SshAgent` +
//! `Direction::TheyDialed` entry: **that write-site guard is the
//! load-bearing control**, not the sweep clause's own kind conjunct — the
//! gortyn/1.1 landmine lesson, restated. The sweep's agent clause only fires
//! on a connection with a non-empty record set, so what keeps agent
//! retention policy off presence/stoa/coord/inference/ssh connections is that
//! their record sets stay EMPTY.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use prost::Message;
use proxenos_ipc::{Candidate, IrohTransport, MeshConn, MeshId, MeshStream, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, is_canonical_device_uuid};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use zeroize::{Zeroize as _, Zeroizing};

use crate::MeshCallError;
use crate::carrier::{Admission, CarrierGate, Gated, GatedSession, SendAdmission};
use crate::ssh::{self, Heard, is_closed, wait_heard};
#[cfg(test)]
use crate::supervisor::path_kind_str;
use crate::supervisor::{ConnKey, Event, hex};
use crate::{CLOSE_SHUTDOWN, SSH_AGENT_ALPN};

// =============================================================================
// Caps and timers
// =============================================================================

/// Cap on the FIRST frame in each direction — the open the server reads and
/// the decision the dialer reads. Any MEMBER reaches the open frame before
/// membership is resolved, so this is the one cap an unauthorized-but-admitted
/// peer can make the seat allocate against.
///
/// 1,024 bytes against a maximal DEFINED open of 144 (a 36-byte
/// `correlation_id`, a 36-byte `sandbox_id`, a 64-byte hash, and 8 bytes of
/// tags and lengths). The headroom is for permitted unknown fields — an
/// appended `/1` field must not need a wire break — and nothing more.
pub const AGENT_OPEN_MAX_LEN: u32 = 1_024;

/// Cap on every frame after the decision: the ssh-agent broker's own
/// `MAX_FRAME_LEN` (262,144 — the largest frame OpenSSH's agent accepts) plus
/// 64 bytes of framing allowance. The COMPUTED prost overhead of a maximal
/// [`AgentRequest`] is 8 bytes (two tag bytes and two 3-byte length varints);
/// the rest is slack for appended fields.
///
/// Deliberately NOT the shared 4 MiB `coord` cap, and deliberately not a
/// dependency on the broker crate — this crate stays a leaf of the mesh
/// stack. `the_agent_caps_track_the_brokers_frame_len` keeps the two in
/// lockstep by reading the broker's source, the
/// `grant_denial_reasons_match_the_deny_reason_source` mould.
pub const AGENT_MAX_FRAME_LEN: u32 = 262_144 + 64;

/// The largest inner ssh-agent `message` this tenant relays: the broker's own
/// cap. A request or reply whose inner message is EMPTY or larger is a
/// framing fault the tenant refuses ITSELF, before the core sees a byte —
/// the broker's framing treats both as fatal and its encoder cannot even
/// encode them, so there is no core reason to relay.
pub const AGENT_MAX_INNER_MESSAGE_LEN: usize = 262_144;

/// Bound on each first protocol exchange, each by itself: the serving open-frame
/// read and the write of its decision, the fresh dial, the open of the dialer's
/// stream, and its open frame together with the decision (the `proxenos/ssh/1`
/// and `proxenos/inference/1` parity). A wedged peer must not park either end,
/// and expiry ends THAT STREAM ONLY — a broken stream is not authority to
/// close a connection.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(30);
// A dial under this bound must not outlast the accept side's handshake deadline;
// by relay to a seat it can (`SEAT_RELAYED_HANDSHAKE_DEADLINE`).
const _: () =
    assert!(FIRST_FRAME_TIMEOUT.as_nanos() <= proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE.as_nanos());

/// The server's [`AgentProgress`] cadence, from a stream's ACCEPTANCE until
/// it ends — idle streams included.
///
/// The cadence runs on an idle accepted stream too, because "open early,
/// sign late" is the normal shape: a client may hold an agent connection
/// for minutes before it signs, and a pending sign has no deadline at all
/// (the upstream may be prompting a human). The cadence is the dialer's only
/// evidence that a long sign is still alive. It is NOT what keeps the
/// connection alive: iroh's 5 s transport keepalive does that on a reachable
/// peer (P4-8, `measure_a_silent_accepted_stream_against_the_quic_idle_timeout`),
/// although proxd's own keepalive pingers run only on presence connections.
const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);

/// The dialer's gap timeout, for the stream's WHOLE LIFE, reset only by a
/// RECOGNIZED frame. Generous against the 10 s cadence: several consecutive
/// lost frames mean the peer is gone. Expiry ends the stream, and therefore
/// the local agent connection it is bound to for life.
const GAP_TIMEOUT: Duration = Duration::from_secs(60);

/// Concurrent agent streams one PEER may hold, counted across ALL that peer's
/// agent connections.
///
/// Why 64. One dialing door presents at most `AGENT_DRIVEN_LIMIT` = 32
/// streams here (`proxenos-sandbox`'s agent module): a stream opens only
/// when a DRIVEN local connection forwards its first message, a queued
/// connection holds none, and the map is 1:1 for life — P4-45's structural
/// per-door cap, which `a_saturated_door_leaves_a_second_door_able_to_open`
/// pins at 32 per door. 64 is twice that, so one saturated door leaves the
/// seat room for another. (The gortyn/4.1 derivation read 64 as one door's
/// `AGENT_DRIVEN_LIMIT + AGENT_QUEUE_DEPTH`, counting queued connections as
/// streams; they are not, as M4.1's own `handed_to_4_3` records.) It also
/// sits below the transport's own limit of 100 concurrent
/// incoming bidirectional streams per CONNECTION
/// (`proxenos_ipc::MESH_CONNECTION_STREAMS`), which is why this bound is
/// load-bearing rather than decorative: the transport bounds one connection,
/// this bounds a peer across all of them.
///
/// gortyn/4.3's per-door cap goes strictly below this (P4-45) so one sandbox
/// cannot exhaust its seat's allowance at the key-holding seat.
pub const AGENT_PEER_STREAM_LIMIT: u32 = 64;

/// Serving agent connections one PEER may hold registered.
///
/// An honest dialer caches exactly ONE (the `proxenos/ssh/1` dial-leg
/// discipline: the registry IS the cache). 4 leaves three windows of
/// headroom for the transient overlaps an honest peer really produces — a
/// stale-cache fall-through registering a fresh connection while the old
/// entry's watcher has not yet fired, and a dialer restart whose previous
/// connection is unreaped until the ~30 s QUIC idle timeout. Anything larger
/// is a memory lever with no honest use.
pub const AGENT_PEER_CONNECTION_LIMIT: usize = 4;

// =============================================================================
// The wire (tags append-only from birth)
// =============================================================================

/// The dialer's open frame: the ONE first frame of every stream.
///
/// Deliberately has NO `oneof body`. Its shape is closed, so "absent body" is
/// not a state it can be in; the field rule on `correlation_id` is what a
/// malformed open trips.
#[derive(Clone, PartialEq, Message)]
pub struct AgentOpenFrame {
    /// Canonical lowercase hyphenated UUID, else the open refuses
    /// `malformed`. **Dialer-asserted; audit-only; never authority;
    /// uniqueness not required** — the cross-seat row join treats it as a
    /// match candidate, never as a key.
    #[prost(string, tag = "1")]
    pub correlation_id: String,
    /// Absent = a host-side or unattributed request. MUST-IGNORE for
    /// authorization under every v1 grant profile (ADR 0029 decision 2).
    #[prost(message, optional, tag = "2")]
    pub principal: Option<AttestedPrincipalProto>,
}

/// The attestation slot's wire form. An append-only message with an OPEN
/// taxonomy: an agent uuid (ADR 0031) or a user principal appends later.
/// Populated rather than merely reserved because a dead reserved field's
/// semantics rot.
#[derive(Clone, PartialEq, Message)]
pub struct AttestedPrincipalProto {
    /// The dialing seat's sandbox id — canonical UUID, else the open refuses.
    #[prost(string, tag = "1")]
    pub sandbox_id: String,
    /// The sandbox's recipe content hash — 64 lowercase hex, or empty (a raw
    /// create has none).
    #[prost(string, tag = "2")]
    pub recipe_content_hash: String,
}

/// The key-holding seat's decision frame — at most one per stream. ATTEMPTED
/// for every open frame that is read and whose sender the carrier check
/// admits, a malformed one included; never guaranteed delivered.
#[derive(Clone, PartialEq, Message)]
pub struct AgentDecision {
    /// The decision. Absent is FATAL here (unlike an [`AgentFrame`] body):
    /// this message's shape is closed.
    #[prost(oneof = "agent_decision::Body", tags = "1, 2")]
    pub body: Option<agent_decision::Body>,
}

/// The [`AgentDecision`] arms. Tags append-only.
pub mod agent_decision {
    /// One decision kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// Accepted; the stream carries requests until it ends.
        #[prost(message, tag = "1")]
        Accepted(super::AgentAccepted),
        /// Refused; the STREAM ends and the connection stands.
        #[prost(message, tag = "2")]
        Refused(super::AgentRefused),
    }
}

/// An acceptance. Deliberately EMPTY: a negotiated progress interval was
/// considered and rejected (a faster cadence is always compatible with the
/// fixed 60 s gap), and this message is extensible if that ever changes.
#[derive(Clone, PartialEq, Message)]
pub struct AgentAccepted {}

/// A refusal. `reason` is carried VERBATIM from a registered vocabulary (the
/// [`crate::stoa::StoaRefused`] / [`crate::ssh::SshRefused`] discipline); the
/// dialing seat relays it only if it is in that seat's OWN registered set.
#[derive(Clone, PartialEq, Message)]
pub struct AgentRefused {
    /// Why (append-only vocabulary).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// Every frame after an acceptance, both directions.
#[derive(Clone, PartialEq, Message)]
pub struct AgentFrame {
    /// The frame body. Absent or unrecognized after acceptance is IGNORED
    /// and resets no timer — with prost an unknown `oneof` arm decodes as
    /// absent, so making it fatal would foreclose every future frame type.
    #[prost(oneof = "agent_frame::Body", tags = "1, 2, 3, 4")]
    pub body: Option<agent_frame::Body>,
}

/// The [`AgentFrame`] body arms. Tags append-only. Each arm is legal in
/// exactly one direction and set of states; the annotations here are the
/// normative statement of which.
pub mod agent_frame {
    /// One frame kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// One ssh-agent request. **Dialer → server ONLY**, and only while
        /// no request is pending.
        #[prost(message, tag = "1")]
        Request(super::AgentRequest),
        /// The upstream's reply. **Server → dialer ONLY**, and only while a
        /// request is pending.
        #[prost(message, tag = "2")]
        Reply(super::AgentReply),
        /// A typed refusal of the pending request. **Server → dialer
        /// ONLY**, and only while a request is pending.
        #[prost(message, tag = "3")]
        Refused(super::AgentRefused),
        /// The liveness heartbeat. **Server → dialer ONLY**, legal both
        /// accepted-idle and request-pending.
        #[prost(message, tag = "4")]
        Progress(super::AgentProgress),
    }
}

/// Exactly ONE ssh-agent protocol message: the type byte then its payload.
///
/// The agent protocol's own length prefix is NOT carried — one length, one
/// parser. `1 <= message.len() <= ` [`AGENT_MAX_INNER_MESSAGE_LEN`].
#[derive(Clone, PartialEq, Default)]
pub struct AgentRequest {
    /// The raw ssh-agent message.
    pub message: Vec<u8>,
}

/// The upstream agent's raw reply, relayed verbatim. A FAILURE byte in here
/// is only ever the UPSTREAM's own answer — a refusal the key-holding seat
/// sends crosses as [`AgentRefused`] instead.
#[derive(Clone, PartialEq, Default)]
pub struct AgentReply {
    /// The raw ssh-agent message.
    pub message: Vec<u8>,
}

// These two payloads need owned, wiping storage even when a decoded frame is
// rejected or a queued request is cancelled. A derived bytes-field merger can
// replace an allocation without wiping it, and can make an intermediate Bytes
// copy. Decode directly into guarded storage, preserving protobuf's last-field
// wins semantics and the existing tag/wire type.
macro_rules! agent_payload_impl {
    ($name:ident) => {
        impl Drop for $name {
            fn drop(&mut self) {
                self.message.zeroize();
            }
        }
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name))
                    .field("len", &self.message.len())
                    .finish_non_exhaustive()
            }
        }
        impl Message for $name {
            fn encode_raw(&self, buf: &mut impl prost::bytes::BufMut) {
                if !self.message.is_empty() {
                    prost::encoding::bytes::encode(1, &self.message, buf);
                }
            }
            fn merge_field(
                &mut self,
                tag: u32,
                wire_type: prost::encoding::WireType,
                buf: &mut impl prost::bytes::Buf,
                ctx: prost::encoding::DecodeContext,
            ) -> Result<(), prost::DecodeError> {
                if tag != 1 {
                    return prost::encoding::skip_field(wire_type, tag, buf, ctx);
                }
                prost::encoding::check_wire_type(
                    prost::encoding::WireType::LengthDelimited,
                    wire_type,
                )?;
                let len = prost::encoding::decode_varint(buf)?;
                if len > buf.remaining() as u64 {
                    return Err(prost::DecodeError::new("buffer underflow"));
                }
                let mut message = Zeroizing::new(vec![0; len as usize]);
                buf.copy_to_slice(&mut message);
                self.message.zeroize();
                self.message = std::mem::take(&mut *message);
                Ok(())
            }
            fn encoded_len(&self) -> usize {
                if self.message.is_empty() {
                    0
                } else {
                    prost::encoding::bytes::encoded_len(1, &self.message)
                }
            }
            fn clear(&mut self) {
                self.message.zeroize();
            }
        }
    };
}
agent_payload_impl!(AgentRequest);
agent_payload_impl!(AgentReply);

/// The liveness heartbeat. Empty, and extensible if it ever needs not to be.
#[derive(Clone, PartialEq, Message)]
pub struct AgentProgress {}

// =============================================================================
// Framing
// =============================================================================

/// Why a frame read or write failed. The three terminal shapes map straight
/// onto [`AgentStreamEnd`]: [`Self::Eof`] is `Fin`, [`Self::PartialFrame`]
/// and the two malformed variants are `Framing`, and [`Self::Io`] is `Io`.
#[derive(Debug, thiserror::Error)]
pub enum AgentFrameError {
    /// EOF exactly on a frame boundary — the peer FINished with nothing in
    /// flight. A CLEAN end, and the only variant that is.
    #[error("agent stream ended cleanly")]
    Eof,
    /// EOF inside a partial frame. A framing fault, NOT a clean end — and it
    /// takes precedence over the clean-FIN row.
    #[error("agent stream ended inside a partial frame")]
    PartialFrame,
    /// Stream I/O failure. A peer RESET arrives here as
    /// [`std::io::ErrorKind::ConnectionReset`].
    #[error("agent stream io: {0}")]
    Io(#[from] std::io::Error),
    /// The peer claimed a frame length above the cap in force. Refused on
    /// the LENGTH CLAIM, before the body is allocated.
    #[error("agent frame length {claimed} exceeds cap {cap}")]
    TooLarge {
        /// The claimed length.
        claimed: u32,
        /// The cap that was in force for this frame.
        cap: u32,
    },
    /// The frame bytes are not a valid message of the expected type.
    #[error("agent frame decode: {0}")]
    Decode(#[from] prost::DecodeError),
}

impl AgentFrameError {
    /// How this fault ends an accepted stream. `Eof` alone is clean.
    fn stream_end(&self) -> AgentStreamEnd {
        match self {
            Self::Eof => AgentStreamEnd::Fin,
            Self::PartialFrame | Self::TooLarge { .. } | Self::Decode(_) => AgentStreamEnd::Framing,
            Self::Io(_) => AgentStreamEnd::Io,
        }
    }

    /// Whether this fault is a WIRE VIOLATION, which is answered with a
    /// reset. A clean `Eof` is not, and neither is an `Io` fault — the
    /// stream is already gone in both cases and there is nothing to reset.
    fn is_violation(&self) -> bool {
        matches!(
            self,
            Self::PartialFrame | Self::TooLarge { .. } | Self::Decode(_)
        )
    }
}

/// One framed agent stream: the boxed [`MeshStream`] plus the frame in
/// progress.
///
/// **Cancellation-safe by construction.** `read_frame` reads into `buf` in
/// place and tracks how much of the current frame has arrived, so losing a
/// select race leaves the partial frame intact and the next call resumes at
/// the same byte. The buffer never holds more than one frame: the length
/// claim is checked against the cap BEFORE the body is sized, and the
/// allocation is reused across frames up to `WIRE_BUF_RETAIN`; a buffer a
/// larger frame grew is released when that frame ends.
///
/// **A frame's cost is proportional to THAT frame.** The scrub after each
/// frame covers only the bytes a read wrote, and every read spends tokio's
/// cooperative budget. Without both, one maximal frame followed by a flood of
/// tiny ignored ones made each tiny frame re-scrub the whole grown buffer on
/// a task that never yielded (noq's reads take no budget of their own).
pub struct AgentWire {
    stream: Box<dyn MeshStream>,
    /// The frame in progress: 4 header bytes, then the body.
    buf: Zeroizing<Vec<u8>>,
    /// How many bytes of `buf` are valid. Reset to 0 once a frame is
    /// consumed; NEVER reset by a cancelled read.
    filled: usize,
    /// The high-water mark of the buffer a read was handed since the last
    /// scrub: everything past it is zero, so the scrub stops here.
    dirty: usize,
    /// The frame being written, header and body in ONE buffer so a frame
    /// is one `write_all`. Between frames it holds only ZEROS: a frame up to
    /// [`WIRE_BUF_RETAIN`] is zeroed in place (its length kept, so what the
    /// allocation holds stays observable), a larger one is zeroed and its
    /// allocation released, like `buf`.
    out: Zeroizing<Vec<u8>>,
    /// A frame write has started and not finished. Set across the
    /// `write_all`, so it is still set iff that future was DROPPED part-way
    /// — the peer may hold a partial frame, and only a reset says so. A FIN
    /// after it would read as a framing fault on an honest stream.
    writing: bool,
}

/// The largest buffer a wire keeps between frames. It trades a reallocation
/// per larger frame against resident memory per stream, and has no security
/// role: a frame over it is still read whole, then its buffer is dropped.
const WIRE_BUF_RETAIN: usize = 16 * 1024;

impl AgentWire {
    /// Wrap an opened stream.
    pub fn new(stream: Box<dyn MeshStream>) -> Self {
        Self {
            stream,
            buf: Zeroizing::new(Vec::new()),
            filled: 0,
            dirty: 0,
            out: Zeroizing::new(Vec::new()),
            writing: false,
        }
    }

    /// Fill `buf` to exactly `target` valid bytes. Reads are bounded to what
    /// is still needed, so the wire never buffers past the frame in
    /// progress, and `AsyncReadExt::read` is cancel-safe — a lost race read
    /// nothing.
    async fn fill_to(&mut self, target: usize) -> Result<(), AgentFrameError> {
        if self.buf.len() < target {
            // Only ever GROW: a cancelled body read must not be truncated
            // back to the header by the next call.
            self.buf.resize(target, 0);
        }
        // Before the read, not after it: a reader that wrote into the slice and
        // then failed or was cancelled still leaves nothing past `dirty`.
        self.dirty = self.dirty.max(target);
        while self.filled < target {
            let n = self.stream.read(&mut self.buf[self.filled..target]).await?;
            if n == 0 {
                return Err(if self.filled == 0 {
                    AgentFrameError::Eof
                } else {
                    AgentFrameError::PartialFrame
                });
            }
            self.filled += n;
        }
        Ok(())
    }

    /// Read one length-prefixed frame, refusing a claim over `cap` on the
    /// HEADER. Returns the body length; the body is `self.body(len)`.
    async fn read_frame_bytes(&mut self, cap: u32) -> Result<usize, AgentFrameError> {
        self.fill_to(4).await?;
        let len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]);
        if len > cap {
            // Before the body is sized: an oversized claim costs nothing.
            return Err(AgentFrameError::TooLarge { claimed: len, cap });
        }
        let total = 4 + len as usize;
        self.fill_to(total).await?;
        self.filled = 0;
        Ok(len as usize)
    }

    fn body(&self, len: usize) -> &[u8] {
        &self.buf[4..4 + len]
    }

    /// Read one frame of the expected type under `cap`.
    pub async fn read_frame<M: Message + Default>(
        &mut self,
        cap: u32,
    ) -> Result<M, AgentFrameError> {
        // Before any byte moves, so a cancelled call here lost nothing. The
        // loops that IGNORE a frame read the next one straight away; this is
        // what makes them yield to the rest of the runtime.
        tokio::task::coop::consume_budget().await;
        let result = match self.read_frame_bytes(cap).await {
            Ok(len) => M::decode(self.body(len)).map_err(AgentFrameError::from),
            Err(error) => Err(error),
        };
        // A cancelled read retains its prefix so the next poll can resume.
        // A completed read, including every error, has no such owner.
        self.scrub();
        result
    }

    /// Zero what reads wrote and forget the frame in progress; release a
    /// buffer a frame grew past [`WIRE_BUF_RETAIN`] (already zero, so the
    /// freed allocation holds nothing).
    fn scrub(&mut self) {
        self.buf[..self.dirty].zeroize();
        self.dirty = 0;
        self.filled = 0;
        if self.buf.len() > WIRE_BUF_RETAIN {
            self.buf.truncate(WIRE_BUF_RETAIN);
            self.buf.shrink_to(WIRE_BUF_RETAIN);
        }
    }

    /// Write one length-prefixed frame. A message that encodes above
    /// [`AGENT_MAX_FRAME_LEN`] is a LOCAL bug, not a wire condition — the
    /// inner-message checks upstream of here make it unreachable — and is
    /// refused rather than truncated.
    ///
    /// **Not cancel-safe, and made safe to cancel:** a dropped call can
    /// leave part of a frame on the wire. `writing` records that; the wire
    /// then RESETS rather than FINishing when it is dropped, and refuses
    /// (resetting) any later write, which could only follow the fragment.
    pub async fn write_frame<M: Message>(&mut self, msg: &M) -> Result<(), AgentFrameError> {
        if self.writing {
            self.out.zeroize();
            self.reset();
            return Err(AgentFrameError::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "an earlier frame write was cancelled part-way",
            )));
        }
        let len = u32::try_from(msg.encoded_len()).unwrap_or(u32::MAX);
        if len > AGENT_MAX_FRAME_LEN {
            return Err(AgentFrameError::TooLarge {
                claimed: len,
                cap: AGENT_MAX_FRAME_LEN,
            });
        }
        // Only zeros from the previous frame.
        self.out.clear();
        self.out.reserve(4 + len as usize);
        self.out.extend_from_slice(&len.to_be_bytes());
        msg.encode_raw(&mut *self.out);
        self.writing = true;
        let written = self.stream.write_all(&self.out).await;
        self.writing = false;
        if self.out.capacity() > WIRE_BUF_RETAIN {
            self.out.zeroize();
            self.out.shrink_to(WIRE_BUF_RETAIN);
        } else {
            self.out.as_mut_slice().zeroize();
        }
        written?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Abort the stream so the peer observes a transport RESET, not a FIN.
    /// Every "the stream ends" outcome that names a wire violation goes
    /// through here.
    pub fn reset(&mut self) {
        self.scrub();
        self.stream.reset();
    }
}

impl Drop for AgentWire {
    fn drop(&mut self) {
        // A frame write dropped part-way: the peer must see a reset, not a
        // FIN after a fragment (which it would record as `framing`).
        if self.writing {
            self.stream.reset();
        }
    }
}

/// Whether an inner ssh-agent `message` is relayable at all: non-empty and
/// within the broker's own frame cap. Both bounds are the broker's, and both
/// are checked HERE so the core never sees bytes it classifies as a fatal
/// framing error and its encoder could not have produced.
fn inner_message_is_relayable(message: &[u8]) -> bool {
    !message.is_empty() && message.len() <= AGENT_MAX_INNER_MESSAGE_LEN
}

// =============================================================================
// The seam (proxenos-mesh -> proxenos-daemon)
// =============================================================================

/// What a dialing seat asserts when it opens an agent stream. The DECODED
/// form of [`AgentOpenFrame`], grammar-checked: by the time a handler sees
/// one, `correlation_id` is a canonical uuid and any `principal` has a
/// canonical `sandbox_id` and a 64-hex-or-empty hash.
///
/// Every field is an UNVERIFIED claim by whoever holds the connection,
/// meaningful only scoped by the connection's own resolved peer, and never
/// an authorization input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentOpen {
    /// The dialer's audit-only correlation id (canonical uuid).
    pub correlation_id: String,
    /// The attestation slot. `None` = a host-side or unattributed request.
    pub principal: Option<AttestedPrincipal>,
}

/// The attestation slot, decoded (ADR 0029 decision 2). Holds against a
/// compromised sandbox under an honest seat; under a compromised seat it is
/// misattribution, which is why it is recorded scoped by the row's own
/// `peer_device_uuid` and never joined across seats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestedPrincipal {
    /// The dialing seat's sandbox id (canonical uuid).
    pub sandbox_id: String,
    /// The sandbox's recipe content hash (64 lowercase hex, or empty).
    pub recipe_content_hash: String,
}

/// The key-holding seat's verdict on one stream's OPEN.
pub enum AgentOpenVerdict {
    /// Accepted — the session serves this stream's requests until it ends.
    Accepted(Box<dyn AgentSession>),
    /// Refused with an append-only reason string. The STREAM ends; the
    /// connection stands.
    Refused {
        /// Why (append-only vocabulary).
        reason: String,
    },
}

/// What the handler produced for one request.
pub enum AgentOutcome {
    /// The upstream's raw reply, relayed verbatim.
    Reply(Zeroizing<Vec<u8>>),
    /// A typed refusal. The stream STAYS UP — teardown authority is the
    /// sweep's.
    Refused {
        /// Why (append-only vocabulary).
        reason: String,
    },
    /// Write `refused{reason}`, THEN end the stream — the local driver's
    /// refuse-then-close for an upstream I/O or framing fault, and the
    /// answer to a request whose requester no record names any longer.
    RefusedThenEnd {
        /// Why (append-only vocabulary).
        reason: String,
    },
    /// End the stream with no frame — the core's framing `Err` on the
    /// re-framed bytes, or a gone supervisor.
    End,
}

/// Why an accepted stream ended, as the MESH layer observed it: the daemon
/// owns the audit row, the mesh layer owns the transport fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStreamEnd {
    /// The dialer FINished — a clean end.
    Fin,
    /// A framing fault: a partial frame at EOF, an over-cap length claim, a
    /// frame that did not decode, a recognized arm in an illegal direction
    /// or state, a second `request` while one was pending, or an inner
    /// message the tenant itself refuses to relay.
    Framing,
    /// A reset, a dead carrying connection, or any other stream I/O fault.
    Io,
    /// The carrying connection closed under the seat's OWN hand — the sweep,
    /// shutdown — or the supervisor is gone. Also a request the carrier check
    /// refused: the installed set did not admit the peer at that request, and
    /// closing the connection is left to the sweep.
    MeshClosed,
    /// The handler's own `End` / `RefusedThenEnd`. It already knows why, so
    /// the mesh layer does not guess.
    Local,
}

/// The ONE lowercase mapping for [`AgentStreamEnd`], and the only way it
/// reaches a log line or a wire field.
///
/// The `path_kind_str` / `backend_kind_str` rule, applied from birth: `{:?}`
/// renders the variant name (`Fin`, `MeshClosed`) while every rendered form
/// is the lowercase discriminant, and a seat that prints both spellings of
/// one value is exactly the drift these functions exist to prevent. The
/// discriminants are APPEND-ONLY.
pub fn agent_stream_end_str(end: AgentStreamEnd) -> &'static str {
    match end {
        AgentStreamEnd::Fin => "fin",
        AgentStreamEnd::Framing => "framing",
        AgentStreamEnd::Io => "io",
        AgentStreamEnd::MeshClosed => "mesh_closed",
        AgentStreamEnd::Local => "local",
    }
}

/// The serving-side agent seam: injected via
/// [`MeshConfig::ssh_agent_handler`](crate::MeshConfig) by the daemon (which
/// wraps its `GrantPlane` and the broker crate), keeping the dependency
/// direction intact — this crate never depends on the kernel and never
/// learns what a grant is.
///
/// **Fail-closed binding** (the [`crate::stoa::StoaHandler`] precedent): the
/// supervisor offers `proxenos/ssh-agent/1` iff a handler is configured, so no
/// handler means no ALPN and therefore no serving `ConnKind::SshAgent`
/// connection can exist — which is what makes the sweep's agent clause
/// unreachable rather than merely unused on a seat that does not serve.
#[async_trait::async_trait]
pub trait SshAgentHandler: Send + Sync {
    /// Judge one stream's open against `set`, snapshotted for this call.
    ///
    /// The handler resolves the requester from `peer` through `set` and
    /// nothing else — nothing in `open` may name, hint or override it. A
    /// refusal ends the STREAM only. The handler owns all auditing.
    async fn open(&self, peer: MeshId, set: AuthorizedSet, open: AgentOpen) -> AgentOpenVerdict;

    /// May a connection that served `key_fp` stay up?
    ///
    /// **Sync, and deliberately so** (the [`crate::ssh::SshHandler::retains`]
    /// reasoning): this runs inside `sweep()`, on the supervisor loop. An
    /// async predicate here would put an await on the teardown path and
    /// invite exactly the I/O this answer must not do. It never spends —
    /// an exhausted budget is not a withdrawal of authorization — and an
    /// unresolvable peer retains nothing.
    ///
    /// `now` is the caller's instant, the sweep's or the record-time
    /// re-check's (the [`crate::ssh::SshHandler::retains`] reasoning): the
    /// implementor judges at it and reads no clock of its own.
    fn retains_key(&self, peer: MeshId, set: &AuthorizedSet, key_fp: &str, now: u64) -> bool;
}

/// One accepted stream's session. Created by
/// [`SshAgentHandler::open`]; owns the stream's upstream agent connection and
/// its own instance of the broker's per-connection state.
#[async_trait::async_trait]
pub trait AgentSession: Send {
    /// Serve one request.
    ///
    /// `peer` and `set` arrive PER REQUEST and the session holds no resolved
    /// requester: streams are long-lived, and caching the uuid at open would
    /// let a stale connection sign under a grant a newer set re-bound to a
    /// different endpoint.
    ///
    /// On a verdict ALLOW the key fingerprint is reported through `keys`
    /// BEFORE any upstream contact, and the upstream is contacted only once
    /// `served()` has resolved `Ok`.
    async fn request(
        &mut self,
        peer: MeshId,
        set: AuthorizedSet,
        message: Zeroizing<Vec<u8>>,
        keys: &dyn AgentKeySink,
    ) -> AgentOutcome;

    /// Exactly once, after the last `request` returned or was cancelled: the
    /// session writes its close row here.
    ///
    /// Not `Drop`, for two reasons it cannot satisfy — `Drop` cannot tell a
    /// clean FIN from a framing fault, and it cannot await the audit log.
    /// `requests = 0` means the stream carried none, and the session writes
    /// nothing: a stream opened and closed with nothing on it leaves no
    /// permanent row.
    async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64);
}

/// Why a key record could not be acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AgentKeySinkError {
    /// The supervisor is gone. The request has no terminal outcome — as a
    /// cancellation, the spend and its `grant.allowed` row stand.
    #[error("the supervisor is gone")]
    SupervisorGone,
    /// The connection's registry entry vanished, or the record-time re-check
    /// closed it. End the stream; NEVER contact the upstream.
    #[error("the connection is gone")]
    ConnectionGone,
}

/// Where an allowed signature's key fingerprint is reported, before the
/// upstream is contacted.
#[async_trait::async_trait]
pub trait AgentKeySink: Send + Sync {
    /// Resolves after the supervisor has RECORDED `key_fp` on this
    /// connection and re-checked it under the CURRENT set.
    ///
    /// This is an acknowledgment, not an enqueue: the `proxenos/ssh/1`
    /// admission awaits the channel send alone, and one oneshot per allowed
    /// request buys the stronger order — an install that overtakes the
    /// record cannot leave the connection unsweepable while a signature is
    /// in flight on it.
    ///
    /// The wait is bounded only by the supervisor loop's own liveness, which
    /// is the property every tenant already depends on; no timer is added
    /// for it, and the holder's stream keeps its progress cadence while it
    /// waits.
    async fn served(&self, key_fp: &str) -> Result<(), AgentKeySinkError>;
}

// =============================================================================
// The per-peer bounds
// =============================================================================

/// The per-PEER agent gates, held by the supervisor and shared with every
/// serve loop for that peer: the concurrent-STREAM bound (gortyn/4.1) and the
/// requester's TURN (gortyn/4.2, P4-26).
///
/// Why neither can live anywhere else: the registry is peer-keyed but
/// `register()` pushes connections uncapped, and a serve loop sees only its
/// own connection — so a per-connection counter cannot express "this peer's
/// concurrent streams across all of them", and a per-stream permit cannot
/// express "one request per REQUESTER SEAT past the snapshot". The supervisor
/// creates one of these per peer at the first agent registration and drops it
/// once the peer's last agent connection has deregistered and no serve task
/// still holds it, so the map is bounded by membership.
///
/// One peer IS one requester seat, which is what makes a per-peer permit the
/// right shape for the turn.
pub(crate) struct AgentPeerSlots {
    held: AtomicU32,
    cap: u32,
    /// The requester's turn: exactly one permit, held from the request's
    /// snapshot until its reply or refusal is written.
    ///
    /// What it bounds (restated per gortyn/4.6 review F-21, as amended): at
    /// most ONE request per requester seat reaches `served()` and the
    /// upstream at a time, which is what makes decision 7's residual (iv)
    /// "at most one signature", and upstream prompts from one requester
    /// arrive SINGLY rather than as a burst of up to
    /// [`AGENT_PEER_STREAM_LIMIT`]. It does NOT bound verdicts: a request
    /// cancelled by a FIN, a reset or a second frame releases the turn with
    /// its request future, while the daemon's detached verdict for it runs
    /// on — so the next request's verdict can overlap it. Those detached
    /// verdicts are bounded by the daemon's pending-sign permit, which moves
    /// into the verdict task, not by this turn.
    turn: Arc<tokio::sync::Semaphore>,
}

impl AgentPeerSlots {
    pub(crate) fn new(cap: u32) -> Self {
        Self {
            held: AtomicU32::new(0),
            cap,
            turn: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }

    /// Wait for this peer's turn.
    ///
    /// `None` only if the semaphore were closed, which nothing does — the
    /// caller ends the stream rather than panicking, because a permit that
    /// cannot be obtained is indistinguishable from teardown and neither
    /// deserves an abort.
    async fn turn(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        self.turn.clone().acquire_owned().await.ok()
    }

    #[cfg(test)]
    pub(crate) fn turn_is_held(&self) -> bool {
        self.turn.available_permits() == 0
    }

    /// Claim one stream slot, or `None` when the peer is at its bound.
    ///
    /// A CAS loop rather than a fetch_add-then-undo: an undo makes the count
    /// transiently exceed the cap, which a concurrent acquirer would observe.
    fn try_acquire(self: &Arc<Self>) -> Option<AgentStreamSlot> {
        let mut held = self.held.load(Ordering::Acquire);
        loop {
            if held >= self.cap {
                return None;
            }
            match self.held.compare_exchange_weak(
                held,
                held + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(AgentStreamSlot {
                        slots: self.clone(),
                    });
                }
                Err(observed) => held = observed,
            }
        }
    }

    /// The bound, for the WARN that names it.
    pub(crate) fn cap(&self) -> u32 {
        self.cap
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> u32 {
        self.held.load(Ordering::Acquire)
    }
}

/// One claimed stream slot, returned on EVERY exit path.
///
/// A drop guard rather than an explicit release, and rather than a channel
/// message to the supervisor: `JoinSet::abort` (which is how a closing
/// connection tears its streams down) drops the task's future, which drops
/// this — so the slot comes back on the abort path too, with no send that
/// could fail against a full or closed channel.
struct AgentStreamSlot {
    slots: Arc<AgentPeerSlots>,
}

impl AgentStreamSlot {
    /// The peer's gates, for the request loop's TURN. Reached through the
    /// slot rather than passed separately so a serving stream cannot hold one
    /// peer's stream slot while queueing on another's turn.
    fn gates(&self) -> &Arc<AgentPeerSlots> {
        &self.slots
    }
}

impl Drop for AgentStreamSlot {
    fn drop(&mut self) {
        self.slots.held.fetch_sub(1, Ordering::AcqRel);
    }
}

// =============================================================================
// The serving loop
// =============================================================================

/// Serve agent streams on one accepted agent connection until it closes.
///
/// Each stream runs in its OWN task: a stream lives for its dialing agent
/// connection's whole life (a client may open early and sign late), so a
/// sequential loop would let the first stream block every later one — the
/// `serve_ssh_conn` divergence, for the same reason.
///
/// The per-peer bound is consulted HERE, before a serving task exists. Two
/// outcomes, differing only in whether the spawned task carries a slot:
///
/// - A slot was free: the task serves.
/// - The peer is at its bound: the task's only job is to read the open under
///   the first-frame timeout and answer the typed refusal
///   `peer_stream_limit` (an open that breaks the wire or the grammar is
///   judged first, as anywhere else — see `refuse_open`). It holds no
///   slot, because it will never serve.
///   That refusal population is bounded by the transport itself — at most
///   100 concurrent incoming bidirectional streams per connection
///   (`proxenos_ipc::MESH_CONNECTION_STREAMS`) times
///   [`AGENT_PEER_CONNECTION_LIMIT`] registered connections —
///   each living at most twice [`FIRST_FRAME_TIMEOUT`], once for its open and
///   once for the answer, and holding at most one 1 KiB buffer. A refusal
///   still owes a peer the carrier check admits an answer, so it does not
///   start as an unread reset; it must not be able to
///   displace a serving stream, so it cannot hold a slot.
pub(crate) async fn serve_ssh_agent_conn(
    conn: Arc<dyn MeshConn>,
    handler: Gated<dyn SshAgentHandler>,
    key: ConnKey,
    slots: Arc<AgentPeerSlots>,
    tx: mpsc::Sender<Event>,
    closing: CancellationToken,
) {
    let mut streams = tokio::task::JoinSet::new();
    // `closing` is the supervisor's: cancelled when the SEAT closes this
    // connection (a sweep, shutdown), BEFORE the close is issued, so every
    // accepted stream on it ends `MeshClosed` whichever of its reads or its
    // token it notices first — and STILL reports through
    // `AgentSession::ended`. A `JoinSet` abort would drop those futures
    // mid-`ended` and lose the close row, which `ended`'s exactly-once
    // contract does not allow — an abort is how `serve_ssh_conn` can do it,
    // because its report is a `Drop` guard and this one cannot be (a guard
    // can neither tell a FIN from a framing fault nor await the audit log).
    loop {
        tokio::select! {
            accepted = conn.accept_stream() => {
                let Ok(stream) = accepted else {
                    // Connection closing/closed — the watcher attributes the
                    // cause, and the close already failed every stream's
                    // reads. DRAIN: each stream task's remaining work is its
                    // own `ended`, whose promptness is the daemon's contract
                    // (`run()`'s leaf-task drain bounds the whole set at
                    // shutdown). Nothing is cancelled here: a connection the
                    // peer or the transport ended is `io`, not `mesh_closed`.
                    while streams.join_next().await.is_some() {}
                    return;
                };
                let peer = conn.peer_id();
                match slots.try_acquire() {
                    Some(slot) => {
                        let handler = handler.clone();
                        let tx = tx.clone();
                        let closing = closing.clone();
                        streams.spawn(async move {
                            serve_one_agent_stream(
                                AgentWire::new(stream), peer, key, handler, tx, slot, closing,
                            )
                            .await;
                        });
                    }
                    None => {
                        let (cap, gate) = (slots.cap(), handler.gate().clone());
                        streams.spawn(async move {
                            refuse_open(
                                AgentWire::new(stream), peer, "peer_stream_limit", cap, gate,
                            )
                            .await;
                        });
                    }
                }
            }
            // Reap finished streams so a long-lived connection does not
            // accumulate completed join handles.
            Some(_) = streams.join_next() => {}
        }
    }
}

/// Read a stream's open under the first-frame timeout and answer one typed
/// refusal, with no handler consulted and no slot held.
///
/// The open still has to be READ: the client speaks first, so there is
/// nowhere to write a decision until it has. It is read and judged exactly
/// as an accepted stream's open is, in the same order: a wire violation
/// (an over-cap claim, a partial frame, bytes that do not decode) RESETS
/// with no decision frame; any other read fault or the timeout ends the
/// stream silently; an open that decodes but fails the grammar is refused
/// `malformed`; only a well-formed open earns `reason`. This seat writes
/// no row for a stream refused here — the handler never sees it — so the
/// mesh WARN below is its only record on this side. The answer takes its own
/// admission, as an accepted stream's open does, and the WARN follows it: a
/// peer the seat no longer admits leaves the gate's one line and not one per
/// stream, and a stream that never sends an open leaves a debug line.
async fn refuse_open(mut wire: AgentWire, peer: MeshId, reason: &str, cap: u32, gate: CarrierGate) {
    let open: AgentOpenFrame = match tokio::time::timeout(
        FIRST_FRAME_TIMEOUT,
        wire.read_frame(AGENT_OPEN_MAX_LEN),
    )
    .await
    {
        Ok(Ok(f)) => f,
        Ok(Err(e)) => {
            if e.is_violation() {
                wire.reset();
            }
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "agent open frame error");
            return;
        }
        Err(_) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), "agent open frame timed out");
            return;
        }
    };
    let reason = if decode_open(open).is_some() {
        reason
    } else {
        "malformed"
    };
    let Some(SendAdmission { .. }) = gate.admit_send("agent stream-limit answer") else {
        return;
    };
    tracing::warn!(
        target: "mesh",
        peer = %hex(&peer),
        cap,
        "agent stream over the per-peer bound; refusing {reason}"
    );
    refuse_decided(&mut wire, peer, reason).await;
}

/// Decode and grammar-check an open frame. `None` = refuse `malformed`.
///
/// The mesh layer owns the GRAMMAR so a malformed open never reaches the
/// handler; the handler owns every POLICY question. An empty decoded open has
/// a missing `correlation_id` and therefore lands here.
fn decode_open(frame: AgentOpenFrame) -> Option<AgentOpen> {
    if !is_canonical_device_uuid(&frame.correlation_id) {
        return None;
    }
    let principal = match frame.principal {
        None => None,
        Some(p) => {
            if !is_canonical_device_uuid(&p.sandbox_id) {
                return None;
            }
            // 64 lowercase hex, or empty: a raw create has no recipe.
            let hash_ok = p.recipe_content_hash.is_empty()
                || (p.recipe_content_hash.len() == 64
                    && p.recipe_content_hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')));
            if !hash_ok {
                return None;
            }
            Some(AttestedPrincipal {
                sandbox_id: p.sandbox_id,
                recipe_content_hash: p.recipe_content_hash,
            })
        }
    };
    Some(AgentOpen {
        correlation_id: frame.correlation_id,
        principal,
    })
}

/// One agent stream: open -> decision -> (serve requests | end).
///
/// `slot` is held for the whole call and released by its `Drop` on every exit
/// path, cancellation included; the request loop borrows the peer's gates out
/// of it for the TURN.
#[allow(clippy::too_many_arguments)]
async fn serve_one_agent_stream(
    mut wire: AgentWire,
    peer: MeshId,
    key: ConnKey,
    handler: Gated<dyn SshAgentHandler>,
    tx: mpsc::Sender<Event>,
    slot: AgentStreamSlot,
    closing: CancellationToken,
) {
    let open: AgentOpenFrame = match tokio::time::timeout(
        FIRST_FRAME_TIMEOUT,
        wire.read_frame(AGENT_OPEN_MAX_LEN),
    )
    .await
    {
        Ok(Ok(f)) => f,
        Ok(Err(e)) => {
            // An UNACCEPTED stream writes no close row — its open-time
            // refusal row, which the daemon owns, is its whole record. A
            // violation still resets: the dialer must not read an
            // over-cap open claim as an orderly end.
            if e.is_violation() {
                wire.reset();
            }
            tracing::debug!(
                target: "mesh",
                peer = %hex(&peer),
                error = %e,
                "agent open frame error"
            );
            return;
        }
        Err(_) => {
            // iroh keeps a reachable connection alive below this
            // protocol (its transport config sets a 5 s keep-alive), so
            // the QUIC idle timeout cannot reclaim a stream whose opener
            // never sends the first frame. End only THIS stream: a broken
            // stream is not authority to close the connection.
            tracing::debug!(
                target: "mesh",
                peer = %hex(&peer),
                "agent open frame timed out"
            );
            return;
        }
    };
    // Admitted PER STREAM for the open, and again PER REQUEST below: authority
    // is never cached across either boundary. Before the grammar's answer too,
    // because `malformed` is an answer. A refused carrier's stream ends with
    // none (`crate::carrier`).
    let Some(by) = handler.gate().admit("agent open") else {
        return;
    };
    let Some(open) = decode_open(open) else {
        refuse_decided(&mut wire, peer, "malformed").await;
        return;
    };
    match handler.open(by, open).await {
        Err(reason) => {
            refuse_decided(&mut wire, peer, &reason).await;
        }
        Ok(session) => {
            let accepted = AgentDecision {
                body: Some(agent_decision::Body::Accepted(AgentAccepted {})),
            };
            if let Err(e) = write_decision(&mut wire, &accepted).await {
                // A decision is ATTEMPTED, never guaranteed delivered. An
                // acceptance that failed to write leaves NO row, so the
                // session is dropped without `ended` — the stream was never
                // accepted as far as either seat's record goes.
                tracing::debug!(
                    target: "mesh",
                    peer = %hex(&peer),
                    error = %e,
                    "agent acceptance write error"
                );
                return;
            }
            let end = serve_accepted(
                wire,
                peer,
                key,
                handler.gate(),
                &tx,
                session,
                slot,
                &closing,
            )
            .await;
            tracing::debug!(
                target: "mesh",
                peer = %hex(&peer),
                end = agent_stream_end_str(end),
                "agent stream closed"
            );
        }
    }
}

/// Write the decision, for at most [`FIRST_FRAME_TIMEOUT`]: a dialer that does not read
/// must not hold the stream, or the peer's slot. The caller ends the stream on an error,
/// and the wire's drop resets it when a part of the frame may have left.
async fn write_decision(
    wire: &mut AgentWire,
    decision: &AgentDecision,
) -> Result<(), AgentFrameError> {
    tokio::time::timeout(FIRST_FRAME_TIMEOUT, wire.write_frame(decision))
        .await
        .unwrap_or_else(|_| Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()))
}

/// Write one refusal decision frame. The STREAM ends and the CONNECTION
/// stands — a peer must not be able to drop its own live streams by opening
/// one it knows will refuse.
async fn refuse_decided(wire: &mut AgentWire, peer: MeshId, reason: &str) {
    let frame = AgentDecision {
        body: Some(agent_decision::Body::Refused(AgentRefused {
            reason: reason.to_owned(),
        })),
    };
    if let Err(e) = write_decision(wire, &frame).await {
        tracing::debug!(
            target: "mesh",
            peer = %hex(&peer),
            error = %e,
            "agent refusal write error"
        );
    }
}

/// Serve an accepted stream until it ends, then report to the session
/// EXACTLY once.
///
/// The `ended` call is the reason this function exists separately: it must
/// happen on every path out of the request loop, and it must NOT be a `Drop`
/// (a drop guard cannot tell a clean FIN from a framing fault, and cannot
/// await the audit log). A closing connection therefore ENDS its streams —
/// the supervisor's `closing` token, or the close failing their reads — and
/// the serve loop DRAINS them rather than aborting them; see
/// `serve_ssh_agent_conn`.
///
/// The STREAM is released before `ended` is awaited: `ended` appends the
/// close row, and a slow audit store must not keep a finished stream's QUIC
/// stream open or its dialer waiting for the end. The per-peer SLOT is
/// released only AFTER `ended` returns, deliberately: it is the one bound
/// on how many of a peer's streams can sit in the close-row append. Not
/// every stream touches the store under its slot on the way in — an
/// accepted open writes nothing, and a stream that FINs while queued
/// reaches no verdict — so a slot released early would let a churning peer
/// grow that population without limit (memory, the audit queue every
/// writer shares, the connection drain, shutdown's wait). Held, it
/// throttles only the churning peer.
#[allow(clippy::too_many_arguments)]
async fn serve_accepted(
    mut wire: AgentWire,
    peer: MeshId,
    key: ConnKey,
    gate: &CarrierGate,
    tx: &mpsc::Sender<Event>,
    session: GatedSession,
    slot: AgentStreamSlot,
    closing: &CancellationToken,
) -> AgentStreamEnd {
    let (end, requests, session) = serve_requests(
        &mut wire,
        peer,
        key,
        gate,
        tx,
        session,
        slot.gates(),
        closing,
    )
    .await;
    // The ONE place the seat's own close is attributed. The supervisor
    // cancels `closing` before it closes the connection. A buffered FIN or
    // partial frame can still finish a read after that close, and a handler
    // can finish concurrently too. The seat's close wins every such tie,
    // whichever `select!` arm noticed first.
    let end = if closing.is_cancelled() {
        AgentStreamEnd::MeshClosed
    } else {
        end
    };
    // A violation already reset the stream; any other end FINishes it here.
    drop(wire);
    session.ended(end, requests).await;
    drop(slot);
    end
}

/// The accepted-stream request loop: idle under the progress cadence until a
/// request arrives, serve it, repeat.
#[allow(clippy::too_many_arguments)]
async fn serve_requests(
    wire: &mut AgentWire,
    peer: MeshId,
    key: ConnKey,
    gate: &CarrierGate,
    tx: &mpsc::Sender<Event>,
    mut session: GatedSession,
    gates: &Arc<AgentPeerSlots>,
    closing: &CancellationToken,
) -> (AgentStreamEnd, u64, GatedSession) {
    let mut requests: u64 = 0;
    let mut ticker = progress_ticker();

    loop {
        // `select!` used as an EXPRESSION, deliberately: the frame-read
        // future borrows `wire` and every handler below needs `wire` too, so
        // the borrow has to end at this statement's semicolon. Arms therefore
        // carry a value out and do no work.
        let step = tokio::select! {
            read = wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN) => Idle::Read(read),
            _ = ticker.tick() => Idle::Progress,
            () = closing.cancelled() => Idle::Closing,
        };
        match step {
            // The carrying connection is going away under the SEAT's own
            // hand (the sweep, shutdown). Every accepted stream on it ends
            // the same way, and each one still gets its close report.
            Idle::Closing => return (AgentStreamEnd::MeshClosed, requests, session),
            Idle::Progress => {
                if write_progress(wire).await.is_err() {
                    return (AgentStreamEnd::Io, requests, session);
                }
            }
            Idle::Read(Err(e)) => {
                let end = e.stream_end();
                if e.is_violation() {
                    wire.reset();
                }
                tracing::debug!(
                    target: "mesh",
                    peer = %hex(&peer),
                    error = %e,
                    "agent stream ended"
                );
                return (end, requests, session);
            }
            Idle::Read(Ok(frame)) => match frame.body {
                Some(agent_frame::Body::Request(mut req)) => {
                    if !inner_message_is_relayable(&req.message) {
                        // The core's framing treats an empty or over-cap
                        // message as a fatal error and its encoder cannot
                        // produce one, so there is no core reason to relay:
                        // the tenant refuses it ITSELF, before the core sees
                        // a byte.
                        wire.reset();
                        return (AgentStreamEnd::Framing, requests, session);
                    }
                    requests = requests.saturating_add(1);
                    // The requester's TURN, taken BEFORE the snapshot
                    // (gortyn/4.2 P4-26). A queued request holds no snapshot
                    // and has spent nothing, and the handler never sees one:
                    // it is the MESH layer that queues, so `request` itself
                    // never waits for a turn. Bound inside this arm so the
                    // permit is released at its closing brace — after the
                    // reply or refused frame is written — rather than held for
                    // the stream's whole life.
                    let _turn = match await_turn(wire, gates, &mut ticker, closing).await {
                        Turn::Held(permit) => permit,
                        // A stream that ends while QUEUED simply leaves the
                        // queue: no snapshot was taken, no verdict ran, the
                        // session's `request` was never called and nothing was
                        // spent. Its close row still follows decision 8 — the
                        // stream DID carry a request, which is why `requests`
                        // was incremented above rather than here.
                        Turn::End(end) => return (end, requests, session),
                    };
                    // ONE snapshot per request, taken here: the session holds
                    // no resolved requester, so this read is what the
                    // requester resolution, its cert-expiry check, the
                    // identities coverage and the verdict all see. Taken AFTER
                    // the turn, so a request that waited judges the set that
                    // is current when it runs rather than the one it queued
                    // under. A carrier that set refuses gets no answer, and
                    // its stream ends; its connection is the sweep's to close.
                    let Some(by) = gate.admit("agent request") else {
                        return (AgentStreamEnd::MeshClosed, requests, session);
                    };
                    match serve_one_request(
                        wire,
                        &mut session,
                        peer,
                        key,
                        tx,
                        by,
                        Zeroizing::new(std::mem::take(&mut req.message)),
                        &mut ticker,
                        closing,
                    )
                    .await
                    {
                        Pending::Continue => {}
                        Pending::End(end) => return (end, requests, session),
                    }
                }
                // Server -> dialer arms arriving AT the server: a recognized
                // arm in an illegal direction.
                Some(agent_frame::Body::Reply(_))
                | Some(agent_frame::Body::Refused(_))
                | Some(agent_frame::Body::Progress(_)) => {
                    wire.reset();
                    return (AgentStreamEnd::Framing, requests, session);
                }
                // Absent or unrecognized after acceptance: IGNORED, and it
                // resets no timer — the ticker is untouched on this path.
                None => {}
            },
        }
    }
}

/// Serve one request while the stream keeps reading and ticking.
///
/// Three things run concurrently and all three are load-bearing: the
/// handler's own work (which awaits the verdict, the key record's
/// acknowledgment and the upstream, none of them time-bounded), the progress
/// cadence (the dialer's only evidence that a long sign is alive), and the
/// inbound read (so a second `request`, a FIN or a reset is noticed WHILE
/// the upstream is silent rather than only at the next write).
#[allow(clippy::too_many_arguments)]
async fn serve_one_request(
    wire: &mut AgentWire,
    session: &mut GatedSession,
    peer: MeshId,
    key: ConnKey,
    tx: &mpsc::Sender<Event>,
    by: Admission,
    message: Zeroizing<Vec<u8>>,
    ticker: &mut tokio::time::Interval,
    closing: &CancellationToken,
) -> Pending {
    let sink = SupervisorKeySink {
        key,
        tx: tx.clone(),
    };
    // Every way the stream ends while the handler works — the seat's close,
    // a FIN or reset, a violation (a SECOND request included, which ends the
    // stream before any verdict, upstream contact or spend FOR IT) — drops
    // the request future, which CANCELS it: no reply is written, the
    // session's upstream connection closes with the stream, and a use spent
    // at the verdict stands, as does its `grant.allowed` row (the local
    // door's documented contract, inherited unchanged).
    let outcome =
        match while_pending(wire, ticker, closing, session.request(by, message, &sink)).await {
            Waited::Done(outcome) => outcome,
            Waited::End(end) => return Pending::End(end),
        };

    match outcome {
        AgentOutcome::Reply(mut message) => {
            if !inner_message_is_relayable(&message) {
                // Unreachable through the broker crate, whose encoder cannot
                // produce one — kept because "the only caller is careful" is
                // not a property a reviewer can check.
                tracing::warn!(
                    target: "mesh",
                    peer = %hex(&peer),
                    len = message.len(),
                    "agent reply message out of bounds; ending the stream"
                );
                wire.reset();
                return Pending::End(AgentStreamEnd::Framing);
            }
            let frame = AgentFrame {
                body: Some(agent_frame::Body::Reply(AgentReply {
                    message: std::mem::take(&mut *message),
                })),
            };
            if wire.write_frame(&frame).await.is_err() {
                return Pending::End(AgentStreamEnd::Io);
            }
            Pending::Continue
        }
        AgentOutcome::Refused { reason } => {
            // The stream STAYS UP: teardown authority is the sweep's, and a
            // refusal a peer can provoke must not let it drop its own live
            // streams.
            if write_refused(wire, reason).await.is_err() {
                return Pending::End(AgentStreamEnd::Io);
            }
            Pending::Continue
        }
        AgentOutcome::RefusedThenEnd { reason } => {
            // The write is attempted, then the stream ends regardless — the
            // local driver's refuse-then-close. `Local`: the handler already
            // knows why, so the mesh layer does not guess.
            let _ = write_refused(wire, reason).await;
            Pending::End(AgentStreamEnd::Local)
        }
        AgentOutcome::End => Pending::End(AgentStreamEnd::Local),
    }
}

/// Wait for this peer's TURN while the stream stays alive.
///
/// Three things must keep running while a request is queued, and each is why
/// this is [`while_pending`]'s select loop rather than a bare await:
///
/// - the progress cadence, because the dialer's 60 s gap timeout does not stop
///   for a queue and a queued request is exactly the long silence it would
///   otherwise read as a dead peer;
/// - the inbound read, so a FIN, a reset or an illegal frame ends the stream
///   WHILE it waits rather than only when its turn comes;
/// - the connection's own teardown.
///
/// The acquire future is created ONCE, here, and `while_pending` polls it by
/// reference. Re-creating it each iteration would drop the queue position and
/// lose the semaphore's FIFO fairness, so a peer whose stream ticks often
/// could starve one that does not.
async fn await_turn(
    wire: &mut AgentWire,
    gates: &Arc<AgentPeerSlots>,
    ticker: &mut tokio::time::Interval,
    closing: &CancellationToken,
) -> Turn {
    match while_pending(wire, ticker, closing, gates.turn()).await {
        Waited::Done(Some(permit)) => Turn::Held(permit),
        // Only reachable if the semaphore were closed, which nothing does.
        Waited::Done(None) => Turn::End(AgentStreamEnd::MeshClosed),
        Waited::End(end) => Turn::End(end),
    }
}

/// Drive `work` to completion while the stream stays alive: the QUEUED and
/// the PENDING states share this loop, because a request is pending for its
/// stream from the moment its frame was read, whether it waits for the
/// peer's turn or for the handler (gortyn/4.6 review F-96: it was written
/// out once per state, so any change to the arms needed coordinated edits).
///
/// `work` is created ONCE by the caller and polled by reference, so a
/// cancel-sensitive future keeps its place: re-creating the turn's acquire
/// future each iteration would drop its queue position and lose the
/// semaphore's FIFO fairness.
///
/// The arms, and why each ends the stream as it does:
/// - the seat closing the connection → `MeshClosed`;
/// - the progress cadence, which must keep running in both states (the
///   dialer's gap timeout does not stop for a queue or a slow upstream) — a
///   failed write → `Io`;
/// - the inbound read, so a FIN, a reset or a violation ends the stream
///   WHILE it waits: a read fault ends it by its own classification
///   (resetting on a violation), and EVERY recognized arm is illegal here —
///   a second `request` included, because the broker's bind and taint state
///   is order-dependent — so it resets and ends `Framing`. An absent or
///   unrecognized body is ignored and resets no timer.
async fn while_pending<F: std::future::Future>(
    wire: &mut AgentWire,
    ticker: &mut tokio::time::Interval,
    closing: &CancellationToken,
    work: F,
) -> Waited<F::Output> {
    tokio::pin!(work);
    loop {
        // `select!` as an EXPRESSION: the read borrows `wire`, which the
        // arms' handling below needs too.
        let step = tokio::select! {
            out = &mut work => PendingStep::Done(out),
            read = wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN) => PendingStep::Read(read),
            _ = ticker.tick() => PendingStep::Progress,
            () = closing.cancelled() => PendingStep::Closing,
        };
        match step {
            PendingStep::Done(out) => return Waited::Done(out),
            PendingStep::Closing => return Waited::End(AgentStreamEnd::MeshClosed),
            PendingStep::Progress => {
                if write_progress(wire).await.is_err() {
                    return Waited::End(AgentStreamEnd::Io);
                }
            }
            PendingStep::Read(Err(e)) => {
                let end = e.stream_end();
                if e.is_violation() {
                    wire.reset();
                }
                return Waited::End(end);
            }
            PendingStep::Read(Ok(frame)) => match frame.body {
                Some(agent_frame::Body::Request(_))
                | Some(agent_frame::Body::Reply(_))
                | Some(agent_frame::Body::Refused(_))
                | Some(agent_frame::Body::Progress(_)) => {
                    wire.reset();
                    return Waited::End(AgentStreamEnd::Framing);
                }
                None => {}
            },
        }
    }
}

/// The queued request's outcome.
enum Turn {
    /// The turn is held for as long as the permit lives.
    Held(tokio::sync::OwnedSemaphorePermit),
    /// The stream ended before its turn came.
    End(AgentStreamEnd),
}

/// How [`while_pending`] ended: its work finished, or the stream did.
enum Waited<T> {
    Done(T),
    End(AgentStreamEnd),
}

/// A fresh progress ticker. `tokio::time::interval` fires its first tick
/// immediately, which would put a progress frame on the wire at acceptance;
/// the cadence is specified as starting one interval AFTER it.
fn progress_ticker() -> tokio::time::Interval {
    let mut ticker = tokio::time::interval(PROGRESS_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.reset();
    ticker
}

async fn write_progress(wire: &mut AgentWire) -> Result<(), AgentFrameError> {
    let frame = AgentFrame {
        body: Some(agent_frame::Body::Progress(AgentProgress {})),
    };
    wire.write_frame(&frame).await
}

async fn write_refused(wire: &mut AgentWire, reason: String) -> Result<(), AgentFrameError> {
    let frame = AgentFrame {
        body: Some(agent_frame::Body::Refused(AgentRefused { reason })),
    };
    wire.write_frame(&frame).await
}

/// One step of the idle (no request pending) loop, carried out of the
/// `select!` expression so the wire's borrow ends with it.
enum Idle {
    Read(Result<AgentFrame, AgentFrameError>),
    Progress,
    Closing,
}

/// One step of [`while_pending`]'s loop, same reason.
enum PendingStep<T> {
    Done(T),
    Read(Result<AgentFrame, AgentFrameError>),
    Progress,
    Closing,
}

/// Whether the stream continues after one request.
enum Pending {
    Continue,
    End(AgentStreamEnd),
}

/// The [`AgentKeySink`] the serving loop hands each request: one
/// `Event::SshAgentKeyServed` per allowed signature, ACKNOWLEDGED rather than
/// merely enqueued.
struct SupervisorKeySink {
    key: ConnKey,
    tx: mpsc::Sender<Event>,
}

#[async_trait::async_trait]
impl AgentKeySink for SupervisorKeySink {
    async fn served(&self, key_fp: &str) -> Result<(), AgentKeySinkError> {
        let (ack, answered) = oneshot::channel();
        // A full channel BACKPRESSURES here, which is the behaviour we want:
        // the requester's turn is held and nothing else is pending for it, so
        // waiting costs this request its own latency and nobody else's.
        if self
            .tx
            .send(Event::SshAgentKeyServed {
                key: self.key,
                key_fp: key_fp.to_owned(),
                ack,
            })
            .await
            .is_err()
        {
            return Err(AgentKeySinkError::SupervisorGone);
        }
        // The answer comes AFTER the loop recorded the key and re-checked it
        // under the current set. A dropped sender means the loop went away
        // mid-record.
        answered
            .await
            .map_err(|_| AgentKeySinkError::SupervisorGone)?
    }
}

// =============================================================================
// The dial plane
// =============================================================================

/// The dial leg's success payload.
pub struct AgentDialed {
    /// The accepted stream, framed.
    pub stream: AgentClientStream,
    /// The connection's `path()` read at handshake success.
    pub path_open: proxenos_ipc::PathKind,
    /// Whether the stream rode a connection to the peer that ALREADY existed
    /// (`true`) or one dialed for this request (`false`). Defined by the
    /// observable, not the mechanism — a stale-cache fall-through and a
    /// coalesced-loser dial both dialed, so both are `false`.
    pub reused: bool,
}

/// What the dial leg hands back through the oneshot.
pub type AgentDialReply = Result<AgentDialed, MeshCallError>;

/// A dialer-side agent stream: one request at a time, progress frames
/// consumed, the gap timeout applied for the stream's whole life.
///
/// A dead stream is TERMINAL — the client stream is never re-opened. A fresh
/// stream would reach the key-holding seat without this connection's
/// verified bind state, and a request bound to a refused destination would be
/// judged as unbound.
pub struct AgentClientStream {
    wire: AgentWire,
    /// The gap timeout, as ONE absolute deadline for the stream's whole
    /// life: armed at acceptance, moved only by a RECOGNIZED frame. Held
    /// here rather than in any future so that neither a loop iteration nor a
    /// cancelled [`Self::idle`] can re-arm it — a timeout rebuilt per read is
    /// reset by whatever arrives, including frames this version ignores.
    gap_deadline: tokio::time::Instant,
}

/// Why a dialer-side request did not produce a reply.
#[derive(Debug, thiserror::Error)]
pub enum AgentClientError {
    /// The key-holding seat refused this request, with its reason VERBATIM.
    /// The stream stays up; the refusal is final for this request.
    #[error("refused: {0}")]
    Refused(String),
    /// The stream is gone — it died, the gap timeout fired, or a write
    /// failed. TERMINAL: end the local connection; never re-stream.
    #[error("stream lost: {0}")]
    Lost(String),
    /// The key-holding seat violated the wire, and this side has already
    /// RESET the stream. TERMINAL like [`Self::Lost`], and split from it
    /// because the dialing door's close row must say which: a violation
    /// closes `framing`, a loss `mesh_closed`.
    #[error("wire violation: {0}")]
    Violation(String),
}

impl AgentClientStream {
    /// An ACCEPTED stream: the gap deadline is armed here, at acceptance.
    fn accepted(wire: AgentWire) -> Self {
        Self {
            wire,
            gap_deadline: tokio::time::Instant::now() + GAP_TIMEOUT,
        }
    }

    fn heard_from_the_peer(&mut self) {
        self.gap_deadline = tokio::time::Instant::now() + GAP_TIMEOUT;
    }

    /// One frame's body under the gap deadline. `timeout_at` polls the read
    /// FIRST, so a recognized frame already buffered is consumed — and moves
    /// the deadline — before a deadline that passed while nobody was reading
    /// can fire. Cancel-safe: the partial frame lives in the wire and the
    /// deadline in `self`, so a dropped call loses nothing.
    async fn read_body(&mut self) -> Result<Option<agent_frame::Body>, AgentClientError> {
        let read = tokio::time::timeout_at(
            self.gap_deadline,
            self.wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN),
        )
        .await;
        match read {
            // A gap timeout ends the stream — and therefore the local
            // connection. It is a LOSS, not a wire violation, but it still
            // RESETS: the key-holding seat must record `io` for it (PRD
            // terminal table, "a gap timeout at the dialer" → `io`), and a
            // FIN would read there as the dialer's clean end, `eof`.
            Err(_) => {
                self.wire.reset();
                Err(AgentClientError::Lost("gap timeout".into()))
            }
            Ok(Err(e)) if e.is_violation() => {
                self.wire.reset();
                Err(AgentClientError::Violation(e.to_string()))
            }
            Ok(Err(e)) => Err(AgentClientError::Lost(e.to_string())),
            // `timeout_at` never consults a deadline while its read keeps
            // completing, so a peer streaming frames this version ignores
            // would otherwise outlive the gap. An ignored frame read after
            // the deadline IS the gap timeout; a recognized one still counts.
            Ok(Ok(frame))
                if frame.body.is_none() && tokio::time::Instant::now() >= self.gap_deadline =>
            {
                self.wire.reset();
                Err(AgentClientError::Lost("gap timeout".into()))
            }
            Ok(Ok(frame)) => Ok(frame.body),
        }
    }

    /// Round-trip one ssh-agent message.
    ///
    /// Progress frames are consumed and RESET THE GAP TIMER — that is their
    /// whole purpose, since a pending sign has no deadline and the upstream
    /// may be prompting a human. An absent or unrecognized body is ignored
    /// and resets NOTHING, so a peer cannot hold the stream open with
    /// frames this version does not understand.
    pub fn request(
        &mut self,
        message: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<Zeroizing<Vec<u8>>, AgentClientError>> + Send + '_
    {
        // Guard at call time, even if the returned future is never polled.
        let mut message = Zeroizing::new(message);
        async move {
            let frame = AgentFrame {
                body: Some(agent_frame::Body::Request(AgentRequest {
                    message: std::mem::take(&mut *message),
                })),
            };
            // Under the reads' own deadline: a key-holding seat that does not read
            // holds this write as one that says nothing holds a read.
            let written = tokio::time::timeout_at(self.gap_deadline, self.wire.write_frame(&frame));
            match written.await {
                Ok(written) => written.map_err(|e| AgentClientError::Lost(e.to_string()))?,
                Err(_) => {
                    self.wire.reset();
                    return Err(AgentClientError::Lost("gap timeout".into()));
                }
            }
            loop {
                match self.read_body().await? {
                    Some(agent_frame::Body::Reply(mut reply)) => {
                        if !inner_message_is_relayable(&reply.message) {
                            self.wire.reset();
                            return Err(AgentClientError::Violation(
                                "reply message out of bounds".into(),
                            ));
                        }
                        self.heard_from_the_peer();
                        return Ok(Zeroizing::new(std::mem::take(&mut reply.message)));
                    }
                    Some(agent_frame::Body::Refused(r)) => {
                        self.heard_from_the_peer();
                        return Err(AgentClientError::Refused(r.reason));
                    }
                    // Legal in both accepted-idle and request-pending.
                    Some(agent_frame::Body::Progress(_)) => self.heard_from_the_peer(),
                    // A `request` arriving at the DIALER is a recognized arm in
                    // an illegal direction: a wire violation.
                    Some(agent_frame::Body::Request(_)) => {
                        self.wire.reset();
                        return Err(AgentClientError::Violation(
                            "request arrived at the dialer".into(),
                        ));
                    }
                    // Absent or unrecognized: ignored, and the deadline stays
                    // where the last recognized frame left it.
                    None => {}
                }
            }
        }
    }

    /// Watch an accepted stream while NO request is pending, and return only
    /// when it is gone. The gap timeout runs for the stream's whole life, so
    /// somebody has to be reading between requests — otherwise a sweep at the
    /// key-holding seat goes unnoticed until the client's next sign, and "a
    /// dead stream closes the local connection" is untrue while idle.
    ///
    /// Progress moves the deadline; an absent or unrecognized body moves
    /// nothing; a `reply`, `refused` or `request` with nothing pending is a
    /// wire violation, answered with a reset.
    ///
    /// CANCEL-SAFE, and meant to be cancelled: the caller drops this every
    /// time it has a request to send, and [`Self::request`] resumes whatever
    /// frame was in flight.
    pub async fn idle(&mut self) -> AgentClientError {
        loop {
            match self.read_body().await {
                Err(gone) => return gone,
                Ok(Some(agent_frame::Body::Progress(_))) => self.heard_from_the_peer(),
                Ok(None) => {}
                Ok(Some(_)) => {
                    self.wire.reset();
                    return AgentClientError::Violation(
                        "a request-scoped frame arrived with no request pending".into(),
                    );
                }
            }
        }
    }

    /// Abort the stream so the peer observes a RESET.
    pub fn reset(&mut self) {
        self.wire.reset();
    }
}

/// The dialer's half of the one-frame handshake on a FRESH connection: write
/// [`AgentOpenFrame`], read [`AgentDecision`] under the first-frame timeout.
/// The cached path runs the same exchange under its own bound
/// ([`cached_exchange`]).
///
/// Every refusal outcome leaves the CONNECTION standing (the serving side's
/// own doctrine — teardown authority is the sweep's). An absent decision body
/// is FATAL: this message's shape is closed. It and every other wire
/// violation on the decision frame reset the stream and answer
/// [`MeshCallError::Protocol`]; a path fault answers
/// [`MeshCallError::Unreachable`].
async fn handshake(
    conn: &dyn MeshConn,
    stream: Box<dyn MeshStream>,
    open: &AgentOpen,
    reused: bool,
) -> AgentDialReply {
    let mut wire = AgentWire::new(stream);
    // ONE deadline over the open's write AND the decision's read: a
    // key-holding seat that stops reading parks the write (flow control)
    // exactly as one that never answers parks the read, and either would
    // otherwise hold the local client with no bound.
    match tokio::time::timeout(FIRST_FRAME_TIMEOUT, exchange(&mut wire, open)).await {
        Ok(exchanged) => settle(conn, wire, exchanged, reused),
        Err(_) => Err(MeshCallError::Unreachable(
            "agent decision timed out".into(),
        )),
    }
}

/// The handshake's two frames, with no bound of their own.
async fn exchange(
    wire: &mut AgentWire,
    open: &AgentOpen,
) -> Result<AgentDecision, AgentFrameError> {
    let frame = AgentOpenFrame {
        correlation_id: open.correlation_id.clone(),
        principal: open.principal.as_ref().map(|p| AttestedPrincipalProto {
            sandbox_id: p.sandbox_id.clone(),
            recipe_content_hash: p.recipe_content_hash.clone(),
        }),
    };
    wire.write_frame(&frame).await?;
    wire.read_frame::<AgentDecision>(AGENT_OPEN_MAX_LEN).await
}

/// Map a finished exchange to the leg's reply, on both paths, so a cached
/// decision is exactly as final as a fresh one.
fn settle(
    conn: &dyn MeshConn,
    mut wire: AgentWire,
    exchanged: Result<AgentDecision, AgentFrameError>,
    reused: bool,
) -> AgentDialReply {
    let decision = match exchanged {
        Ok(d) => d,
        // A wire violation on the decision frame is the key-holding seat's
        // fault, not the path's: `Protocol`, after the reset, so the door
        // closes its local connection `framing` (PRD: "a wire violation
        // closes under the existing `framing`"). A plain read fault is the
        // path's.
        Err(e) if e.is_violation() => {
            wire.reset();
            return Err(MeshCallError::Protocol(e.to_string()));
        }
        Err(e) => return Err(MeshCallError::Unreachable(e.to_string())),
    };
    match decision.body {
        None => {
            wire.reset();
            Err(MeshCallError::Protocol("empty agent decision".into()))
        }
        Some(agent_decision::Body::Refused(r)) => Err(MeshCallError::Refused(r.reason)),
        Some(agent_decision::Body::Accepted(_)) => Ok(AgentDialed {
            path_open: conn.path().path_kind,
            stream: AgentClientStream::accepted(wire),
            reused,
        }),
    }
}

/// The cached path's exchange, under the ssh leg's silence test
/// ([`wait_heard`]; owed/release-readiness/t13/23): the stream's open and the
/// two frames share one start. `None` is a cache miss: the open failed, or was
/// still not done at `FIRST_FRAME_TIMEOUT`; or the connection received nothing
/// from its peer by [`ssh::CACHED_ANSWER_TIMEOUT`]; or it ended the exchange
/// while still silent or already closed. `Some` is the caller's answer, a wire
/// violation included: that one is the key-holding seat's own frame, so it is
/// final whatever became of the connection since.
///
/// A miss goes back to the supervisor for a fresh dial ([`reuse`]), and once
/// that registers, the stale connection is closed with every agent stream
/// riding it. So once its stream is open, a connection that was heard, and that
/// has not closed, is never a miss. Two limits carry over from the ssh leg: a
/// dead path that still receives datagrams reads as heard, and waits
/// `FIRST_FRAME_TIMEOUT`; and on a throttled relay a live connection can stay
/// silent past the bound (owed/release-readiness/t13/20).
///
/// The open step differs from the ssh leg's: heard does not save the connection
/// there (rr-1015-review1-triage-1). An open waits only for the peer to grant
/// stream credit, so one still waiting at the deadline says that this connection
/// carries no new stream, however alive it is. Kept, it could fail every later
/// request the same way (gortyn/4.6 review F-56). A third limit, accepted with
/// that: the grant crosses the link too, so with all credit in use on a slow
/// one, it can come after the deadline, and the streams still running are lost.
///
/// No agent message has crossed yet, so nothing is sent twice but the open.
/// The leg is not given the peer's other connections, so the silence test's
/// log lines leave them out.
pub(crate) async fn cached_exchange(
    conn: &dyn MeshConn,
    open: &AgentOpen,
) -> Option<AgentDialReply> {
    let started = tokio::time::Instant::now();
    let heard = Heard::now(conn, None);
    let opened = wait_heard("agent", conn, None, heard, started, conn.open_stream()).await;
    let mut wire = match opened {
        ssh::Waited::Done(Ok(stream)) => AgentWire::new(stream),
        ssh::Waited::Done(Err(_)) | ssh::Waited::Silent | ssh::Waited::Unanswered => return None,
    };
    let step = exchange(&mut wire, open);
    match wait_heard("agent", conn, None, heard, started, step).await {
        ssh::Waited::Done(Ok(decision)) => Some(settle(conn, wire, Ok(decision), true)),
        ssh::Waited::Done(Err(e)) if e.is_violation() => Some(settle(conn, wire, Err(e), true)),
        // As on the ssh leg: a stream error from a connection that has heard
        // from its peer is that stream's failure, unless the peer closed the
        // connection, whose close is itself a received datagram.
        ssh::Waited::Done(Err(e))
            if conn.rx_datagrams() != heard.this && !is_closed(conn).await =>
        {
            wire.reset();
            Some(Err(MeshCallError::Unreachable(e.to_string())))
        }
        ssh::Waited::Done(Err(_)) | ssh::Waited::Silent => {
            wire.reset();
            None
        }
        ssh::Waited::Unanswered => {
            wire.reset();
            Some(Err(MeshCallError::Unreachable(
                "agent decision timed out".into(),
            )))
        }
    }
}

/// The leg of a request that was handed the loop's cached live `WeDialed`
/// conn. It answers the request, or on a miss sends it back to the loop as
/// `Event::AgentDial` with that connection as `stale`. It never dials: only
/// the loop can put the dial in the peer's single flight, read the address and
/// the relay ceiling as they are now, and refuse it because the seat is
/// stopping (the send then fails, or the event is never read, and the dropped
/// `reply` tells the caller `SupervisorStopped`).
///
/// `returned` says the request has been sent back once already. A second miss
/// is its answer, so every request ends.
///
/// **The stale-cache fall-through applies only when opening a stream for a NEW
/// local connection** — never to re-stream a dead one.
pub(crate) async fn reuse(
    conn: Arc<dyn MeshConn>,
    returned: bool,
    peer_device_uuid: String,
    open: AgentOpen,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<AgentDialReply>,
) {
    if let Some(answer) = cached_exchange(&*conn, &open).await {
        let _ = reply.send(answer);
        return;
    }
    if returned {
        let _ = reply.send(Err(MeshCallError::Unreachable(
            "a second cached agent connection did not answer".into(),
        )));
        return;
    }
    let _ = loop_tx
        .send(Event::AgentDial {
            peer_device_uuid,
            open,
            stale: Some(conn),
            reply,
        })
        .await;
}

/// The fresh dial leg — spawned by the supervisor loop (which resolved
/// membership and the dial address; NO mint, and no grant verdict: authority
/// lives at the key-holding seat).
///
/// Dials `proxenos/ssh-agent/1` and funnels that physical candidate back into
/// the loop for canonical selection (the `proxenos/ssh/1` discipline,
/// verbatim). A live cached connection never reaches this leg: [`reuse`] takes
/// it. `stale` is the connection this request already missed on, if any. It is
/// handed on to the registration, which alone retires it, so a dial that fails
/// leaves it standing.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn dial(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<std::net::SocketAddr>,
    stale: Option<Arc<dyn MeshConn>>,
    peer_device_uuid: String,
    open: AgentOpen,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<AgentDialReply>,
) {
    let dial = async {
        match &relay_url {
            Some(url) => {
                transport
                    .dial_with_relay(peer, url, &hints, SSH_AGENT_ALPN)
                    .await
            }
            None => transport.dial(peer, &hints, SSH_AGENT_ALPN).await,
        }
    };
    let conn = match tokio::time::timeout(FIRST_FRAME_TIMEOUT, dial).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            let _ = reply.send(Err(MeshCallError::Unreachable(e.to_string())));
            return;
        }
        Err(_) => {
            let _ = reply.send(Err(MeshCallError::Unreachable("dial timed out".into())));
            return;
        }
    };
    let conn = Arc::new(conn);
    match open_registered_stream(conn, stale, &peer_device_uuid, &loop_tx).await {
        Ok((registered_conn, stream)) => {
            let _ = reply.send(handshake(&*registered_conn, stream, &open, false).await);
        }
        Err(e) => {
            let _ = reply.send(Err(e));
        }
    }
}

/// Funnel a fresh agent connection through the supervisor's canonical cache
/// selection before any stream is opened — the `proxenos/ssh/1`
/// `open_registered_stream` discipline, on the agent event.
///
/// Register BEFORE first use: the sweep must cover the stream's whole life,
/// and `register()`'s insert-then-check tears down a revoked peer's fresh
/// connection immediately.
pub(crate) async fn open_registered_stream(
    candidate: Arc<Candidate>,
    mut stale: Option<Arc<dyn MeshConn>>,
    peer_device_uuid: &str,
    loop_tx: &mpsc::Sender<Event>,
) -> Result<(Arc<dyn MeshConn>, Box<dyn MeshStream>), MeshCallError> {
    loop {
        let (registration_complete, registered) = oneshot::channel();
        if loop_tx
            .send(Event::AgentOutbound {
                conn: candidate.clone(),
                peer_device_uuid: peer_device_uuid.to_owned(),
                stale: stale.take(),
                registered: registration_complete,
            })
            .await
            .is_err()
        {
            candidate.close(CLOSE_SHUTDOWN, b"shutdown");
            return Err(MeshCallError::SupervisorStopped);
        }
        let selected = tokio::select! {
            result = registered => match result {
                Ok(selected) => selected,
                Err(_) => {
                    candidate.close(CLOSE_SHUTDOWN, b"shutdown");
                    return Err(MeshCallError::SupervisorStopped);
                }
            },
            // `run()` closes the receiver before draining leaf tasks. Observe
            // that directly so a queued AgentOutbound cannot make shutdown
            // wait for the drain timeout while this task waits on its
            // undelivered ack.
            _ = loop_tx.closed() => {
                candidate.close(CLOSE_SHUTDOWN, b"shutdown");
                return Err(MeshCallError::SupervisorStopped);
            }
        };
        let Some(selected) = selected else {
            // The loop has dealt with the candidate, as on the ssh leg.
            return Err(MeshCallError::Unreachable(
                "the installed authorized set stopped admitting this connection for this device \
                 during agent dial"
                    .into(),
            ));
        };

        // Bounded like every other step of the leg: a connection whose peer
        // grants no stream credit would otherwise park the caller here with
        // no deadline at all.
        let opened = tokio::select! {
            opened = tokio::time::timeout(FIRST_FRAME_TIMEOUT, selected.open_stream()) => {
                opened.unwrap_or_else(|_| {
                    Err(proxenos_ipc::MeshError::Stream("agent stream open timed out".into()))
                })
            }
            _ = loop_tx.closed() => {
                if !candidate.is(&selected) {
                    candidate.close(CLOSE_SHUTDOWN, b"shutdown");
                }
                return Err(MeshCallError::SupervisorStopped);
            }
        };
        match opened {
            Ok(stream) => {
                if !candidate.is(&selected) {
                    candidate.close(CLOSE_SHUTDOWN, b"agent-cache-coalesced");
                }
                return Ok((selected, stream));
            }
            Err(e) if candidate.is(&selected) => {
                return Err(MeshCallError::Unreachable(e.to_string()));
            }
            Err(_) => {
                stale = Some(selected);
            }
        }
    }
}

/// The daemon-facing outbound agent handle (the [`crate::SshClient`]
/// pattern): a clonable sender into the supervisor loop, obtained from
/// [`MeshSupervisor::agent_client`](crate::MeshSupervisor::agent_client)
/// between `start` and `run`. The loop owns membership + address resolution
/// and the dial-leg spawn; the stream is driven on the caller's task.
#[derive(Clone)]
pub struct AgentClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

/// The reply half of an agent dial that has been successfully enqueued.
///
/// The split is load-bearing for cancellation ownership (the
/// [`crate::ssh::EnqueuedSshDial`] reasoning): before this value exists,
/// dropping the call cancels a backpressured send and nothing reaches the
/// supervisor; afterward the supervisor owns the dial.
#[must_use = "an enqueued agent dial's reply must be awaited or deliberately abandoned"]
pub struct EnqueuedAgentDial {
    reply: oneshot::Receiver<AgentDialReply>,
}

impl EnqueuedAgentDial {
    /// Wait for the supervisor-owned dial leg's result.
    pub async fn wait(self) -> AgentDialReply {
        self.reply
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?
    }
}

impl AgentClient {
    /// Enqueue one agent open and return its reply half.
    pub async fn enqueue_open(
        &self,
        peer_device_uuid: String,
        open: AgentOpen,
    ) -> Result<EnqueuedAgentDial, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::AgentDial {
                peer_device_uuid,
                open,
                stale: None,
                reply,
            })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        Ok(EnqueuedAgentDial { reply: rx })
    }

    /// Open one accepted agent stream on `peer_device_uuid`, reusing a live
    /// outbound connection when the registry holds one.
    pub async fn open(
        &self,
        peer_device_uuid: String,
        open: AgentOpen,
    ) -> Result<AgentDialed, MeshCallError> {
        self.enqueue_open(peer_device_uuid, open)
            .await?
            .wait()
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carrier::{Served, testing};
    use proxenos_ipc::PlainMeshStream;
    use std::sync::{Mutex, RwLock};

    // The serving entry points as these tests call them: a handler and a set,
    // which the supervisor joins as `Served::behind` does here.

    async fn serve_ssh_agent_conn(
        conn: Arc<dyn MeshConn>,
        handler: Arc<dyn SshAgentHandler>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        key: ConnKey,
        slots: Arc<AgentPeerSlots>,
        tx: mpsc::Sender<Event>,
        closing: CancellationToken,
    ) {
        let handler = Served::new(handler).behind(testing::gate(key.peer, authorized));
        super::serve_ssh_agent_conn(conn, handler, key, slots, tx, closing).await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn serve_one_agent_stream(
        wire: AgentWire,
        peer: MeshId,
        key: ConnKey,
        handler: Arc<dyn SshAgentHandler>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        tx: mpsc::Sender<Event>,
        slot: AgentStreamSlot,
        closing: CancellationToken,
    ) {
        let handler = Served::new(handler).behind(testing::gate(peer, authorized));
        super::serve_one_agent_stream(wire, peer, key, handler, tx, slot, closing).await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn serve_accepted(
        wire: AgentWire,
        peer: MeshId,
        key: ConnKey,
        authorized: &Arc<RwLock<AuthorizedSet>>,
        tx: &mpsc::Sender<Event>,
        session: Box<dyn AgentSession>,
        slot: AgentStreamSlot,
        closing: &CancellationToken,
    ) -> AgentStreamEnd {
        let gate = testing::gate(peer, authorized.clone());
        let session = testing::session(session);
        super::serve_accepted(wire, peer, key, &gate, tx, session, slot, closing).await
    }

    async fn refuse_open(wire: AgentWire, peer: MeshId, reason: &str) {
        let gate = testing::gate(peer, Arc::new(RwLock::new(AuthorizedSet::default())));
        super::refuse_open(wire, peer, reason, 0, gate).await;
    }

    const CORRELATION: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
    const SANDBOX: &str = "00000000-0000-4000-8000-0000000005b0";
    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[tokio::test]
    async fn consumed_and_malformed_frames_leave_no_body_in_the_wire_buffer() {
        for malformed in [false, true] {
            let (mut client, server) = tokio::io::duplex(4096);
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
            let mut body = request_frame(b"SIGNATURE-OR-TBS-SENTINEL".to_vec()).encode_to_vec();
            if malformed {
                body.push(0xff);
            }
            client
                .write_all(&framed_claim(body.len() as u32, &body))
                .await
                .unwrap();
            let read = wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN).await;
            assert_eq!(read.is_err(), malformed);
            assert!(
                wire.buf.iter().all(|byte| *byte == 0),
                "a consumed or rejected frame must be scrubbed from the reusable buffer"
            );
        }
    }

    #[tokio::test]
    async fn cancelled_partial_read_is_preserved_until_reset_then_scrubbed() {
        let (mut client, server) = tokio::io::duplex(4096);
        let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
        client
            .write_all(&framed_claim(100, b"PARTIAL-SECRET"))
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(
                Duration::from_millis(10),
                wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN)
            )
            .await
            .is_err()
        );
        assert!(
            wire.filled > 4,
            "the read consumed a partial body before cancellation"
        );
        assert!(
            wire.buf
                .windows(b"PARTIAL-SECRET".len())
                .any(|w| w == b"PARTIAL-SECRET")
        );
        wire.reset();
        assert!(wire.buf.iter().all(|b| *b == 0));
        assert_eq!(wire.filled, 0);
    }

    /// A pre-buffered stream whose reads never spend tokio's cooperative
    /// budget — the property of noq's `RecvStream` that a tokio duplex
    /// (which does spend it) would hide.
    fn prebuffered(bytes: Vec<u8>) -> AgentWire {
        AgentWire::new(Box::new(PlainMeshStream::new(std::io::Cursor::new(bytes))))
    }

    /// gortyn/4.6 review F-27: a frame write cancelled part-way (a door stop
    /// while the send window is exhausted) leaves a fragment on the wire.
    /// Dropping the stream then RESETS — a FIN after a fragment would make
    /// the key-holding seat record `framing` for an honest shutdown — and
    /// any later write on it refuses, resetting. The control: a write that
    /// completed, then a drop, does not reset.
    #[tokio::test(start_paused = true)]
    async fn a_frame_write_cancelled_part_way_resets_instead_of_finishing() {
        // Cancelled mid-frame, then dropped.
        let (_far, near) = tokio::io::duplex(8);
        let wrapped = PlainMeshStream::new(near);
        let reset = wrapped.reset_observer();
        let mut stream = AgentClientStream::accepted(AgentWire::new(Box::new(wrapped)));
        let cancelled =
            tokio::time::timeout(Duration::from_secs(1), stream.request(vec![7u8; 1000])).await;
        assert!(
            cancelled.is_err(),
            "the far end never reads: the write parks"
        );
        assert!(!reset.load(std::sync::atomic::Ordering::SeqCst));
        drop(stream);
        assert!(
            reset.load(std::sync::atomic::Ordering::SeqCst),
            "a stream dropped with a fragment on the wire must RESET"
        );

        // Cancelled mid-frame, then written again.
        let (_far, near) = tokio::io::duplex(8);
        let wrapped = PlainMeshStream::new(near);
        let reset = wrapped.reset_observer();
        let mut wire = AgentWire::new(Box::new(wrapped));
        let frame = request_frame(vec![7u8; 1000]);
        let cancelled =
            tokio::time::timeout(Duration::from_secs(1), wire.write_frame(&frame)).await;
        assert!(cancelled.is_err());
        let again = tokio::time::timeout(
            Duration::from_secs(1),
            wire.write_frame(&request_frame(b"sign".to_vec())),
        )
        .await;
        assert!(
            matches!(again, Ok(Err(AgentFrameError::Io(_)))),
            "nothing can be framed after a fragment, got {again:?}"
        );
        assert!(reset.load(std::sync::atomic::Ordering::SeqCst));

        // The control: a completed write, then a drop, FINishes.
        let (mut far, near) = tokio::io::duplex(1 << 16);
        let wrapped = PlainMeshStream::new(near);
        let reset = wrapped.reset_observer();
        let mut wire = AgentWire::new(Box::new(wrapped));
        wire.write_frame(&request_frame(vec![7u8; 40_000]))
            .await
            .unwrap();
        assert!(
            wire.out.is_empty() && wire.out.capacity() <= WIRE_BUF_RETAIN,
            "the write buffer is emptied and released past the retain bound"
        );
        drop(wire);
        let mut got = Vec::new();
        far.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, framed(&request_frame(vec![7u8; 40_000])));
        assert!(!reset.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// gortyn/4.6 review F-110, round 2: the RETAINED write buffer holds no
    /// frame bytes once a frame is written — every byte of the allocation
    /// the frame used is zero. The retained length is what makes this
    /// observable without reading uninitialised capacity.
    #[tokio::test]
    async fn a_written_frame_leaves_only_zeros_in_the_retained_write_buffer() {
        let frame = request_frame(vec![0xA5; 1_000]);
        let (mut far, near) = tokio::io::duplex(1 << 16);
        let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(near)));
        wire.write_frame(&frame).await.unwrap();
        let mut got = vec![0u8; framed(&frame).len()];
        far.read_exact(&mut got).await.unwrap();
        assert_eq!(got, framed(&frame), "the frame itself crossed intact");
        assert_eq!(
            wire.out.len(),
            framed(&frame).len(),
            "a frame under the retain bound keeps its (zeroed) length"
        );
        assert!(
            wire.out.iter().all(|b| *b == 0),
            "the retained allocation still holds frame bytes"
        );
    }

    /// One maximal frame must not tax every frame after it: the buffer it
    /// grew is released at its end, and nothing stays behind in it.
    #[tokio::test]
    async fn a_frame_over_the_retain_bound_releases_its_buffer() {
        let big = request_frame(vec![0xa5; 200_000]);
        let mut bytes = framed(&big);
        bytes.extend_from_slice(&unknown_frame());
        let mut wire = prebuffered(bytes);
        let read: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
        assert_eq!(read, big);
        assert!(
            wire.buf.capacity() <= WIRE_BUF_RETAIN,
            "a {}-byte allocation outlived its frame (length {})",
            wire.buf.capacity(),
            wire.buf.len()
        );
        assert!(wire.buf.iter().all(|b| *b == 0));
        assert_eq!(wire.dirty, 0);
        let next: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
        assert!(next.body.is_none());
    }

    /// A peer streaming frames the loops ignore must not keep this task on
    /// its worker: on a current-thread runtime, a sibling task has to get a
    /// turn before the flood is drained.
    #[tokio::test]
    async fn a_flood_of_ignored_frames_yields_to_the_runtime() {
        const FRAMES: usize = 10_000;
        let mut wire = prebuffered(unknown_frame().repeat(FRAMES));
        let sibling_ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = sibling_ran.clone();
        tokio::spawn(async move { flag.store(true, std::sync::atomic::Ordering::SeqCst) });
        let mut ran_after = None;
        for i in 0..FRAMES {
            let frame: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            assert!(frame.body.is_none());
            if ran_after.is_none() && sibling_ran.load(std::sync::atomic::Ordering::SeqCst) {
                ran_after = Some(i);
            }
        }
        assert!(
            ran_after.is_some(),
            "{FRAMES} ignored frames were read without the task ever yielding"
        );
    }

    #[test]
    fn guarded_payloads_preserve_protobuf_encoding_and_last_field_wins() {
        #[derive(Clone, PartialEq, Message)]
        struct Original {
            #[prost(bytes = "vec", tag = "1")]
            message: Vec<u8>,
        }
        let first = Original {
            message: b"first-secret".to_vec(),
        }
        .encode_to_vec();
        let last = Original {
            message: b"last-secret".to_vec(),
        }
        .encode_to_vec();
        let mut duplicate = first;
        duplicate.extend_from_slice(&last);
        duplicate.extend_from_slice(&[0x12, 1, 0]); // unknown field
        let mut request = AgentRequest::decode(duplicate.as_slice()).unwrap();
        let reply = AgentReply::decode(duplicate.as_slice()).unwrap();
        assert_eq!(request.encode_to_vec(), last);
        assert_eq!(reply.encode_to_vec(), last);
        request.clear();
        assert!(request.message.is_empty());
        assert!(request.encode_to_vec().is_empty());
        // A payload followed by an invalid field must reject the whole frame.
        duplicate.push(0xff);
        assert!(AgentRequest::decode(duplicate.as_slice()).is_err());
    }

    #[test]
    fn agent_payload_debug_is_redacted() {
        let frame = request_frame(b"PAYLOAD-SENTINEL".to_vec());
        let formatted = format!("{frame:?}");
        assert!(
            !formatted.contains("80, 65, 89, 76, 79, 65, 68"),
            "protobuf Debug must not disclose protocol payload bytes"
        );
        assert!(!formatted.contains("PAYLOAD-SENTINEL"));
    }

    // -------------------------------------------------------------------
    // Fixtures (`Rig`, never `Harness` — `Harness` is a domain type here)
    // -------------------------------------------------------------------

    /// Hand-encode a length-prefixed frame, so a test can put bytes on the
    /// wire that this module's own writer would refuse.
    fn framed<M: Message>(msg: &M) -> Vec<u8> {
        let body = msg.encode_to_vec();
        let mut out = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
        out.extend_from_slice(&body);
        out
    }

    /// A frame whose declared length is a LIE about its body — the only way
    /// to test that the cap is refused on the claim.
    fn framed_claim(len: u32, body: &[u8]) -> Vec<u8> {
        let mut out = len.to_be_bytes().to_vec();
        out.extend_from_slice(body);
        out
    }

    fn open_frame() -> AgentOpenFrame {
        AgentOpenFrame {
            correlation_id: CORRELATION.into(),
            principal: Some(AttestedPrincipalProto {
                sandbox_id: SANDBOX.into(),
                recipe_content_hash: HASH.into(),
            }),
        }
    }

    fn request_frame(message: Vec<u8>) -> AgentFrame {
        AgentFrame {
            body: Some(agent_frame::Body::Request(AgentRequest { message })),
        }
    }

    /// What one stub session observed. The tests assert on this rather than
    /// on log scraping.
    #[derive(Default)]
    struct Observed {
        opens: Vec<AgentOpen>,
        requests: Vec<Vec<u8>>,
        /// One entry per `ended` call — so "exactly once" is countable, and
        /// "never for an unaccepted stream" is an empty vec.
        ended: Vec<(AgentStreamEnd, u64)>,
        /// Fingerprints the session reported, and what `served()` answered.
        keys: Vec<(String, Result<(), AgentKeySinkError>)>,
    }

    /// A stub handler whose open verdict and per-request outcomes are
    /// scripted. `outcomes` is drained front-to-back; an exhausted script
    /// answers `End`.
    struct StubHandler {
        accept: bool,
        refusal: String,
        outcomes: Arc<Mutex<std::collections::VecDeque<AgentOutcome>>>,
        /// Fingerprints the session reports before each outcome.
        report_key: Option<String>,
        observed: Arc<Mutex<Observed>>,
        retains: bool,
    }

    impl StubHandler {
        fn accepting(outcomes: Vec<AgentOutcome>) -> (Arc<Self>, Arc<Mutex<Observed>>) {
            let observed = Arc::new(Mutex::new(Observed::default()));
            (
                Arc::new(Self {
                    accept: true,
                    refusal: String::new(),
                    outcomes: Arc::new(Mutex::new(outcomes.into())),
                    report_key: None,
                    observed: observed.clone(),
                    retains: true,
                }),
                observed,
            )
        }

        fn refusing(reason: &str) -> (Arc<Self>, Arc<Mutex<Observed>>) {
            let observed = Arc::new(Mutex::new(Observed::default()));
            (
                Arc::new(Self {
                    accept: false,
                    refusal: reason.into(),
                    outcomes: Arc::new(Mutex::new(Default::default())),
                    report_key: None,
                    observed: observed.clone(),
                    retains: true,
                }),
                observed,
            )
        }
    }

    struct StubSession {
        outcomes: Arc<Mutex<std::collections::VecDeque<AgentOutcome>>>,
        report_key: Option<String>,
        observed: Arc<Mutex<Observed>>,
    }

    #[async_trait::async_trait]
    impl SshAgentHandler for StubHandler {
        async fn open(
            &self,
            _peer: MeshId,
            _set: AuthorizedSet,
            open: AgentOpen,
        ) -> AgentOpenVerdict {
            self.observed.lock().unwrap().opens.push(open);
            if self.accept {
                AgentOpenVerdict::Accepted(Box::new(StubSession {
                    outcomes: self.outcomes.clone(),
                    report_key: self.report_key.clone(),
                    observed: self.observed.clone(),
                }))
            } else {
                AgentOpenVerdict::Refused {
                    reason: self.refusal.clone(),
                }
            }
        }

        fn retains_key(
            &self,
            _peer: MeshId,
            _set: &AuthorizedSet,
            _key_fp: &str,
            _now: u64,
        ) -> bool {
            self.retains
        }
    }

    #[async_trait::async_trait]
    impl AgentSession for StubSession {
        async fn request(
            &mut self,
            _peer: MeshId,
            _set: AuthorizedSet,
            message: Zeroizing<Vec<u8>>,
            keys: &dyn AgentKeySink,
        ) -> AgentOutcome {
            self.observed
                .lock()
                .unwrap()
                .requests
                .push(message.to_vec());
            if let Some(fp) = &self.report_key {
                let answer = keys.served(fp).await;
                self.observed
                    .lock()
                    .unwrap()
                    .keys
                    .push((fp.clone(), answer));
                if answer.is_err() {
                    // The documented contract: never contact the upstream.
                    return AgentOutcome::End;
                }
            }
            self.outcomes
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(AgentOutcome::End)
        }

        async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
            self.observed.lock().unwrap().ended.push((end, requests));
        }
    }

    /// One serving stream over an in-memory duplex: the module's serve path
    /// on one end, hand-written bytes on the other.
    struct StreamRig {
        client: tokio::io::DuplexStream,
        task: tokio::task::JoinHandle<()>,
        /// Kept alive so `Event`s the serve path emits do not fail their
        /// send; drained by the tests that care.
        events: mpsc::Receiver<Event>,
        observed: Arc<Mutex<Observed>>,
        closing: CancellationToken,
    }

    impl StreamRig {
        fn start(handler: Arc<StubHandler>, observed: Arc<Mutex<Observed>>) -> Self {
            Self::start_with_slots(handler, observed, AGENT_PEER_STREAM_LIMIT)
        }

        fn start_with_slots(
            handler: Arc<StubHandler>,
            observed: Arc<Mutex<Observed>>,
            cap: u32,
        ) -> Self {
            let (client, server) = tokio::io::duplex(1 << 20);
            let (tx, events) = mpsc::channel(16);
            let slots = Arc::new(AgentPeerSlots::new(cap));
            let slot = slots.try_acquire().expect("a fresh rig has a free slot");
            let closing = CancellationToken::new();
            let token = closing.clone();
            let task = tokio::spawn(async move {
                serve_one_agent_stream(
                    AgentWire::new(Box::new(PlainMeshStream::new(server))),
                    [7u8; 32],
                    ConnKey {
                        peer: [7u8; 32],
                        id: 1,
                    },
                    handler,
                    Arc::new(RwLock::new(AuthorizedSet::default())),
                    tx,
                    slot,
                    token,
                )
                .await;
            });
            Self {
                client,
                task,
                events,
                observed,
                closing,
            }
        }

        async fn write(&mut self, bytes: &[u8]) {
            self.client.write_all(bytes).await.unwrap();
            self.client.flush().await.unwrap();
        }

        /// Read one frame of the expected type off the client end.
        async fn read<M: Message + Default>(&mut self) -> M {
            let mut header = [0u8; 4];
            self.client.read_exact(&mut header).await.unwrap();
            let len = u32::from_be_bytes(header) as usize;
            let mut body = vec![0u8; len];
            self.client.read_exact(&mut body).await.unwrap();
            M::decode(body.as_slice()).unwrap()
        }

        /// Read to EOF/error on the client end and report which it was.
        async fn read_end(&mut self) -> std::io::Result<usize> {
            let mut one = [0u8; 1];
            self.client.read(&mut one).await
        }

        async fn finish(self) -> Vec<(AgentStreamEnd, u64)> {
            drop(self.client);
            let _ = tokio::time::timeout(Duration::from_secs(5), self.task).await;
            let out = self.observed.lock().unwrap().ended.clone();
            drop(self.events);
            drop(self.closing);
            out
        }
    }

    // -------------------------------------------------------------------
    // P4-2 — the open frame's grammar
    // -------------------------------------------------------------------

    /// The open's field rules, table-driven. `decode_open` is the ONE place
    /// the mesh layer judges the open's grammar, so a handler never sees a
    /// malformed one — and `None` here is exactly the `malformed` refusal.
    #[test]
    fn the_open_frames_field_rules() {
        let cases: &[(&str, AgentOpenFrame, bool)] = &[
            ("a canonical id with a full slot", open_frame(), true),
            (
                "an absent slot is accepted — a host-side or unattributed request",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: None,
                },
                true,
            ),
            (
                "an empty hash is accepted — a raw create has no recipe",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: Some(AttestedPrincipalProto {
                        sandbox_id: SANDBOX.into(),
                        recipe_content_hash: String::new(),
                    }),
                },
                true,
            ),
            (
                // The empty decoded open lands here: a missing
                // `correlation_id` is a MISSING field, not a permitted one.
                "an empty decoded open has no correlation id",
                AgentOpenFrame::default(),
                false,
            ),
            (
                "an uppercase correlation id is not canonical",
                AgentOpenFrame {
                    correlation_id: CORRELATION.to_uppercase(),
                    principal: None,
                },
                false,
            ),
            (
                "a correlation id without hyphens is not canonical",
                AgentOpenFrame {
                    correlation_id: CORRELATION.replace('-', ""),
                    principal: None,
                },
                false,
            ),
            (
                "a non-canonical sandbox id refuses the whole open",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: Some(AttestedPrincipalProto {
                        sandbox_id: "not-a-uuid".into(),
                        recipe_content_hash: HASH.into(),
                    }),
                },
                false,
            ),
            (
                "a 63-hex hash is not 64",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: Some(AttestedPrincipalProto {
                        sandbox_id: SANDBOX.into(),
                        recipe_content_hash: HASH[..63].into(),
                    }),
                },
                false,
            ),
            (
                "an UPPERCASE hash is not lowercase hex",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: Some(AttestedPrincipalProto {
                        sandbox_id: SANDBOX.into(),
                        recipe_content_hash: HASH.to_uppercase(),
                    }),
                },
                false,
            ),
            (
                "a non-hex hash of the right length is still not hex",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: Some(AttestedPrincipalProto {
                        sandbox_id: SANDBOX.into(),
                        recipe_content_hash: "z".repeat(64),
                    }),
                },
                false,
            ),
        ];
        for (name, frame, ok) in cases {
            assert_eq!(
                decode_open(frame.clone()).is_some(),
                *ok,
                "{name}: decode_open disagreed"
            );
        }
    }

    /// Unknown FIELDS are ignored everywhere — an appended `/1` field must
    /// not need a wire break. Encoded by hand at an unused tag, because
    /// nothing in the tree can produce one yet.
    #[test]
    fn unknown_open_fields_are_ignored() {
        let mut bytes = open_frame().encode_to_vec();
        // Tag 9, wire type 2 (length-delimited), 3 bytes: a field this
        // version has never heard of.
        bytes.extend_from_slice(&[(9 << 3) | 2, 3, b'a', b'b', b'c']);
        let decoded = AgentOpenFrame::decode(bytes.as_slice()).expect("unknown fields decode");
        assert_eq!(decoded.correlation_id, CORRELATION);
        assert!(
            decode_open(decoded).is_some(),
            "an unknown field must not make an otherwise-valid open malformed"
        );
    }

    /// The same rule over the SERVING path, which the test above never
    /// reaches: it decodes with prost directly, so a frame reader that
    /// refused bytes outrunning the fields it knows left it green
    /// (future/0140). Here the open arrives on the wire with an unknown
    /// field, and the stream is ACCEPTED with the handler seeing the open.
    #[tokio::test]
    async fn an_open_with_an_unknown_field_is_accepted_over_the_serving_path() {
        let mut body = open_frame().encode_to_vec();
        body.extend_from_slice(&[(9 << 3) | 2, 3, b'a', b'b', b'c']);
        let (handler, observed) = StubHandler::accepting(vec![]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed_claim(u32::try_from(body.len()).unwrap(), &body))
            .await;
        let mut header = [0u8; 4];
        let answered = tokio::time::timeout(PATIENCE, rig.client.read_exact(&mut header))
            .await
            .expect("the open must be answered");
        assert!(
            answered.is_ok(),
            "an open carrying an unknown field must be ANSWERED, not reset as a \
             violation: {answered:?}"
        );
        let mut decision = vec![0u8; u32::from_be_bytes(header) as usize];
        rig.client.read_exact(&mut decision).await.unwrap();
        assert!(
            matches!(
                AgentDecision::decode(decision.as_slice()).unwrap().body,
                Some(agent_decision::Body::Accepted(_))
            ),
            "an unknown field must not make an otherwise-valid open malformed"
        );
        assert_eq!(
            rig.observed.lock().unwrap().opens.len(),
            1,
            "the handler judged the open"
        );
        let _ = rig.finish().await;
    }

    // -------------------------------------------------------------------
    // P4-3 — the caps, on the LENGTH CLAIM, before allocation
    // -------------------------------------------------------------------

    /// The open cap is refused on the header, and the body is never read.
    /// Proved by the bytes LEFT ON THE WIRE: the rig writes a lying header
    /// plus a marker, and the marker is still readable afterwards, so the
    /// reader cannot have consumed a body it never allocated.
    #[tokio::test]
    async fn an_over_cap_open_claim_is_refused_before_the_body() {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
        let marker = b"MARKER";
        client
            .write_all(&framed_claim(AGENT_OPEN_MAX_LEN + 1, marker))
            .await
            .unwrap();
        client.flush().await.unwrap();
        // The read is BOUNDED by the test, deliberately: "refused on the
        // length claim" means the reader never waits for a body it will not
        // accept, so a read that PARKS is the failure mode this pins. An
        // unbounded read would turn that into a hang instead of an
        // assertion.
        let err = tokio::time::timeout(
            Duration::from_secs(2),
            wire.read_frame::<AgentOpenFrame>(AGENT_OPEN_MAX_LEN),
        )
        .await
        .expect(
            "the over-cap claim must be refused on the HEADER — a read that parks here \
             means the cap is checked only after the body was read, which lets a peer \
             park the reader on bytes it never sends",
        )
        .expect_err("an over-cap claim must be refused");
        assert!(
            matches!(
                err,
                AgentFrameError::TooLarge { claimed, cap }
                    if claimed == AGENT_OPEN_MAX_LEN + 1 && cap == AGENT_OPEN_MAX_LEN
            ),
            "got {err:?}"
        );
        assert!(err.is_violation(), "an over-cap claim is a wire violation");
        assert_eq!(err.stream_end(), AgentStreamEnd::Framing);
        // The body was never read: the marker is still queued.
        let mut left = [0u8; 6];
        wire.stream.read_exact(&mut left).await.unwrap();
        assert_eq!(&left, marker, "the reader consumed a body it must not have");
    }

    /// A maximal legal post-decision frame round-trips, and one byte more
    /// ends the stream. The two halves together are the claim: a cap that
    /// refused the maximal frame too would pass a one-sided test.
    #[tokio::test]
    async fn the_frame_cap_admits_the_maximal_frame_and_refuses_one_more() {
        let (mut client, server) = tokio::io::duplex(1 << 20);
        let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));

        // The largest inner message the tenant relays, inside a real frame.
        let maximal = request_frame(vec![0xA5; AGENT_MAX_INNER_MESSAGE_LEN]);
        let encoded = framed(&maximal);
        assert!(
            encoded.len() - 4 <= AGENT_MAX_FRAME_LEN as usize,
            "a maximal request must fit the cap: {} vs {AGENT_MAX_FRAME_LEN}",
            encoded.len() - 4
        );
        client.write_all(&encoded).await.unwrap();
        client.flush().await.unwrap();
        let got: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
        assert_eq!(got, maximal);

        client
            .write_all(&framed_claim(AGENT_MAX_FRAME_LEN + 1, b""))
            .await
            .unwrap();
        client.flush().await.unwrap();
        // Bounded, like the open cap's test: an admitted claim PARKS on a body
        // that never comes, and this turns that into an assertion.
        let err = tokio::time::timeout(
            Duration::from_secs(2),
            wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN),
        )
        .await
        .expect(
            "one byte over the cap must be refused on the HEADER — a read that parks here \
             means the claim was admitted",
        )
        .expect_err("one byte over the cap must be refused");
        assert!(
            matches!(err, AgentFrameError::TooLarge { .. }),
            "got {err:?}"
        );
    }

    /// gortyn/4.6 review F-58: every frame cap ADMITS a frame of exactly its
    /// size — on the read side for both caps (the open's and the stream's),
    /// on the write side for the one the writer enforces. The maximal-frame
    /// test above sits below the cap, so a `>=` in place of `>` survived it.
    #[tokio::test]
    async fn every_frame_cap_admits_a_frame_of_exactly_its_size() {
        for cap in [AGENT_OPEN_MAX_LEN, AGENT_MAX_FRAME_LEN] {
            let mut bytes = framed_claim(cap, &vec![0u8; cap as usize]);
            bytes.extend_from_slice(&framed_claim(cap + 1, b""));
            let mut wire = prebuffered(bytes);
            assert_eq!(
                wire.read_frame_bytes(cap).await.unwrap(),
                cap as usize,
                "a claim of exactly {cap} is admitted"
            );
            assert!(
                matches!(
                    wire.read_frame_bytes(cap).await,
                    Err(AgentFrameError::TooLarge { .. })
                ),
                "and one byte more is not"
            );
        }

        // The writer: a request whose encoding is exactly the cap.
        let exact = (0..=AGENT_MAX_FRAME_LEN as usize)
            .rev()
            .map(|n| request_frame(vec![1u8; n]))
            .find(|frame| frame.encoded_len() == AGENT_MAX_FRAME_LEN as usize)
            .expect("some message length encodes to exactly the cap");
        let (mut far, near) = tokio::io::duplex(1 << 20);
        let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(near)));
        let reader = tokio::spawn(async move {
            let mut got = vec![0u8; 4 + AGENT_MAX_FRAME_LEN as usize];
            far.read_exact(&mut got).await.unwrap();
            got
        });
        wire.write_frame(&exact)
            .await
            .expect("a frame of exactly the cap is written");
        assert_eq!(reader.await.unwrap(), framed(&exact));
        let mut over = exact.clone();
        if let Some(agent_frame::Body::Request(req)) = &mut over.body {
            req.message.push(1);
        }
        assert!(matches!(
            wire.write_frame(&over).await,
            Err(AgentFrameError::TooLarge { .. })
        ));
    }

    /// The inner-message bounds, and that they are the TENANT's check rather
    /// than a relayed core verdict: an empty or over-cap `message` ends the
    /// stream `framing` with the session never seeing a request at all.
    #[tokio::test]
    async fn an_inner_message_out_of_bounds_ends_the_stream_before_the_core() {
        for message in [Vec::new(), vec![1u8; AGENT_MAX_INNER_MESSAGE_LEN + 1]] {
            let empty = message.is_empty();
            assert!(!inner_message_is_relayable(&message));
            let (handler, observed) = StubHandler::accepting(vec![]);
            let mut rig = StreamRig::start(handler, observed);
            rig.write(&framed(&open_frame())).await;
            let decision: AgentDecision = rig.read().await;
            assert!(matches!(
                decision.body,
                Some(agent_decision::Body::Accepted(_))
            ));
            rig.write(&framed(&request_frame(message))).await;
            let observed = rig.observed.clone();
            let ended = rig.finish().await;
            // `requests = 0`, deliberately: the counter increments only
            // AFTER the relayability check, so a frame the tenant refuses to
            // relay never became a request. Under decision 8 that means the
            // stream leaves NO permanent close row — the same answer every
            // other pure-framing fault gets, and the reason the terminal
            // table's `agent.connection_closed{framing}` row is what a close
            // row WOULD say rather than a promise that one is written.
            assert_eq!(
                ended,
                vec![(AgentStreamEnd::Framing, 0)],
                "empty={empty}: an out-of-bounds inner message ends the stream \
                 framing, and never counts as a request"
            );
            assert!(
                observed.lock().unwrap().requests.is_empty(),
                "empty={empty}: the session must never see an out-of-bounds message"
            );
        }
    }

    /// `AgentWire`'s reader is cancellation-safe, which is why this module
    /// does not use `coord::read_frame`: the serving loop races a frame read
    /// against the progress cadence and a pending request, so a lost race
    /// must resume rather than corrupt the stream.
    ///
    /// Written as a torn frame plus an aborted read: the header arrives, the
    /// read is cancelled, the body arrives, and the SAME wire then reads the
    /// whole frame.
    #[tokio::test]
    async fn the_frame_reader_resumes_after_a_cancelled_read() {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
        let frame = request_frame(b"hello agent".to_vec());
        let encoded = framed(&frame);
        // Only the header and one body byte.
        client.write_all(&encoded[..5]).await.unwrap();
        client.flush().await.unwrap();
        // Cancel a read that cannot complete. Several times, so a single
        // lucky poll cannot pass this.
        for _ in 0..3 {
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(20),
                    wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN)
                )
                .await
                .is_err(),
                "the read must not complete on a partial frame"
            );
        }
        client.write_all(&encoded[5..]).await.unwrap();
        client.flush().await.unwrap();
        let got: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
        assert_eq!(
            got, frame,
            "a resumed read must reassemble the frame byte-for-byte"
        );
    }

    // -------------------------------------------------------------------
    // P4-4 — the state machine
    // -------------------------------------------------------------------

    /// Each recognized arm arriving at the SERVER in an illegal direction
    /// ends the stream — three server-only arms, plus the second-request
    /// case below, are P4-4's four vectors.
    #[tokio::test]
    async fn a_server_only_arm_at_the_server_ends_the_stream() {
        let arms: Vec<(&str, agent_frame::Body)> = vec![
            (
                "reply",
                agent_frame::Body::Reply(AgentReply {
                    message: b"x".to_vec(),
                }),
            ),
            (
                "refused",
                agent_frame::Body::Refused(AgentRefused {
                    reason: "nope".into(),
                }),
            ),
            ("progress", agent_frame::Body::Progress(AgentProgress {})),
        ];
        for (name, body) in arms {
            let (handler, observed) = StubHandler::accepting(vec![]);
            let mut rig = StreamRig::start(handler, observed);
            rig.write(&framed(&open_frame())).await;
            let _: AgentDecision = rig.read().await;
            rig.write(&framed(&AgentFrame { body: Some(body) })).await;
            assert_eq!(
                rig.finish().await,
                vec![(AgentStreamEnd::Framing, 0)],
                "{name} at the server is an illegal direction"
            );
        }
    }

    /// An absent or unrecognized body after acceptance is IGNORED and resets
    /// no timer — with prost an unknown `oneof` arm decodes as absent, so
    /// making it fatal would foreclose every future frame type.
    ///
    /// The "resets no timer" half is the discriminating one, and it is what
    /// the paused clock buys: the stream sees two ignorable frames spanning
    /// more than a cadence interval, and the cadence still fires on its own
    /// schedule rather than being pushed out by them.
    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_body_is_ignored_and_resets_no_timer() {
        let (handler, observed) = StubHandler::accepting(vec![]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let _: AgentDecision = rig.read().await;

        // An unknown oneof arm, as a peer of a future version would send it:
        // tag 77, which decodes as an ABSENT body.
        let unknown = {
            let mut body = Vec::new();
            body.extend_from_slice(&[(77 << 3) | 2, 1, 0]);
            let mut out = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
            out.extend_from_slice(&body);
            out
        };
        assert!(
            AgentFrame::decode(&unknown[4..]).unwrap().body.is_none(),
            "the fixture must actually decode as an absent body"
        );

        rig.write(&unknown).await;
        tokio::time::sleep(PROGRESS_INTERVAL / 2).await;
        assert!(
            !rig.task.is_finished(),
            "an absent or unrecognized body after acceptance is IGNORED: the stream stays up"
        );
        rig.write(&unknown).await;
        // Past one interval from ACCEPTANCE: the cadence must have fired
        // once, from acceptance, not from the last ignored frame. The window
        // closes BEFORE a cadence re-armed by that frame would fire (one
        // interval after it), so that bug cannot tie with the deadline.
        let progress: AgentFrame = tokio::time::timeout(
            PROGRESS_INTERVAL - Duration::from_secs(1),
            rig.read(),
        )
        .await
        .expect("the cadence must fire one interval after ACCEPTANCE, not after an ignored frame");
        assert!(
            matches!(progress.body, Some(agent_frame::Body::Progress(_))),
            "the cadence must not be pushed out by ignored frames"
        );
        // The stream is still up and the session saw no request.
        assert!(rig.observed.lock().unwrap().requests.is_empty());
        let ended = rig.finish().await;
        assert_eq!(
            ended,
            vec![(AgentStreamEnd::Fin, 0)],
            "ignored frames must not end the stream"
        );
    }

    // -------------------------------------------------------------------
    // P4-5 — the first-frame timeout
    // -------------------------------------------------------------------

    /// A stream whose opener never sends the first frame ends — and ONLY
    /// that stream. No `ended` row, because it was never accepted.
    #[tokio::test(start_paused = true)]
    async fn a_silent_open_times_out_and_ends_only_that_stream() {
        let (handler, observed) = StubHandler::accepting(vec![]);
        let rig = StreamRig::start(handler, observed);
        // The TIMEOUT must end the task, before the client does anything:
        // `finish()` below FINs, which alone would end a stream with no
        // timeout at all (gortyn/4.6 review F-56).
        tokio::time::sleep(FIRST_FRAME_TIMEOUT - Duration::from_secs(1)).await;
        assert!(
            !rig.task.is_finished(),
            "not before the first-frame timeout"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(
            until_paused(|| rig.task.is_finished()).await,
            "the first-frame timeout ends the stream with the client still silent"
        );
        let ended = rig.finish().await;
        assert!(
            ended.is_empty(),
            "an unaccepted stream must not report through `ended`: {ended:?}"
        );
    }

    /// The next frame off a dialer-side duplex that is not progress, or
    /// `None` once the stream has ended.
    async fn next_non_progress(client: &mut tokio::io::DuplexStream) -> Option<AgentFrame> {
        loop {
            let mut header = [0u8; 4];
            client.read_exact(&mut header).await.ok()?;
            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut body).await.ok()?;
            let frame = AgentFrame::decode(body.as_slice()).unwrap();
            if !matches!(frame.body, Some(agent_frame::Body::Progress(_))) {
                return Some(frame);
            }
        }
    }

    /// A dialer that does not read its decision has its stream reset after
    /// [`FIRST_FRAME_TIMEOUT`], whatever the decision is. The connection goes on
    /// serving, the peer's slot is free again, and an accepted stream whose acceptance
    /// did not leave reports no end.
    #[tokio::test(start_paused = true)]
    async fn a_decision_that_nobody_reads_ends_its_stream_after_thirty_seconds() {
        let malformed = AgentOpenFrame::default();
        for (at, admit, cap, open) in [
            ("accepted", true, 1, open_frame()),
            ("refused", false, 1, open_frame()),
            ("malformed", true, 1, malformed),
            ("over the bound", true, 0, open_frame()),
        ] {
            let (handler, observed) = if admit {
                StubHandler::accepting(vec![])
            } else {
                StubHandler::refusing("a-test")
            };
            let (streams, incoming) = mpsc::unbounded_channel();
            let conn = Arc::new(QueuedConn {
                incoming: tokio::sync::Mutex::new(incoming),
            });
            let slots = Arc::new(AgentPeerSlots::new(cap));
            let (tx, _events) = mpsc::channel(16);
            let serve = tokio::spawn(serve_ssh_agent_conn(
                conn,
                handler,
                Arc::new(RwLock::new(AuthorizedSet::default())),
                ConnKey {
                    peer: [7u8; 32],
                    id: 1,
                },
                slots.clone(),
                tx,
                CancellationToken::new(),
            ));
            // The serving side reads the open as it comes, and no decision fits.
            let (mut theirs, ours) = tokio::io::duplex(4);
            let ours = PlainMeshStream::new(ours);
            let reset = ours.reset_observer();
            streams.send(Box::new(ours)).unwrap();
            theirs.write_all(&framed(&open)).await.unwrap();

            let moment = Duration::from_millis(1);
            tokio::time::sleep(FIRST_FRAME_TIMEOUT - moment).await;
            assert!(!reset.load(Ordering::SeqCst), "{at}: too soon");
            assert_eq!(slots.held(), cap, "{at}: served, or over the bound");
            tokio::time::sleep(moment * 2).await;
            assert!(reset.load(Ordering::SeqCst), "{at}");
            assert_eq!(slots.held(), 0, "{at}: the slot is free");
            assert!(!serve.is_finished(), "{at}: the connection stands");
            assert!(observed.lock().unwrap().ended.is_empty(), "{at}");
            serve.abort();
        }
    }

    /// Hand a fresh stream to a [`QueuedConn`]'s accept loop, write `open`,
    /// and read the decision back.
    async fn queue_stream(
        incoming: &mpsc::UnboundedSender<Box<dyn MeshStream>>,
        open: &AgentOpenFrame,
    ) -> (tokio::io::DuplexStream, AgentDecision) {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        incoming
            .send(Box::new(PlainMeshStream::new(server)))
            .unwrap();
        client.write_all(&framed(open)).await.unwrap();
        client.flush().await.unwrap();
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();
        (client, AgentDecision::decode(body.as_slice()).unwrap())
    }

    /// P4-5's "THAT stream only", at the SERVER (future/0140): the test above
    /// runs one stream, so nothing in it could see a timeout that ended more.
    /// Here an ACCEPTED stream shares the connection — the real accept loop —
    /// with one whose opener stays silent, and it must still be served after
    /// the silent one's first-frame timeout ends it.
    #[tokio::test(start_paused = true)]
    async fn a_first_frame_timeout_leaves_the_connections_other_streams_up() {
        let (handler, observed) =
            StubHandler::accepting(vec![AgentOutcome::Reply(b"sig".to_vec().into())]);
        let (streams, incoming) = mpsc::unbounded_channel();
        let conn = Arc::new(QueuedConn {
            incoming: tokio::sync::Mutex::new(incoming),
        });
        let (tx, _events) = mpsc::channel(16);
        let serve = tokio::spawn(serve_ssh_agent_conn(
            conn,
            handler,
            Arc::new(RwLock::new(AuthorizedSet::default())),
            ConnKey {
                peer: [7u8; 32],
                id: 1,
            },
            Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT)),
            tx,
            CancellationToken::new(),
        ));
        let (mut live, decision) = queue_stream(&streams, &open_frame()).await;
        assert!(matches!(
            decision.body,
            Some(agent_decision::Body::Accepted(_))
        ));
        let (mut silent, server) = tokio::io::duplex(1 << 16);
        streams
            .send(Box::new(PlainMeshStream::new(server)))
            .unwrap();
        tokio::time::sleep(FIRST_FRAME_TIMEOUT + Duration::from_secs(1)).await;
        let mut rest = Vec::new();
        tokio::time::timeout(Duration::from_secs(1), silent.read_to_end(&mut rest))
            .await
            .expect("the silent stream ended at its first-frame timeout")
            .unwrap();

        live.write_all(&framed(&request_frame(b"sign".to_vec())))
            .await
            .unwrap_or_else(|e| {
                panic!(
                    "a first-frame timeout ends THAT stream only: the connection's \
                     accepted stream is gone ({e})"
                )
            });
        live.flush().await.unwrap();
        let reply = tokio::time::timeout(PATIENCE, next_non_progress(&mut live))
            .await
            .expect("the live stream answers");
        assert_eq!(
            reply,
            Some(reply_frame(b"sig".to_vec())),
            "a first-frame timeout ends THAT stream only: the connection's accepted \
             stream must still be served"
        );
        assert!(
            observed.lock().unwrap().ended.is_empty(),
            "the live stream has not ended"
        );
        drop(live);
        drop(streams);
        let _ = tokio::time::timeout(PATIENCE, serve).await;
    }

    // -------------------------------------------------------------------
    // P4-6 — the terminal table
    // -------------------------------------------------------------------

    /// noq may return a buffered FIN even after the carrying connection has
    /// closed: `RecvStream::poll_read_generic` consults stream data/FIN before
    /// `conn.error`. The seat's token must therefore win against EOF and a
    /// partial frame, as well as against an I/O error.
    ///
    /// Cancel immediately before returning the scripted EOF to force the read
    /// arm to notice first, without relying on select's random polling order.
    /// The held turn keeps this stream queued after its first valid request;
    /// it has a close row to write but has contacted no handler or upstream.
    #[tokio::test]
    async fn the_seats_close_wins_a_buffered_fin_or_partial_frame() {
        struct ClosingReader {
            bytes: std::io::Cursor<Vec<u8>>,
            closing: Option<CancellationToken>,
        }

        impl tokio::io::AsyncRead for ClosingReader {
            fn poll_read(
                mut self: std::pin::Pin<&mut Self>,
                cx: &mut std::task::Context<'_>,
                buf: &mut tokio::io::ReadBuf<'_>,
            ) -> std::task::Poll<std::io::Result<()>> {
                let before = buf.filled().len();
                let polled = std::pin::Pin::new(&mut self.bytes).poll_read(cx, buf);
                if matches!(polled, std::task::Poll::Ready(Ok(())))
                    && buf.filled().len() == before
                    && let Some(closing) = self.closing.take()
                {
                    closing.cancel();
                }
                polled
            }
        }

        for partial in [false, true] {
            for seat_closes in [false, true] {
                let closing = CancellationToken::new();
                let mut bytes = framed(&request_frame(vec![11]));
                if partial {
                    bytes.extend_from_slice(&[0, 0]);
                }
                let reader = ClosingReader {
                    bytes: std::io::Cursor::new(bytes),
                    closing: seat_closes.then(|| closing.clone()),
                };
                let stream = tokio::io::join(reader, tokio::io::sink());
                let wire = AgentWire::new(Box::new(PlainMeshStream::new(stream)));
                let (handler, observed) = StubHandler::accepting(vec![]);
                let set = AuthorizedSet::default();
                let AgentOpenVerdict::Accepted(session) = handler
                    .open([7u8; 32], set.clone(), decode_open(open_frame()).unwrap())
                    .await
                else {
                    panic!("the fixture accepts the stream");
                };
                let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
                let slot = gates.try_acquire().unwrap();
                let held = gates.turn().await.unwrap();
                let authorized = Arc::new(RwLock::new(set));
                let (tx, _events) = mpsc::channel(1);
                let end = serve_accepted(
                    wire,
                    [7u8; 32],
                    ConnKey {
                        peer: [7u8; 32],
                        id: 1,
                    },
                    &authorized,
                    &tx,
                    session,
                    slot,
                    &closing,
                )
                .await;
                drop(held);
                let expected = if seat_closes {
                    AgentStreamEnd::MeshClosed
                } else if partial {
                    AgentStreamEnd::Framing
                } else {
                    AgentStreamEnd::Fin
                };
                assert_eq!(
                    end, expected,
                    "partial={partial}, seat_closes={seat_closes}"
                );
                let observed = observed.lock().unwrap();
                assert_eq!(observed.ended, vec![(expected, 1)]);
                assert!(observed.requests.is_empty(), "the request stayed queued");
            }
        }
    }

    /// gortyn/4.6 review F-26 (the mesh half): a finished stream's QUIC
    /// stream is released BEFORE `ended` — which appends the close row — is
    /// awaited, so the dialer sees the end promptly; its per-peer SLOT is
    /// held until `ended` returns, because the slot is the one bound on how
    /// many of a peer's streams can sit in that append. The session's
    /// `ended` parks until the test releases it.
    #[tokio::test]
    async fn a_finished_stream_releases_its_wire_before_ended_and_its_slot_after() {
        struct ParkedEnd {
            entered: Arc<tokio::sync::Notify>,
            release: Arc<tokio::sync::Notify>,
        }
        #[async_trait::async_trait]
        impl AgentSession for ParkedEnd {
            async fn request(
                &mut self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _message: Zeroizing<Vec<u8>>,
                _keys: &dyn AgentKeySink,
            ) -> AgentOutcome {
                AgentOutcome::End
            }
            async fn ended(self: Box<Self>, _end: AgentStreamEnd, _requests: u64) {
                self.entered.notify_one();
                self.release.notified().await;
            }
        }
        struct H {
            entered: Arc<tokio::sync::Notify>,
            release: Arc<tokio::sync::Notify>,
        }
        #[async_trait::async_trait]
        impl SshAgentHandler for H {
            async fn open(&self, _p: MeshId, _s: AuthorizedSet, _o: AgentOpen) -> AgentOpenVerdict {
                AgentOpenVerdict::Accepted(Box::new(ParkedEnd {
                    entered: self.entered.clone(),
                    release: self.release.clone(),
                }))
            }
            fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
                true
            }
        }
        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let (tx, _events) = mpsc::channel(16);
        let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let slot = slots.try_acquire().unwrap();
        let task = tokio::spawn(serve_one_agent_stream(
            AgentWire::new(Box::new(PlainMeshStream::new(server))),
            [6u8; 32],
            ConnKey {
                peer: [6u8; 32],
                id: 1,
            },
            Arc::new(H {
                entered: entered.clone(),
                release: release.clone(),
            }),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            tx,
            slot,
            CancellationToken::new(),
        ));
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();
        // A request the session ends the stream on.
        client
            .write_all(&framed(&request_frame(b"sign".to_vec())))
            .await
            .unwrap();
        client.flush().await.unwrap();
        tokio::time::timeout(PATIENCE, entered.notified())
            .await
            .expect("the session reaches `ended`");

        let mut rest = Vec::new();
        tokio::time::timeout(PATIENCE, client.read_to_end(&mut rest))
            .await
            .expect("the dialer sees the stream end while `ended` is still parked")
            .unwrap();
        assert_eq!(
            slots.held(),
            1,
            "the slot stays held while `ended` is parked: it bounds the parked population"
        );
        assert!(!task.is_finished(), "`ended` is genuinely still parked");

        release.notify_one();
        tokio::time::timeout(PATIENCE, task)
            .await
            .expect("the stream task ends once `ended` returns")
            .unwrap();
        assert_eq!(slots.held(), 0, "and it is released once `ended` returns");
    }

    /// An open-time refusal: the decision frame carries the handler's reason
    /// VERBATIM, the stream ends, and NO close row is written — an
    /// unaccepted stream's refusal row is its whole record.
    #[tokio::test]
    async fn an_open_refusal_writes_the_reason_and_no_close_row() {
        let (handler, observed) = StubHandler::refusing("no_matching_grant");
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let decision: AgentDecision = rig.read().await;
        match decision.body {
            Some(agent_decision::Body::Refused(r)) => {
                assert_eq!(r.reason, "no_matching_grant", "reasons cross verbatim");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(
            rig.finish().await.is_empty(),
            "an unaccepted stream writes no close row"
        );
    }

    /// A malformed open refuses `malformed` — the mesh layer's own grammar
    /// verdict, with the handler NEVER consulted.
    #[tokio::test]
    async fn a_malformed_open_refuses_without_consulting_the_handler() {
        let (handler, observed) = StubHandler::accepting(vec![]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&AgentOpenFrame {
            correlation_id: "not-a-uuid".into(),
            principal: None,
        }))
        .await;
        let decision: AgentDecision = rig.read().await;
        assert!(matches!(
            decision.body,
            Some(agent_decision::Body::Refused(AgentRefused { ref reason }))
                if reason == "malformed"
        ));
        assert!(
            rig.observed.lock().unwrap().opens.is_empty(),
            "the handler must never see a malformed open"
        );
        assert!(rig.finish().await.is_empty());
    }

    /// A refused REQUEST leaves the stream up: teardown authority is the
    /// sweep's, and a refusal a peer can provoke must not let it drop its
    /// own live streams. A second request on the same stream is then served.
    #[tokio::test]
    async fn a_refused_request_leaves_the_stream_up() {
        let (handler, observed) = StubHandler::accepting(vec![
            AgentOutcome::Refused {
                reason: "key_not_covered".into(),
            },
            AgentOutcome::Reply(b"signature".to_vec().into()),
        ]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let _: AgentDecision = rig.read().await;

        rig.write(&framed(&request_frame(b"sign me".to_vec())))
            .await;
        let frame: AgentFrame = rig.read().await;
        assert!(matches!(
            frame.body,
            Some(agent_frame::Body::Refused(AgentRefused { ref reason }))
                if reason == "key_not_covered"
        ));

        // Still up: the next request is served.
        rig.write(&framed(&request_frame(b"sign me too".to_vec())))
            .await;
        let frame: AgentFrame = rig.read().await;
        assert!(matches!(
            frame.body,
            Some(agent_frame::Body::Reply(AgentReply { ref message }))
                if message == b"signature"
        ));
        assert_eq!(rig.finish().await, vec![(AgentStreamEnd::Fin, 2)]);
    }

    /// `RefusedThenEnd`: the refusal is written, THEN the stream ends —
    /// the local driver's refuse-then-close, and the answer to a requester
    /// no record names any longer. `Local`, because the handler already
    /// knows why.
    #[tokio::test]
    async fn refused_then_end_writes_the_refusal_and_then_ends() {
        let (handler, observed) = StubHandler::accepting(vec![AgentOutcome::RefusedThenEnd {
            reason: "no_matching_grant".into(),
        }]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let _: AgentDecision = rig.read().await;
        rig.write(&framed(&request_frame(b"sign".to_vec()))).await;
        let frame: AgentFrame = rig.read().await;
        assert!(
            matches!(
                frame.body,
                Some(agent_frame::Body::Refused(AgentRefused { ref reason }))
                    if reason == "no_matching_grant"
            ),
            "the refusal must be written BEFORE the stream ends"
        );
        assert_eq!(
            rig.finish().await,
            vec![(AgentStreamEnd::Local, 1)],
            "the handler's own ending is `local`"
        );
    }

    /// `End`: the stream ends with no frame at all — the core's framing
    /// `Err` on the re-framed bytes, or a gone supervisor.
    #[tokio::test]
    async fn end_ends_the_stream_with_no_frame() {
        let (handler, observed) = StubHandler::accepting(vec![AgentOutcome::End]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let _: AgentDecision = rig.read().await;
        rig.write(&framed(&request_frame(b"sign".to_vec()))).await;
        // The next thing on the wire is the ending, not a frame.
        let n = rig.read_end().await.unwrap_or(0);
        assert_eq!(n, 0, "`End` writes no frame");
        assert_eq!(rig.finish().await, vec![(AgentStreamEnd::Local, 1)]);
    }

    /// A clean dialer FIN with nothing pending is a CLEAN end, and it is
    /// reported as such — the row the terminal table calls `eof`.
    #[tokio::test]
    async fn a_dialer_fin_with_nothing_pending_is_a_clean_end() {
        let (handler, observed) = StubHandler::accepting(vec![]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let _: AgentDecision = rig.read().await;
        assert_eq!(
            rig.finish().await,
            vec![(AgentStreamEnd::Fin, 0)],
            "a FIN on a frame boundary is `fin`, never `framing`"
        );
    }

    /// A FIN inside a PARTIAL outer frame is a framing fault, and it takes
    /// precedence over the clean-FIN row. The discriminating pair: the same
    /// rig, one byte short, reports `framing` where the test above reports
    /// `fin`.
    #[tokio::test]
    async fn a_fin_inside_a_partial_frame_is_framing_not_eof() {
        let (handler, observed) = StubHandler::accepting(vec![]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let _: AgentDecision = rig.read().await;
        let torn = framed(&request_frame(b"sign".to_vec()));
        rig.write(&torn[..torn.len() - 1]).await;
        assert_eq!(
            rig.finish().await,
            vec![(AgentStreamEnd::Framing, 0)],
            "a FIN mid-frame is a framing fault, not a clean end"
        );
    }

    /// A FIN while a request is PENDING cancels it: no reply is written, and
    /// the close row still lands with the request counted.
    #[tokio::test]
    async fn a_fin_while_a_request_is_pending_cancels_it() {
        // A session that never answers: the request stays pending.
        struct Parked {
            observed: Arc<Mutex<Observed>>,
        }
        #[async_trait::async_trait]
        impl AgentSession for Parked {
            async fn request(
                &mut self,
                _peer: MeshId,
                _set: AuthorizedSet,
                message: Zeroizing<Vec<u8>>,
                _keys: &dyn AgentKeySink,
            ) -> AgentOutcome {
                self.observed
                    .lock()
                    .unwrap()
                    .requests
                    .push(message.to_vec());
                std::future::pending().await
            }
            async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
                self.observed.lock().unwrap().ended.push((end, requests));
            }
        }
        struct ParkedHandler {
            observed: Arc<Mutex<Observed>>,
        }
        #[async_trait::async_trait]
        impl SshAgentHandler for ParkedHandler {
            async fn open(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _open: AgentOpen,
            ) -> AgentOpenVerdict {
                AgentOpenVerdict::Accepted(Box::new(Parked {
                    observed: self.observed.clone(),
                }))
            }
            fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
                true
            }
        }

        let observed = Arc::new(Mutex::new(Observed::default()));
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let (tx, _events) = mpsc::channel(16);
        let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let slot = slots.try_acquire().unwrap();
        let obs = observed.clone();
        let task = tokio::spawn(async move {
            serve_one_agent_stream(
                AgentWire::new(Box::new(PlainMeshStream::new(server))),
                [9u8; 32],
                ConnKey {
                    peer: [9u8; 32],
                    id: 1,
                },
                Arc::new(ParkedHandler { observed: obs }),
                Arc::new(RwLock::new(AuthorizedSet::default())),
                tx,
                slot,
                CancellationToken::new(),
            )
            .await;
        });
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        // Drain the acceptance.
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();

        client
            .write_all(&framed(&request_frame(b"sign".to_vec())))
            .await
            .unwrap();
        client.flush().await.unwrap();
        // Wait for the session to have the request in hand, then FIN.
        for _ in 0..200 {
            if !observed.lock().unwrap().requests.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(observed.lock().unwrap().requests.len(), 1);
        drop(client);
        let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
        assert_eq!(
            observed.lock().unwrap().ended.clone(),
            vec![(AgentStreamEnd::Fin, 1)],
            "a FIN mid-request cancels it, and the close row still lands"
        );
        // Slot returned on the cancellation path.
        assert_eq!(slots.held(), 0, "the slot must come back on every path");
    }

    /// Accepts an open iff it carries the attestation slot; its sessions
    /// refuse a request whose message is `refuse` and answer `sig` to any
    /// other, recording every `ended`.
    struct GateBySlot {
        ended: Arc<Mutex<Vec<(AgentStreamEnd, u64)>>>,
    }

    struct AnswerOrRefuse {
        ended: Arc<Mutex<Vec<(AgentStreamEnd, u64)>>>,
    }

    #[async_trait::async_trait]
    impl SshAgentHandler for GateBySlot {
        async fn open(&self, _p: MeshId, _s: AuthorizedSet, open: AgentOpen) -> AgentOpenVerdict {
            if open.principal.is_none() {
                return AgentOpenVerdict::Refused {
                    reason: "no_matching_grant".into(),
                };
            }
            AgentOpenVerdict::Accepted(Box::new(AnswerOrRefuse {
                ended: self.ended.clone(),
            }))
        }
        fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
            true
        }
    }

    #[async_trait::async_trait]
    impl AgentSession for AnswerOrRefuse {
        async fn request(
            &mut self,
            _peer: MeshId,
            _set: AuthorizedSet,
            message: Zeroizing<Vec<u8>>,
            _keys: &dyn AgentKeySink,
        ) -> AgentOutcome {
            if message.as_slice() == b"refuse" {
                AgentOutcome::Refused {
                    reason: "key_not_covered".into(),
                }
            } else {
                AgentOutcome::Reply(b"sig".to_vec().into())
            }
        }
        async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
            self.ended.lock().unwrap().push((end, requests));
        }
    }

    /// P4-6, "the connection stands, and a peer cannot drop its own live
    /// streams by opening one it knows will refuse" (future/0140): every
    /// refusal test above runs ONE stream, so a refusal that tore down the
    /// whole connection was invisible to them. Here stream A is accepted on a
    /// connection served by the real accept loop; B is refused by the handler
    /// at open, C is refused `malformed` by the mesh layer at open, and one of
    /// A's own requests is refused — and after EACH, A still answers.
    #[tokio::test]
    async fn a_refusal_ends_at_most_its_stream_and_the_connection_stands() {
        let ended = Arc::new(Mutex::new(Vec::new()));
        let (streams, incoming) = mpsc::unbounded_channel();
        let conn = Arc::new(QueuedConn {
            incoming: tokio::sync::Mutex::new(incoming),
        });
        let (tx, _events) = mpsc::channel(16);
        let serve = tokio::spawn(serve_ssh_agent_conn(
            conn,
            Arc::new(GateBySlot {
                ended: ended.clone(),
            }),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            ConnKey {
                peer: [7u8; 32],
                id: 1,
            },
            Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT)),
            tx,
            CancellationToken::new(),
        ));
        async fn a_still_answers(a: &mut tokio::io::DuplexStream, after: &str) {
            a.write_all(&framed(&request_frame(b"sign".to_vec())))
                .await
                .unwrap_or_else(|e| panic!("after {after}: A's stream is gone ({e})"));
            a.flush().await.unwrap();
            let reply = tokio::time::timeout(PATIENCE, next_non_progress(a))
                .await
                .unwrap_or_else(|_| panic!("after {after}: A must answer"));
            assert_eq!(
                reply,
                Some(reply_frame(b"sig".to_vec())),
                "after {after}: a refusal ends at most ITS stream — the connection's \
                 accepted stream A must still be served"
            );
        }

        let (mut a, decision) = queue_stream(&streams, &open_frame()).await;
        assert!(matches!(
            decision.body,
            Some(agent_decision::Body::Accepted(_))
        ));

        let unattributed = AgentOpenFrame {
            correlation_id: CORRELATION.into(),
            principal: None,
        };
        let (_b, decision) = queue_stream(&streams, &unattributed).await;
        assert!(
            matches!(
                decision.body,
                Some(agent_decision::Body::Refused(AgentRefused { ref reason }))
                    if reason == "no_matching_grant"
            ),
            "the fixture refuses B at open: {decision:?}"
        );
        a_still_answers(&mut a, "B's open was refused by the handler").await;

        let mut malformed = open_frame();
        malformed.correlation_id = "not-a-uuid".into();
        let (_c, decision) = queue_stream(&streams, &malformed).await;
        assert!(
            matches!(
                decision.body,
                Some(agent_decision::Body::Refused(AgentRefused { ref reason }))
                    if reason == "malformed"
            ),
            "the mesh layer refuses C at open: {decision:?}"
        );
        a_still_answers(&mut a, "C's open was refused malformed").await;

        a.write_all(&framed(&request_frame(b"refuse".to_vec())))
            .await
            .unwrap();
        a.flush().await.unwrap();
        let refused = tokio::time::timeout(PATIENCE, next_non_progress(&mut a))
            .await
            .expect("A answers its refused request");
        assert!(
            matches!(
                refused,
                Some(AgentFrame {
                    body: Some(agent_frame::Body::Refused(AgentRefused { ref reason }))
                }) if reason == "key_not_covered"
            ),
            "the fixture refuses A's request: {refused:?}"
        );
        a_still_answers(&mut a, "A's own request was refused").await;

        assert!(
            ended.lock().unwrap().is_empty(),
            "no accepted stream has ended: {:?}",
            ended.lock().unwrap()
        );
        drop(a);
        assert!(
            until(|| ended.lock().unwrap().clone() == vec![(AgentStreamEnd::Fin, 4)]).await,
            "A ends once, at its own FIN, having carried four requests: {:?}",
            ended.lock().unwrap()
        );
        drop(streams);
        let _ = tokio::time::timeout(PATIENCE, serve).await;
    }

    /// P4-6, "`ended` ... never for an unaccepted one" (future/0140). Every
    /// other unaccepted path has no session to report through; this one does:
    /// the handler ACCEPTED, but the acceptance frame could not be written,
    /// so the stream was never accepted as far as either seat's record goes.
    #[tokio::test]
    async fn an_acceptance_that_cannot_be_written_never_reports_ended() {
        struct BrokenPipe;
        impl tokio::io::AsyncWrite for BrokenPipe {
            fn poll_write(
                self: std::pin::Pin<&mut Self>,
                _cx: &mut std::task::Context<'_>,
                _buf: &[u8],
            ) -> std::task::Poll<std::io::Result<usize>> {
                std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()))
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
        let stream = tokio::io::join(std::io::Cursor::new(framed(&open_frame())), BrokenPipe);
        let (handler, observed) = StubHandler::accepting(vec![]);
        let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let slot = slots.try_acquire().unwrap();
        let (tx, _events) = mpsc::channel(16);
        tokio::time::timeout(
            PATIENCE,
            serve_one_agent_stream(
                AgentWire::new(Box::new(PlainMeshStream::new(stream))),
                [8u8; 32],
                ConnKey {
                    peer: [8u8; 32],
                    id: 1,
                },
                handler,
                Arc::new(RwLock::new(AuthorizedSet::default())),
                tx,
                slot,
                CancellationToken::new(),
            ),
        )
        .await
        .expect("an unwritable acceptance ends the stream");
        let obs = observed.lock().unwrap();
        assert_eq!(
            obs.opens.len(),
            1,
            "the handler accepted: the fixture reaches the one unaccepted path that holds a session"
        );
        assert!(
            obs.ended.is_empty(),
            "an acceptance that was never written leaves the stream unaccepted, so \
             `ended` must not be called: {:?}",
            obs.ended
        );
        assert_eq!(slots.held(), 0, "the slot comes back");
    }

    /// A session that parks in `request` until released, and reports what it
    /// saw. The instrument behind every turn test below: "B's `request` has
    /// not been called" is only observable if A can be held.
    struct Parked {
        observed: Arc<Mutex<Observed>>,
        release: Arc<tokio::sync::Notify>,
    }

    #[async_trait::async_trait]
    impl AgentSession for Parked {
        async fn request(
            &mut self,
            _peer: MeshId,
            _set: AuthorizedSet,
            message: Zeroizing<Vec<u8>>,
            _keys: &dyn AgentKeySink,
        ) -> AgentOutcome {
            self.observed
                .lock()
                .unwrap()
                .requests
                .push(message.to_vec());
            self.release.notified().await;
            AgentOutcome::Reply(b"sig".to_vec().into())
        }
        async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
            self.observed.lock().unwrap().ended.push((end, requests));
        }
    }

    struct ParkingHandler {
        observed: Arc<Mutex<Observed>>,
        release: Arc<tokio::sync::Notify>,
    }

    #[async_trait::async_trait]
    impl SshAgentHandler for ParkingHandler {
        async fn open(&self, _p: MeshId, _s: AuthorizedSet, _o: AgentOpen) -> AgentOpenVerdict {
            AgentOpenVerdict::Accepted(Box::new(Parked {
                observed: self.observed.clone(),
                release: self.release.clone(),
            }))
        }
        fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
            true
        }
    }

    /// Spawn one serving stream on `gates`, drive its open, and hand back the
    /// client end and the task.
    async fn parked_stream(
        gates: &Arc<AgentPeerSlots>,
        handler: Arc<ParkingHandler>,
        id: u64,
    ) -> (
        tokio::io::DuplexStream,
        tokio::task::JoinHandle<()>,
        mpsc::Receiver<Event>,
    ) {
        let (client, task, events, _reset) = parked_stream_observed(gates, handler, id).await;
        (client, task, events)
    }

    /// [`parked_stream`], plus the serving side's reset observer.
    async fn parked_stream_observed(
        gates: &Arc<AgentPeerSlots>,
        handler: Arc<ParkingHandler>,
        id: u64,
    ) -> (
        tokio::io::DuplexStream,
        tokio::task::JoinHandle<()>,
        mpsc::Receiver<Event>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let wrapped = PlainMeshStream::new(server);
        let reset = wrapped.reset_observer();
        // The receiver is handed BACK rather than dropped: these streams emit
        // no events, but a dropped receiver would make any future send fail
        // and end the stream for a reason the test did not intend.
        let (tx, events) = mpsc::channel(16);
        let slot = gates.try_acquire().expect("a free stream slot");
        let task = tokio::spawn(async move {
            serve_one_agent_stream(
                AgentWire::new(Box::new(wrapped)),
                [3u8; 32],
                ConnKey {
                    peer: [3u8; 32],
                    id,
                },
                handler,
                Arc::new(RwLock::new(AuthorizedSet::default())),
                tx,
                slot,
                CancellationToken::new(),
            )
            .await;
        });
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();
        (client, task, events, reset)
    }

    /// gortyn/4.6 review F-55/F-96, round 2 — the negative controls for the
    /// table below, in the same two states (`while_pending`): a clean FIN
    /// ends the stream `eof` with NO reset, and an absent/unknown body is
    /// IGNORED — no reset, and the request stays pending (it is still
    /// answered once the handler, or the turn, is released).
    #[tokio::test]
    async fn a_clean_fin_and_an_unknown_body_pass_while_queued_and_while_pending() {
        for queued in [false, true] {
            for fin in [true, false] {
                let state = if queued { "queued" } else { "pending" };
                let row = if fin {
                    "a clean FIN"
                } else {
                    "an unknown body"
                };
                let observed = Arc::new(Mutex::new(Observed::default()));
                let release = Arc::new(tokio::sync::Notify::new());
                let handler = Arc::new(ParkingHandler {
                    observed: observed.clone(),
                    release: release.clone(),
                });
                let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
                let (mut a, task_a, _events_a, reset_a) =
                    parked_stream_observed(&gates, handler.clone(), 1).await;
                a.write_all(&framed(&request_frame(b"A".to_vec())))
                    .await
                    .unwrap();
                a.flush().await.unwrap();
                assert!(until(|| !observed.lock().unwrap().requests.is_empty()).await);
                let (mut target, task, _events, reset, _a) = if queued {
                    let (mut b, task_b, events_b, reset_b) =
                        parked_stream_observed(&gates, handler.clone(), 2).await;
                    b.write_all(&framed(&request_frame(b"B".to_vec())))
                        .await
                        .unwrap();
                    b.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    (b, task_b, events_b, reset_b, Some((a, task_a, reset_a)))
                } else {
                    (a, task_a, _events_a, reset_a, None)
                };

                if fin {
                    target.shutdown().await.unwrap();
                    tokio::time::timeout(Duration::from_secs(5), task)
                        .await
                        .unwrap_or_else(|_| panic!("{state}, {row}: the stream must end"))
                        .unwrap();
                    assert!(
                        !reset.load(std::sync::atomic::Ordering::SeqCst),
                        "{state}, {row}: a clean end must not reset"
                    );
                    let ended = observed.lock().unwrap().ended.clone();
                    assert!(
                        ended.contains(&(AgentStreamEnd::Fin, 1)),
                        "{state}, {row}: ends `eof`, got {ended:?}"
                    );
                } else {
                    target.write_all(&unknown_frame()).await.unwrap();
                    target.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    assert!(!task.is_finished(), "{state}, {row}: the stream stays up");
                    assert!(
                        !reset.load(std::sync::atomic::Ordering::SeqCst),
                        "{state}, {row}: an ignored body must not reset"
                    );
                    // Still pending: released, the request is answered (or,
                    // queued, reaches the handler).
                    release.notify_waiters();
                    if queued {
                        assert!(
                            until(|| observed.lock().unwrap().requests.len() == 2).await,
                            "{state}, {row}: the queued request must still be queued"
                        );
                    } else {
                        let reply = loop {
                            let mut header = [0u8; 4];
                            target.read_exact(&mut header).await.unwrap();
                            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
                            target.read_exact(&mut body).await.unwrap();
                            let frame = AgentFrame::decode(body.as_slice()).unwrap();
                            if !matches!(frame.body, Some(agent_frame::Body::Progress(_))) {
                                break frame;
                            }
                        };
                        assert_eq!(
                            reply,
                            reply_frame(b"sig".to_vec()),
                            "{state}, {row}: the pending request must still be answered"
                        );
                    }
                    task.abort();
                }
                release.notify_waiters();
            }
        }
    }

    /// gortyn/4.6 review F-55: P4-6's violation rows, in the two states
    /// `every_violation_row_asks_for_a_reset` (idle only) never reaches —
    /// QUEUED (another stream of the peer holds the turn) and PENDING (the
    /// handler is working on this stream's request). Every row must reset
    /// the stream and close it `framing`, and a queued stream's request
    /// must never reach the handler.
    #[tokio::test]
    async fn every_violation_row_resets_while_queued_and_while_pending() {
        let violations: Vec<(&str, Vec<u8>)> = vec![
            (
                "an over-cap length claim",
                framed_claim(AGENT_MAX_FRAME_LEN + 1, b"x"),
            ),
            (
                "a frame that does not decode",
                framed_claim(3, &[(1u8 << 3) | 2, 5, 0xFF]),
            ),
            (
                "a server-only arm",
                framed(&AgentFrame {
                    body: Some(agent_frame::Body::Progress(AgentProgress {})),
                }),
            ),
            ("a second request", framed(&request_frame(b"C".to_vec()))),
        ];
        for queued in [false, true] {
            for (name, violation) in &violations {
                let state = if queued { "queued" } else { "pending" };
                let observed = Arc::new(Mutex::new(Observed::default()));
                let release = Arc::new(tokio::sync::Notify::new());
                let handler = Arc::new(ParkingHandler {
                    observed: observed.clone(),
                    release: release.clone(),
                });
                let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));

                // A's request reaches the handler and parks there, holding
                // the peer's turn.
                let (mut a, task_a, _events_a, reset_a) =
                    parked_stream_observed(&gates, handler.clone(), 1).await;
                a.write_all(&framed(&request_frame(b"A".to_vec())))
                    .await
                    .unwrap();
                a.flush().await.unwrap();
                assert!(until(|| !observed.lock().unwrap().requests.is_empty()).await);

                // The stream under test: A itself (pending), or B queued
                // behind A's turn.
                let (mut target, task, _events, reset, _b) = if queued {
                    let (mut b, task_b, events_b, reset_b) =
                        parked_stream_observed(&gates, handler.clone(), 2).await;
                    b.write_all(&framed(&request_frame(b"B".to_vec())))
                        .await
                        .unwrap();
                    b.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    (b, task_b, events_b, reset_b, Some((a, task_a, reset_a)))
                } else {
                    (a, task_a, _events_a, reset_a, None)
                };
                target.write_all(violation).await.unwrap();
                target.flush().await.unwrap();
                tokio::time::timeout(Duration::from_secs(5), task)
                    .await
                    .unwrap_or_else(|_| panic!("{state}, {name}: the stream must end"))
                    .unwrap();
                assert!(
                    reset.load(std::sync::atomic::Ordering::SeqCst),
                    "{state}, {name}: a violation must RESET, never FIN"
                );
                {
                    let obs = observed.lock().unwrap();
                    assert_eq!(
                        obs.requests,
                        vec![b"A".to_vec()],
                        "{state}, {name}: nothing but A's request reached the handler"
                    );
                    assert!(
                        obs.ended.contains(&(AgentStreamEnd::Framing, 1)),
                        "{state}, {name}: closed `framing`, got {:?}",
                        obs.ended
                    );
                }
                release.notify_waiters();
            }
        }
    }

    /// Poll until `f` holds, or give up — the rig's one wait primitive.
    async fn until(mut f: impl FnMut() -> bool) -> bool {
        for _ in 0..400 {
            if f() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        false
    }

    /// **gortyn/4.2 P4-26, the mesh half.** One peer is one requester seat, so
    /// at most ONE of its requests is being served — past the snapshot and
    /// not yet answered or cancelled — at a time. (A cancelled request's
    /// detached verdict can outlive its turn; see `AgentPeerSlots::turn`.)
    /// With A held at the handler, B's `request` must NOT have been called —
    /// B is queued in the MESH layer, which is what makes "a queued request
    /// holds no snapshot and has spent nothing" true of the handler by
    /// construction rather than by the handler's own care.
    #[tokio::test]
    async fn one_requester_seats_request_is_past_the_snapshot_at_a_time() {
        let observed = Arc::new(Mutex::new(Observed::default()));
        let release = Arc::new(tokio::sync::Notify::new());
        let handler = Arc::new(ParkingHandler {
            observed: observed.clone(),
            release: release.clone(),
        });
        let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));

        let (mut a, task_a, _events_a) = parked_stream(&gates, handler.clone(), 1).await;
        let (mut b, task_b, _events_b) = parked_stream(&gates, handler.clone(), 2).await;

        a.write_all(&framed(&request_frame(b"A".to_vec())))
            .await
            .unwrap();
        a.flush().await.unwrap();
        assert!(
            until(|| !observed.lock().unwrap().requests.is_empty()).await,
            "A's request must reach the handler"
        );
        assert!(gates.turn_is_held(), "A holds the peer's turn");

        b.write_all(&framed(&request_frame(b"B".to_vec())))
            .await
            .unwrap();
        b.flush().await.unwrap();
        // Long enough that a missing turn would have let B through: B's frame
        // is already on the wire and its serve loop is running.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            observed.lock().unwrap().requests,
            vec![b"A".to_vec()],
            "B's request must NOT reach the handler while A holds the turn"
        );

        // Releasing A hands the turn on, and B is served without a second
        // request ever being sent — the queue really was a queue.
        release.notify_waiters();
        assert!(
            until(|| observed.lock().unwrap().requests.len() == 2).await,
            "B must be served once A releases the turn"
        );
        release.notify_waiters();

        drop(a);
        drop(b);
        let _ = tokio::time::timeout(Duration::from_secs(5), task_a).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), task_b).await;
    }

    /// Each request's message and the size of the set it was handed.
    type Seen = Arc<Mutex<Vec<(Vec<u8>, usize)>>>;

    /// The turn pins' session: records each request into `seen`, parks until
    /// `release` when the message is `park_on`, then answers a reply of
    /// `reply_len` bytes.
    #[derive(Clone)]
    struct TurnSession {
        seen: Seen,
        release: Arc<tokio::sync::Notify>,
        park_on: Option<Vec<u8>>,
        reply_len: usize,
    }

    #[async_trait::async_trait]
    impl AgentSession for TurnSession {
        async fn request(
            &mut self,
            _peer: MeshId,
            set: AuthorizedSet,
            message: Zeroizing<Vec<u8>>,
            _keys: &dyn AgentKeySink,
        ) -> AgentOutcome {
            let parks = self.park_on.as_deref() == Some(message.as_slice());
            self.seen
                .lock()
                .unwrap()
                .push((message.to_vec(), set.len()));
            if parks {
                self.release.notified().await;
            }
            AgentOutcome::Reply(Zeroizing::new(vec![0x0e; self.reply_len]))
        }
        async fn ended(self: Box<Self>, _end: AgentStreamEnd, _requests: u64) {}
    }

    #[async_trait::async_trait]
    impl SshAgentHandler for TurnSession {
        async fn open(&self, _p: MeshId, _s: AuthorizedSet, _o: AgentOpen) -> AgentOpenVerdict {
            AgentOpenVerdict::Accepted(Box::new(self.clone()))
        }
        fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
            true
        }
    }

    /// One serving stream on `gates`, reading `authorized` per request, over a
    /// pipe of `capacity` bytes; the open is driven and the acceptance read.
    async fn turn_stream(
        gates: &Arc<AgentPeerSlots>,
        handler: &TurnSession,
        id: u64,
        authorized: &Arc<RwLock<AuthorizedSet>>,
        capacity: usize,
    ) -> (
        tokio::io::DuplexStream,
        tokio::task::JoinHandle<()>,
        mpsc::Receiver<Event>,
    ) {
        let (mut client, server) = tokio::io::duplex(capacity);
        let (tx, events) = mpsc::channel(16);
        let task = tokio::spawn(serve_one_agent_stream(
            AgentWire::new(Box::new(PlainMeshStream::new(server))),
            [3u8; 32],
            ConnKey {
                peer: [3u8; 32],
                id,
            },
            Arc::new(handler.clone()),
            authorized.clone(),
            tx,
            gates.try_acquire().expect("a free stream slot"),
            CancellationToken::new(),
        ));
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();
        (client, task, events)
    }

    /// **gortyn/4.2 P4-26, the pin its normative text prescribes**: "holding
    /// A's reply WRITE and asserting B's `request` has not been called". The
    /// test above holds A inside `request()`, and a 3-byte reply never parks
    /// its pipe, so a turn released between `request()` and the write passed
    /// it (future/0140). Here A's `request()` returns at once with a reply
    /// larger than A's 64-byte pipe, and the test does not read it: A's reply
    /// write PARKS, and the turn must still be held.
    #[tokio::test]
    async fn the_turn_is_released_only_after_the_reply_write() {
        let session = TurnSession {
            seen: Arc::new(Mutex::new(Vec::new())),
            release: Arc::new(tokio::sync::Notify::new()),
            park_on: None,
            reply_len: 16 * 1024,
        };
        let messages = || -> Vec<Vec<u8>> {
            session
                .seen
                .lock()
                .unwrap()
                .iter()
                .map(|(m, _)| m.clone())
                .collect()
        };
        let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        let (mut a, task_a, _events_a) = turn_stream(&gates, &session, 1, &authorized, 64).await;
        let (mut b, task_b, _events_b) =
            turn_stream(&gates, &session, 2, &authorized, 1 << 20).await;

        a.write_all(&framed(&request_frame(b"A".to_vec())))
            .await
            .unwrap();
        a.flush().await.unwrap();
        assert!(
            until(|| messages() == vec![b"A".to_vec()]).await,
            "A's request reaches the handler"
        );
        b.write_all(&framed(&request_frame(b"B".to_vec())))
            .await
            .unwrap();
        b.flush().await.unwrap();
        // Long enough for B to have been served had the turn been free.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            messages(),
            vec![b"A".to_vec()],
            "B's `request` must NOT be called while A's reply WRITE is parked: the turn \
             is released only after the reply is written"
        );
        assert!(
            gates.turn_is_held(),
            "A's parked write still holds the turn"
        );

        // Reading A's reply lets its write finish, and the turn passes to B.
        let reply = tokio::time::timeout(PATIENCE, next_non_progress(&mut a))
            .await
            .expect("A's reply arrives once it is read");
        assert!(matches!(
            reply,
            Some(AgentFrame {
                body: Some(agent_frame::Body::Reply(AgentReply { ref message }))
            }) if message.len() == 16 * 1024
        ));
        assert!(
            until(|| messages().len() == 2).await,
            "B is served once A's write completes"
        );
        drop(a);
        drop(b);
        let _ = tokio::time::timeout(PATIENCE, task_a).await;
        let _ = tokio::time::timeout(PATIENCE, task_b).await;
    }

    /// P4-26, "the turn is taken BEFORE the snapshot" (future/0140): a request
    /// that waited for the turn is judged against the set current when its
    /// turn COMES, never the one it queued under — "a narrowing installed
    /// meanwhile is judged by B's verdict". The set's size is the marker: B
    /// queues under the empty set, a two-member set is installed while it
    /// waits, and B's `request` must be handed the two-member set.
    #[tokio::test]
    async fn a_queued_request_is_judged_against_the_set_current_when_its_turn_comes() {
        let session = TurnSession {
            seen: Arc::new(Mutex::new(Vec::new())),
            release: Arc::new(tokio::sync::Notify::new()),
            park_on: Some(b"A".to_vec()),
            reply_len: 3,
        };
        let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let authorized = Arc::new(RwLock::new(testing::keyed_set([3u8; 32])));
        let (mut a, task_a, _events_a) =
            turn_stream(&gates, &session, 1, &authorized, 1 << 16).await;
        let (mut b, task_b, _events_b) =
            turn_stream(&gates, &session, 2, &authorized, 1 << 16).await;

        a.write_all(&framed(&request_frame(b"A".to_vec())))
            .await
            .unwrap();
        a.flush().await.unwrap();
        assert!(
            until(|| session.seen.lock().unwrap().len() == 1).await,
            "A parks at the handler, holding the turn"
        );
        b.write_all(&framed(&request_frame(b"B".to_vec())))
            .await
            .unwrap();
        b.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(session.seen.lock().unwrap().len(), 1, "B is queued");

        // The carrier is a member of both sets, so only the count tells them
        // apart.
        *authorized.write().unwrap() =
            two_member_set([3u8; 32], *random_secret().public().as_bytes());
        session.release.notify_waiters();
        assert!(
            until(|| session.seen.lock().unwrap().len() == 2).await,
            "B is served once A releases the turn"
        );
        assert_eq!(
            session.seen.lock().unwrap().clone(),
            vec![(b"A".to_vec(), 1), (b"B".to_vec(), 2)],
            "B's request must be handed the set installed while it was QUEUED: the \
             snapshot is taken after the turn, never before it"
        );
        drop(a);
        drop(b);
        let _ = tokio::time::timeout(PATIENCE, task_a).await;
        let _ = tokio::time::timeout(PATIENCE, task_b).await;
    }

    /// A stream that ends while QUEUED leaves the queue: its session's
    /// `request` is never called, so no snapshot was taken and nothing was
    /// spent. Its close row still says the stream carried a request
    /// (decision 8), which is why the counter is incremented when the frame
    /// is read rather than when the turn is won.
    #[tokio::test]
    async fn a_stream_that_ends_while_queued_reaches_no_verdict_and_still_counts_its_request() {
        let observed = Arc::new(Mutex::new(Observed::default()));
        let release = Arc::new(tokio::sync::Notify::new());
        let handler = Arc::new(ParkingHandler {
            observed: observed.clone(),
            release: release.clone(),
        });
        let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));

        let (mut a, task_a, _events_a) = parked_stream(&gates, handler.clone(), 1).await;
        let (mut b, task_b, _events_b) = parked_stream(&gates, handler.clone(), 2).await;

        a.write_all(&framed(&request_frame(b"A".to_vec())))
            .await
            .unwrap();
        a.flush().await.unwrap();
        assert!(until(|| !observed.lock().unwrap().requests.is_empty()).await);

        b.write_all(&framed(&request_frame(b"B".to_vec())))
            .await
            .unwrap();
        b.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        // B FINs while queued.
        drop(b);
        let _ = tokio::time::timeout(Duration::from_secs(5), task_b).await;

        // A BLOCK, not a `drop`: `clippy::await_holding_lock` is
        // flow-insensitive, so an explicit drop does not end the guard's
        // region as far as the lint is concerned.
        {
            let obs = observed.lock().unwrap();
            assert_eq!(
                obs.requests,
                vec![b"A".to_vec()],
                "the queued stream's request must never reach a verdict"
            );
            assert_eq!(
                obs.ended,
                vec![(AgentStreamEnd::Fin, 1)],
                "a clean FIN while queued ends `eof`, and the close row still \
                 reports the request the stream carried"
            );
        }

        release.notify_waiters();
        drop(a);
        let _ = tokio::time::timeout(Duration::from_secs(5), task_a).await;
    }

    /// The progress cadence keeps running while a request is QUEUED. Without
    /// it the dialer's 60 s gap timeout would read a long queue as a dead peer
    /// and kill the stream — the same reason the cadence runs while a request
    /// is pending at the handler.
    #[tokio::test(start_paused = true)]
    async fn the_progress_cadence_runs_while_a_request_is_queued() {
        let observed = Arc::new(Mutex::new(Observed::default()));
        let release = Arc::new(tokio::sync::Notify::new());
        let handler = Arc::new(ParkingHandler {
            observed: observed.clone(),
            release: release.clone(),
        });
        let gates = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));

        let (mut a, task_a, _events_a) = parked_stream(&gates, handler.clone(), 1).await;
        let (mut b, task_b, _events_b) = parked_stream(&gates, handler.clone(), 2).await;

        a.write_all(&framed(&request_frame(b"A".to_vec())))
            .await
            .unwrap();
        a.flush().await.unwrap();
        while observed.lock().unwrap().requests.is_empty() {
            tokio::task::yield_now().await;
        }
        b.write_all(&framed(&request_frame(b"B".to_vec())))
            .await
            .unwrap();
        b.flush().await.unwrap();

        // Three consecutive intervals, so one frame written at acceptance
        // cannot pass for a cadence.
        for n in 1..=3 {
            tokio::time::advance(PROGRESS_INTERVAL).await;
            let mut header = [0u8; 4];
            tokio::time::timeout(Duration::from_secs(5), b.read_exact(&mut header))
                .await
                .unwrap_or_else(|_| panic!("no progress frame {n} while queued"))
                .unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
            b.read_exact(&mut body).await.unwrap();
            let frame = AgentFrame::decode(body.as_slice()).unwrap();
            assert!(
                matches!(frame.body, Some(agent_frame::Body::Progress(_))),
                "frame {n} while queued must be progress"
            );
        }

        release.notify_waiters();
        drop(a);
        drop(b);
        let _ = tokio::time::timeout(Duration::from_secs(5), task_a).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), task_b).await;
    }

    /// A SECOND request while one is pending ends the stream before any
    /// verdict for it — the session sees exactly ONE request, not two.
    #[tokio::test]
    async fn a_second_request_while_one_is_pending_ends_the_stream() {
        struct Parked {
            observed: Arc<Mutex<Observed>>,
            release: Arc<tokio::sync::Notify>,
        }
        #[async_trait::async_trait]
        impl AgentSession for Parked {
            async fn request(
                &mut self,
                _peer: MeshId,
                _set: AuthorizedSet,
                message: Zeroizing<Vec<u8>>,
                _keys: &dyn AgentKeySink,
            ) -> AgentOutcome {
                self.observed
                    .lock()
                    .unwrap()
                    .requests
                    .push(message.to_vec());
                self.release.notified().await;
                AgentOutcome::Reply(b"sig".to_vec().into())
            }
            async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
                self.observed.lock().unwrap().ended.push((end, requests));
            }
        }
        struct H {
            observed: Arc<Mutex<Observed>>,
            release: Arc<tokio::sync::Notify>,
        }
        #[async_trait::async_trait]
        impl SshAgentHandler for H {
            async fn open(&self, _p: MeshId, _s: AuthorizedSet, _o: AgentOpen) -> AgentOpenVerdict {
                AgentOpenVerdict::Accepted(Box::new(Parked {
                    observed: self.observed.clone(),
                    release: self.release.clone(),
                }))
            }
            fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
                true
            }
        }

        let observed = Arc::new(Mutex::new(Observed::default()));
        let release = Arc::new(tokio::sync::Notify::new());
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let (tx, _events) = mpsc::channel(16);
        let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let slot = slots.try_acquire().unwrap();
        let task = tokio::spawn({
            let observed = observed.clone();
            let release = release.clone();
            async move {
                serve_one_agent_stream(
                    AgentWire::new(Box::new(PlainMeshStream::new(server))),
                    [3u8; 32],
                    ConnKey {
                        peer: [3u8; 32],
                        id: 1,
                    },
                    Arc::new(H { observed, release }),
                    Arc::new(RwLock::new(AuthorizedSet::default())),
                    tx,
                    slot,
                    CancellationToken::new(),
                )
                .await;
            }
        });
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();

        client
            .write_all(&framed(&request_frame(b"first".to_vec())))
            .await
            .unwrap();
        client.flush().await.unwrap();
        for _ in 0..200 {
            if !observed.lock().unwrap().requests.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // The second request arrives while the first is still pending.
        client
            .write_all(&framed(&request_frame(b"second".to_vec())))
            .await
            .unwrap();
        client.flush().await.unwrap();

        let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
        let obs = observed.lock().unwrap();
        assert_eq!(
            obs.requests,
            vec![b"first".to_vec()],
            "the SECOND request must never reach a verdict"
        );
        assert_eq!(
            obs.ended,
            vec![(AgentStreamEnd::Framing, 1)],
            "a second request while one is pending ends the stream framing"
        );
        drop(obs);
        release.notify_waiters();
        assert_eq!(slots.held(), 0);
    }

    // -------------------------------------------------------------------
    // P4-7 — the per-peer stream bound
    // -------------------------------------------------------------------

    /// The slot counter's arithmetic, and that a slot returns on drop —
    /// including when the holder is aborted rather than finishing.
    #[test]
    fn the_stream_slots_bound_and_return() {
        let slots = Arc::new(AgentPeerSlots::new(2));
        let a = slots.try_acquire().expect("1 of 2");
        let b = slots.try_acquire().expect("2 of 2");
        assert!(
            slots.try_acquire().is_none(),
            "the third acquire is over the bound"
        );
        assert_eq!(slots.held(), 2);
        drop(a);
        assert_eq!(slots.held(), 1, "a dropped slot comes back");
        let _c = slots.try_acquire().expect("the freed slot is reusable");
        assert!(slots.try_acquire().is_none());
        drop(b);
        assert_eq!(slots.held(), 1);
    }

    /// A stream over the per-peer bound gets the TYPED refusal
    /// `peer_stream_limit` rather than a hang or a silent reset — and the
    /// handler is never consulted for it.
    #[tokio::test]
    async fn a_stream_over_the_peer_bound_is_refused_typed() {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let task = tokio::spawn(async move {
            refuse_open(
                AgentWire::new(Box::new(PlainMeshStream::new(server))),
                [1u8; 32],
                "peer_stream_limit",
            )
            .await;
        });
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        let mut header = [0u8; 4];
        client.read_exact(&mut header).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        client.read_exact(&mut body).await.unwrap();
        let decision = AgentDecision::decode(body.as_slice()).unwrap();
        assert!(
            matches!(
                decision.body,
                Some(agent_decision::Body::Refused(AgentRefused { ref reason }))
                    if reason == "peer_stream_limit"
            ),
            "got {decision:?}"
        );
        task.await.unwrap();
    }

    /// gortyn/4.6 review F-16, round 2 — the negative control for the table
    /// below: an opener that FINs before sending a single byte has committed
    /// no violation. `refuse_open` ends silently: no reset, no decision.
    #[tokio::test]
    async fn a_fin_before_any_open_at_the_bound_ends_silently() {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let wrapped = PlainMeshStream::new(server);
        let reset = wrapped.reset_observer();
        let task = tokio::spawn(async move {
            refuse_open(
                AgentWire::new(Box::new(wrapped)),
                [1u8; 32],
                "peer_stream_limit",
            )
            .await;
        });
        client.shutdown().await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("a FIN ends the refusal task")
            .unwrap();
        let mut answered = Vec::new();
        client.read_to_end(&mut answered).await.unwrap();
        assert!(
            !reset.load(std::sync::atomic::Ordering::SeqCst),
            "a clean FIN is no violation: no reset"
        );
        assert!(answered.is_empty(), "and no decision: {answered:?}");
    }

    /// gortyn/4.6 review F-16: a stream refused at the per-peer bound has
    /// its open's WIRE and GRAMMAR judged as an accepted stream's are, and
    /// before the bound (P4-6). The handler's policy refusals are not
    /// reached on this path — a noted residual, `future/0122`.
    /// A violation RESETS with no decision frame; a decodable open that
    /// fails the grammar is refused `malformed`, never the bound's reason;
    /// a well-formed open gets the bound's reason and no reset.
    #[tokio::test]
    async fn an_open_refused_at_the_bound_is_judged_like_any_open() {
        let mut malformed = open_frame();
        malformed.correlation_id = "not-a-uuid".into();
        // (row, bytes the dialer sends, FIN after them, the decision reason
        // expected, or None for "reset, no decision").
        let cases: Vec<(&str, Vec<u8>, bool, Option<&str>)> = vec![
            (
                "an over-cap open claim",
                framed_claim(AGENT_OPEN_MAX_LEN + 1, b"x"),
                false,
                None,
            ),
            (
                "an open that does not decode",
                framed_claim(3, &[(1u8 << 3) | 2, 5, 0xFF]),
                false,
                None,
            ),
            (
                "a partial open frame, then FIN",
                framed_claim(10, b"abc"),
                true,
                None,
            ),
            (
                "an open that fails the grammar",
                framed(&malformed),
                false,
                Some("malformed"),
            ),
            (
                "a well-formed open",
                framed(&open_frame()),
                false,
                Some("peer_stream_limit"),
            ),
        ];
        for (row, bytes, fin, expected) in cases {
            let (mut client, server) = tokio::io::duplex(1 << 16);
            let wrapped = PlainMeshStream::new(server);
            let observer = wrapped.reset_observer();
            let task = tokio::spawn(async move {
                refuse_open(
                    AgentWire::new(Box::new(wrapped)),
                    [1u8; 32],
                    "peer_stream_limit",
                )
                .await;
            });
            client.write_all(&bytes).await.unwrap();
            if fin {
                client.shutdown().await.unwrap();
            }
            client.flush().await.unwrap();
            tokio::time::timeout(Duration::from_secs(5), task)
                .await
                .unwrap_or_else(|_| panic!("{row}: refuse_open must finish"))
                .unwrap();
            let mut answered = Vec::new();
            client.read_to_end(&mut answered).await.unwrap();
            let reset = observer.load(std::sync::atomic::Ordering::SeqCst);
            match expected {
                None => {
                    assert!(reset, "{row}: a violation must RESET, never FIN");
                    assert!(
                        answered.is_empty(),
                        "{row}: a violation earns no decision frame, got {answered:?}"
                    );
                }
                Some(reason) => {
                    assert!(!reset, "{row}: a decided refusal must not reset");
                    let decision = AgentDecision::decode(&answered[4..]).unwrap();
                    assert!(
                        matches!(
                            decision.body,
                            Some(agent_decision::Body::Refused(AgentRefused { reason: ref got }))
                                if got == reason
                        ),
                        "{row}: expected refused {reason}, got {decision:?}"
                    );
                }
            }
        }
    }

    /// Yield until `f` holds (paused-clock tests: no real sleeping).
    async fn until_paused(mut f: impl FnMut() -> bool) -> bool {
        for _ in 0..100 {
            if f() {
                return true;
            }
            tokio::task::yield_now().await;
        }
        false
    }

    /// gortyn/4.6 review F-56: a stream refused at the bound whose opener
    /// stays silent is ended by `refuse_open`'s first-frame timeout, not
    /// before it and not by anything the client does.
    #[tokio::test(start_paused = true)]
    async fn a_silent_open_over_the_bound_times_out() {
        let (client, server) = tokio::io::duplex(1 << 16);
        let task = tokio::spawn(async move {
            refuse_open(
                AgentWire::new(Box::new(PlainMeshStream::new(server))),
                [1u8; 32],
                "peer_stream_limit",
            )
            .await;
        });
        tokio::time::sleep(FIRST_FRAME_TIMEOUT - Duration::from_secs(1)).await;
        assert!(!task.is_finished(), "not before the first-frame timeout");
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(
            until_paused(|| task.is_finished()).await,
            "the first-frame timeout ends a silent over-bound open"
        );
        drop(client);
    }

    /// A served connection whose incoming streams are handed in by the test.
    struct QueuedConn {
        incoming: tokio::sync::Mutex<mpsc::UnboundedReceiver<Box<dyn MeshStream>>>,
    }

    #[async_trait::async_trait]
    impl MeshConn for QueuedConn {
        fn peer_id(&self) -> MeshId {
            [7u8; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            SSH_AGENT_ALPN.to_vec()
        }
        fn path(&self) -> proxenos_ipc::PathMetrics {
            proxenos_ipc::PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
            Err(proxenos_ipc::MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
            self.incoming
                .lock()
                .await
                .recv()
                .await
                .ok_or_else(|| proxenos_ipc::MeshError::Stream("closed".into()))
        }
        fn close(&self, _code: u32, _reason: &[u8]) {}
        async fn closed(&self) -> proxenos_ipc::CloseCause {
            std::future::pending().await
        }
    }

    /// The per-peer stream bound, through the REAL accept loop and the
    /// production cap: [`AGENT_PEER_STREAM_LIMIT`] streams are accepted and
    /// held, and the next is refused `peer_stream_limit` with no handler
    /// consulted. The refusal fixture above calls `refuse_open` with its own
    /// literal, so neither the cap nor the loop's over-bound arm was pinned.
    #[tokio::test]
    async fn the_accept_loop_refuses_the_stream_past_the_peer_bound() {
        assert_eq!(
            AGENT_PEER_STREAM_LIMIT, 64,
            "P4-7's bound; moving it needs the derivation re-argued, not this literal"
        );
        let (handler, observed) = StubHandler::accepting(vec![]);
        let (tx_streams, incoming) = mpsc::unbounded_channel();
        let conn = Arc::new(QueuedConn {
            incoming: tokio::sync::Mutex::new(incoming),
        });
        let (tx, _events) = mpsc::channel(16);
        let serve = tokio::spawn(serve_ssh_agent_conn(
            conn,
            handler,
            Arc::new(RwLock::new(AuthorizedSet::default())),
            ConnKey {
                peer: [7u8; 32],
                id: 1,
            },
            Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT)),
            tx,
            CancellationToken::new(),
        ));
        let mut held = Vec::new();
        for i in 0..=AGENT_PEER_STREAM_LIMIT {
            let (mut client, server) = tokio::io::duplex(1 << 12);
            tx_streams
                .send(Box::new(PlainMeshStream::new(server)) as Box<dyn MeshStream>)
                .unwrap();
            client.write_all(&framed(&open_frame())).await.unwrap();
            let mut header = [0u8; 4];
            // Bounded: "never a hang" is half the obligation, and an unbounded
            // read would turn a parked over-bound stream into a harness timeout.
            tokio::time::timeout(Duration::from_secs(5), client.read_exact(&mut header))
                .await
                .unwrap_or_else(|_| {
                    panic!("stream {i}: every stream is ANSWERED, the over-bound one included — never left hanging")
                })
                .unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut body).await.unwrap();
            let decision = AgentDecision::decode(body.as_slice()).unwrap();
            let refused = matches!(
                decision.body,
                Some(agent_decision::Body::Refused(AgentRefused { ref reason }))
                    if reason == "peer_stream_limit"
            );
            assert_eq!(
                refused,
                i == AGENT_PEER_STREAM_LIMIT,
                "stream {i} of a {AGENT_PEER_STREAM_LIMIT}-stream bound: {decision:?}"
            );
            held.push(client);
        }
        assert_eq!(
            observed.lock().unwrap().opens.len(),
            AGENT_PEER_STREAM_LIMIT as usize,
            "the over-bound stream never reaches the handler"
        );
        drop(held);
        drop(tx_streams);
        let _ = tokio::time::timeout(Duration::from_secs(5), serve).await;
    }

    // -------------------------------------------------------------------
    // P4-8 — the progress cadence and the dialer's gap timeout
    // -------------------------------------------------------------------

    /// The cadence runs from ACCEPTANCE until the stream ends — on an IDLE
    /// accepted stream, which is what keeps "open early, sign late" alive
    /// across the mesh. Three consecutive intervals, so a single
    /// acceptance-time frame cannot pass this.
    #[tokio::test(start_paused = true)]
    async fn the_progress_cadence_runs_on_an_idle_accepted_stream() {
        let (handler, observed) = StubHandler::accepting(vec![]);
        let mut rig = StreamRig::start(handler, observed);
        rig.write(&framed(&open_frame())).await;
        let decision: AgentDecision = rig.read().await;
        assert!(matches!(
            decision.body,
            Some(agent_decision::Body::Accepted(_))
        ));
        for n in 1..=3 {
            let frame: AgentFrame =
                tokio::time::timeout(PROGRESS_INTERVAL + Duration::from_secs(1), rig.read())
                    .await
                    .unwrap_or_else(|_| panic!("no progress frame {n}"));
            assert!(
                matches!(frame.body, Some(agent_frame::Body::Progress(_))),
                "frame {n} must be progress, got {frame:?}"
            );
        }
        let _ = rig.finish().await;
    }

    /// The cadence keeps running while a request is PENDING — the dialer's
    /// only evidence that a long sign (an upstream prompting a human) is
    /// still alive.
    #[tokio::test(start_paused = true)]
    async fn the_progress_cadence_runs_while_a_request_is_pending() {
        struct Parked;
        #[async_trait::async_trait]
        impl AgentSession for Parked {
            async fn request(
                &mut self,
                _p: MeshId,
                _s: AuthorizedSet,
                _m: Zeroizing<Vec<u8>>,
                _k: &dyn AgentKeySink,
            ) -> AgentOutcome {
                std::future::pending().await
            }
            async fn ended(self: Box<Self>, _e: AgentStreamEnd, _r: u64) {}
        }
        struct H;
        #[async_trait::async_trait]
        impl SshAgentHandler for H {
            async fn open(&self, _p: MeshId, _s: AuthorizedSet, _o: AgentOpen) -> AgentOpenVerdict {
                AgentOpenVerdict::Accepted(Box::new(Parked))
            }
            fn retains_key(&self, _p: MeshId, _s: &AuthorizedSet, _k: &str, _now: u64) -> bool {
                true
            }
        }
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let (tx, _events) = mpsc::channel(16);
        let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
        let slot = slots.try_acquire().unwrap();
        let task = tokio::spawn(async move {
            serve_one_agent_stream(
                AgentWire::new(Box::new(PlainMeshStream::new(server))),
                [5u8; 32],
                ConnKey {
                    peer: [5u8; 32],
                    id: 1,
                },
                Arc::new(H),
                Arc::new(RwLock::new(AuthorizedSet::default())),
                tx,
                slot,
                CancellationToken::new(),
            )
            .await;
        });
        let read_frame = async |client: &mut tokio::io::DuplexStream| {
            let mut header = [0u8; 4];
            client.read_exact(&mut header).await.unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut body).await.unwrap();
            body
        };
        client.write_all(&framed(&open_frame())).await.unwrap();
        client.flush().await.unwrap();
        let _ = read_frame(&mut client).await;
        client
            .write_all(&framed(&request_frame(b"sign".to_vec())))
            .await
            .unwrap();
        client.flush().await.unwrap();
        for n in 1..=3 {
            let body = tokio::time::timeout(
                PROGRESS_INTERVAL + Duration::from_secs(1),
                read_frame(&mut client),
            )
            .await
            .unwrap_or_else(|_| panic!("no progress frame {n} under a pending request"));
            let frame = AgentFrame::decode(body.as_slice()).unwrap();
            assert!(matches!(frame.body, Some(agent_frame::Body::Progress(_))));
        }
        task.abort();
    }

    /// The dialer's gap timeout: it runs for the stream's whole life, and a
    /// progress frame RESETS it. Two halves, and the pair is the claim —
    /// a client that ignored progress would fail the first, and one with no
    /// timeout at all would fail the second.
    #[tokio::test(start_paused = true)]
    async fn the_dialers_gap_timeout_is_reset_by_progress_and_fires_without_it() {
        // Half one: progress keeps a long sign alive past the gap.
        let (client, server) = tokio::io::duplex(1 << 16);
        let mut stream =
            AgentClientStream::accepted(AgentWire::new(Box::new(PlainMeshStream::new(client))));
        let server_task = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
            let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            // Well past the gap, in progress-sized steps.
            for _ in 0..8 {
                tokio::time::sleep(GAP_TIMEOUT / 2).await;
                write_progress(&mut wire).await.unwrap();
            }
            let frame = AgentFrame {
                body: Some(agent_frame::Body::Reply(AgentReply {
                    message: b"sig".to_vec(),
                })),
            };
            wire.write_frame(&frame).await.unwrap();
        });
        let reply = stream
            .request(b"sign".to_vec())
            .await
            .expect("progress must reset the gap");
        assert_eq!(reply.as_slice(), b"sig");
        server_task.await.unwrap();

        // Half two: silence past the gap ends the stream, terminally.
        let (client, server) = tokio::io::duplex(1 << 16);
        let mut stream =
            AgentClientStream::accepted(AgentWire::new(Box::new(PlainMeshStream::new(client))));
        let silent = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
            let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            // Hold the stream open, saying nothing.
            std::future::pending::<()>().await;
        });
        let err = stream
            .request(b"sign".to_vec())
            .await
            .expect_err("silence past the gap must end the stream");
        assert!(
            matches!(err, AgentClientError::Lost(ref m) if m.contains("gap timeout")),
            "got {err:?}"
        );
        silent.abort();
    }

    /// An unknown oneof arm, as a peer of a future version would send it: tag
    /// 77, which decodes as an ABSENT body. Framed for the wire.
    fn unknown_frame() -> Vec<u8> {
        let body = [(77 << 3) | 2, 1, 0];
        assert!(
            AgentFrame::decode(&body[..]).unwrap().body.is_none(),
            "the fixture must actually decode as an absent body"
        );
        framed_claim(u32::try_from(body.len()).unwrap(), &body)
    }

    /// The inherited defect (gortyn/4.2 security review, fixed in 4.3): the
    /// gap is ONE absolute deadline reset only by a RECOGNIZED frame. A peer
    /// that sends frames this version does not understand, faster than the
    /// gap, must not hold a pending request open — the progress-versus-silence
    /// pair above cannot fail on this, because it never sends such traffic.
    #[tokio::test(start_paused = true)]
    async fn unknown_frames_faster_than_the_gap_do_not_hold_a_request_open() {
        let (client, server) = tokio::io::duplex(1 << 16);
        let mut stream =
            AgentClientStream::accepted(AgentWire::new(Box::new(PlainMeshStream::new(client))));
        let chatter = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
            let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            // Twice per gap, for ten gaps: a per-iteration timeout is never
            // allowed to elapse.
            for _ in 0..20 {
                tokio::time::sleep(GAP_TIMEOUT / 2).await;
                if wire.stream.write_all(&unknown_frame()).await.is_err() {
                    return;
                }
            }
            std::future::pending::<()>().await;
        });
        let started = tokio::time::Instant::now();
        let err = tokio::time::timeout(GAP_TIMEOUT * 3, stream.request(b"sign".to_vec()))
            .await
            .expect("unknown frames must not keep the request open past its gap")
            .expect_err("nothing recognized ever arrived");
        assert!(
            matches!(err, AgentClientError::Lost(ref m) if m.contains("gap timeout")),
            "got {err:?}"
        );
        assert_eq!(
            started.elapsed(),
            GAP_TIMEOUT,
            "the deadline is the one armed at the request, not one pushed out by ignored frames"
        );
        chatter.abort();
    }

    /// The flood half of the gap: frames that keep arriving mean the
    /// deadline is never consulted by `timeout_at`, so the read itself must
    /// see that the gap passed. Two ignored frames are buffered and the clock
    /// is past the gap: the first read is the gap timeout and the second
    /// frame is still unread.
    #[tokio::test(start_paused = true)]
    async fn an_ignored_frame_read_past_the_gap_is_the_gap_timeout() {
        let wrapped = PlainMeshStream::new(std::io::Cursor::new(unknown_frame().repeat(2)));
        let reset = wrapped.reset_observer();
        let mut stream = AgentClientStream::accepted(AgentWire::new(Box::new(wrapped)));
        tokio::time::advance(GAP_TIMEOUT + Duration::from_secs(1)).await;
        let got = stream.read_body().await;
        assert!(
            matches!(got, Err(AgentClientError::Lost(ref m)) if m.contains("gap timeout")),
            "got {got:?}"
        );
        assert!(
            reset.load(std::sync::atomic::Ordering::SeqCst),
            "this arm is the gap timeout too, and resets like it (F-28)"
        );
        let left: AgentFrame = stream.wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
        assert!(
            left.body.is_none(),
            "the timeout must stop the read, not drain the flood"
        );
    }

    /// Q01 / P4-21, through the REAL sink: `served()` answers with the
    /// supervisor's ACKNOWLEDGEMENT of the key record, never with the
    /// enqueue. While the record is unanswered the request does not finish
    /// (so no upstream is contacted); the answer the supervisor gives is the
    /// answer the session sees, a `ConnectionGone` included — which ends the
    /// request with no reply frame. A sink that answered `Ok` once its event
    /// was queued would let an install overtake the record and a signature
    /// outlive its revocation.
    #[tokio::test]
    async fn a_served_key_is_acknowledged_by_the_supervisor_not_by_the_enqueue() {
        const KEY: &str = "SHA256:the-served-key";
        for answer in [Ok(()), Err(AgentKeySinkError::ConnectionGone)] {
            let observed = Arc::new(Mutex::new(Observed::default()));
            let handler = Arc::new(StubHandler {
                accept: true,
                refusal: String::new(),
                outcomes: Arc::new(Mutex::new(
                    vec![AgentOutcome::Reply(Zeroizing::new(vec![14, 1]))].into(),
                )),
                report_key: Some(KEY.into()),
                observed: observed.clone(),
                retains: true,
            });
            let mut rig = StreamRig::start(handler, observed.clone());
            rig.write(&framed(&open_frame())).await;
            let _: AgentDecision = rig.read().await;
            rig.write(&framed(&request_frame(b"sign".to_vec()))).await;

            let event = tokio::time::timeout(Duration::from_secs(5), rig.events.recv())
                .await
                .expect("the key record reaches the supervisor")
                .expect("the rig keeps its receiver");
            let Event::SshAgentKeyServed { key, key_fp, ack } = event else {
                panic!("expected the key record");
            };
            assert_eq!((key.id, key_fp.as_str()), (1, KEY));
            // Queued, not yet answered: `served()` must still be waiting.
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(
                observed.lock().unwrap().keys.is_empty(),
                "served() returned before the supervisor answered the record"
            );
            ack.send(answer).unwrap();
            if answer.is_ok() {
                let reply: AgentFrame = rig.read().await;
                assert!(matches!(reply.body, Some(agent_frame::Body::Reply(_))));
            } else {
                // The server ends the stream on its own, with no frame first.
                assert_eq!(rig.read_end().await.unwrap(), 0);
            }
            let keys = observed.lock().unwrap().keys.clone();
            assert_eq!(keys, vec![(KEY.to_owned(), answer)]);
            let ended = rig.finish().await;
            if answer.is_err() {
                assert_eq!(
                    ended,
                    vec![(AgentStreamEnd::Local, 1)],
                    "an unacknowledged record ends the stream with no reply"
                );
            }
        }
    }

    /// The dialer's own side of the terminal table: a refusal is a REFUSAL
    /// (the stream stays usable), while an arm in an illegal direction is a
    /// wire violation the dialer answers by ending the stream.
    #[tokio::test]
    async fn the_dialer_separates_a_refusal_from_a_wire_violation() {
        let (client, server) = tokio::io::duplex(1 << 16);
        let mut stream =
            AgentClientStream::accepted(AgentWire::new(Box::new(PlainMeshStream::new(client))));
        let server_task = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(server)));
            let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            write_refused(&mut wire, "budget_exhausted".into())
                .await
                .unwrap();
            let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            // A `request` arriving AT the dialer: an illegal direction.
            wire.write_frame(&request_frame(b"nope".to_vec()))
                .await
                .unwrap();
        });
        let err = stream.request(b"sign".to_vec()).await.unwrap_err();
        assert!(
            matches!(err, AgentClientError::Refused(ref r) if r == "budget_exhausted"),
            "a registered reason crosses verbatim: {err:?}"
        );
        let err = stream.request(b"sign again".to_vec()).await.unwrap_err();
        assert!(
            matches!(err, AgentClientError::Violation(_)),
            "an arm in an illegal direction is a violation, not a refusal: {err:?}"
        );
        let _ = server_task.await;
    }

    /// A dialer stream over an in-memory pair: the client stream, whether it
    /// has asked for a RESET, and the far end as raw bytes.
    fn dialer_pair() -> (
        AgentClientStream,
        Arc<std::sync::atomic::AtomicBool>,
        tokio::io::DuplexStream,
    ) {
        let (client, server) = tokio::io::duplex(1 << 20);
        let wrapped = PlainMeshStream::new(client);
        let reset = wrapped.reset_observer();
        (
            AgentClientStream::accepted(AgentWire::new(Box::new(wrapped))),
            reset,
            server,
        )
    }

    fn reply_frame(message: Vec<u8>) -> AgentFrame {
        AgentFrame {
            body: Some(agent_frame::Body::Reply(AgentReply { message })),
        }
    }

    fn progress_frame() -> AgentFrame {
        AgentFrame {
            body: Some(agent_frame::Body::Progress(AgentProgress {})),
        }
    }

    /// gortyn/4.3: `Violation` is exactly the set of endings this side RESETS,
    /// and `Lost` exactly the rest — the dialing door closes its local row
    /// `framing` for the first and `mesh_closed` for the second, so a case
    /// filed under the wrong variant is a wrong audit row. Both columns are
    /// asserted per case: the variant AND whether a reset was asked for.
    #[tokio::test]
    async fn a_pending_requests_terminal_errors_split_violation_from_loss() {
        enum Ending {
            Bytes(Vec<u8>),
            Fin,
        }
        let cases: Vec<(&str, Ending, bool)> = vec![
            (
                "a request arm at the dialer",
                Ending::Bytes(framed(&request_frame(b"nope".to_vec()))),
                true,
            ),
            (
                "an empty reply",
                Ending::Bytes(framed(&reply_frame(Vec::new()))),
                true,
            ),
            (
                "a reply above the broker's cap",
                Ending::Bytes(framed(&reply_frame(vec![
                    1u8;
                    AGENT_MAX_INNER_MESSAGE_LEN + 1
                ]))),
                true,
            ),
            (
                "an over-cap length claim",
                Ending::Bytes(framed_claim(AGENT_MAX_FRAME_LEN + 1, b"x")),
                true,
            ),
            (
                "a frame that does not decode",
                Ending::Bytes(framed_claim(3, &[(2u8 << 3) | 2, 5, 0xFF])),
                true,
            ),
            // A FIN inside a partial frame is a framing fault; the far end is
            // dropped after these bytes.
            (
                "a FIN inside a partial frame",
                Ending::Bytes(vec![0, 0, 0, 9, 1]),
                true,
            ),
            ("a clean FIN under a pending request", Ending::Fin, false),
        ];
        for (name, ending, violation) in cases {
            let (mut stream, reset, mut far) = dialer_pair();
            let far_end = tokio::spawn(async move {
                let mut header = [0u8; 4];
                far.read_exact(&mut header).await.unwrap();
                let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
                far.read_exact(&mut body).await.unwrap();
                if let Ending::Bytes(bytes) = ending {
                    far.write_all(&bytes).await.unwrap();
                }
                // Dropping `far` is the FIN.
            });
            let err =
                tokio::time::timeout(Duration::from_secs(5), stream.request(b"sign".to_vec()))
                    .await
                    .unwrap_or_else(|_| panic!("{name}: the request must end"))
                    .expect_err(name);
            far_end.await.unwrap();
            assert_eq!(
                matches!(err, AgentClientError::Violation(_)),
                violation,
                "{name}: got {err:?}"
            );
            assert_eq!(
                matches!(err, AgentClientError::Lost(_)),
                !violation,
                "{name}: got {err:?}"
            );
            assert_eq!(
                reset.load(std::sync::atomic::Ordering::SeqCst),
                violation,
                "{name}: a violation is RESET and a loss is not"
            );
        }

        // A write that cannot be made is a loss too: the far end is gone
        // before the request is sent.
        let (mut stream, reset, far) = dialer_pair();
        drop(far);
        let err = stream.request(b"sign".to_vec()).await.unwrap_err();
        assert!(matches!(err, AgentClientError::Lost(_)), "got {err:?}");
        assert!(!reset.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// `timeout_at` polls the read before the deadline, and that ordering is
    /// load-bearing: a stream nobody read for longer than the gap is NOT dead
    /// if the peer's progress frames are sitting in the buffer. Checking the
    /// clock first would kill every stream whose owner was busy for a minute.
    #[tokio::test(start_paused = true)]
    async fn a_buffered_progress_frame_is_consumed_before_a_passed_deadline_fires() {
        let (mut stream, _reset, far) = dialer_pair();
        let far_end = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(far)));
            for _ in 0..9 {
                tokio::time::sleep(PROGRESS_INTERVAL).await;
                wire.write_frame(&progress_frame()).await.unwrap();
            }
            let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            wire.write_frame(&reply_frame(b"sig".to_vec()))
                .await
                .unwrap();
        });
        // Nobody reads for a gap and a half.
        tokio::time::sleep(GAP_TIMEOUT + GAP_TIMEOUT / 2).await;
        let reply = stream
            .request(b"sign".to_vec())
            .await
            .expect("buffered progress proves the peer was alive the whole time");
        assert_eq!(reply.as_slice(), b"sig");
        far_end.await.unwrap();
    }

    /// `idle()` on an accepted stream with nothing pending: progress keeps it
    /// alive past the gap, and silence ends it at EXACTLY the gap.
    #[tokio::test(start_paused = true)]
    async fn the_idle_reader_is_kept_alive_by_progress_and_ended_by_silence() {
        let (mut stream, reset, far) = dialer_pair();
        let far_end = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(far)));
            for _ in 0..18 {
                tokio::time::sleep(PROGRESS_INTERVAL).await;
                wire.write_frame(&progress_frame()).await.unwrap();
            }
            // Then silence, holding the stream open.
            std::future::pending::<()>().await;
        });
        let started = tokio::time::Instant::now();
        let gone = stream.idle().await;
        assert!(
            matches!(gone, AgentClientError::Lost(ref m) if m.contains("gap timeout")),
            "got {gone:?}"
        );
        assert_eq!(
            started.elapsed(),
            PROGRESS_INTERVAL * 18 + GAP_TIMEOUT,
            "the gap runs from the LAST progress frame"
        );
        // A LOSS (the arm above), not a violation — and still a reset, so the
        // key-holding seat records `io`, never the clean end `eof` a FIN
        // would read as (PRD terminal table; gortyn/4.6 review F-28).
        assert!(
            reset.load(std::sync::atomic::Ordering::SeqCst),
            "a gap timeout must RESET the stream"
        );
        far_end.abort();
    }

    /// The idle half of the unknown-frame rule: ignored frames move nothing.
    #[tokio::test(start_paused = true)]
    async fn unknown_frames_do_not_keep_an_idle_stream_alive() {
        let (mut stream, _reset, mut far) = dialer_pair();
        let chatter = tokio::spawn(async move {
            for _ in 0..20 {
                tokio::time::sleep(GAP_TIMEOUT / 2).await;
                if far.write_all(&unknown_frame()).await.is_err() {
                    return;
                }
            }
            std::future::pending::<()>().await;
        });
        let started = tokio::time::Instant::now();
        let gone = tokio::time::timeout(GAP_TIMEOUT * 3, stream.idle())
            .await
            .expect("unknown frames must not keep an idle stream open");
        assert!(
            matches!(gone, AgentClientError::Lost(ref m) if m.contains("gap timeout")),
            "got {gone:?}"
        );
        assert_eq!(started.elapsed(), GAP_TIMEOUT);
        chatter.abort();
    }

    /// With nothing pending, every request-scoped arm is a wire violation
    /// (reset); a FIN is a loss.
    #[tokio::test]
    async fn the_idle_reader_separates_a_violation_from_a_loss() {
        let cases: Vec<(&str, Option<AgentFrame>)> = vec![
            ("a reply", Some(reply_frame(b"sig".to_vec()))),
            (
                "a refusal",
                Some(AgentFrame {
                    body: Some(agent_frame::Body::Refused(AgentRefused {
                        reason: "budget_exhausted".into(),
                    })),
                }),
            ),
            ("a request", Some(request_frame(b"nope".to_vec()))),
            ("a FIN", None),
        ];
        for (name, frame) in cases {
            let (mut stream, reset, mut far) = dialer_pair();
            let violation = frame.is_some();
            if let Some(frame) = frame {
                far.write_all(&framed(&frame)).await.unwrap();
            }
            drop(far);
            let gone = tokio::time::timeout(Duration::from_secs(5), stream.idle())
                .await
                .unwrap_or_else(|_| panic!("{name}: idle must return"));
            assert_eq!(
                matches!(gone, AgentClientError::Violation(_)),
                violation,
                "{name}: got {gone:?}"
            );
            assert_eq!(
                matches!(gone, AgentClientError::Lost(_)),
                !violation,
                "{name}: got {gone:?}"
            );
            assert_eq!(
                reset.load(std::sync::atomic::Ordering::SeqCst),
                violation,
                "{name}"
            );
        }
    }

    /// The door drops `idle()` every time its local socket becomes readable,
    /// so a cancellation can land anywhere inside a frame. The frame in
    /// progress lives in the wire, not in the future: cancel mid-HEADER and
    /// mid-BODY, several times each, and the next `request()` still reads a
    /// stream that is in step.
    #[tokio::test(start_paused = true)]
    async fn cancelling_the_idle_reader_mid_frame_never_desyncs_the_stream() {
        let (mut stream, reset, mut far) = dialer_pair();
        let progress = framed(&progress_frame());
        assert_eq!(progress.len(), 6, "a 4-byte header and a 2-byte body");
        for cut in [2, 5] {
            far.write_all(&progress[..cut]).await.unwrap();
            for _ in 0..3 {
                assert!(
                    tokio::time::timeout(Duration::from_millis(20), stream.idle())
                        .await
                        .is_err(),
                    "idle cannot return on a partial frame"
                );
            }
            far.write_all(&progress[cut..]).await.unwrap();
        }
        let far_end = tokio::spawn(async move {
            let mut wire = AgentWire::new(Box::new(PlainMeshStream::new(far)));
            let got: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
            assert_eq!(got, request_frame(b"sign".to_vec()));
            wire.write_frame(&reply_frame(b"sig".to_vec()))
                .await
                .unwrap();
            wire
        });
        let reply = stream
            .request(b"sign".to_vec())
            .await
            .expect("the torn progress frames were reassembled, not misread");
        assert_eq!(reply.as_slice(), b"sig");
        assert!(!reset.load(std::sync::atomic::Ordering::SeqCst));
        drop(far_end.await.unwrap());
    }

    /// The deadline lives in the STRUCT. A deadline held by the `idle()`
    /// future would be re-armed by every cancellation, and a door whose
    /// client chatters would never notice a dead stream.
    #[tokio::test(start_paused = true)]
    async fn cancelling_the_idle_reader_never_re_arms_the_gap() {
        let (mut stream, _reset, _far) = dialer_pair();
        let started = tokio::time::Instant::now();
        let mut gone = None;
        for _ in 0..4 {
            // Two thirds of a gap, so no cancellation coincides with the deadline.
            if let Ok(error) = tokio::time::timeout(GAP_TIMEOUT * 2 / 3, stream.idle()).await {
                gone = Some(error);
                break;
            }
        }
        let gone = gone.expect("silence past the gap ends the stream across cancellations");
        assert!(
            matches!(gone, AgentClientError::Lost(ref m) if m.contains("gap timeout")),
            "got {gone:?}"
        );
        assert_eq!(started.elapsed(), GAP_TIMEOUT);
    }

    // -------------------------------------------------------------------
    // P4-9 — no code path offers 0-RTT on this ALPN
    // -------------------------------------------------------------------

    /// The 0-RTT mechanism lives in `proxenos-ipc`'s transport, shared by
    /// EVERY ALPN, so it cannot be tested from inside this module: there is
    /// no agent-specific dial to assert about. A source scrape over the
    /// transport crate is the mechanism (the
    /// `grant_denial_reasons_match_the_deny_reason_source` mould) — it
    /// cannot fail at runtime, only at authoring time.
    ///
    /// A replayed sign request would spend a counted budget, and G5 is a
    /// latency gate that will tempt exactly this.
    #[test]
    fn no_transport_path_offers_zero_rtt() {
        // iroh 1.0's 0-RTT API: `Connecting::into_0rtt()` on the dial side,
        // and `Connection::into_0rtt`/`accept_with` shapes on the accept
        // side. `ZeroRttRejected` is the error a 0-RTT stream can carry.
        const FORBIDDEN: &[&str] = &["into_0rtt", "ZeroRttRejected", "zero_rtt", "0rtt("];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../proxenos-ipc/src");
        let mut stack = vec![dir.clone()];
        let mut scanned = 0usize;
        let mut offenders: Vec<String> = Vec::new();
        while let Some(d) = stack.pop() {
            for entry in
                std::fs::read_dir(&d).unwrap_or_else(|e| panic!("read {}: {e}", d.display()))
            {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("read source");
                scanned += 1;
                for (lineno, line) in text.lines().enumerate() {
                    // The doc comment on `ReadError`-adjacent text may name
                    // the API; only CODE counts, so skip comment lines.
                    let trimmed = line.trim_start();
                    if trimmed.starts_with("//") || trimmed.starts_with("///") {
                        continue;
                    }
                    for needle in FORBIDDEN {
                        if line.contains(needle) {
                            offenders.push(format!("{}:{}: {needle}", path.display(), lineno + 1));
                        }
                    }
                }
            }
        }
        assert!(
            scanned > 3,
            "the transport-crate scan found only {scanned} source files — the scrape is broken, \
             not the property"
        );
        assert!(
            offenders.is_empty(),
            "`proxenos/ssh-agent/1` must never ride 0-RTT: a replayed sign request would spend a \
             counted budget (gortyn/4.1 P4-9). Offenders: {offenders:#?}"
        );
    }

    // -------------------------------------------------------------------
    // Cap lockstep with the broker crate
    // -------------------------------------------------------------------

    /// `AGENT_MAX_FRAME_LEN` is defined as the ssh-agent broker's own
    /// `MAX_FRAME_LEN` plus a framing allowance, and this crate takes no
    /// dependency on that one — so the two are kept in lockstep by reading
    /// its source (the `grant_denial_reasons_match_the_deny_reason_source`
    /// mould). A cap bump there without a line here fails CI, instead of
    /// silently truncating the largest frame OpenSSH's agent accepts.
    #[test]
    fn the_agent_caps_track_the_brokers_frame_len() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../proxenos-ssh-agent-broker/src/lib.rs");
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {} for the cap lockstep check: {e}", path.display()));
        let decl = "pub const MAX_FRAME_LEN: usize = ";
        let rest = src
            .split_once(decl)
            .expect("MAX_FRAME_LEN not found — the scrape anchor moved")
            .1;
        let expr = rest.split_once(';').expect("unterminated const").0.trim();
        // The declaration is an arithmetic expression (`256 * 1024`), so it
        // is evaluated rather than parsed as a literal.
        let broker: usize = match expr.split_once('*') {
            Some((a, b)) => {
                a.trim().replace('_', "").parse::<usize>().unwrap()
                    * b.trim().replace('_', "").parse::<usize>().unwrap()
            }
            None => expr.replace('_', "").parse().unwrap(),
        };
        assert_eq!(
            broker, AGENT_MAX_INNER_MESSAGE_LEN,
            "AGENT_MAX_INNER_MESSAGE_LEN must equal the broker's MAX_FRAME_LEN"
        );
        assert_eq!(
            AGENT_MAX_FRAME_LEN as usize,
            broker + 64,
            "AGENT_MAX_FRAME_LEN must be the broker's cap plus the 64-byte framing allowance"
        );
    }

    /// The caps' own literals, frozen. Every other test here names them by
    /// constant and would therefore accept any value; these are wire-visible
    /// forever.
    #[test]
    fn the_agent_cap_literals_are_frozen() {
        assert_eq!(AGENT_OPEN_MAX_LEN, 1_024);
        assert_eq!(AGENT_MAX_FRAME_LEN, 262_208);
        assert_eq!(AGENT_MAX_INNER_MESSAGE_LEN, 262_144);
        assert_eq!(AGENT_PEER_STREAM_LIMIT, 64);
        assert_eq!(AGENT_PEER_CONNECTION_LIMIT, 4);
        assert_eq!(FIRST_FRAME_TIMEOUT, Duration::from_secs(30));
        assert_eq!(PROGRESS_INTERVAL, Duration::from_secs(10));
        assert_eq!(GAP_TIMEOUT, Duration::from_secs(60));
    }

    /// The ONE mapping for [`AgentStreamEnd`], exhaustively — the
    /// `path_kind_str` discipline: these discriminants reach log lines and
    /// (at gortyn/4.2) audit rows, and a seat that printed two spellings of
    /// one value is the drift the function exists to prevent.
    #[test]
    fn the_stream_end_discriminants_are_frozen() {
        let all = [
            (AgentStreamEnd::Fin, "fin"),
            (AgentStreamEnd::Framing, "framing"),
            (AgentStreamEnd::Io, "io"),
            (AgentStreamEnd::MeshClosed, "mesh_closed"),
            (AgentStreamEnd::Local, "local"),
        ];
        for (end, expected) in all {
            assert_eq!(agent_stream_end_str(end), expected);
        }
        let rendered: std::collections::BTreeSet<&str> = all.iter().map(|(_, s)| *s).collect();
        assert_eq!(rendered.len(), all.len(), "discriminants must be distinct");
    }

    /// The frame-error classification: which faults are clean ends, which
    /// are violations answered with a RESET, and what each reports. The
    /// table is what the terminal table's rows rest on.
    #[test]
    fn the_frame_error_classification_table() {
        let cases: Vec<(&str, AgentFrameError, AgentStreamEnd, bool)> = vec![
            (
                "clean eof",
                AgentFrameError::Eof,
                AgentStreamEnd::Fin,
                false,
            ),
            (
                "partial frame at eof",
                AgentFrameError::PartialFrame,
                AgentStreamEnd::Framing,
                true,
            ),
            (
                "over-cap claim",
                AgentFrameError::TooLarge { claimed: 1, cap: 0 },
                AgentStreamEnd::Framing,
                true,
            ),
            (
                "undecodable body",
                AgentFrameError::Decode(prost::DecodeError::new("x")),
                AgentStreamEnd::Framing,
                true,
            ),
            (
                "peer reset",
                AgentFrameError::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset)),
                AgentStreamEnd::Io,
                false,
            ),
        ];
        for (name, err, end, violation) in cases {
            assert_eq!(err.stream_end(), end, "{name}: stream_end");
            assert_eq!(err.is_violation(), violation, "{name}: is_violation");
        }
    }

    // -------------------------------------------------------------------
    // P4-2 — the raw-byte wire vectors
    // -------------------------------------------------------------------
    //
    // **Why bytes and not round-trips.** Every other test here builds a
    // frame with the same prost types it then decodes, so a tag
    // renumbering, a field-type change, or a `oneof` arm moved between tags
    // is invisible to all of them: encoder and decoder move together. This
    // ALPN is append-only from birth and a peer on an older binary is a
    // permanent possibility, so the ENCODING is frozen by committed bytes —
    // the `proxenos-mesh-cert` golden-vector discipline, applied to this
    // wire.
    //
    // The files live at `tests/vectors/ssh-agent/`, beside the crate's other
    // fixtures, but the tests are IN-CRATE rather than a `tests/` binary:
    // the macOS test-binary count is this repo's standing build-time pain
    // and these need no harness of their own. `pub mod ssh_agent` means a
    // future integration test could still reach every type by path.

    /// Fixed inputs. Every committed byte is a pure function of these, so a
    /// regeneration with different inputs is itself a reviewable diff.
    /// A short, recognizable stand-in for an ssh-agent message — NOT a real
    /// protocol message, because this wire carries the inner bytes opaquely
    /// and pinning a real one would imply a parse this layer never performs.
    const VECTOR_INNER: &[u8] = &[11, 0, 0, 0, 1];

    fn vectors_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/ssh-agent")
    }

    /// Every vector: its filename stem and the bytes it must hold.
    fn vector_manifest() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            // The open, fully populated — a sandbox-attributed request.
            ("open-full", open_frame().encode_to_vec()),
            // An ABSENT slot — a host-side or unattributed request, the
            // shape gortyn/4.4's host door sends.
            (
                "open-no-principal",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: None,
                }
                .encode_to_vec(),
            ),
            // A slot whose hash is EMPTY — a raw create has no recipe.
            // Distinct from an absent slot, and the distinction is on the
            // wire.
            (
                "open-empty-hash",
                AgentOpenFrame {
                    correlation_id: CORRELATION.into(),
                    principal: Some(AttestedPrincipalProto {
                        sandbox_id: SANDBOX.into(),
                        recipe_content_hash: String::new(),
                    }),
                }
                .encode_to_vec(),
            ),
            (
                "decision-accepted",
                AgentDecision {
                    body: Some(agent_decision::Body::Accepted(AgentAccepted {})),
                }
                .encode_to_vec(),
            ),
            (
                "decision-refused",
                AgentDecision {
                    body: Some(agent_decision::Body::Refused(AgentRefused {
                        reason: "no_matching_grant".into(),
                    })),
                }
                .encode_to_vec(),
            ),
            (
                "frame-request",
                request_frame(VECTOR_INNER.to_vec()).encode_to_vec(),
            ),
            (
                "frame-reply",
                AgentFrame {
                    body: Some(agent_frame::Body::Reply(AgentReply {
                        message: VECTOR_INNER.to_vec(),
                    })),
                }
                .encode_to_vec(),
            ),
            (
                "frame-refused",
                AgentFrame {
                    body: Some(agent_frame::Body::Refused(AgentRefused {
                        reason: "prompt_unavailable".into(),
                    })),
                }
                .encode_to_vec(),
            ),
            (
                "frame-progress",
                AgentFrame {
                    body: Some(agent_frame::Body::Progress(AgentProgress {})),
                }
                .encode_to_vec(),
            ),
        ]
    }

    /// The live pin: every committed file is byte-identical to what this
    /// tree's encoder produces from the fixed inputs.
    #[test]
    fn agent_wire_vectors_are_byte_identical() {
        for (stem, expected) in vector_manifest() {
            let path = vectors_dir().join(format!("{stem}.bin"));
            let committed = std::fs::read(&path).unwrap_or_else(|e| {
                panic!(
                    "read {}: {e} — run `regenerate_agent_wire_vectors -- --ignored` and \
                     review the diff as a WIRE change",
                    path.display()
                )
            });
            assert_eq!(
                committed, expected,
                "{stem}: the committed encoding changed. `proxenos/ssh-agent/1` is \
                 append-only from birth, so this is a wire break unless the change is \
                 purely additive and deliberate."
            );
        }
    }

    /// The decode half, stated per message so a renumbered tag cannot hide
    /// behind a byte-compare that was regenerated alongside it. The PAIR of
    /// these two tests is the claim: a byte-compare alone passes against a
    /// decoder that stopped understanding the bytes, and a decode alone
    /// passes against a renumbered tag.
    #[test]
    fn agent_wire_vectors_decode_to_their_messages() {
        let read = |stem: &str| {
            std::fs::read(vectors_dir().join(format!("{stem}.bin"))).expect("read vector")
        };

        let full = AgentOpenFrame::decode(read("open-full").as_slice()).expect("open-full");
        assert_eq!(full.correlation_id, CORRELATION);
        let principal = full.principal.expect("open-full carries a slot");
        assert_eq!(principal.sandbox_id, SANDBOX);
        assert_eq!(principal.recipe_content_hash, HASH);
        // And the committed bytes are a VALID open under the field rules —
        // the vectors are executable, not decorative.
        assert!(
            decode_open(AgentOpenFrame::decode(read("open-full").as_slice()).unwrap()).is_some()
        );

        let bare = AgentOpenFrame::decode(read("open-no-principal").as_slice())
            .expect("open-no-principal");
        assert!(
            bare.principal.is_none(),
            "an absent slot must decode ABSENT, not as an empty slot — the two mean \
             different things (host-side versus a sandbox with no recipe)"
        );
        assert!(decode_open(bare).is_some());

        let empty_hash =
            AgentOpenFrame::decode(read("open-empty-hash").as_slice()).expect("open-empty-hash");
        let principal = empty_hash
            .clone()
            .principal
            .expect("open-empty-hash carries a slot");
        assert_eq!(principal.sandbox_id, SANDBOX);
        assert!(principal.recipe_content_hash.is_empty());
        assert!(decode_open(empty_hash).is_some());

        assert!(matches!(
            AgentDecision::decode(read("decision-accepted").as_slice())
                .expect("decision-accepted")
                .body,
            Some(agent_decision::Body::Accepted(_))
        ));
        assert!(matches!(
            AgentDecision::decode(read("decision-refused").as_slice())
                .expect("decision-refused")
                .body,
            Some(agent_decision::Body::Refused(AgentRefused { ref reason }))
                if reason == "no_matching_grant"
        ));

        assert!(matches!(
            AgentFrame::decode(read("frame-request").as_slice())
                .expect("frame-request")
                .body,
            Some(agent_frame::Body::Request(AgentRequest { ref message }))
                if message.as_slice() == VECTOR_INNER
        ));
        assert!(matches!(
            AgentFrame::decode(read("frame-reply").as_slice())
                .expect("frame-reply")
                .body,
            Some(agent_frame::Body::Reply(AgentReply { ref message }))
                if message.as_slice() == VECTOR_INNER
        ));
        assert!(matches!(
            AgentFrame::decode(read("frame-refused").as_slice())
                .expect("frame-refused")
                .body,
            Some(agent_frame::Body::Refused(AgentRefused { ref reason }))
                if reason == "prompt_unavailable"
        ));
        assert!(matches!(
            AgentFrame::decode(read("frame-progress").as_slice())
                .expect("frame-progress")
                .body,
            Some(agent_frame::Body::Progress(_))
        ));
    }

    /// The open cap's arithmetic, against the ENCODING rather than a
    /// remembered number: the maximal DEFINED open is far under
    /// [`AGENT_OPEN_MAX_LEN`], and the headroom is what lets an appended
    /// `/1` field ride without a wire break.
    #[test]
    fn the_maximal_defined_open_is_well_under_its_cap() {
        let maximal = open_frame().encode_to_vec();
        assert_eq!(
            maximal.len(),
            144,
            "the normative surface COMPUTES 144 bytes for the maximal defined open — a \
             36-byte correlation id, a 36-byte sandbox id, a 64-byte hash, and 8 bytes \
             of tags and lengths. A change here means that computation is stale."
        );
        assert!(
            (maximal.len() as u32) < AGENT_OPEN_MAX_LEN,
            "the cap must leave room for permitted unknown fields"
        );
    }

    /// A maximal `AgentRequest`'s prost overhead is the 8 bytes the
    /// normative surface computes — two tag bytes and two 3-byte length
    /// varints — which is what the 64-byte framing allowance is sized
    /// against.
    #[test]
    fn a_maximal_request_carries_the_computed_prost_overhead() {
        let maximal = request_frame(vec![0u8; AGENT_MAX_INNER_MESSAGE_LEN]).encode_to_vec();
        let overhead = maximal.len() - AGENT_MAX_INNER_MESSAGE_LEN;
        assert_eq!(
            overhead, 8,
            "the normative surface computes 8 bytes of prost overhead for a maximal \
             request; the 64-byte framing allowance is sized against it"
        );
    }

    /// Write every vector. `#[ignore]`d so it never runs in the gate:
    /// these bytes are a wire contract, and a diff in them is reviewed as a
    /// wire break rather than accepted as a fixture refresh.
    #[test]
    #[ignore = "regenerates the committed wire vectors; run deliberately"]
    fn regenerate_agent_wire_vectors() {
        let dir = vectors_dir();
        std::fs::create_dir_all(&dir).expect("create the vectors dir");
        for (stem, bytes) in vector_manifest() {
            let path = dir.join(format!("{stem}.bin"));
            std::fs::write(&path, &bytes)
                .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
            println!("wrote {} ({} bytes)", path.display(), bytes.len());
        }
    }

    // -------------------------------------------------------------------
    // P4-6 — a violation is a RESET, over the REAL adapter
    // -------------------------------------------------------------------

    async fn agent_endpoint_pair() -> (
        proxenos_ipc::IrohTransport,
        proxenos_ipc::IrohTransport,
        Arc<RwLock<AuthorizedSet>>,
    ) {
        use proxenos_ipc::{AdmissionHook, IrohTransport};
        use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};

        fn member(id: [u8; 32], device: &str) -> CertPayload {
            CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: device.to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: crate::supervisor::now_unix() + 30 * 86_400,
                format_version: 0, // stamped by mint
                // Keyed: the keyless rule (coordinator-roles part 1) refuses a member
                // with an empty slot on every protocol but coordination.
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                transport_key_kind: 0, // stamped by mint
                not_before_unix: 0,
                key_provenance: 0,       // stamped by mint
                issuer_key_sec1: vec![], // stamped by mint
            }
        }
        fn secret() -> iroh::SecretKey {
            let mut seed = [0u8; 32];
            rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
            iroh::SecretKey::from_bytes(&seed)
        }

        let (sk_s, sk_c) = (secret(), secret());
        let (id_s, id_c) = (*sk_s.public().as_bytes(), *sk_c.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member(id_s, "00000000-0000-4000-8000-0000000000e1"))
                .unwrap(),
            root.mint(member(id_c, "00000000-0000-4000-8000-0000000000e2"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            crate::supervisor::now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let authorized = Arc::new(RwLock::new(set));

        let server = IrohTransport::bind_local(
            sk_s,
            vec![crate::SSH_AGENT_ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap()
        .0;
        let client = IrohTransport::bind_local(
            sk_c,
            vec![crate::SSH_AGENT_ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap()
        .0;
        (server, client, authorized)
    }

    /// A FIN the real adapter has received remains EOF after this seat closes
    /// the connection. Local close does not turn every readable ending into an
    /// I/O error; the attribution pin above deliberately covers that result.
    #[tokio::test]
    async fn a_received_fin_remains_eof_after_local_close_over_the_real_adapter() {
        use proxenos_ipc::MeshTransport as _;

        let (server, client, _authorized) = agent_endpoint_pair().await;
        let peer = server.local_id();
        let hints = server.bound_sockets();
        let (accepted, dialed) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(
                server.accept(),
                client.dial_for_test(peer, &hints, crate::SSH_AGENT_ALPN)
            )
        })
        .await
        .expect("the endpoint pair connects");
        let accepted = accepted.unwrap().into_conn_for_test();
        let dialed = dialed.unwrap();
        let mut sender = dialed.open_stream().await.unwrap();
        sender.write_all(b"x").await.unwrap();
        sender.shutdown().await.unwrap();
        let mut receiver = tokio::time::timeout(Duration::from_secs(10), accepted.accept_stream())
            .await
            .expect("the primed stream arrives")
            .unwrap();
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), receiver.read_to_end(&mut bytes))
            .await
            .expect("the peer's FIN arrives")
            .unwrap();
        assert_eq!(bytes, b"x");
        accepted.close(crate::CLOSE_SHUTDOWN, b"shutdown");
        let mut one = [0u8; 1];
        assert_eq!(
            receiver.read(&mut one).await.unwrap(),
            0,
            "noq preserves the received FIN across a local connection close"
        );
    }

    /// Every in-module test above runs over [`PlainMeshStream`], whose
    /// `reset()` is a recorded flag — so **none of them can discriminate
    /// the reset**: neutering `AgentWire::reset` leaves them all green.
    /// That is precisely why P4-6 forbids a fake stream here and the pin
    /// below runs two REAL iroh endpoints.
    ///
    /// The claim: a wire violation on an accepted stream makes the peer
    /// observe a transport RESET (`ConnectionReset`), never an orderly
    /// `eof`. An over-cap length claim is the violation, because it is the
    /// one a peer can commit without the serving side having to decode
    /// anything.
    #[tokio::test]
    async fn a_violation_resets_the_stream_over_the_real_adapter() {
        use proxenos_ipc::MeshTransport as _;

        let (server, client, authorized) = agent_endpoint_pair().await;
        let id_s = server.local_id();
        let hints = server.bound_sockets();

        // The serving side: one real accepted stream through the module's
        // own serve path.
        let (handler, _observed) = StubHandler::accepting(vec![]);
        let authorized_srv = authorized.clone();
        let serving = tokio::spawn(async move {
            let conn = server.accept().await.expect("accept").into_conn_for_test();
            let stream = conn.accept_stream().await.expect("accept_stream");
            let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
            let slot = slots.try_acquire().unwrap();
            let (tx, _rx) = mpsc::channel(16);
            serve_one_agent_stream(
                AgentWire::new(stream),
                conn.peer_id(),
                ConnKey {
                    peer: conn.peer_id(),
                    id: 1,
                },
                handler,
                authorized_srv,
                tx,
                slot,
                CancellationToken::new(),
            )
            .await;
            // Hold the endpoint up until the dialer has observed the
            // ending, so an endpoint drop cannot masquerade as the reset.
            tokio::time::sleep(Duration::from_secs(3)).await;
            conn
        });

        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            client.dial_for_test(id_s, &hints, crate::SSH_AGENT_ALPN),
        )
        .await
        .expect("dial must not hang")
        .expect("a member reaches the configured tenant");
        let mut stream = conn.open_stream().await.expect("open_stream");

        // A valid open, and the acceptance read back — so the stream is
        // genuinely ACCEPTED when the violation lands.
        stream.write_all(&framed(&open_frame())).await.unwrap();
        stream.flush().await.unwrap();
        let mut header = [0u8; 4];
        tokio::time::timeout(Duration::from_secs(10), stream.read_exact(&mut header))
            .await
            .expect("the decision must arrive")
            .unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
        stream.read_exact(&mut body).await.unwrap();
        assert!(
            matches!(
                AgentDecision::decode(body.as_slice()).unwrap().body,
                Some(agent_decision::Body::Accepted(_))
            ),
            "the fixture must reach the ACCEPTED state before the violation"
        );

        // The violation: a length claim above the post-decision cap.
        stream
            .write_all(&framed_claim(AGENT_MAX_FRAME_LEN + 1, b"x"))
            .await
            .unwrap();
        stream.flush().await.unwrap();

        // THE assertion. Not "the stream ended" — which a clean FIN also
        // satisfies, and which is what the pre-4.1 drop-is-finish behaviour
        // produced — but specifically a transport RESET.
        let mut one = [0u8; 1];
        let observed = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut one))
            .await
            .expect("the ending must arrive");
        let err = observed.expect_err(
            "a wire violation must make the peer observe a RESET, never an orderly eof — \
             `io`, not `eof`, in the terminal table's own vocabulary",
        );
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::ConnectionReset,
            "the violation must surface as ConnectionReset, got {err:?}"
        );
        drop(serving.await.unwrap());
    }

    /// gortyn/4.6 review F-59: the DIALER-side twin of the test above. When
    /// the forwarding door detects a violation (a reply of the wrong type)
    /// it resets through `AgentClientStream::reset`; over two REAL
    /// endpoints the key-holding seat must then record `io` — never the
    /// `eof` a neutered reset (the stream merely dropped, which FINishes)
    /// would give it. The control stream is dropped without a reset and
    /// records `eof`.
    #[tokio::test]
    async fn a_dialer_reset_reaches_the_key_holding_seat_as_io_over_the_real_adapter() {
        use proxenos_ipc::MeshTransport as _;

        let (server, client, authorized) = agent_endpoint_pair().await;
        let id_s = server.local_id();
        let hints = server.bound_sockets();
        let (handler, observed) = StubHandler::accepting(vec![]);
        let serving = tokio::spawn(async move {
            let conn = server.accept().await.expect("accept").into_conn_for_test();
            let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
            let (tx, _rx) = mpsc::channel(16);
            for id in 1..=2 {
                let stream = conn.accept_stream().await.expect("accept_stream");
                serve_one_agent_stream(
                    AgentWire::new(stream),
                    conn.peer_id(),
                    ConnKey {
                        peer: conn.peer_id(),
                        id,
                    },
                    handler.clone(),
                    authorized.clone(),
                    tx.clone(),
                    slots.try_acquire().unwrap(),
                    CancellationToken::new(),
                )
                .await;
            }
            // Hold the endpoint until the dialer is done, so an endpoint
            // drop cannot stand in for either ending.
            tokio::time::sleep(Duration::from_secs(3)).await;
            conn
        });

        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            client.dial_for_test(id_s, &hints, crate::SSH_AGENT_ALPN),
        )
        .await
        .expect("dial must not hang")
        .expect("a member reaches the configured tenant");
        for reset in [true, false] {
            let stream = conn.open_stream().await.expect("open_stream");
            let mut dialed = handshake(&*conn, stream, &agent_open(), false)
                .await
                .expect("the stream is accepted");
            if reset {
                dialed.stream.reset();
            }
            drop(dialed);
            let expected = if reset {
                AgentStreamEnd::Io
            } else {
                AgentStreamEnd::Fin
            };
            let seen =
                until(|| observed.lock().unwrap().ended.last() == Some(&(expected, 0))).await;
            assert!(
                seen,
                "reset={reset}: the key-holding seat must record {expected:?}, saw {:?}",
                observed.lock().unwrap().ended
            );
        }
        drop(serving.await.unwrap());
    }

    /// The in-module companion, so a neutered `reset()` cannot pass the
    /// whole module: every violation ROW is asserted to have ASKED for a
    /// reset. This is the cheap, exhaustive half — it says nothing about
    /// what a peer observed (see the real-adapter test above for that), but
    /// it does cover every row rather than one.
    #[tokio::test]
    async fn every_violation_row_asks_for_a_reset() {
        // Each case: a description, and the bytes that commit the violation
        // on an already-accepted stream.
        let cases: Vec<(&str, Vec<u8>)> = vec![
            (
                "an over-cap length claim",
                framed_claim(AGENT_MAX_FRAME_LEN + 1, b"x"),
            ),
            (
                "a frame that does not decode as an AgentFrame",
                // Tag 1 declared as a length-delimited message, whose body
                // is not a valid AgentRequest: a 5-byte length with 1 byte.
                framed_claim(3, &[(1u8 << 3) | 2, 5, 0xFF]),
            ),
            (
                "a server-only arm in an illegal direction",
                framed(&AgentFrame {
                    body: Some(agent_frame::Body::Progress(AgentProgress {})),
                }),
            ),
            (
                "an inner message above the broker's cap",
                framed(&request_frame(vec![1u8; AGENT_MAX_INNER_MESSAGE_LEN + 1])),
            ),
            ("an empty inner message", framed(&request_frame(Vec::new()))),
        ];
        for (name, violation) in cases {
            let (client, server) = tokio::io::duplex(1 << 20);
            let wrapped = PlainMeshStream::new(server);
            let observer = wrapped.reset_observer();
            let (tx, _events) = mpsc::channel(16);
            let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
            let slot = slots.try_acquire().unwrap();
            let (handler, _obs) = StubHandler::accepting(vec![]);
            let task = tokio::spawn(async move {
                serve_one_agent_stream(
                    AgentWire::new(Box::new(wrapped)),
                    [2u8; 32],
                    ConnKey {
                        peer: [2u8; 32],
                        id: 1,
                    },
                    handler,
                    Arc::new(RwLock::new(AuthorizedSet::default())),
                    tx,
                    slot,
                    CancellationToken::new(),
                )
                .await;
            });
            let mut client = client;
            client.write_all(&framed(&open_frame())).await.unwrap();
            client.flush().await.unwrap();
            let mut header = [0u8; 4];
            client.read_exact(&mut header).await.unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut body).await.unwrap();
            client.write_all(&violation).await.unwrap();
            client.flush().await.unwrap();
            let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
            assert!(
                observer.load(std::sync::atomic::Ordering::SeqCst),
                "{name}: a violation row must RESET the stream, never let it FIN"
            );
        }
    }

    /// The complement, and the half that makes the test above discriminating
    /// rather than vacuous: a CLEAN ending must NOT reset. A pair that only
    /// checked "violations reset" would pass against a module that reset
    /// unconditionally, which would report every orderly end as `io`.
    #[tokio::test]
    async fn a_clean_ending_does_not_reset() {
        for (name, outcome) in [
            ("a dialer FIN on a frame boundary", None),
            ("the handler's own End", Some(AgentOutcome::End)),
            (
                "the handler's own RefusedThenEnd",
                Some(AgentOutcome::RefusedThenEnd {
                    reason: "no_matching_grant".into(),
                }),
            ),
        ] {
            let (client, server) = tokio::io::duplex(1 << 20);
            let wrapped = PlainMeshStream::new(server);
            let observer = wrapped.reset_observer();
            let (tx, _events) = mpsc::channel(16);
            let slots = Arc::new(AgentPeerSlots::new(AGENT_PEER_STREAM_LIMIT));
            let slot = slots.try_acquire().unwrap();
            let (handler, _obs) = StubHandler::accepting(outcome.into_iter().collect::<Vec<_>>());
            let task = tokio::spawn(async move {
                serve_one_agent_stream(
                    AgentWire::new(Box::new(wrapped)),
                    [4u8; 32],
                    ConnKey {
                        peer: [4u8; 32],
                        id: 1,
                    },
                    handler,
                    Arc::new(RwLock::new(AuthorizedSet::default())),
                    tx,
                    slot,
                    CancellationToken::new(),
                )
                .await;
            });
            let mut client = client;
            client.write_all(&framed(&open_frame())).await.unwrap();
            client.flush().await.unwrap();
            let mut header = [0u8; 4];
            client.read_exact(&mut header).await.unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
            client.read_exact(&mut body).await.unwrap();
            if name != "a dialer FIN on a frame boundary" {
                client
                    .write_all(&framed(&request_frame(b"sign".to_vec())))
                    .await
                    .unwrap();
                client.flush().await.unwrap();
            }
            drop(client);
            let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
            assert!(
                !observer.load(std::sync::atomic::Ordering::SeqCst),
                "{name}: a clean ending must NOT reset — otherwise every orderly end \
                 would be reported `io` instead of `eof`/`local`"
            );
        }
    }

    // -------------------------------------------------------------------
    // P4-8 — the idle-timeout MEASUREMENT
    // -------------------------------------------------------------------

    /// **The measurement, not a claim.** The tree said two things about a
    /// silent accepted stream and they could not both be the whole truth:
    ///
    /// - `inference.rs`: "the iroh ~30 s QUIC idle timeout is NOT
    ///   overridden and keepalive pingers exist only on presence
    ///   connections — model load and long prefill are silent windows that
    ///   WOULD kill a naive stream".
    /// - `ssh.rs`: "iroh keeps a reachable connection alive below this
    ///   protocol, so its transport idle timeout cannot reclaim a stream
    ///   whose opener never sends the first frame".
    ///
    /// Reading the pinned deps says why both sentences are locally
    /// defensible and which conclusion is wrong: noq's `TransportConfig`
    /// default sets `max_idle_timeout = 30 s` (RFC 9308 §3.2) and iroh
    /// 1.0.1's `QuicTransportConfigBuilder::new` then sets
    /// `keep_alive_interval = 5 s` and `default_path_keep_alive_interval =
    /// 5 s` (`iroh/src/endpoint/quic.rs`). So the 30 s idle timeout is real
    /// and unoverridden — and it never fires on a REACHABLE peer, because
    /// the transport itself sends PINGs under the application. Nothing
    /// about the application's silence matters.
    ///
    /// That is a hypothesis until executed, which is what this does: one
    /// accepted stream, silent in BOTH directions, on a connection with no
    /// other traffic, held well past the idle timeout — then a byte, to
    /// prove the stream is still alive rather than merely un-errored.
    ///
    /// Opt-in (`PROXENOS_LIVE_IDLE_TIMEOUT_MEASUREMENT=1`) because it
    /// deliberately spends real wall-clock seconds past a 30 s timeout; the
    /// default gate must stay fast. Direct path only — a relayed leg needs
    /// a live relay and is a fleet observation, not a hermetic one.
    #[tokio::test]
    async fn measure_a_silent_accepted_stream_against_the_quic_idle_timeout() {
        use proxenos_ipc::{AdmissionHook, IrohTransport, MeshTransport as _};
        use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};

        if std::env::var_os("PROXENOS_LIVE_IDLE_TIMEOUT_MEASUREMENT").is_none() {
            eprintln!(
                "DEFERRED[opt-in]: set PROXENOS_LIVE_IDLE_TIMEOUT_MEASUREMENT=1 to run the \
                 gortyn/4.1 P4-8 idle-timeout measurement (spends ~80 s of wall clock)"
            );
            return;
        }

        /// Comfortably past noq's 30 s `max_idle_timeout`, and past two
        /// 30 s windows, so a single missed timer cannot be mistaken for
        /// survival.
        const SILENCE: Duration = Duration::from_secs(75);

        fn member(id: [u8; 32], device: &str) -> CertPayload {
            CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: device.to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: crate::supervisor::now_unix() + 30 * 86_400,
                format_version: 0,
                // Keyed: the keyless rule (coordinator-roles part 1) refuses a member
                // with an empty slot on every protocol but coordination.
                capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                    .public_bytes()
                    .to_vec(),
                transport_key_kind: 0,
                not_before_unix: 0,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            }
        }
        fn secret() -> iroh::SecretKey {
            let mut seed = [0u8; 32];
            rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
            iroh::SecretKey::from_bytes(&seed)
        }

        let (sk_s, sk_c) = (secret(), secret());
        let (id_s, id_c) = (*sk_s.public().as_bytes(), *sk_c.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member(id_s, "00000000-0000-4000-8000-0000000000f1"))
                .unwrap(),
            root.mint(member(id_c, "00000000-0000-4000-8000-0000000000f2"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign");
        let authorized = Arc::new(RwLock::new(
            AuthorizedSet::from_snapshot(
                &snapshot,
                &root.root_public_sec1(),
                crate::supervisor::now_unix(),
                VerifierPolicy::AllowDevSoftware,
            )
            .unwrap(),
        ));
        let server = IrohTransport::bind_local(
            sk_s,
            vec![crate::SSH_AGENT_ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap()
        .0;
        let client = IrohTransport::bind_local(
            sk_c,
            vec![crate::SSH_AGENT_ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap()
        .0;
        let hints = server.bound_sockets();

        // ---- Leg A: SILENT in both directions, no application traffic at
        // all after the stream is established.
        //
        // The DIALER opens the stream and sends the priming byte, because
        // QUIC streams are lazy: the peer's `accept_stream` completes only
        // once the first bytes arrive. The serving side then reads that
        // byte, stays silent for the whole window, and writes one byte at
        // the end — so the silence is genuinely bidirectional and the final
        // byte is what proves the stream still CARRIES data rather than
        // merely being un-errored.
        // `observed` is not optional bookkeeping — it is what keeps this a
        // MEASUREMENT rather than an instrument fault. The serving
        // `IrohTransport` is moved into this task and drops when the task
        // returns; an endpoint drop closes the connection abruptly, so
        // without this handshake the final byte can be written into a
        // connection that is torn down before it flushes, and the dialer
        // reads nothing for a reason that has nothing to do with the idle
        // timeout. (Observed on the first run: `server_still_writable =
        // true` with `no byte within the window` — a QUIC `write_all`
        // succeeds into a local send buffer and says nothing about
        // delivery.)
        let (observed_tx, observed_rx) = tokio::sync::oneshot::channel::<()>();
        let serving = tokio::spawn(async move {
            let conn = server.accept().await.expect("accept").into_conn_for_test();
            let mut stream = conn.accept_stream().await.expect("accept_stream");
            let mut one = [0u8; 1];
            stream
                .read_exact(&mut one)
                .await
                .expect("the dialer's priming byte");
            assert_eq!(&one, b"A");
            tokio::time::sleep(SILENCE).await;
            let alive = stream.write_all(b"Z").await.is_ok() && stream.flush().await.is_ok();
            let _ = observed_rx.await;
            (conn, alive)
        });

        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            client.dial_for_test(id_s, &hints, crate::SSH_AGENT_ALPN),
        )
        .await
        .expect("dial")
        .expect("dial");
        let mut stream = conn.open_stream().await.expect("open_stream");
        let mut one = [0u8; 1];
        stream.write_all(b"A").await.expect("prime");
        stream.flush().await.expect("flush");

        let opened_path = conn.path().path_kind;
        let started = std::time::Instant::now();
        let after_silence =
            tokio::time::timeout(SILENCE + Duration::from_secs(20), stream.read(&mut one)).await;
        let elapsed = started.elapsed();
        let _ = observed_tx.send(());
        let (conn_srv, writable) = serving.await.unwrap();

        let read_outcome = match &after_silence {
            Err(_) => "no byte within the window".to_string(),
            Ok(Err(e)) => format!("io error: {:?}", e.kind()),
            Ok(Ok(0)) => "eof".to_string(),
            Ok(Ok(n)) => format!("{n} byte(s): {:?}", &one[..*n]),
        };

        // The record. Printed rather than asserted into a file so the
        // evidence JSONL is assembled from an accepted-tree run, never from
        // whatever a local run happened to produce.
        println!("== gortyn/4.1 P4-8 idle-timeout measurement ==");
        println!("iroh 1.0.1 / noq 1.0.1, loopback, RelayMode::Disabled");
        println!("  noq TransportConfig::default max_idle_timeout = 30s (RFC 9308 3.2)");
        println!("  iroh QuicTransportConfigBuilder::new keep_alive_interval = 5s");
        println!("  iroh default_path_keep_alive_interval = 5s, PATH_MAX_IDLE_TIMEOUT = 15s");
        println!("  silence_secs = {}", SILENCE.as_secs());
        println!("  path_kind_at_open = {}", path_kind_str(opened_path));
        println!(
            "  path_kind_at_close = {}",
            path_kind_str(conn_srv.path().path_kind)
        );
        println!("  elapsed_secs = {:.1}", elapsed.as_secs_f64());
        println!("  server_still_writable = {writable}");
        println!("  dialer_read_after_silence = {read_outcome}");

        // The assertion the tree's comments disagreed about. A silent
        // accepted stream on a REACHABLE peer survives the QUIC idle
        // timeout, because the transport's own 5 s keep-alive resets it
        // under the application.
        assert!(
            writable,
            "a silent accepted stream must survive the idle timeout on a reachable peer \
             — the transport's own keep-alive resets it under the application"
        );
        assert!(
            matches!(after_silence, Ok(Ok(1))),
            "and the stream must still CARRY a byte afterwards, not merely be un-errored: \
             {read_outcome}"
        );
        assert!(
            elapsed >= SILENCE,
            "the measurement must actually have spent the silence: {elapsed:?}"
        );
    }

    // -------------------------------------------------------------------
    // P4-44 — the dial leg (gortyn/4.3; 4.1 deferred its evidence here)
    // -------------------------------------------------------------------

    /// Generous outer bound for dial-completing awaits (the ssh dial leg's).
    const PATIENCE: Duration = Duration::from_secs(15);
    type Closes = Arc<Mutex<Vec<(u32, Vec<u8>)>>>;

    fn random_secret() -> iroh::SecretKey {
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        iroh::SecretKey::from_bytes(&seed)
    }

    /// A two-member set over one dev root: the dial-side membership gate
    /// applies symmetrically, so BOTH transports' hooks verify it.
    fn two_member_set(a: MeshId, b: MeshId) -> AuthorizedSet {
        use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};
        let root = MeshRoot::generate();
        let member = |id: MeshId, device: &str| CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            not_after_unix: crate::supervisor::now_unix() + 30 * 86_400,
            // Keyed: the keyless rule (coordinator-roles part 1) refuses a
            // member with an empty slot on every protocol but coordination.
            capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                .public_bytes()
                .to_vec(),
            ..Default::default()
        };
        let certs = vec![
            root.mint(member(a, "00000000-0000-4000-8000-0000000000aa"))
                .unwrap(),
            root.mint(member(b, "00000000-0000-4000-8000-0000000000bb"))
                .unwrap(),
        ];
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            crate::supervisor::now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    /// A `MeshConn` whose `open_stream` hands out pre-seeded in-memory
    /// streams — the cached connection from the DIALER's side. Empty = a
    /// dying conn: `open_stream` errs, the fall-through trigger.
    struct DialerConn {
        streams: Mutex<Vec<Box<dyn MeshStream>>>,
        closes: Closes,
        /// What `rx_datagrams` reports; a test bumps it to say "heard".
        rx: std::sync::atomic::AtomicU64,
        /// Once set, `closed()` resolves at once (the peer closed the conn).
        peer_closed: std::sync::atomic::AtomicBool,
        /// How long `open_stream` takes, in milliseconds.
        open_ms: std::sync::atomic::AtomicU64,
    }

    impl DialerConn {
        fn new(streams: Vec<Box<dyn MeshStream>>) -> (Arc<Self>, Closes) {
            let closes = Arc::new(Mutex::new(Vec::new()));
            (
                Arc::new(Self {
                    streams: Mutex::new(streams),
                    closes: closes.clone(),
                    rx: Default::default(),
                    peer_closed: Default::default(),
                    open_ms: Default::default(),
                }),
                closes,
            )
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for DialerConn {
        fn peer_id(&self) -> MeshId {
            [9u8; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            SSH_AGENT_ALPN.to_vec()
        }
        fn path(&self) -> proxenos_ipc::PathMetrics {
            proxenos_ipc::PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            self.rx.load(Ordering::SeqCst)
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
            let takes = self.open_ms.load(Ordering::SeqCst);
            if takes > 0 {
                tokio::time::sleep(Duration::from_millis(takes)).await;
            }
            // Guard dropped before any await (Send-future discipline).
            let next = self.streams.lock().unwrap().pop();
            next.ok_or_else(|| proxenos_ipc::MeshError::Stream("seeded streams exhausted".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> proxenos_ipc::CloseCause {
            if self.peer_closed.load(Ordering::SeqCst) {
                return proxenos_ipc::CloseCause::Peer {
                    code: 0,
                    reason: b"closed".to_vec(),
                };
            }
            std::future::pending().await
        }
    }

    fn agent_open() -> AgentOpen {
        AgentOpen {
            correlation_id: CORRELATION.into(),
            principal: Some(AttestedPrincipal {
                sandbox_id: SANDBOX.into(),
                recipe_content_hash: HASH.into(),
            }),
        }
    }

    /// gortyn/4.6 review F-17: a wire violation on the DECISION frame is the
    /// key-holding seat's fault, not the path's. The dialer resets and
    /// answers `Protocol` — which the forwarding door closes `framing` —
    /// while a plain FIN before any decision stays `Unreachable`, unreset.
    #[tokio::test]
    async fn a_violating_decision_is_a_protocol_error_and_resets() {
        // (row, what K writes after reading the open; None = FIN).
        let cases: Vec<(&str, Option<Vec<u8>>)> = vec![
            (
                "an empty decision",
                Some(framed(&AgentDecision { body: None })),
            ),
            (
                "an over-cap decision claim",
                Some(framed_claim(AGENT_OPEN_MAX_LEN + 1, b"x")),
            ),
            (
                "a decision that does not decode",
                Some(framed_claim(3, &[(1u8 << 3) | 2, 5, 0xFF])),
            ),
            ("a FIN before any decision", None),
        ];
        for (row, answer) in cases {
            let (theirs, ours) = tokio::io::duplex(1 << 16);
            let wrapped = PlainMeshStream::new(ours);
            let observer = wrapped.reset_observer();
            let (conn, _closes) = DialerConn::new(vec![]);
            let far = tokio::spawn(async move {
                let mut theirs = theirs;
                let mut header = [0u8; 4];
                theirs.read_exact(&mut header).await.unwrap();
                let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
                theirs.read_exact(&mut body).await.unwrap();
                if let Some(bytes) = answer {
                    theirs.write_all(&bytes).await.unwrap();
                }
                theirs.shutdown().await.unwrap();
                theirs
            });
            let result = tokio::time::timeout(
                PATIENCE,
                handshake(&*conn, Box::new(wrapped), &agent_open(), true),
            )
            .await
            .unwrap_or_else(|_| panic!("{row}: the handshake must finish"));
            let reset = observer.load(std::sync::atomic::Ordering::SeqCst);
            if row == "a FIN before any decision" {
                assert!(
                    matches!(result, Err(MeshCallError::Unreachable(_))),
                    "{row}: a path fault stays Unreachable"
                );
                assert!(!reset, "{row}: a clean end is not reset");
            } else {
                assert!(
                    matches!(result, Err(MeshCallError::Protocol(_))),
                    "{row}: a violating decision is Protocol, got {:?}",
                    result.map(|_| ())
                );
                assert!(reset, "{row}: a violating decision resets");
            }
            drop(far.await.unwrap());
        }
    }

    /// gortyn/4.6 review F-56, the dialer: the open's write AND the
    /// decision's read sit under ONE first-frame deadline. A key-holding
    /// seat that reads the open and never answers, and one that never reads
    /// at all (so the write parks on flow control), both end in
    /// `Unreachable` at exactly `FIRST_FRAME_TIMEOUT` — never a parked local
    /// client.
    #[tokio::test(start_paused = true)]
    async fn a_silent_key_holding_seat_times_the_handshake_out() {
        for reads_the_open in [true, false] {
            // 4 bytes of buffer: a far end that never reads parks the write.
            let (theirs, ours) = tokio::io::duplex(if reads_the_open { 1 << 16 } else { 4 });
            let far = tokio::spawn(async move {
                let mut theirs = theirs;
                if reads_the_open {
                    let mut header = [0u8; 4];
                    theirs.read_exact(&mut header).await.unwrap();
                    let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
                    theirs.read_exact(&mut body).await.unwrap();
                }
                std::future::pending::<()>().await;
            });
            let (conn, closes) = DialerConn::new(vec![]);
            let started = tokio::time::Instant::now();
            // The outer bound only turns a missing deadline into a failure
            // rather than a hang.
            let result = tokio::time::timeout(
                FIRST_FRAME_TIMEOUT * 2,
                handshake(
                    &*conn,
                    Box::new(PlainMeshStream::new(ours)),
                    &agent_open(),
                    true,
                ),
            )
            .await
            .unwrap_or_else(|_| panic!("reads_the_open={reads_the_open}: no deadline fired"));
            assert!(
                matches!(&result, Err(MeshCallError::Unreachable(m)) if m.contains("timed out")),
                "reads_the_open={reads_the_open}: got {:?}",
                result.map(|_| ())
            );
            assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT);
            // P4-5, "ends that stream ONLY" (future/0140): the timeout is not
            // authority to close the connection the stream rode.
            assert!(
                closes.lock().unwrap().is_empty(),
                "reads_the_open={reads_the_open}: a first-frame timeout ends THAT stream \
                 only — the connection must not be closed: {:?}",
                closes.lock().unwrap()
            );
            far.abort();
        }
    }

    /// A key-holding seat that does not read a request loses its stream when the gap
    /// deadline passes, as one that does not answer: reset, and the caller told.
    #[tokio::test(start_paused = true)]
    async fn a_request_that_nobody_reads_ends_at_the_gap_deadline() {
        let (_unread, ours) = tokio::io::duplex(8);
        let ours = PlainMeshStream::new(ours);
        let reset = ours.reset_observer();
        let mut stream = AgentClientStream::accepted(AgentWire::new(Box::new(ours)));
        let started = tokio::time::Instant::now();
        let answer = tokio::time::timeout(GAP_TIMEOUT * 2, stream.request(vec![11; 64]))
            .await
            .expect("the request's write has a limit");
        assert!(
            matches!(&answer, Err(AgentClientError::Lost(m)) if m == "gap timeout"),
            "{:?}",
            answer.map(|_| ())
        );
        assert_eq!(started.elapsed(), GAP_TIMEOUT);
        assert!(reset.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// A connection whose `open_stream` never completes: a peer that grants
    /// no stream credit.
    struct WedgedConn;

    #[async_trait::async_trait]
    impl MeshConn for WedgedConn {
        fn peer_id(&self) -> MeshId {
            [9u8; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            SSH_AGENT_ALPN.to_vec()
        }
        fn path(&self) -> proxenos_ipc::PathMetrics {
            proxenos_ipc::PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            0
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
            std::future::pending().await
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
            std::future::pending().await
        }
        fn close(&self, _code: u32, _reason: &[u8]) {}
        async fn closed(&self) -> proxenos_ipc::CloseCause {
            std::future::pending().await
        }
    }

    /// gortyn/4.6 review F-56: a registered candidate whose `open_stream`
    /// never completes ends the leg `Unreachable` at the first-frame
    /// deadline rather than parking the caller forever.
    #[tokio::test(start_paused = true)]
    async fn a_wedged_stream_open_on_a_registered_candidate_times_out() {
        let candidate: Arc<dyn MeshConn> = Arc::new(WedgedConn);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let open = {
            let candidate = candidate.clone();
            tokio::spawn(async move {
                open_registered_stream(
                    crate::outbound::dialed(candidate),
                    None,
                    "the-peer",
                    &loop_tx,
                )
                .await
            })
        };
        let Some(Event::AgentOutbound { registered, .. }) = loop_rx.recv().await else {
            panic!("expected AgentOutbound");
        };
        let started = tokio::time::Instant::now();
        assert!(registered.send(Some(candidate)).is_ok());
        let outcome = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, open)
            .await
            .expect("no deadline fired on the wedged open")
            .unwrap();
        assert!(
            matches!(&outcome, Err(MeshCallError::Unreachable(m)) if m.contains("timed out")),
            "got {:?}",
            outcome.map(|_| ())
        );
        assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT);
    }

    /// gortyn/4.6 review F-56: a CACHED connection whose `open_stream`
    /// never completes is treated as stale at the cached bound, and the
    /// request goes back for a fresh dial — the leg ends, rather than parking
    /// the caller.
    #[tokio::test(start_paused = true)]
    async fn a_wedged_cached_connection_falls_through_instead_of_parking() {
        let (_, outcome) = reuse_cached(Arc::new(WedgedConn)).await;
        assert!(
            outcome.is_none(),
            "the wedged cached connection must be treated as stale, got {:?}",
            outcome.map(|answer| answer.map(|_| ()))
        );
    }

    /// One request over a cached connection, on paused time: when its leg
    /// ended, and the leg's answer. `None` is a miss: the leg left the request
    /// unanswered and sent it back whole, naming that exact connection.
    async fn reuse_cached(conn: Arc<dyn MeshConn>) -> (Duration, Option<AgentDialReply>) {
        const PEER: &str = "the-peer";
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, mut rx) = oneshot::channel();
        let started = tokio::time::Instant::now();
        let leg = reuse(
            conn.clone(),
            false,
            PEER.into(),
            agent_open(),
            loop_tx,
            reply,
        );
        tokio::time::timeout(FIRST_FRAME_TIMEOUT * 3, leg)
            .await
            .expect("the leg ends: a cached exchange is bounded");
        let took = started.elapsed();
        let Some(sent) = loop_rx.recv().await else {
            return (took, Some(rx.await.expect("the leg answered")));
        };
        let Event::AgentDial {
            peer_device_uuid,
            open,
            stale: Some(stale),
            reply: _reply,
        } = sent
        else {
            panic!("the leg sends nothing but the request itself");
        };
        assert_eq!(peer_device_uuid, PEER);
        assert_eq!(open.correlation_id, CORRELATION);
        assert!(Arc::ptr_eq(&stale, &conn), "it names the exact connection");
        assert!(
            matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
            "the reply travels with the request"
        );
        (took, None)
    }

    /// The far end of a cached stream: bump the connection's receive count
    /// `heard_after`, then, where there is one, write `answer` after its own
    /// delay. The stream stays open until the returned task is dropped.
    fn far_end(
        conn: Arc<DialerConn>,
        mut theirs: tokio::io::DuplexStream,
        heard_after: Option<Duration>,
        answer: Option<(Duration, Vec<u8>)>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            if let Some(after) = heard_after {
                tokio::time::sleep(after).await;
                conn.rx.fetch_add(1, Ordering::SeqCst);
            }
            if let Some((after, bytes)) = answer {
                tokio::time::sleep(after).await;
                theirs.write_all(&bytes).await.unwrap();
            }
            std::future::pending::<()>().await;
        })
    }

    const HEARD_AT: Duration = Duration::from_secs(1);

    /// owed/release-readiness/t13/23: a cached connection that hears NOTHING
    /// from its peer is given up at exactly 10 s, whichever step it is in, and
    /// the request goes back for a fresh dial, never answered with the cached
    /// step's own timeout. The open and the frames share one start: a slow open
    /// does not buy a second 10 s. The bound is written out, so a longer one
    /// fails here.
    #[tokio::test(start_paused = true)]
    async fn a_silent_cached_agent_conn_is_given_up_at_ten_seconds() {
        const NEVER: u64 = 3_600_000;
        for (step, open_ms) in [("open", NEVER), ("decision", 0), ("a slow open", 6_000)] {
            let (theirs, ours) = tokio::io::duplex(1 << 16);
            let ours = PlainMeshStream::new(ours);
            let reset = ours.reset_observer();
            let (conn, closes) = DialerConn::new(vec![Box::new(ours) as Box<dyn MeshStream>]);
            conn.open_ms.store(open_ms, Ordering::SeqCst);
            let far = far_end(conn.clone(), theirs, None, None);
            let (took, answer) = reuse_cached(conn).await;
            assert_eq!(took, Duration::from_secs(10), "{step}");
            assert!(
                answer.is_none(),
                "{step}: got {:?}",
                answer.map(|answer| answer.map(|_| ()))
            );
            assert_eq!(
                reset.load(Ordering::SeqCst),
                open_ms != NEVER,
                "{step}: a stream that was opened is reset"
            );
            assert!(
                closes.lock().unwrap().is_empty(),
                "{step}: the leg never closes it"
            );
            far.abort();
        }
    }

    /// The other half: a connection that HAS heard from its peer, and has the
    /// stream open, is alive, however slow, so it is never replaced.
    /// Unanswered, it ends the request at the first-frame deadline with that
    /// step's own error; answered at 12 s, past the cached bound, it is reused.
    #[tokio::test(start_paused = true)]
    async fn a_heard_cached_agent_conn_is_waited_for_and_never_replaced() {
        let accepted = framed(&AgentDecision {
            body: Some(agent_decision::Body::Accepted(AgentAccepted {})),
        });
        for (row, open_ms, answer, want) in [
            ("decision", 0, None, Err("agent decision timed out")),
            (
                "answered late",
                0,
                Some((Duration::from_secs(11), accepted)),
                Ok(()),
            ),
        ] {
            let (theirs, ours) = tokio::io::duplex(1 << 16);
            let (conn, closes) = DialerConn::new(vec![
                Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
            ]);
            conn.open_ms.store(open_ms, Ordering::SeqCst);
            let far = far_end(conn.clone(), theirs, Some(HEARD_AT), answer);
            let (took, answer) = reuse_cached(conn).await;
            let answer = answer.unwrap_or_else(|| panic!("{row}: sent back for a fresh dial"));
            match want {
                Ok(()) => {
                    assert_eq!(took, Duration::from_secs(12), "{row}");
                    assert!(
                        answer.unwrap_or_else(|e| panic!("{row}: {e}")).reused,
                        "{row}"
                    );
                }
                Err(message) => {
                    assert_eq!(took, FIRST_FRAME_TIMEOUT, "{row}");
                    assert!(
                        matches!(&answer, Err(MeshCallError::Unreachable(m)) if m == message),
                        "{row}: got {:?}",
                        answer.map(|_| ())
                    );
                }
            }
            assert!(closes.lock().unwrap().is_empty(), "{row}: not closed");
            far.abort();
        }
    }

    /// The PR #1015 review's first finding: a connection that is heard but
    /// grants no stream credit is given up when the open's 30 s are over. Kept,
    /// it would cost every later request the same 30 s, for as long as it
    /// lived. The bound is written out, so a longer one fails here.
    #[tokio::test(start_paused = true)]
    async fn a_heard_cached_agent_conn_that_opens_no_stream_is_given_up_at_thirty_seconds() {
        let (theirs, ours) = tokio::io::duplex(1 << 16);
        let (conn, closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        conn.open_ms.store(3_600_000, Ordering::SeqCst);
        let far = far_end(conn.clone(), theirs, Some(HEARD_AT), None);
        let (took, answer) = reuse_cached(conn).await;
        assert!(
            answer.is_none(),
            "the request goes back for a fresh dial, got {:?}",
            answer.map(|answer| answer.map(|_| ()))
        );
        assert_eq!(took, Duration::from_secs(30));
        assert!(closes.lock().unwrap().is_empty(), "the leg never closes it");
        far.abort();
    }

    /// A stream that ends with no decision, on a connection that was heard:
    /// the stream's own failure while the connection is open, and a cache miss
    /// once the peer has closed it, whose close is itself a datagram heard.
    #[tokio::test(start_paused = true)]
    async fn an_ended_cached_agent_stream_is_a_miss_only_on_a_closed_conn() {
        for (peer_closed, miss) in [(false, false), (true, true)] {
            let (theirs, ours) = tokio::io::duplex(1 << 16);
            let (conn, _closes) = DialerConn::new(vec![
                Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
            ]);
            conn.peer_closed.store(peer_closed, Ordering::SeqCst);
            let far = far_end(conn.clone(), theirs, Some(HEARD_AT), None);
            tokio::spawn(async move {
                tokio::time::sleep(HEARD_AT * 2).await;
                far.abort();
            });
            let (took, answer) = reuse_cached(conn).await;
            assert_eq!(took, HEARD_AT * 2, "peer_closed={peer_closed}");
            assert_eq!(answer.is_none(), miss, "peer_closed={peer_closed}");
            assert!(
                matches!(answer, None | Some(Err(MeshCallError::Unreachable(_)))),
                "peer_closed={peer_closed}: a path fault is Unreachable"
            );
        }
    }

    /// What the key-holding seat wrote is final, even when it closed the
    /// connection right after: a wire violation is `Protocol` and resets, a
    /// refusal is the refusal, and neither is dialed again.
    #[tokio::test(start_paused = true)]
    async fn a_cached_agent_conns_own_frame_is_final_even_if_it_then_closed() {
        let refused = framed(&AgentDecision {
            body: Some(agent_decision::Body::Refused(AgentRefused {
                reason: "peer_stream_limit".into(),
            })),
        });
        for (row, frame) in [
            ("a violation", framed_claim(AGENT_OPEN_MAX_LEN + 1, b"x")),
            ("a refusal", refused),
        ] {
            let (theirs, ours) = tokio::io::duplex(1 << 16);
            let ours = PlainMeshStream::new(ours);
            let reset = ours.reset_observer();
            let (conn, _closes) = DialerConn::new(vec![Box::new(ours) as Box<dyn MeshStream>]);
            conn.peer_closed.store(true, Ordering::SeqCst);
            let answer = Some((Duration::ZERO, frame));
            let far = far_end(conn.clone(), theirs, Some(HEARD_AT), answer);
            let (took, answer) = reuse_cached(conn).await;
            assert_eq!(took, HEARD_AT, "{row}");
            match answer.unwrap_or_else(|| panic!("{row}: sent back for a fresh dial")) {
                Err(MeshCallError::Protocol(_)) => {
                    assert_eq!(row, "a violation");
                    assert!(reset.load(Ordering::SeqCst), "{row}: the stream is reset");
                }
                Err(MeshCallError::Refused(reason)) => {
                    assert_eq!((row, reason.as_str()), ("a refusal", "peer_stream_limit"));
                }
                other => panic!("{row}: got {:?}", other.map(|_| ())),
            }
            far.abort();
        }
    }

    /// gortyn/4.6 review F-57: the agent dial leg's twin of the ssh leg's
    /// `supervisor_shutdown_while_registration_is_queued_closes_without_opening`.
    /// Supervisor shutdown can win with `AgentOutbound` still queued. Closing
    /// the receiver must wake the acknowledgment wait, explicitly close the
    /// unregistered connection, and leave its first stream unopened.
    #[tokio::test]
    async fn supervisor_shutdown_while_agent_registration_is_queued_closes_without_opening() {
        let (_theirs, ours) = tokio::io::duplex(64);
        let (conn, closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });
        let queued = loop_rx.recv().await.unwrap();
        let Event::AgentOutbound { registered, .. } = queued else {
            panic!("expected AgentOutbound");
        };

        loop_rx.close();
        let outcome = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("loop closure wakes the registration wait within the bound")
            .unwrap();
        assert!(
            matches!(outcome, Err(MeshCallError::SupervisorStopped)),
            "shutdown preserves the supervisor-stopped error"
        );
        assert_eq!(
            closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"shutdown".to_vec())]
        );
        assert_eq!(conn.streams.lock().unwrap().len(), 1);
        drop(registered);
    }

    /// The far end of one accepted stream: read the open, accept it, answer
    /// one request with `sig`. Returns the open it saw.
    async fn accept_and_answer_one(stream: Box<dyn MeshStream>) -> AgentOpenFrame {
        let mut wire = AgentWire::new(stream);
        let open: AgentOpenFrame = wire.read_frame(AGENT_OPEN_MAX_LEN).await.unwrap();
        wire.write_frame(&AgentDecision {
            body: Some(agent_decision::Body::Accepted(AgentAccepted {})),
        })
        .await
        .unwrap();
        let _: AgentFrame = wire.read_frame(AGENT_MAX_FRAME_LEN).await.unwrap();
        wire.write_frame(&reply_frame(b"sig".to_vec()))
            .await
            .unwrap();
        // Hold the stream until the dialer is done with it.
        let _ = wire.read_frame::<AgentFrame>(AGENT_MAX_FRAME_LEN).await;
        open
    }

    /// P4-44a: the completion ACKNOWLEDGMENT, not the channel enqueue, is the
    /// register-before-first-use boundary. While it is withheld the seeded
    /// stream is untouched; a mutant that opens right after `send()` pops it
    /// before the assertion, with no reliance on scheduler timing.
    #[tokio::test]
    async fn a_fresh_agent_stream_stays_unopened_until_registration_completes() {
        let (_theirs, ours) = tokio::io::duplex(64);
        let (conn, _closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let acknowledged = conn_for_open.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });

        let event = tokio::time::timeout(PATIENCE, loop_rx.recv())
            .await
            .expect("the registration event is queued within the bound")
            .expect("the registration channel stays open");
        let Event::AgentOutbound { registered, .. } = event else {
            panic!("expected AgentOutbound");
        };
        assert_eq!(
            conn.streams.lock().unwrap().len(),
            1,
            "no stream opens while registration is merely queued"
        );
        assert!(
            !open.is_finished(),
            "the fresh-open task remains parked on registration completion"
        );

        assert!(registered.send(Some(acknowledged)).is_ok());
        let (_registered_conn, stream) = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("the acknowledged open completes within the bound")
            .unwrap()
            .expect("a retained connection opens its first stream");
        assert!(
            conn.streams.lock().unwrap().is_empty(),
            "the stream opens only after the positive acknowledgment"
        );
        drop(stream);
    }

    /// P4-44d, the dial leg's half: a REJECTED registration — `register()`
    /// already removed and closed the revoked peer's connection — never opens
    /// a stream on it. The supervisor's half is
    /// `an_agent_outbound_conn_from_a_revoked_peer_is_torn_down_at_register`.
    #[tokio::test]
    async fn a_rejected_fresh_agent_registration_never_opens_a_stream() {
        let (_theirs, ours) = tokio::io::duplex(64);
        let (conn, _closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });
        let Some(Event::AgentOutbound { registered, .. }) = loop_rx.recv().await else {
            panic!("expected AgentOutbound");
        };
        assert!(registered.send(None).is_ok());
        let outcome = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("the rejected open completes within the bound")
            .unwrap();
        assert!(
            matches!(outcome, Err(MeshCallError::Unreachable(_))),
            "registration rejection is an unreachable peer, never a stream"
        );
        assert_eq!(
            conn.streams.lock().unwrap().len(),
            1,
            "a rejected connection's stream is never opened"
        );
    }

    /// P4-44b: a live cached connection is REUSED for a new local
    /// connection's stream. The leg has nothing to dial with, and it sends the
    /// loop no event: neither a registration, because the conn already is, nor
    /// the request back; and `reused` says so — the observable G5 labels warm
    /// and cold by.
    #[tokio::test]
    async fn the_agent_dial_leg_reuses_a_live_cached_conn_without_a_fresh_dial() {
        let (theirs, ours) = tokio::io::duplex(64 * 1024);
        let (conn, closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let served = tokio::spawn(accept_and_answer_one(Box::new(PlainMeshStream::new(
            theirs,
        ))));
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        reuse(conn, false, "the-peer".into(), agent_open(), loop_tx, reply).await;
        let mut dialed = tokio::time::timeout(PATIENCE, rx)
            .await
            .expect("the cached path answers within the bound")
            .unwrap()
            .unwrap_or_else(|e| panic!("the cached-conn handshake succeeds: {e}"));
        assert!(
            dialed.reused,
            "a cache hit reports the stream as riding an existing connection"
        );
        assert_eq!(
            dialed
                .stream
                .request(b"sign".to_vec())
                .await
                .unwrap()
                .as_slice(),
            b"sig",
            "the accepted stream is the cached connection's"
        );
        drop(dialed);
        let open = served.await.unwrap();
        assert_eq!(open.correlation_id, CORRELATION);
        assert_eq!(
            open.principal.map(|p| p.sandbox_id).as_deref(),
            Some(SANDBOX),
            "the slot crosses on a reused connection too"
        );
        assert!(closes.lock().unwrap().is_empty());
        assert!(
            loop_rx.try_recv().is_err(),
            "a cache hit sends the loop nothing"
        );
    }

    /// P4-44c: a DEAD cached connection is a cache miss in the SAME request —
    /// and only there. The request goes back to the loop, and the fresh dial
    /// the loop then spawns carries the failed Arc as exact replacement
    /// evidence, registers BEFORE opening its first stream, and reports
    /// `reused = false` because it dialed. The fall-through lives in `reuse`
    /// alone: an `AgentClientStream` has no way to reach it, so a dead STREAM
    /// is never re-streamed.
    #[tokio::test]
    async fn a_dead_cached_agent_conn_falls_through_to_a_fresh_dial_in_the_same_request() {
        let sk_dialer = random_secret();
        let sk_target = random_secret();
        let id_dialer = *sk_dialer.public().as_bytes();
        let id_target = *sk_target.public().as_bytes();
        let set = two_member_set(id_dialer, id_target);
        let (dialer_transport, registrar) = IrohTransport::bind_local(
            sk_dialer,
            vec![SSH_AGENT_ALPN.to_vec()],
            proxenos_ipc::AdmissionHook::new(Arc::new(RwLock::new(set.clone()))),
        )
        .await
        .unwrap();
        let dialer_transport = Arc::new(dialer_transport);
        let target_transport = Arc::new(
            IrohTransport::bind_local(
                sk_target,
                vec![SSH_AGENT_ALPN.to_vec()],
                proxenos_ipc::AdmissionHook::new(Arc::new(RwLock::new(set))),
            )
            .await
            .unwrap()
            .0,
        );
        let hints = target_transport.bound_sockets();
        let served = tokio::spawn(async move {
            let conn = target_transport
                .accept()
                .await
                .unwrap()
                .into_conn_for_test();
            let stream = conn.accept_stream().await.unwrap();
            accept_and_answer_one(stream).await
        });

        // The dead cached conn: no seeded streams, `open_stream` errs.
        let (dead, dead_closes) = DialerConn::new(vec![]);
        let dead_for_assert: Arc<dyn MeshConn> = dead.clone();
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        reuse(
            dead,
            false,
            "the-peer".into(),
            agent_open(),
            loop_tx.clone(),
            reply,
        )
        .await;
        let Some(Event::AgentDial {
            open, stale, reply, ..
        }) = loop_rx.recv().await
        else {
            panic!("a dead cached connection sends the request back");
        };
        // The loop's part, by hand: resolve the peer, spawn its fresh dial.
        let dial_task = tokio::spawn(dial(
            // The clone keeps the endpoint driver alive past the leg's return.
            dialer_transport.clone(),
            id_target,
            None,
            hints,
            stale,
            "the-peer".into(),
            open,
            loop_tx,
            reply,
        ));

        match tokio::time::timeout(PATIENCE, loop_rx.recv())
            .await
            .expect("the registration request arrives within the bound")
        {
            Some(Event::AgentOutbound {
                conn,
                stale,
                registered,
                ..
            }) => {
                assert_eq!(conn.peer_id(), id_target);
                assert_eq!(conn.alpn(), SSH_AGENT_ALPN.to_vec());
                assert!(
                    stale
                        .as_ref()
                        .is_some_and(|stale| Arc::ptr_eq(stale, &dead_for_assert)),
                    "the failed cached Arc is carried as exact replacement evidence"
                );
                assert!(registered.send(registrar.promote(&conn)).is_ok());
            }
            Some(_) => panic!("expected the queued AgentOutbound, got another event"),
            None => panic!("registration channel closed before AgentOutbound"),
        }
        tokio::time::timeout(PATIENCE, dial_task)
            .await
            .expect("the fall-through dial completes after registration")
            .unwrap();
        let mut dialed = rx
            .await
            .unwrap()
            .unwrap_or_else(|e| panic!("the fresh dial succeeds in the SAME request: {e}"));
        assert!(
            dead_closes.lock().unwrap().is_empty(),
            "the dying cached conn is never closed by the leg — the watcher owns its removal"
        );
        assert!(
            !dialed.reused,
            "a stale-cache fall-through DIALED: the stream is not a reuse"
        );
        assert_eq!(
            dialed
                .stream
                .request(b"sign".to_vec())
                .await
                .unwrap()
                .as_slice(),
            b"sig"
        );
        drop(dialed);
        served.await.unwrap();
    }
}
