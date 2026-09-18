// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The KEY-HOLDING SEAT: the daemon-side handler for `proxenos/agent/1`
//! (gortyn/4.2). The mesh crate carries the wire and stays grant-blind; this
//! file runs the whole gate and writes the seat's audit chain — the
//! [`crate::ssh::KernelSshHandler`] division, verbatim.
//!
//! # What this door is, and how it differs from the local one
//!
//! [`crate::agent`] serves a SANDBOX over a Unix socket on this seat, and its
//! attribution is the listener's. This door serves a PEER SEAT over the mesh,
//! and its attribution is the CONNECTION's. Everything below follows from that
//! one difference:
//!
//! | | the local door | here |
//! |---|---|---|
//! | who is asking | the sandbox behind the listener | `Requester::Peer(uuid)`, resolved per REQUEST from the TLS-verified peer |
//! | membership set | the live handle | the request's own snapshot, threaded to the verdict, the identities filter and the naming gate |
//! | posture | `off` serves unevaluated, `audit` serves advisory | ENFORCED at every posture |
//! | refusals | a row each time | budgeted per (peer, reason) — a REMOTE party sets the rate |
//! | the FAILURE byte | the client's answer to a refusal | only ever the UPSTREAM's own answer |
//! | audit actors | the sandbox | ALL-`None`; a foreign principal rides in-payload |
//!
//! # The sole authority parser
//!
//! Only raw ssh-agent protocol messages cross the wire. No field carries a
//! parsed or policy-bearing fact, so this seat runs its OWN instance of the
//! broker's per-stream connection state over the received bytes and derives
//! every verdict input itself. That is what makes "a compromised dialing seat
//! cannot widen its own scope" true, and why version skew between the two
//! seats' broker crates cannot widen authority — only this seat's parse
//! reaches the verdict.
//!
//! The broker crate is UNTOUCHED (P4-31). A received `(type, payload)` is fed
//! to it with its own encoder (`encode_frame` -> [`Connection::push`] ->
//! [`Connection::next`]); a reply comes back FRAMED and the tenant strips the
//! 4-byte length, because the mesh wire carries one length and not two.
//!
//! # Two coverage reads, not one (P4-18)
//!
//! Both come from the REQUEST's snapshot, both set `advisory = false`, and
//! they are deliberately DIFFERENT lists:
//!
//! - the SIGN pre-check gets every key any `ssh-signing` record NAMES for this
//!   requester, prompt-marked records included. Otherwise the core refuses
//!   `key_not_covered` before `Step::Sign` and the verdict never gets to
//!   answer the `prompt_unavailable` decision 12 exists to deliver.
//! - the IDENTITIES filter gets the STANDING-covered keys only, so a key no
//!   human is present to approve is withheld and a stock client never asks to
//!   sign with it. The demand then shows as `identities_withheld` rather than
//!   as a denial.
//!
//! # The order that IS the security property
//!
//! turn (the mesh layer's) -> snapshot -> requester -> naming gate -> bounds
//! -> verdict (which spends) -> KEY RECORD, acknowledged -> upstream -> row ->
//! reply.
//!
//! The key record before the upstream is what makes revocation safe on the
//! release side: `served()` resolves only once the supervisor has RECORDED the
//! fingerprint on this connection and re-checked it under the CURRENT set, so
//! an install that overtakes the record cannot leave the connection
//! unsweepable with a signature in flight on it. Either `Err` ends the stream
//! and the upstream is NEVER contacted.
//!
//! The row before the reply is the local door's contract inherited unchanged:
//! the row is handed to a detached writer BEFORE the reply frame is written,
//! so a cancellation landing during the write leaves the row and no reply. A
//! forward cancelled while the upstream is awaited leaves NO `agent.request`
//! row at all — the spend and its `grant.allowed` stand, and the stream's
//! close row is the correlating record.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_grants::{DenyReason, Requester};
use proxenos_ipc::MeshId;
use proxenos_kernel::GrantPlane;
use proxenos_mesh::{
    AgentHandler, AgentKeySink, AgentOpen, AgentOpenVerdict, AgentOutcome, AgentSession,
    AgentStreamEnd,
};
use proxenos_mesh_cert::AuthorizedSet;
use proxenos_proto::audit::{AgentConnectionClosedPayload, AgentRequestPayload};
use proxenos_ssh_agent_broker::connection::{Connection, Outcome, Step, UpstreamFailure};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::identities::Coverage;
use proxenos_ssh_agent_broker::message::kind;
use proxenos_ssh_agent_broker::session_bind::{BindOutcome, BindRefusal};
use tokio::net::UnixStream;
use zeroize::Zeroizing;

use crate::agent::{UpstreamError, micros, now_unix, read_frame, request_row};
use crate::grants::refusal_budget::{PeerRefusalGate, RefusalBudget, RowVerdict};
use crate::grants::signing::{SigningRequest, SigningVerdict, signing_verdict};
use crate::mesh::hex;

/// `direction` on every row this seat writes — the `ssh.stream_closed`
/// vocabulary. The SERVING seat says `served` and names the REQUESTER in
/// `peer_device_uuid`; a cross-seat join normalizes the two seats by audit
/// source and direction before matching, never by equating the raw fields.
const DIRECTION_SERVED: &str = "served";

/// The enforcement point, unchanged: one point, two listeners.
const SIGNING_POINT: &str = "ssh_signing";

/// Refusal EVENTS one (peer, reason) bucket may put on the chain per window.
///
/// # What the measurement found (gortyn/4.2 OQ5, thor / macOS, 2026-09-18)
///
/// `measure_the_refusal_rate_a_hostile_peer_can_force` measured three things
/// on a rig with a real store and a real chain. A named peer forces **20,726
/// refusal events/s** through this handler. The audit chain — append-only,
/// hash-linked, ONE process-wide writer shared with every other subsystem —
/// absorbs **5,991 rows/s**. A verdict denial is a PAIR, so the chain
/// saturates at ~3,000 events/s: **14% of the rate one peer can force.**
///
/// That is the finding this number is chosen from, and it is not the one the
/// design assumed. Unbudgeted, a single hostile member does not merely grow
/// the chain — it DENIES it to the whole daemon, because every other
/// subsystem's rows queue behind its refusals at the one writer. This is an
/// availability control that happens to bound disk, not the other way round.
///
/// The third measurement is the census: **7** reasons are reachable by a
/// named peer (`forbidden_type`, `key_not_covered`, `malformed`,
/// `no_matching_grant`, `peer_not_member`, `self_dial`, `unknown_type`), not
/// the registered array's 41. The budget is per (peer, reason), so the census
/// is the multiplier — using 41 would have overstated the bound six-fold.
///
/// # The derivation
///
/// 7 reasons × 4 events × 2 rows × 1440 windows = 80,640 rows/day for one
/// peer, 725,760 across the nine-member fleet, against a chain that absorbs
/// 517M/day. **0.14% of capacity, a ~700× margin**, versus 1.035 BILLION
/// rows/day unbudgeted — which is to say, saturated.
///
/// # What the measurement does NOT settle, stated rather than papered over
///
/// The availability threat is closed decisively; the DISK one only partly. A
/// sustained all-member attack still grows the chain by roughly 218 MB/day at
/// ~300 B/row. That is an operator-VISIBLE condition — the tracing WARN is
/// unconditional at every refusal, budget or no budget — rather than a silent
/// one, which is why it is a residual and not a defect. A longer window would
/// tighten it at the cost of forensic resolution; the measurement does not
/// pick between them, so 60 s stays as the unit an operator reasons in.
///
/// # On the number 4
///
/// It is the same value as the supervisor's
/// `REJECTION_ROWS_PER_SOURCE_PER_TICK`, and that is a coincidence, not the
/// derivation. That constant is recorded in `future/0084` as an explicit
/// GUESS with no measurement behind it; inheriting it "because the mould uses
/// 4" would launder a guess into a justification, which is precisely the
/// failure `future/0083` records. Note also that the two rates differ by more
/// than the shared numeral suggests: the mould admits 4 per 5 s tick per
/// source, this admits 4 per 60 s per bucket — 12× tighter per bucket.
pub(crate) const AGENT_REFUSAL_EVENTS_PER_WINDOW: u32 = 4;

/// The refusal budget's window, in seconds. See
/// [`AGENT_REFUSAL_EVENTS_PER_WINDOW`] for the measurement both numbers come
/// from; 60 s is the unit an operator reasons in ("refusals in the last
/// minute") and the measurement does not argue for another.
pub(crate) const AGENT_REFUSAL_WINDOW_SECS: u64 = 60;

/// Pending signs this daemon holds at its upstream agent across ALL peers.
///
/// The per-peer turn already bounds one requester seat to ONE pending sign, so
/// this is the fleet-wide multiplier bound decision 2 asks for — "a per-peer
/// bound cannot bound nine peers".
///
/// # What this is a bound ON (gortyn/4.2 OQ6, thor / macOS, 2026-09-18)
///
/// Not descriptors: each STREAM carries its own upstream connection (P4-22),
/// dialed lazily, so a permit costs no socket. Not the per-requester bound:
/// the turn already holds each seat to one in-flight request. It is the
/// FLEET'S SHARE of one resource the operator also uses — the upstream agent,
/// a single process behind a single socket — and the local door takes no
/// permit from this semaphore, deliberately, so the operator's own request is
/// never refused because the fleet is busy.
///
/// `measure_the_upstream_agents_sign_latency_and_concurrency` measured what
/// that costs the operator. OpenSSH's `ssh-agent` SERIALIZES: per-sign is flat
/// at ~370 µs while wall time grows linearly in concurrency (5.9 ms at K=16,
/// 10.5 ms at K=32), so throughput plateaus around 2,700 signs/s. And the
/// queue is strict FIFO ACROSS CONNECTIONS — the operator's own ed25519 sign
/// issued behind K outstanding rsa-4096 signs waits K × 7.0 ms, measured to
/// within 3% at every K from 1 to 64 (109.1 ms observed against 111.9 ms
/// predicted at K=16; 451.4 against 447.7 at K=64).
///
/// # The derivation
///
/// The operator's worst-case wait is `cap × upstream_per_sign`, measured, not
/// assumed. From BELOW, the cap must not refuse legitimate fleet traffic: the
/// turn bounds the fleet to one sign per member, so a cap under the fleet size
/// (9) would refuse a lawful burst. From ABOVE, 16 holds the operator to 8 ms
/// behind a saturated fleet at the measured ed25519 upstream, 112 ms at
/// rsa-4096, and ~1.6 s at a 100 ms hardware-backed one.
///
/// # The residual
///
/// A touch-required or prompting upstream (~1 s/sign) puts the worst case at
/// 16 s, past any budget worth stating. The honest answer is that such an
/// upstream should not be serving the mesh at all rather than that this
/// constant should shrink — a cap small enough for it would refuse the
/// fleet's lawful traffic. No knob is added for a configuration nobody runs.
pub(crate) const AGENT_PENDING_SIGN_LIMIT: usize = 16;

/// The `proxenos/agent/1` key-holding seat.
///
/// A thin handle over [`Inner`] so `open` can hand each accepted stream an
/// owned reference: the seam takes `&self`, and a session outlives the call
/// that created it.
pub(crate) struct KernelAgentHandler {
    inner: Arc<Inner>,
}

struct Inner {
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
    pins: Arc<proxenos_kernel::ssh::SshPinStore>,
    /// The operator's upstream agent socket. NOT an `Option`: a seat that set
    /// `serve_agent` with no resolvable upstream refuses STARTUP, so by the
    /// time a handler exists there is a path. An upstream that is configured
    /// but DOWN stays a per-request `upstream_unavailable`.
    upstream: PathBuf,
    /// This seat's own endpoint, for the self-dial refusal. Injected rather
    /// than read from the plane: [`GrantPlane::seat_device_uuid`] reads the
    /// LIVE handle, and every identity question here is answered against the
    /// request's own snapshot.
    local_id: MeshId,
    budget: Arc<RefusalBudget>,
    /// The daemon-wide pending-sign cap.
    signs: Arc<tokio::sync::Semaphore>,
}

impl KernelAgentHandler {
    pub(crate) fn new(
        plane: Arc<GrantPlane>,
        audit: Arc<dyn AuditLog>,
        pins: Arc<proxenos_kernel::ssh::SshPinStore>,
        upstream: PathBuf,
        local_id: MeshId,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                plane,
                audit,
                pins,
                upstream,
                local_id,
                budget: Arc::new(RefusalBudget::new(
                    AGENT_REFUSAL_EVENTS_PER_WINDOW,
                    AGENT_REFUSAL_WINDOW_SECS,
                )),
                signs: Arc::new(tokio::sync::Semaphore::new(AGENT_PENDING_SIGN_LIMIT)),
            }),
        }
    }
}

impl Inner {
    /// Resolve the requester from `set` and `peer`, and nothing else.
    ///
    /// Two refusals share one reason by ruling: a peer the snapshot does not
    /// bind, and a peer whose cert has EXPIRED per that same snapshot. The
    /// second exists because membership is otherwise time-blind between
    /// snapshot installs (`future/0120`), and a path attacker can delay the
    /// snapshot that would detach a seat.
    ///
    /// `not_after_of` answering `None` means "not a member", which the first
    /// arm has already caught; it must never read as "expired".
    fn resolve(&self, peer: MeshId, set: &AuthorizedSet, now: u64) -> Option<String> {
        let uuid = set.sole_device_uuid_of(&peer)?;
        let not_after = set.not_after_of(uuid)?;
        // Inclusive of the instant, exactly as `verify_cert` treats it.
        (not_after >= now).then(|| uuid.to_owned())
    }

    /// This seat's own name, per the SAME snapshot.
    fn local_seat(&self, set: &AuthorizedSet) -> Option<String> {
        set.sole_device_uuid_of(&self.local_id).map(str::to_owned)
    }

    fn gate(&self, peer: MeshId, now: u64) -> PeerRefusalGate {
        PeerRefusalGate::new(self.budget.clone(), peer, now)
    }

    /// Append one row with ALL-`None` actors: the authority's record of a
    /// FOREIGN principal, attributed in-payload (the `ssh.stream_closed`
    /// served-row precedent). A local session in the actor columns would be a
    /// lie — no session on this seat drove this.
    async fn append(&self, row: AgentRequestPayload) {
        self.audit
            .append_or_log(proxenos_audit::build_event(row, None, None, None, None))
            .await;
    }

    /// An open-time refusal whose reason is the grant plane's: exactly ONE
    /// `grant.denied` row, budgeted, carrying the presenting endpoint.
    ///
    /// The tracing WARN is UNCONDITIONAL and happens first — only the durable
    /// row is budgeted, so a flood stays visible to an operator watching logs
    /// even once the chain stops growing.
    async fn deny_open(
        &self,
        peer: MeshId,
        requester: &str,
        reason: DenyReason,
        gate: &PeerRefusalGate,
    ) {
        tracing::warn!(
            target: "grants",
            peer = %hex(&peer),
            requester = %requester,
            reason = reason.as_str(),
            "agent tenant refused a stream open"
        );
        let RowVerdict::Write { suppressed } = gate.admit(reason.as_str()) else {
            return;
        };
        self.audit
            .append_or_log(proxenos_audit::build_event(
                proxenos_proto::audit::GrantDeniedPayload {
                    reason: reason.as_str().to_owned(),
                    class: proxenos_grants::GrantClass::SshSigning.as_str().to_owned(),
                    enforcement_point: SIGNING_POINT.to_owned(),
                    // Never advisory: a peer's verdict is enforced at every
                    // posture (decision 4).
                    advisory: false,
                    peer_device_uuid: requester.to_owned(),
                    presenting_endpoint_id: hex(&peer),
                    suppressed: Some(suppressed),
                },
                None,
                None,
                None,
                None,
            ))
            .await;
    }
}

#[async_trait::async_trait]
impl AgentHandler for KernelAgentHandler {
    /// The open-time gate, in the order the normative surface fixes. None of
    /// these contacts the upstream, and each writes exactly ONE budgeted row.
    ///
    /// `malformed` does not appear: the mesh layer owns the open frame's
    /// GRAMMAR and refuses before a handler is consulted, so this seat writes
    /// no row for it. Nor does `peer_stream_limit`, refused in the serve
    /// loop's accept path for the same reason. Both are registered only for
    /// the DIALING seat's relay gate.
    async fn open(&self, peer: MeshId, set: AuthorizedSet, open: AgentOpen) -> AgentOpenVerdict {
        let inner = &self.inner;
        let now = now_unix();
        let gate = inner.gate(peer, now);

        let Some(requester) = inner.resolve(peer, &set, now) else {
            inner
                .deny_open(peer, "", DenyReason::PeerNotMember, &gate)
                .await;
            return AgentOpenVerdict::Refused {
                reason: DenyReason::PeerNotMember.as_str().to_owned(),
            };
        };

        // Before any verdict, spending nothing. Only proxd holds the seat's
        // transport key, and the LOCAL door is strictly better for a local
        // ask (it keeps sandbox attribution), so a seat dialing itself is a
        // refusal on BOTH ends.
        if inner.local_seat(&set).as_deref() == Some(requester.as_str()) {
            tracing::warn!(
                target: "mesh",
                peer = %hex(&peer),
                requester = %requester,
                "agent tenant refused a self-dial"
            );
            if let RowVerdict::Write { suppressed } = gate.admit("self_dial") {
                let mut row = AgentRequestPayload {
                    outcome: "refused".into(),
                    reason: "self_dial".into(),
                    posture: inner.plane.posture().as_str().into(),
                    suppressed: Some(suppressed),
                    ..Default::default()
                };
                stamp(&mut row, &requester, &open);
                inner.append(row).await;
            }
            return AgentOpenVerdict::Refused {
                reason: "self_dial".into(),
            };
        }

        // The naming gate, from the SAME read the sign pre-check uses per
        // request (P4-15 + P4-18, one read so the two cannot disagree). A
        // member that is not a named requester holds no stream open past one
        // frame — and a requester named ONLY by a prompt-marked record DOES
        // open, sees its keys withheld, and is told `prompt_unavailable` per
        // request.
        match inner
            .plane
            .signing_records_naming_against(Requester::Peer(&requester), &set, now)
        {
            Err(reason) => {
                inner.deny_open(peer, &requester, reason, &gate).await;
                AgentOpenVerdict::Refused {
                    reason: reason.as_str().to_owned(),
                }
            }
            Ok(found) if !found.named => {
                inner
                    .deny_open(peer, &requester, DenyReason::NoMatchingGrant, &gate)
                    .await;
                AgentOpenVerdict::Refused {
                    reason: DenyReason::NoMatchingGrant.as_str().to_owned(),
                }
            }
            Ok(_) => {
                AgentOpenVerdict::Accepted(Box::new(KeyHoldingSession::new(inner.clone(), open)))
            }
        }
    }

    /// May a connection that served `key_fp` stay up?
    ///
    /// `covered_signing_keys`, never `verify`: the ledger and staleness are
    /// skipped by design, so the sweep never spends and a count-of-1 record's
    /// connection survives exhaustion. There is NO advisory collapse — the
    /// local `retains` keeps a stream up at `audit`, and doing that here would
    /// leave a revoked peer's signature path open at the fleet's DEFAULT
    /// posture.
    ///
    /// An unresolvable peer retains nothing.
    fn retains_key(&self, peer: MeshId, set: &AuthorizedSet, key_fp: &str) -> bool {
        let now = now_unix();
        let Some(requester) = self.inner.resolve(peer, set, now) else {
            return false;
        };
        self.inner
            .plane
            .covered_signing_keys_against(Requester::Peer(&requester), set, now)
            .iter()
            .any(|covered| covered == key_fp)
    }
}

/// The mesh appends every row this seat writes carries.
fn stamp(row: &mut AgentRequestPayload, requester: &str, open: &AgentOpen) {
    row.peer_device_uuid = requester.to_owned();
    row.direction = DIRECTION_SERVED.into();
    row.correlation_id = open.correlation_id.clone();
    if let Some(principal) = &open.principal {
        row.peer_attested_sandbox_id = principal.sandbox_id.clone();
        row.peer_attested_recipe_content_hash = principal.recipe_content_hash.clone();
    }
}

/// One accepted stream: its own broker connection state, its own upstream
/// agent connection, and its own request index.
struct KeyHoldingSession {
    inner: Arc<Inner>,
    open: AgentOpen,
    /// This STREAM's identity on the chain. A fresh uuid rather than the
    /// dialer's `correlation_id`, which is an unverified assertion and not
    /// required to be unique even across simultaneous streams.
    connection_id: String,
    /// The broker's per-connection state, NEVER shared across streams of one
    /// QUIC connection nor across doors: OpenSSH keeps bind state per agent
    /// connection, and sharing it would judge one stream's request against
    /// another's proved destination.
    driver: Connection,
    /// This stream's OWN upstream agent connection, never pooled, closed with
    /// the stream. Lazily dialed: an idle client holds no upstream connection.
    upstream: Option<UnixStream>,
    /// Counted over RECEIVED requests, from 0, for the cross-seat join.
    request_index: u64,
    tainted: bool,
    bind_attempt: Option<BindOutcome>,
    started: Instant,
    /// Why the handler ended the stream, for the close row that
    /// [`AgentStreamEnd::Local`] deliberately does not guess.
    local_close: Option<&'static str>,
}

impl KeyHoldingSession {
    fn new(inner: Arc<Inner>, open: AgentOpen) -> Self {
        Self {
            inner,
            open,
            connection_id: uuid::Uuid::new_v4().to_string(),
            driver: Connection::new(),
            upstream: None,
            request_index: 0,
            tainted: false,
            bind_attempt: None,
            started: Instant::now(),
            local_close: None,
        }
    }
}

/// Hand one row to a DETACHED writer and wait for it.
///
/// The local door's shape, and for its reason: spawn so a dropped caller
/// cannot kill the row, then await the handle so the row cannot follow the
/// reply onto the wire. The pin decoration shares the row's lifetime for the
/// same reason — waiting on a pin file must not make a judged row cancellable.
async fn record_request(inner: &Arc<Inner>, mut row: AgentRequestPayload, started: Instant) {
    let audit = inner.audit.clone();
    let pins = inner.pins.clone();
    if let Err(error) = tokio::spawn(async move {
        decorate_request(&pins, &mut row).await;
        row.duration_us = micros(started);
        audit
            .append_or_log(proxenos_audit::build_event(row, None, None, None, None))
            .await;
    })
    .await
    {
        tracing::error!(%error, "agent tenant request audit task failed");
    }
}

/// Pin lookup decorates audit metadata; it never grants authority.
async fn decorate_request(
    pins: &Arc<proxenos_kernel::ssh::SshPinStore>,
    row: &mut AgentRequestPayload,
) {
    let pins = pins.clone();
    if let Ok(fingerprint) = Fingerprint::parse(&row.destination_fingerprint) {
        row.derived_device_uuid =
            tokio::task::spawn_blocking(move || pins.device_for_hostkey(&fingerprint))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .unwrap_or_default();
    }
}

/// One exchange with a stream's own upstream agent connection.
///
/// A free function over the two pieces it needs, NOT a method: a live `Step`
/// holds `driver` mutably borrowed across the upstream await, and `&mut self`
/// here would extend that borrow over the whole session. Splitting the fields
/// is what lets the borrow checker see that the driver and the socket are
/// disjoint — the local door gets this for free because its two are locals.
///
/// Lazily connected, so an idle client holds no upstream connection; and once
/// connected any broken exchange is TERMINAL for this stream, because
/// resetting would silently reopen it after a possibly successful signature
/// write.
async fn round_trip(
    upstream: &mut Option<UnixStream>,
    path: &std::path::Path,
    request: &[u8],
) -> Result<proxenos_ssh_agent_broker::framing::Frame, UpstreamError> {
    if upstream.is_none() {
        *upstream = Some(
            UnixStream::connect(path)
                .await
                .map_err(|_| UpstreamError::Unavailable)?,
        );
    }
    let agent = upstream.as_mut().expect("connected above");
    agent
        .write_all(request)
        .await
        .map_err(|_| UpstreamError::Io)?;
    read_frame(agent).await
}

use tokio::io::AsyncWriteExt as _;

/// Strip the broker's 4-byte length prefix: the mesh wire carries ONE length,
/// and the inner message is the type byte and its payload.
fn inner_message(framed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    (framed.len() > 4).then(|| Zeroizing::new(framed[4..].to_vec()))
}

#[async_trait::async_trait]
impl AgentSession for KeyHoldingSession {
    async fn request(
        &mut self,
        peer: MeshId,
        set: AuthorizedSet,
        message: Zeroizing<Vec<u8>>,
        keys: &dyn AgentKeySink,
    ) -> AgentOutcome {
        // Destructured up front so the borrow checker can see that the
        // broker's `driver` and this stream's upstream SOCKET are disjoint. A
        // live `Step` holds `driver` mutably for as long as it exists, and any
        // `&mut self` method called while it does — the upstream round trip,
        // the row write — would extend that borrow over the whole session and
        // not compile. The local door never meets this because its two are
        // locals rather than fields.
        let Self {
            inner,
            open,
            connection_id,
            driver,
            upstream,
            request_index,
            tainted,
            bind_attempt,
            started: stream_started,
            local_close,
        } = self;
        let _ = stream_started;
        let started = Instant::now();
        let now = now_unix();
        let gate = inner.gate(peer, now);
        let index = *request_index;
        *request_index = request_index.saturating_add(1);

        // The requester is resolved PER REQUEST from the connection, through
        // ONE snapshot that also serves the cert-expiry check, the naming
        // gate, the identities coverage and the verdict's membership. The
        // session holds no resolved uuid: a newer set that re-bound this uuid
        // to another endpoint would otherwise let a stale connection sign.
        let Some(requester) = inner.resolve(peer, &set, now) else {
            refuse(
                inner,
                connection_id,
                open,
                peer,
                "",
                DenyReason::PeerNotMember.as_str(),
                0,
                index,
                &gate,
            )
            .await;
            *local_close = Some("mesh_closed");
            return AgentOutcome::RefusedThenEnd {
                reason: DenyReason::PeerNotMember.as_str().to_owned(),
            };
        };

        // The naming gate, re-applied PER REQUEST. Omission cuts an
        // already-open stream at its next request whatever that request is —
        // an identities request included — because the sweep's key-record rule
        // cannot cut a stream on which no key was ever recorded.
        let named =
            match inner
                .plane
                .signing_records_naming_against(Requester::Peer(&requester), &set, now)
            {
                Ok(found) if found.named => found.keys,
                Ok(_) => {
                    refuse(
                        inner,
                        connection_id,
                        open,
                        peer,
                        &requester,
                        DenyReason::NoMatchingGrant.as_str(),
                        message.first().copied().unwrap_or_default(),
                        index,
                        &gate,
                    )
                    .await;
                    *local_close = Some("mesh_closed");
                    return AgentOutcome::RefusedThenEnd {
                        reason: DenyReason::NoMatchingGrant.as_str().to_owned(),
                    };
                }
                Err(reason) => {
                    refuse(
                        inner,
                        connection_id,
                        open,
                        peer,
                        &requester,
                        reason.as_str(),
                        message.first().copied().unwrap_or_default(),
                        index,
                        &gate,
                    )
                    .await;
                    *local_close = Some("mesh_closed");
                    return AgentOutcome::RefusedThenEnd {
                        reason: reason.as_str().to_owned(),
                    };
                }
            };

        // BOUNDS BEFORE ANY VERDICT. The cap is taken on the MESSAGE TYPE
        // rather than after the core has produced a `Step::Sign`, for a
        // structural reason: `SignPending` can only be resolved with a
        // `DenyReason`, and `sign_capacity` is a tenant reason with no such
        // variant — so a refusal discovered after the core had parsed would
        // have to drop the pending, which poisons the connection. Taking it
        // here also satisfies "before upstream contact" with nothing to check.
        let _sign_permit = if message.first() == Some(&kind::SIGN_REQUEST) {
            match inner.signs.clone().try_acquire_owned() {
                Ok(permit) => Some(permit),
                Err(_) => {
                    refuse(
                        inner,
                        connection_id,
                        open,
                        peer,
                        &requester,
                        "sign_capacity",
                        kind::SIGN_REQUEST,
                        index,
                        &gate,
                    )
                    .await;
                    // The stream STAYS UP: teardown authority is the sweep's.
                    return AgentOutcome::Refused {
                        reason: "sign_capacity".into(),
                    };
                }
            }
        } else {
            None
        };

        // Re-frame for the core, which is otherwise UNTOUCHED. The mesh layer
        // has already refused an empty or over-cap inner message, so the type
        // byte is present and the payload is within the broker's own ceiling.
        let Some((&message_type, payload)) = message.split_first() else {
            *local_close = Some("framing");
            return AgentOutcome::End;
        };
        let Ok(framed) = encode_frame(message_type, payload) else {
            *local_close = Some("framing");
            return AgentOutcome::End;
        };
        let framed = Zeroizing::new(framed);
        if driver.push(&framed).is_err() {
            *local_close = Some("framing");
            return AgentOutcome::End;
        }

        // Coverage read #1: the NAMED keys, prompt-marked included, so the
        // core's pre-check passes and the verdict is reached. `advisory` is
        // false — the local door's `posture != On` would bypass the pre-check
        // entirely and is exactly the fail-open decision 4 names.
        let named_keys: Vec<Fingerprint> = named
            .iter()
            .filter_map(|key| Fingerprint::parse(key).ok())
            .collect();
        let step = match driver.next(&Coverage {
            keys: &named_keys,
            advisory: false,
        }) {
            Ok(Some(step)) => step,
            // The core classified the re-framed bytes as a framing fault, or
            // produced nothing from a complete frame. Either way the stream
            // ends with no frame.
            Ok(None) | Err(_) => {
                *local_close = Some("framing");
                return AgentOutcome::End;
            }
        };

        let mut grant_id = None;
        let mut close_after_reply = None;
        let mut verdict_denied = false;
        let mut spent = false;
        let (reply, record) = match step {
            Step::Reply { frame, record } => (frame, record),
            Step::Identities(pending) => {
                match round_trip(upstream, &inner.upstream, &[0, 0, 0, 1, 11]).await {
                    Ok(frame) => {
                        // Coverage read #2, from the SAME snapshot: the STANDING
                        // union only, so a prompt-only key is withheld.
                        let standing: Vec<Fingerprint> = inner
                            .plane
                            .covered_signing_keys_against(Requester::Peer(&requester), &set, now)
                            .iter()
                            .filter_map(|key| Fingerprint::parse(key).ok())
                            .collect();
                        pending.answer(
                            &frame,
                            &Coverage {
                                keys: &standing,
                                advisory: false,
                            },
                        )
                    }
                    Err(error) => {
                        close_after_reply = error.close_reason();
                        match error {
                            UpstreamError::Unavailable | UpstreamError::Io => pending.unavailable(),
                            UpstreamError::Framing => {
                                pending.failed(UpstreamFailure::ReplyNotFramed)
                            }
                        }
                    }
                }
            }
            Step::Sign(pending) => {
                let context = pending.context();
                let key_fp = context.key_fp.as_str().to_owned();
                // Copy only verified audit metadata before the await. The verdict
                // task owns a complete denial event even if this stream resets.
                let mut denial_row = request_row(
                    "",
                    connection_id,
                    proxenos_ssh_agent_broker::connection::Record {
                        request: kind::SIGN_REQUEST,
                        outcome: Outcome::Served,
                        key_fp: Some(context.key_fp.clone()),
                        context: Some(context.clone()),
                        identities: None,
                        bind: None,
                        bind_hostkey_fp: None,
                        is_forwarding: None,
                        advisory: false,
                    },
                    inner.plane.posture(),
                    None,
                    None,
                    0,
                );
                denial_row.tainted |= *tainted;
                denial_row.bind_attempt = match *bind_attempt {
                    None => "",
                    Some(BindOutcome::Verified) => "verified",
                    Some(BindOutcome::Refused(_)) => "refused",
                }
                .into();
                stamp(&mut denial_row, &requester, open);
                denial_row.request_index = Some(index);
                decorate_request(&inner.pins, &mut denial_row).await;
                let decision = signing_verdict(
                    &inner.plane,
                    &inner.audit,
                    SigningRequest {
                        key_fp: &key_fp,
                        requester: Requester::Peer(&requester),
                        kind: context.sign_kind(),
                        now,
                        // The REQUEST's snapshot, so the verdict's membership
                        // is the one the requester was resolved from.
                        set: Some(set.clone()),
                        presenting_endpoint_id: hex(&peer),
                        budget: Some(gate.clone()),
                        denial_request: Some(crate::grants::signing::DenialRequest {
                            row: denial_row,
                            started,
                        }),
                    },
                )
                .await;
                grant_id = decision.grant_id.clone();
                spent = decision.spent;
                verdict_denied = matches!(decision.verdict, SigningVerdict::Refuse { .. });
                match decision.verdict {
                    SigningVerdict::Refuse { reason } => pending.deny(reason),
                    SigningVerdict::Sign => {
                        // The key is RECORDED and ACKNOWLEDGED before any
                        // upstream contact. Until this resolves `Ok` the
                        // connection is not provably sweepable, and a
                        // signature released on it could outlive a revocation.
                        let forward = pending.allow();
                        if let Err(error) = keys.served(&key_fp).await {
                            tracing::warn!(
                                target: "mesh",
                                peer = %hex(&peer),
                                error = %error,
                                "agent key record was not acknowledged; ending the stream \
                                 without contacting the upstream"
                            );
                            // Resolve the pending so the driver is not left
                            // poisoned, and DISCARD its reply: nothing is
                            // written, and no `agent.request` row is written
                            // either — this is a cancellation, and the spend
                            // and its `grant.allowed` stand (P4-25).
                            let _ = forward.unavailable();
                            *local_close = Some("mesh_closed");
                            return AgentOutcome::End;
                        }
                        match round_trip(upstream, &inner.upstream, &forward.upstream_frame.clone())
                            .await
                        {
                            Ok(frame) => forward.relay(&frame),
                            Err(error) => {
                                close_after_reply = error.close_reason();
                                match error {
                                    UpstreamError::Unavailable | UpstreamError::Io => {
                                        forward.unavailable()
                                    }
                                    UpstreamError::Framing => {
                                        forward.failed(UpstreamFailure::ReplyNotFramed)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        };

        let reply = Zeroizing::new(reply);
        if let Some(bind) = record.bind {
            *bind_attempt = Some(bind);
            *tainted |= bind == BindOutcome::Refused(BindRefusal::Forwarding);
        }
        let refused = match &record.outcome {
            Outcome::Served => None,
            Outcome::Refused { reason, .. } => Some(*reason),
        };
        let mut row = request_row(
            "",
            connection_id,
            record,
            inner.plane.posture(),
            grant_id,
            // Never advisory for a peer (decision 4), so there is no advisory
            // denial to report.
            None,
            micros(started),
        );
        row.tainted |= *tainted;
        row.bind_attempt = match *bind_attempt {
            None => "",
            Some(BindOutcome::Verified) => "verified",
            Some(BindOutcome::Refused(_)) => "refused",
        }
        .into();
        stamp(&mut row, &requester, open);
        row.request_index = Some(index);

        // The detached verdict worker already wrote (or withheld) its denial
        // pair. Other refusals are budgeted only if they spent no counted use.
        if !verdict_denied {
            if let Some(reason) = refused {
                tracing::warn!(target: "mesh", peer = %hex(&peer), requester = %requester,
                    reason, "agent tenant refused a request");
            }
            let budgeted = refused.is_some() && !spent;
            let write = if budgeted {
                gate.admit(refused.expect("a budgeted event is a refusal"))
            } else {
                RowVerdict::Write { suppressed: 0 }
            };
            if let RowVerdict::Write { suppressed } = write {
                row.suppressed = budgeted.then_some(suppressed);
                record_request(inner, row, started).await;
            }
        }

        if let Some(reason) = refused {
            // Every refusal this seat makes crosses as a TYPED refusal with
            // its reason (P4-20). The core's FAILURE reply is discarded: a
            // `reply` carrying the FAILURE byte must only ever mean the
            // UPSTREAM said so.
            if let Some(reason) = close_after_reply {
                *local_close = Some(reason);
                return AgentOutcome::RefusedThenEnd {
                    reason: refused.unwrap_or(reason).to_owned(),
                };
            }
            return AgentOutcome::Refused {
                reason: reason.to_owned(),
            };
        }
        let Some(message) = inner_message(&reply) else {
            *local_close = Some("framing");
            return AgentOutcome::End;
        };
        if let Some(reason) = close_after_reply {
            *local_close = Some(reason);
            return AgentOutcome::RefusedThenEnd {
                reason: reason.to_owned(),
            };
        }
        AgentOutcome::Reply(message)
    }

    /// Exactly once per accepted stream. `requests = 0` writes NOTHING: a
    /// stream opened and closed with nothing on it leaves no permanent row
    /// (decision 8), so an accepted-then-idle stream is not a chain-growth
    /// lever.
    async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64) {
        if requests == 0 {
            return;
        }
        let reason = match end {
            AgentStreamEnd::Fin => "eof",
            AgentStreamEnd::Framing => "framing",
            AgentStreamEnd::Io => "io",
            AgentStreamEnd::MeshClosed => "mesh_closed",
            // The mesh layer deliberately does not guess why the handler
            // ended a stream, because the handler already knows.
            AgentStreamEnd::Local => self.local_close.unwrap_or("framing"),
        };
        // A close row is never budgeted, and decision 8 says so explicitly:
        // budgeting it would not close the named requester's append path, and
        // a truncated close record is worse than a bounded one.
        self.inner
            .audit
            .append_or_log(proxenos_audit::build_event(
                AgentConnectionClosedPayload {
                    sandbox_id: String::new(),
                    connection_id: self.connection_id.clone(),
                    reason: reason.to_owned(),
                    requests,
                    duration_us: micros(self.started),
                    // Resolving the peer again here would need a snapshot the
                    // close path does not have; the row's correlation is the
                    // `connection_id` its request rows carry.
                    peer_device_uuid: String::new(),
                    direction: DIRECTION_SERVED.to_owned(),
                    correlation_id: self.open.correlation_id.clone(),
                },
                None,
                None,
                None,
                None,
            ))
            .await;
    }
}

/// One budgeted refusal row for a request refused before the core saw it.
#[allow(clippy::too_many_arguments)]
async fn refuse(
    inner: &Arc<Inner>,
    connection_id: &str,
    open: &AgentOpen,
    peer: MeshId,
    requester: &str,
    reason: &'static str,
    message_type: u8,
    index: u64,
    gate: &PeerRefusalGate,
) {
    {
        tracing::warn!(
            target: "mesh",
            peer = %hex(&peer),
            requester = %requester,
            reason = reason,
            "agent tenant refused a request"
        );
        let RowVerdict::Write { suppressed } = gate.admit(reason) else {
            return;
        };
        let mut row = AgentRequestPayload {
            connection_id: connection_id.to_owned(),
            message_type: message_type.into(),
            outcome: "refused".into(),
            reason: reason.to_owned(),
            posture: inner.plane.posture().as_str().into(),
            suppressed: Some(suppressed),
            request_index: Some(index),
            ..Default::default()
        };
        stamp(&mut row, requester, open);
        inner.append(row).await;
    }
}

/// WARN one line per installed `ssh-signing` record that names a PEER
/// requester — the rows going LIVE the moment this seat serves (P4-28).
///
/// This is the first of the approval surface's three carrying duties, and it
/// exists because the phone's grant rendering cannot yet show a requester
/// subtitle: an operator approved those requester rows while the dimension was
/// INERT, and setting `serve_agent` is what turns them into live authority.
/// The gap is named and accepted in the PRD; this WARN, the arming runbook's
/// pre-serve step and the detection property (a served row with an empty
/// `peer_attested_sandbox_id` is a host-side or unattributed request) are what
/// carry it until then.
///
/// WARN and never a refusal: an operator who meant it must be able to serve,
/// and a seat that refused to start over its own installed grants would be
/// unarmable by the very records the ceremony just delivered.
///
/// Names uuids only. There is no display name a daemon can reach that costs no
/// new dependency — petnames live on the signing device and the Fleet pane's
/// map is app-local, both by the `future/0065` doctrine — so the uuid IS the
/// approval surface's named gap, restated at startup rather than papered over.
pub(crate) fn warn_live_requester_rows(plane: &GrantPlane) {
    let Some(set) = plane.installed() else {
        // The honest answer at boot, before the first poll tick lands, and on
        // a seat whose courier has never delivered. Silence here would read as
        // "no requester rows", which is a different and much more comfortable
        // claim than "unknown".
        tracing::warn!(
            target: "grants",
            "serve_agent is set but NO grant set is installed: the requester rows this \
             seat is about to serve are unknown. Review them once the set lands."
        );
        return;
    };
    warn_changed_requester_rows(plane, &set, None);
}

/// Warn for the peer authority added or changed by this exact installation.
/// A sequence-only refresh must not repeat the entire authority inventory.
pub(crate) fn warn_changed_requester_rows(
    plane: &GrantPlane,
    set: &proxenos_mesh_cert::VerifiedGrantSet,
    previous: Option<&proxenos_mesh_cert::VerifiedGrantSet>,
) {
    let now = now_unix();
    let Some(seat) = plane.seat_device_uuid() else {
        tracing::warn!(
            target: "grants",
            "serve_agent is set but this seat resolves no device_uuid in the installed \
             membership: it authorizes nothing until it is enrolled."
        );
        return;
    };
    let Some(subject) = plane.subject_user() else {
        tracing::warn!(
            target: "grants",
            "serve_agent is set but this seat has no subject user: it authorizes nothing."
        );
        return;
    };
    let mut named = 0usize;
    for record in set.records() {
        let profile = record.profile();
        if profile.class() != proxenos_grants::GrantClass::SshSigning.discriminant()
            || record.seat_device_uuid() != seat
            || record.subject_user() != subject
        {
            continue;
        }
        let Some(current) = record.valid_at(now) else {
            continue;
        };
        let Ok(proxenos_grants::Binding::SshSigningV1(binding)) =
            proxenos_grants::decode_binding(profile, current.binding())
        else {
            continue;
        };
        if binding.requester_device_uuids.is_empty() {
            continue;
        }
        named += 1;
        if previous.is_some_and(|set| {
            set.records().iter().any(|old| {
                old.valid_at(now).is_some_and(|old| {
                    old.grant_id() == current.grant_id()
                        && old.profile() == current.profile()
                        && old.subject_user() == current.subject_user()
                        && old.seat_device_uuid() == current.seat_device_uuid()
                        && old.binding() == current.binding()
                        && old.not_before_unix() == current.not_before_unix()
                        && old.expires_at_unix() == current.expires_at_unix()
                        && old.use_count() == current.use_count()
                        && old.human_in_loop() == current.human_in_loop()
                })
            })
        }) {
            continue;
        }
        tracing::warn!(
            target: "grants",
            grant_id = %current.grant_id(),
            requesters = %binding.requester_device_uuids.join(","),
            keys = %binding.key_fingerprints.join(","),
            kinds = %binding.kinds.join(","),
            any_user = binding.any_user,
            users = %binding.users.join(","),
            any_destination = binding.any_destination,
            allow_unbound_destination = binding.allow_unbound_destination,
            destinations = %binding.dest_hostkey_fingerprints.join(","),
            namespaces = %binding.sshsig_namespaces.join(","),
            human_in_loop = current.human_in_loop(),
            expires_at_unix = current.expires_at_unix(),
            "serve_agent: this ssh-signing record names a PEER requester and goes LIVE now \
             — any principal on that seat can ask for these keys"
        );
    }
    if named == 0 {
        tracing::info!(
            target: "grants",
            seq = set.seq(),
            "serve_agent: no installed ssh-signing record names a peer requester, so no \
             peer can be served yet"
        );
    }
}

#[cfg(test)]
mod tests;
