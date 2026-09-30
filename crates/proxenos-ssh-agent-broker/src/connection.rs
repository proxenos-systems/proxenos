// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-7 — the connection driver: the S1 grammars and the P3-5/P3-6 policy
//! surfaces joined into one sans-I/O state machine the daemon door (gortyn/3.2)
//! drives over bytes.
//!
//! The daemon owns every byte and every await; this crate owns every
//! decision. [`Connection::push`] feeds inbound bytes, [`Connection::next`]
//! yields the next [`Step`], and the daemon resolves it: a [`Step::Reply`] is
//! a frame to write back, while [`Step::Identities`] and [`Step::Sign`] are
//! the two effects the crate cannot perform itself — asking the operator's
//! agent for its keys, and asking the grant plane whether to sign. Each effect
//! is a pending value holding `&mut Connection`, so at most one effect is
//! outstanding per connection and replies land in request order — the shape an
//! OpenSSH client's strictly request/reply loop already has, and a guard for
//! any client that is not (the `compile_fail` fence below).
//!
//! Every step also carries a [`Record`]: the request byte, the [`Outcome`],
//! the posture the request was judged under, and — once the request has been
//! split far enough to know them — the signing key's fingerprint, the parsed
//! [`SignContext`] (present on refusals too, as the PRD's audit section asks),
//! and the identities counts. The daemon writes its `agent.*` rows from the
//! record; this crate stores nothing.
//!
//! An effect is resolved exactly once. A pending dropped unresolved has
//! consumed its frame: the sandbox is owed a reply that can no longer land in
//! request order and the daemon a record that was never built, so the
//! connection poisons itself — every later [`Connection::next`] (and
//! [`Connection::finish`]) answers [`FrameError::EffectAbandoned`], and the
//! daemon closes the socket. The `?` on an upstream write or read inside the
//! daemon's per-connection task is the path that gets here.
//!
//! Driver order, every frame (`docs/prds/gortyn/phase-3-ssh-agent-brokering.md`
//! decision 2): a tainted connection answers `SSH_AGENT_FAILURE` to everything
//! BEFORE the type is classified, so a forbidden or unknown byte on a tainted
//! connection is `tainted`, not `forbidden_type`; then the allow-list; then
//! the extension, identities and sign pipelines. Only the two coverage
//! decisions are posture-dependent — every other refusal is a structural
//! incapacity, not a verdict.

use core::fmt;

use proxenos_grants::DenyReason;
use zeroize::Zeroizing;

use crate::fingerprint::Fingerprint;
use crate::framing::{Frame, FrameDecoder, FrameError, encode_frame};
use crate::identities::{
    Coverage, IdentitiesCounts, IdentitiesError, filter, parse_identities_answer,
};
use crate::message::{
    Disposition, Extension, ExtensionRefusal, classify, extension_failure, failure, kind,
    parse_extension, query_response, reply, success,
};
use crate::session_bind::ConnectionState;
use crate::tbs::{SignRequest, parse_sign_request, parse_tbs};
use crate::verdict::SignContext;

/// How one request was answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The request was served — a reply forwarded, a bind recorded, an
    /// answer filtered.
    Served,
    /// The request was refused with this append-only reason (and, where one
    /// sharpens it, a detail). The reply byte is whatever the pipeline chose
    /// — usually `SSH_AGENT_FAILURE`.
    Refused {
        /// The append-only audit reason.
        reason: &'static str,
        /// A finer append-only discriminant, where the reason alone is not
        /// enough (which forbidden type, which malformation, which upstream
        /// failure).
        detail: Option<&'static str>,
    },
}

/// The audit-facing record of one request. Every field the daemon's `agent.*`
/// row needs, and nothing this crate keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The request type byte.
    pub request: u8,
    /// How it was answered.
    pub outcome: Outcome,
    /// The signing key's fingerprint, once the SIGN_REQUEST split far enough
    /// to hash it (present on a `parse_tbs` refusal too).
    pub key_fp: Option<Fingerprint>,
    /// The parsed signing context, once `parse_tbs` succeeded — carried on a
    /// destination or coverage refusal, not only when served.
    pub context: Option<SignContext>,
    /// The identities partition, on a served REQUEST_IDENTITIES.
    pub identities: Option<IdentitiesCounts>,
    /// The outcome of THIS request's session-bind attempt. Absent for query
    /// and every other request, even when an earlier request bound or tainted.
    pub bind: Option<crate::session_bind::BindOutcome>,
    /// Host key proved by THIS successful bind. Never a previous bind's key
    /// or an unverified key from a refused attempt.
    pub bind_hostkey_fp: Option<Fingerprint>,
    /// THIS bind's forwarding flag, if its fields decoded completely.
    pub is_forwarding: Option<bool>,
    /// Whether the posture this request was judged under was advisory
    /// (`audit`) — the coverage decisions record rather than enforce under it.
    /// Stamped on EVERY record from the `Coverage` handed to
    /// [`Connection::next`] (an identities answer takes the posture handed to
    /// [`IdentitiesPending::answer`]), so one connection's rows agree about
    /// the daemon's posture whatever each request was refused for.
    pub advisory: bool,
}

impl Record {
    fn served(request: u8) -> Self {
        Self {
            request,
            outcome: Outcome::Served,
            key_fp: None,
            context: None,
            identities: None,
            bind: None,
            bind_hostkey_fp: None,
            is_forwarding: None,
            advisory: false,
        }
    }

    fn refused(request: u8, reason: &'static str, detail: Option<&'static str>) -> Self {
        Self {
            request,
            outcome: Outcome::Refused { reason, detail },
            key_fp: None,
            context: None,
            identities: None,
            bind: None,
            bind_hostkey_fp: None,
            is_forwarding: None,
            advisory: false,
        }
    }
}

/// Why an upstream reply could not be relayed or an answer filtered — the
/// daemon read the operator's agent and got something a SIGN_RESPONSE or
/// IDENTITIES_ANSWER is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UpstreamFailure {
    /// A REQUEST_IDENTITIES reply that was not an IDENTITIES_ANSWER.
    #[error("upstream reply was not an identities answer")]
    NotIdentitiesAnswer,
    /// A SIGN_REQUEST reply that was not a SIGN_RESPONSE.
    #[error("upstream reply was not a sign response")]
    NotSignResponse,
    /// The upstream refused — `SSH_AGENT_FAILURE` (5) or
    /// `SSH_AGENT_EXTENSION_FAILURE` (28) where a signature was expected.
    #[error("upstream refused the request")]
    UpstreamRefused,
    /// An IDENTITIES_ANSWER that did not parse, or announced too many keys.
    #[error("upstream identities answer: {0}")]
    Identities(IdentitiesError),
    /// The upstream's bytes did not frame at all.
    #[error("upstream reply did not frame")]
    ReplyNotFramed,
}

impl UpstreamFailure {
    /// The append-only detail string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotIdentitiesAnswer => "not_identities_answer",
            Self::NotSignResponse => "not_sign_response",
            Self::UpstreamRefused => "upstream_refused",
            Self::Identities(e) => e.as_str(),
            Self::ReplyNotFramed => "reply_not_framed",
        }
    }
}

/// One agent connection: its inbound framing and its destination state.
#[derive(Debug, Default)]
pub struct Connection {
    decoder: FrameDecoder,
    state: ConnectionState,
    /// A pending was dropped unresolved; see the module doc.
    abandoned: bool,
}

impl Connection {
    /// A fresh connection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed bytes read from the sandbox. A fatal frame header is reported
    /// here, as [`FrameDecoder::push`] reports it.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), FrameError> {
        self.decoder.push(bytes)
    }

    /// The sandbox closed: a partial frame left behind is
    /// [`FrameError::Truncated`], a clean boundary is `Ok`. Drain first —
    /// call it once [`Self::next`] has answered `Ok(None)`: the judgement is
    /// of the front of the buffer, so a complete frame not yet drained hides
    /// a partial one behind it (the decoder's contract, restated here because
    /// the daemon calls this on EOF).
    pub fn finish(&mut self) -> Result<(), FrameError> {
        if self.abandoned {
            return Err(FrameError::EffectAbandoned);
        }
        self.decoder.finish()
    }

    /// The next step for the buffered frames, or `Ok(None)` when none is
    /// complete. `coverage` is read here for the SIGN pre-check; the
    /// identities filter reads it again at [`IdentitiesPending::answer`], so
    /// the freshest covered set is always used.
    ///
    /// The returned [`Step`] borrows the connection until it is resolved, so a
    /// second `next` cannot run while an effect is outstanding:
    ///
    /// ```compile_fail,E0499
    /// # use proxenos_ssh_agent_broker::connection::Connection;
    /// # use proxenos_ssh_agent_broker::identities::Coverage;
    /// let mut conn = Connection::new();
    /// let coverage = Coverage { keys: &[], advisory: false, approval: None };
    /// let first = conn.next(&coverage).unwrap();
    /// let second = conn.next(&coverage).unwrap(); // second &mut borrow
    /// drop(first);
    /// ```
    ///
    /// Resolve the step first, and the next call is fine:
    ///
    /// ```
    /// # use proxenos_ssh_agent_broker::connection::Connection;
    /// # use proxenos_ssh_agent_broker::identities::Coverage;
    /// let mut conn = Connection::new();
    /// let coverage = Coverage { keys: &[], advisory: false, approval: None };
    /// assert!(conn.next(&coverage).unwrap().is_none());
    /// assert!(conn.next(&coverage).unwrap().is_none());
    /// ```
    pub fn next(&mut self, coverage: &Coverage<'_>) -> Result<Option<Step<'_>>, FrameError> {
        if self.abandoned {
            return Err(FrameError::EffectAbandoned);
        }
        let Some(frame) = self.decoder.next_frame()? else {
            return Ok(None);
        };
        let mut step = self.dispatch(frame, coverage);
        // The posture rides on every record, not only the coverage decisions,
        // so one connection's rows never disagree about it.
        if let Step::Reply { record, .. } = &mut step {
            record.advisory = coverage.advisory;
        }
        Ok(Some(step))
    }

    fn dispatch<'c>(&'c mut self, frame: Frame, coverage: &Coverage<'_>) -> Step<'c> {
        let kind = frame.kind();
        // A tainted connection answers FAILURE to everything, and the reason
        // is `tainted` — decided before the type is classified, so a
        // forbidden or unknown byte on a tainted connection is not mis-named.
        if self.state.tainted() {
            return Step::Reply {
                frame: failure(),
                record: Record::refused(kind, "tainted", None),
            };
        }
        match classify(kind) {
            Disposition::Forbidden(k) => Step::Reply {
                frame: failure(),
                record: Record::refused(kind, "forbidden_type", Some(k.as_str())),
            },
            Disposition::Unknown(_) => Step::Reply {
                frame: failure(),
                record: Record::refused(kind, "unknown_type", None),
            },
            Disposition::Extension => self.dispatch_extension(frame),
            Disposition::RequestIdentities => Step::Identities(IdentitiesPending {
                conn: Some(self),
                advisory: coverage.advisory,
            }),
            Disposition::SignRequest => self.dispatch_sign(frame, coverage),
        }
    }

    fn dispatch_extension<'c>(&'c mut self, frame: Frame) -> Step<'c> {
        match parse_extension(frame.payload()) {
            Err(ExtensionRefusal::UnsupportedName { .. }) => Step::Reply {
                frame: failure(),
                record: Record::refused(
                    frame.kind(),
                    "unsupported_extension",
                    Some("unsupported_name"),
                ),
            },
            Err(ExtensionRefusal::Malformed(_)) => Step::Reply {
                frame: failure(),
                record: Record::refused(frame.kind(), "malformed", Some("extension_malformed")),
            },
            Err(ExtensionRefusal::MalformedBody(_)) => Step::Reply {
                frame: extension_failure(),
                record: Record::refused(frame.kind(), "malformed", Some("extension_malformed")),
            },
            Ok((Extension::Query, _)) => Step::Reply {
                frame: query_response(),
                record: Record::served(frame.kind()),
            },
            Ok((Extension::SessionBind, body)) => {
                // The body borrows the frame; apply_bind copies what it keeps,
                // so the frame can drop after.
                let outcome = self.state.apply_bind(body);
                let mut step = match outcome {
                    Ok(()) => Step::Reply {
                        frame: success(),
                        record: Record::served(frame.kind()),
                    },
                    Err(refusal) => Step::Reply {
                        frame: encode_frame(refusal.reply_code(), &[])
                            .expect("a one-byte reply is under the ceiling"),
                        record: Record::refused(frame.kind(), refusal.as_str(), None),
                    },
                };
                if let Step::Reply { record, .. } = &mut step {
                    record.bind = self.state.bind_attempt();
                    record.is_forwarding = self.state.bind_forwarding();
                    if outcome.is_ok() {
                        record.bind_hostkey_fp = self
                            .state
                            .verified_bind()
                            .map(|bind| bind.host_key_fp.clone());
                    }
                }
                step
            }
        }
    }

    fn dispatch_sign<'c>(&'c mut self, frame: Frame, coverage: &Coverage<'_>) -> Step<'c> {
        let kind = frame.kind();
        // 1. Split the three fields.
        let request = match parse_sign_request(frame.payload()) {
            Ok(r) => r,
            Err(e) => {
                return Step::Reply {
                    frame: failure(),
                    record: Record::refused(kind, "malformed", Some(e.as_str())),
                };
            }
        };
        let key_fp = Fingerprint::of_blob(request.key_blob);
        // Read once, before any refusal can carry a context: a destination
        // refusal's row must not say "covered" of a key no grant names.
        let covered = coverage.covers(&key_fp);
        // 2. Parse the to-be-signed grammar. From here the key is known, so a
        // refusal row carries the fingerprint.
        let tbs = match parse_tbs(&request) {
            Ok(t) => t,
            Err(e) => {
                let mut record = Record::refused(kind, "malformed", Some(e.as_str()));
                record.key_fp = Some(key_fp);
                return Step::Reply {
                    frame: failure(),
                    record,
                };
            }
        };
        let mut context = SignContext::from_tbs(
            &tbs,
            key_fp.clone(),
            self.state.tainted(),
            self.state.bind_attempt(),
        );
        context.key_covered = covered;
        // 3. Resolve the destination against the connection.
        let dest = match self.state.resolve_destination(&tbs) {
            Ok(d) => d,
            Err(e) => {
                let mut record = Record::refused(kind, e.as_str(), None);
                record.key_fp = Some(key_fp);
                record.context = Some(context);
                return Step::Reply {
                    frame: failure(),
                    record,
                };
            }
        };
        context.set_destination(&dest);
        // The borrows of the frame (via `tbs`) end here.
        drop(tbs);
        // 4. Coverage pre-check. An uncovered key is refused BEFORE any plane
        // call under enforcement — no `grant.denied` row for a key the
        // sandbox was never shown — and recorded but still offered under
        // advisory, so `audit` posture never refuses here (the daemon's
        // verdict door collapses the same way).
        if !covered && !coverage.advisory {
            let mut record = Record::refused(kind, "key_not_covered", None);
            record.key_fp = Some(key_fp);
            record.context = Some(context);
            return Step::Reply {
                frame: failure(),
                record,
            };
        }
        Step::Sign(SignPending {
            conn: Some(self),
            frame,
            record: Some(SignRecord {
                key_fp,
                context,
                advisory: coverage.advisory,
            }),
        })
    }
}

/// What a sign row carries once the request is admitted: taken out of the
/// pending by exactly one terminal, which is what lets `Drop` tell a resolved
/// pending from an abandoned one.
#[derive(Debug)]
struct SignRecord {
    key_fp: Fingerprint,
    context: SignContext,
    advisory: bool,
}

impl SignRecord {
    fn into_record(self, mut record: Record) -> Record {
        record.key_fp = Some(self.key_fp);
        record.context = Some(self.context);
        record.advisory = self.advisory;
        record
    }
}

/// The next thing the daemon must do for one frame.
#[derive(Debug)]
pub enum Step<'c> {
    /// A frame to write back to the sandbox, and its record. No effect.
    Reply {
        /// The framed reply.
        frame: Vec<u8>,
        /// The audit record.
        record: Record,
    },
    /// Ask the operator's agent for its identities, then resolve the pending.
    Identities(IdentitiesPending<'c>),
    /// Ask the grant plane whether to sign, then resolve the pending.
    Sign(SignPending<'c>),
}

/// A REQUEST_IDENTITIES awaiting the upstream's answer. Resolve it exactly
/// once; dropped unresolved, it poisons the connection (the module doc).
#[derive(Debug)]
pub struct IdentitiesPending<'c> {
    /// The one-outstanding-effect guard; taken by the terminal that resolves
    /// the pending, so a drop that still holds it is an abandonment.
    conn: Option<&'c mut Connection>,
    advisory: bool,
}

impl Drop for IdentitiesPending<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            conn.abandoned = true;
        }
    }
}

impl IdentitiesPending<'_> {
    /// The upstream answered: filter its list by `coverage` (read fresh here,
    /// after the await) and hand the sandbox the covered keys with their
    /// fingerprints for comments. A reply that is not an IDENTITIES_ANSWER, or
    /// one that does not parse, is an upstream failure.
    pub fn answer(mut self, reply_frame: &Frame, coverage: &Coverage<'_>) -> (Vec<u8>, Record) {
        self.conn.take();
        // Every answer exit uses the fresh posture, including failures before
        // filtering and a filtered answer that would exceed the frame ceiling.
        self.advisory = coverage.advisory;
        if reply_frame.kind() != reply::IDENTITIES_ANSWER {
            return self.failed(UpstreamFailure::NotIdentitiesAnswer);
        }
        let identities = match parse_identities_answer(reply_frame.payload()) {
            Ok(list) => list,
            Err(e) => return self.failed(UpstreamFailure::Identities(e)),
        };
        match filter(&identities, coverage) {
            Ok(filtered) => {
                let mut record = Record::served(kind::REQUEST_IDENTITIES);
                record.identities = Some(filtered.counts);
                record.advisory = coverage.advisory;
                (filtered.frame, record)
            }
            Err(e) => self.failed(UpstreamFailure::Identities(e)),
        }
    }

    /// The daemon could not reach the operator's agent.
    pub fn unavailable(mut self) -> (Vec<u8>, Record) {
        self.conn.take();
        let mut record = Record::refused(kind::REQUEST_IDENTITIES, "upstream_unavailable", None);
        record.advisory = self.advisory;
        (failure(), record)
    }

    /// The daemon reached the agent but its reply was unusable.
    pub fn failed(mut self, failure_kind: UpstreamFailure) -> (Vec<u8>, Record) {
        self.conn.take();
        let mut record = Record::refused(
            kind::REQUEST_IDENTITIES,
            "upstream_failed",
            Some(failure_kind.as_str()),
        );
        record.advisory = self.advisory;
        (failure(), record)
    }
}

/// A SIGN_REQUEST admitted to the coverage pre-check, awaiting the grant
/// plane's verdict. Resolve it exactly once — [`Self::allow`] or
/// [`Self::deny`]; dropped unresolved, it poisons the connection (the module
/// doc).
#[derive(Debug)]
pub struct SignPending<'c> {
    /// The one-outstanding-effect guard; taken by the terminal that resolves
    /// the pending (or handed on to the [`Forward`]).
    conn: Option<&'c mut Connection>,
    frame: Frame,
    /// Whole until a terminal takes it.
    record: Option<SignRecord>,
}

impl Drop for SignPending<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            conn.abandoned = true;
        }
    }
}

impl<'c> SignPending<'c> {
    /// The parsed context — the daemon reads `context().key_fp` and
    /// `context().sign_kind()` to build the grant operation.
    pub fn context(&self) -> &SignContext {
        &self.record.as_ref().expect("whole until resolved").context
    }

    /// The request's three fields exactly as [`Self::allow`] will forward
    /// them — re-split from the SAME frame, so what an approval signs over is
    /// the forwarded frame (gortyn/phase-6, P6-2): the key blob, the data and
    /// the flags, RSA's 2 and 4 included.
    pub fn request(&self) -> SignRequest<'_> {
        parse_sign_request(self.frame.payload())
            .expect("the request split once at dispatch, so it splits again")
    }

    fn take(&mut self) -> (&'c mut Connection, SignRecord) {
        let conn = self.conn.take().expect("resolved once");
        let record = self.record.take().expect("resolved once");
        (conn, record)
    }

    /// The grant plane authorized the signature: forward the original request
    /// upstream byte-identically. The effect stays outstanding until the
    /// [`Forward`] is resolved.
    pub fn allow(mut self) -> Forward<'c> {
        let (conn, record) = self.take();
        let upstream_frame = Zeroizing::new(
            encode_frame(kind::SIGN_REQUEST, self.frame.payload())
                .expect("the request framed once, so it frames again"),
        );
        Forward {
            upstream_frame,
            pending: RelayPending {
                conn: Some(conn),
                record: Some(record),
            },
        }
    }

    /// The grant plane refused: the sandbox gets `SSH_AGENT_FAILURE` and the
    /// row carries the plane's reason and the parsed context. The upstream is
    /// never contacted.
    pub fn deny(mut self, reason: DenyReason) -> (Vec<u8>, Record) {
        let (_, record) = self.take();
        let row = Record::refused(kind::SIGN_REQUEST, reason.as_str(), None);
        (failure(), record.into_record(row))
    }
}

/// An authorized signature: the bytes to send upstream, and the terminal that
/// records the outcome once the upstream answers.
/// Debug names the frame's length, never its session identifier or digest.
pub struct Forward<'c> {
    /// The exact SIGN_REQUEST to write to the operator's agent. Zeroizes on
    /// drop: the to-be-signed blob inside repeats the session id.
    pub upstream_frame: Zeroizing<Vec<u8>>,
    pending: RelayPending<'c>,
}

impl fmt::Debug for Forward<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Forward")
            .field("upstream_frame_len", &self.upstream_frame.len())
            .field("pending", &self.pending)
            .finish()
    }
}

impl Forward<'_> {
    /// The upstream signed: relay its SIGN_RESPONSE to the sandbox verbatim. A
    /// reply that is not a SIGN_RESPONSE, or a refusal (5 / 28), is an
    /// upstream failure — the upstream is trusted, so a non-answer is the
    /// upstream's fault, never the sandbox's.
    pub fn relay(self, reply_frame: &Frame) -> (Vec<u8>, Record) {
        match reply_frame.kind() {
            reply::SIGN_RESPONSE => {
                let out = encode_frame(reply::SIGN_RESPONSE, reply_frame.payload())
                    .expect("a reply that framed re-frames");
                let record = self.pending.take();
                (out, record.into_record(Record::served(kind::SIGN_REQUEST)))
            }
            reply::FAILURE | reply::EXTENSION_FAILURE => {
                self.pending.failed(UpstreamFailure::UpstreamRefused)
            }
            _ => self.pending.failed(UpstreamFailure::NotSignResponse),
        }
    }

    /// The daemon could not reach the operator's agent.
    pub fn unavailable(self) -> (Vec<u8>, Record) {
        let record = self.pending.take();
        let row = Record::refused(kind::SIGN_REQUEST, "upstream_unavailable", None);
        (failure(), record.into_record(row))
    }

    /// The daemon reached the agent but its reply was unusable.
    pub fn failed(self, failure_kind: UpstreamFailure) -> (Vec<u8>, Record) {
        self.pending.failed(failure_kind)
    }
}

/// The record-carrying half of a [`Forward`], kept after the upstream frame is
/// handed out. Dropped unresolved, it poisons the connection like the
/// pendings it continues.
#[derive(Debug)]
struct RelayPending<'c> {
    conn: Option<&'c mut Connection>,
    record: Option<SignRecord>,
}

impl Drop for RelayPending<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            conn.abandoned = true;
        }
    }
}

impl RelayPending<'_> {
    fn take(mut self) -> SignRecord {
        self.conn.take();
        self.record.take().expect("resolved once")
    }

    fn failed(self, failure_kind: UpstreamFailure) -> (Vec<u8>, Record) {
        let record = self.take();
        let row = Record::refused(
            kind::SIGN_REQUEST,
            "upstream_failed",
            Some(failure_kind.as_str()),
        );
        (failure(), record.into_record(row))
    }
}
