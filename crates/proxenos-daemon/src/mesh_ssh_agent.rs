// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The KEY-HOLDING SEAT: the daemon-side handler for `proxenos/ssh-agent/1`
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
//! | the FAILURE byte | the client's answer to a refusal | never on the wire: every refusal, the upstream's own FAILURE included (`upstream_failed`), crosses TYPED (P4-20) |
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
use std::time::{Instant, SystemTime};

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_grants::{DenyReason, Requester};
use proxenos_ipc::MeshId;
use proxenos_kernel::GrantPlane;
use proxenos_mesh::{
    AgentKeySink, AgentOpen, AgentOpenVerdict, AgentOutcome, AgentSession, AgentStreamEnd,
    SshAgentHandler,
};
use proxenos_mesh_cert::AuthorizedSet;
use proxenos_proto::audit::{AgentConnectionClosedPayload, AgentRequestPayload};
use proxenos_ssh_agent_broker::connection::{Connection, Outcome, Step, UpstreamFailure};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::identities::Coverage;
use proxenos_ssh_agent_broker::message::kind;
use proxenos_ssh_agent_broker::session_bind::{BindOutcome, BindRefusal};
use zeroize::Zeroizing;

use crate::agent::upstream::Upstream;
use crate::agent::{
    CoverageCheck, UpstreamError, micros, now_unix, read_frame, request_row, stamp_connection,
    wall_micros,
};
use crate::grants::refusal_budget::{PeerRefusalGate, RefusalBudget, RowVerdict};
use crate::grants::signing::{SigningRequest, SigningVerdict, signing_verdict_holding};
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
/// # Measured pressure and conservative bound (gortyn/4.2 OQ5)
///
/// The 2026-09-18 security-review rerun, on this macOS host, measured 14,754
/// verdict-denial events/s with every WARN formatted and written to a file,
/// and 5,544 rows/s appending populated denial pairs to the real audit chain.
/// Two rows per denial exceed that standalone writer capacity on this path.
/// These are local handler/store measurements, not fleet throughput guarantees.
///
/// The original seven-reason sample was incomplete. The corrected witnesses
/// reach 15 reasons, but still do not prove an exhaustive census. Use ALL 47
/// registered reasons as the conservative multiplier: 47 × 4 events × 2 rows
/// × 1440 windows = 541,440 rows/day per peer, or 4,872,960 for nine members.
/// That is 56.4 rows/s, about 100 times below the measured writer capacity.
/// (41 until gortyn/phase-6 registered its four approval outcomes and
/// future/0284 its `target_service_unverified`. This door never writes one of
/// them — its tenant never prompts, and an admission alone looks at the SSH
/// port — so they only make the bound more conservative. 46 until
/// coordinator-roles part 1 registered `no_capability_key`, which this door
/// does write, when the key-holding seat itself has no key. The method, ALL
/// registered reasons, is unchanged.)
///
/// At the explicitly assumed 300 B/row, the budgeted-refusal component is
/// 1.46 GB/day across nine members. This is not a total disk-growth bound:
/// decision 8 leaves allowed/spent/served/close rows and refusal WARNs
/// unbudgeted. Restart/clock residuals are unchanged. The measurement
/// corrects the rationale; it changes neither the 4-event budget nor the
/// 60-second forensic window. See the PRD's OQ5 record for run id and scope.
///
/// The supervisor's similarly numbered rejection budget is independent and
/// remains the unmeasured follow-up recorded in `future/0084`.
pub(crate) const AGENT_REFUSAL_EVENTS_PER_WINDOW: u32 = 4;

/// The refusal budget's window, in seconds. See
/// [`AGENT_REFUSAL_EVENTS_PER_WINDOW`] for the measurement both numbers come
/// from; 60 s is the unit an operator reasons in ("refusals in the last
/// minute") and the measurement does not argue for another.
pub(crate) const AGENT_REFUSAL_WINDOW_SECS: u64 = 60;

/// Upstream agent CONNECTIONS this daemon holds open across ALL peers.
///
/// Distinct from [`AGENT_PENDING_SIGN_LIMIT`], which bounds pending SIGNS. An
/// idle accepted stream holds its upstream connection open (P4-22) without
/// ever taking a sign permit, so that bound does not bound this resource at
/// all — and the mesh layer admits `AGENT_PEER_STREAM_LIMIT` = 64 streams per
/// peer, so nine members reach **576 concurrent upstream connections**.
///
/// # The measurement (gortyn/4.2 security review Q3, thor / macOS)
///
/// `measure_the_upstream_agents_concurrent_connection_ceiling` found that
/// OpenSSH's `ssh-agent` imposes NO cap of its own: it served 700 concurrent
/// connections without refusing. Its ceiling is its `RLIMIT_NOFILE` — the same
/// agent under a deliberate 128-descriptor limit served 118. And
/// `launchctl limit maxfiles` on this host is **256**, which is what a
/// launchd-started agent inherits, so a real operator's agent serves roughly
/// 246.
///
/// **576 exhausts 246 twice over.** Four busy members would leave the operator
/// unable to reach their own agent — a denial of service on precisely the key
/// this tenant exists to protect, and the failure lands on the operator rather
/// than on the peers causing it.
///
/// # The derivation
///
/// The fleet gets at most half of a conservative agent, so the operator always
/// keeps more capacity than the whole mesh can take: 128 against ~246 leaves
/// ≥118 for the operator and their tools at every moment. Deliberately
/// DAEMON-WIDE and not a smaller per-peer stream limit, for decision 2's own
/// reason — a per-peer bound cannot bound nine peers.
///
/// A stream refused here is answered `upstream_unavailable`, which is what it
/// is from the requester's side, and costs no new audit vocabulary.
///
/// # One peer's share of it
///
/// A daemon-wide bound alone let ONE named requester take the whole fleet's
/// share: identities-only streams record no key, so the sweep spares them, and
/// the naming gate cuts a stream only at its next request, which an idle
/// holder never sends. Two requesters × 64 idle streams held all 128, and
/// every other member's first upstream contact was refused (gortyn/4.6 review
/// F-19). [`AGENT_PEER_UPSTREAM_SHARE`] and [`AGENT_UPSTREAM_RESERVE`] are the
/// fair share that answers it.
pub(crate) const AGENT_UPSTREAM_CONNECTION_LIMIT: usize = 128;

/// One peer's FAIR SHARE of [`AGENT_UPSTREAM_CONNECTION_LIMIT`]: the upstream
/// connections it may take whenever any is free.
///
/// # The rule (operator ruling, 2026-09-23 — fair share with a reserve)
///
/// A peer holding FEWER than its share takes a permit whenever one is free. A
/// peer at or past its share takes one ONLY IF at least
/// [`AGENT_UPSTREAM_RESERVE`] stay free after the take. Past that it is
/// refused `upstream_unavailable`, as at the daemon-wide bound.
///
/// # The derivation
///
/// The most streams one HONEST forwarding door can present at once is the
/// door's driven limit — `proxenos_sandbox::agent::AGENT_DRIVEN_LIMIT` = 32;
/// its queued connections have no task and therefore no stream — so a busy
/// door is always within its share, and the const-assert below ties the two.
///
/// # What follows from it
///
/// - A lone busy seat — several doors at once — can use up to the mesh
///   layer's 64-stream per-peer bound while the fleet is quiet: beyond-share
///   takes are refused only when they would eat into the reserve.
/// - The starvation bound: beyond-share takes never consume the last
///   [`AGENT_UPSTREAM_RESERVE`] permits, so any peer still within its share
///   can always get one while the reserve lasts — one member's idle streams
///   cannot lock every other member out.
/// - The residual, the same as a hard per-peer cap's: four or more named
///   requesters EACH holding their full share still exhaust the 128, because
///   takes within a share may use the reserve.
pub(crate) const AGENT_PEER_UPSTREAM_SHARE: usize = 32;

/// Permits a peer past its [`AGENT_PEER_UPSTREAM_SHARE`] may never take: the
/// part of [`AGENT_UPSTREAM_CONNECTION_LIMIT`] held back for peers still
/// within theirs. One share's worth, so a member arriving at a busy seat can
/// still bring a full door's worth of streams.
pub(crate) const AGENT_UPSTREAM_RESERVE: usize = 32;

const _: () = assert!(
    AGENT_PEER_UPSTREAM_SHARE == proxenos_sandbox::agent::AGENT_DRIVEN_LIMIT,
    "a peer's upstream share is one honest door's driven limit"
);
const _: () = assert!(
    AGENT_UPSTREAM_RESERVE <= AGENT_UPSTREAM_CONNECTION_LIMIT - AGENT_PEER_UPSTREAM_SHARE,
    "the reserve must leave a full share takeable before it starts"
);

/// Pending signs this daemon holds at its upstream agent across ALL peers.
///
/// The per-peer turn bounds one requester seat to ONE request that reaches
/// `served()` and the upstream, so this is the fleet-wide multiplier bound
/// decision 2 asks for — "a per-peer bound cannot bound nine peers".
///
/// The turn does NOT bound verdicts. A FIN, reset or second frame cancels the
/// request and releases the turn while its detached verdict keeps running (a
/// ledger await can last up to 10 s), so the seat's next request can reach a
/// verdict concurrently with it. The permit therefore rides INTO the detached
/// verdict task (`signing_verdict_holding`) and is released only when the
/// verdict finishes, so detached verdicts stay inside this cap (gortyn/4.6
/// review F-21).
///
/// # What this is a bound ON (gortyn/4.2 OQ6, thor / macOS, 2026-09-18)
///
/// Not descriptors: each STREAM carries its own upstream connection (P4-22),
/// dialed lazily, so a permit costs no socket. Not the per-requester bound:
/// the turn already holds each seat to one request at the upstream. It is the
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
/// turn bounds the fleet to one sign per member at the upstream, so a cap under the fleet size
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

/// The `proxenos/ssh-agent/1` key-holding seat.
///
/// A thin handle over [`Inner`] so `open` can hand each accepted stream an
/// owned reference: the seam takes `&self`, and a session outlives the call
/// that created it.
pub(crate) struct KernelSshAgentHandler {
    inner: Arc<Inner>,
}

struct Inner {
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
    pins: Arc<proxenos_kernel::ssh::SshPinStore>,
    /// The operator's upstream agent socket. NOT an `Option`: a seat that set
    /// `serve_ssh_agent` with no resolvable upstream refuses STARTUP, so by the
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
    /// The daemon-wide cap on OPEN upstream connections.
    upstreams: Arc<tokio::sync::Semaphore>,
    /// How many of `upstreams`' permits each peer holds, keyed by the
    /// TLS-verified endpoint — the fair-share rule's input. An entry no slot
    /// references any more is pruned at the next take, so the map is bounded
    /// by the peers holding upstream connections right now.
    peer_upstreams:
        std::sync::Mutex<std::collections::HashMap<MeshId, Arc<std::sync::atomic::AtomicUsize>>>,
    work: tokio_util::task::TaskTracker,
    /// Every handler/session reference is a possible producer. Keep the
    /// drain open until even aborted nested stream tasks have dropped their
    /// references, before relying on an empty set of detached writers.
    _producer: tokio_util::task::task_tracker::TaskTrackerToken,
}

impl KernelSshAgentHandler {
    pub(crate) fn new(
        plane: Arc<GrantPlane>,
        audit: Arc<dyn AuditLog>,
        pins: Arc<proxenos_kernel::ssh::SshPinStore>,
        upstream: PathBuf,
        local_id: MeshId,
        work: tokio_util::task::TaskTracker,
    ) -> Self {
        // P4-28 on a seat whose first grant install precedes its first local
        // client (gortyn/4.6 review F-30): the install-time WARN found no
        // subject and said only that, and nothing re-ran it once the subject
        // latched — so the peer authority went live silently. The latch now
        // restates the installed peer rows. Nothing when no set is installed:
        // the startup WARN already said so, and the first install will speak.
        plane.on_first_subject(|plane| {
            if let Some(set) = plane.installed() {
                warn_changed_requester_rows(plane, &set, None);
            }
        });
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
                upstreams: Arc::new(tokio::sync::Semaphore::new(AGENT_UPSTREAM_CONNECTION_LIMIT)),
                peer_upstreams: std::sync::Mutex::default(),
                _producer: work.token(),
                work,
            }),
        }
    }
}

impl Inner {
    /// Resolve the requester from `set` and `peer`, and nothing else.
    ///
    /// Two refusals share one reason by ruling: a peer the snapshot does not
    /// bind, and a peer whose cert has EXPIRED per that same snapshot. The
    /// second keeps the tenant's own resolution as strict as the transport
    /// gate, which since `future/0120` also judges each member at the clock:
    /// a path attacker can delay the snapshot that would detach a seat, so
    /// expiry is checked here, per request, without waiting for one.
    ///
    /// Retention resolves through here too ([`SshAgentHandler::retains_key`]),
    /// so the expiry is re-checked by the SWEEP as well as at open and per
    /// request: a lapsed requester's connection that served a key retains
    /// nothing, and the supervisor's next sweep closes it — recorded
    /// `revoked`, a membership loss (ruling 3: an expired cert is a
    /// membership fact, not a grant omission; the supervisor classifies the
    /// agent clause's close that way since G1's gortyn/4.6 fix, 72c44090),
    /// never `grant-revoked`, which ruling 2 reserves for omission
    /// (gortyn/4.6 review F-15). Completion of an in-flight request is
    /// therefore bounded by the cert's expiry plus at most one sweep tick; a
    /// connection that never served a key is cut at its next request
    /// instead.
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

    /// Claim one upstream connection's slot for `peer` under the fair-share
    /// rule ([`AGENT_PEER_UPSTREAM_SHARE`]). `None` is answered
    /// `upstream_unavailable`, the WARN saying which bound was hit.
    ///
    /// The check and the take happen under ONE lock, which every take goes
    /// through, so two takes cannot both see the last beyond-reserve permit
    /// free. A release only ever frees permits, so racing one is safe.
    fn take_upstream_slot(&self, peer: MeshId) -> Option<UpstreamSlot> {
        use std::sync::atomic::Ordering;
        let mut holders = self
            .peer_upstreams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A slot holds a reference to its peer's counter, so a counter only
        // the map references has no holder left.
        holders.retain(|_, held| Arc::strong_count(held) > 1);
        let held = holders.entry(peer).or_default().clone();
        let within_share = held.load(Ordering::SeqCst) < AGENT_PEER_UPSTREAM_SHARE;
        if !within_share && self.upstreams.available_permits() <= AGENT_UPSTREAM_RESERVE {
            tracing::warn!(
                target: "mesh",
                peer = %hex(&peer),
                share = AGENT_PEER_UPSTREAM_SHARE,
                reserve = AGENT_UPSTREAM_RESERVE,
                "agent tenant: this peer is past its share of upstream connections and \
                 only the reserve is left; refusing rather than taking it from the peers \
                 still within theirs"
            );
            return None;
        }
        let Ok(fleet) = self.upstreams.clone().try_acquire_owned() else {
            tracing::warn!(
                target: "mesh",
                limit = AGENT_UPSTREAM_CONNECTION_LIMIT,
                "agent tenant is at its daemon-wide upstream connection bound; \
                 refusing rather than spending the operator's agent descriptors"
            );
            return None;
        };
        held.fetch_add(1, Ordering::SeqCst);
        Some(UpstreamSlot {
            _fleet: fleet,
            peer: held,
        })
    }

    fn gate(&self, peer: MeshId, now: u64) -> PeerRefusalGate {
        PeerRefusalGate::new(self.budget.clone(), peer, now)
    }

    /// Append one row with ALL-`None` actors: the authority's record of a
    /// FOREIGN principal, attributed in-payload (the `ssh.stream_closed`
    /// served-row precedent). A local session in the actor columns would be a
    /// lie — no session on this seat drove this.
    ///
    /// Written from a DETACHED task and awaited, `record_request`'s shape and
    /// for its reason. The chain's `append` rolls back when its future is
    /// dropped, and the mesh layer drops `request()` on a FIN, a reset or a
    /// second frame — all three the REQUESTER's to send. Awaited inline, a
    /// refusal's row could be deleted by the party it refuses, after the
    /// budget had been debited and the withheld tally taken: an event neither
    /// written nor withheld.
    async fn append(&self, row: AgentRequestPayload) {
        let audit = self.audit.clone();
        if let Err(error) = self
            .work
            .spawn(async move {
                audit
                    .append_or_log(proxenos_audit::build_event(row, None, None, None, None))
                    .await;
            })
            .await
        {
            tracing::error!(%error, "agent tenant refusal audit task failed");
        }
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
        let event = proxenos_audit::build_event(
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
                // gortyn/phase-6's approval fields stay ABSENT: the tenant
                // never prompts (decision 2).
                ..Default::default()
            },
            None,
            None,
            None,
            None,
        );
        let audit = self.audit.clone();
        if let Err(error) = self
            .work
            .spawn(async move {
                audit.append_or_log(event).await;
            })
            .await
        {
            tracing::error!(%error, "agent tenant open-denial audit task failed");
        }
    }
}

#[async_trait::async_trait]
impl SshAgentHandler for KernelSshAgentHandler {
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
                stamp(&mut row, peer, &requester, &open);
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
                let reason = unnamed_reason(&found);
                inner.deny_open(peer, &requester, reason, &gate).await;
                AgentOpenVerdict::Refused {
                    reason: reason.as_str().to_owned(),
                }
            }
            Ok(_) => AgentOpenVerdict::Accepted(Box::new(KeyHoldingSession::new(
                inner.clone(),
                peer,
                open,
            ))),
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
    fn retains_key(&self, peer: MeshId, set: &AuthorizedSet, key_fp: &str, now: u64) -> bool {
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

/// Why a member that no CURRENT record names is refused, at open and per
/// request alike (gortyn/4.6 review F-37).
///
/// A requester named only by records whose window has ENDED is told
/// `grant_expired` — the reason this seat's local door gives for the same
/// lapse, and the one that sends an operator to renew rather than to mint.
/// `grant_expired` is already registered and the dialing seat's relay gate
/// passes it. A scheduled record never counts as expired (F-52), so a grant
/// that has not started yet stays `no_matching_grant`.
fn unnamed_reason(found: &proxenos_grants::SigningRecordsNaming) -> DenyReason {
    if found.named_by_expired {
        DenyReason::GrantExpired
    } else {
        DenyReason::NoMatchingGrant
    }
}

/// The mesh appends every row this seat writes carries.
fn stamp(row: &mut AgentRequestPayload, peer: MeshId, requester: &str, open: &AgentOpen) {
    row.peer_device_uuid = requester.to_owned();
    row.presenting_endpoint_id = hex(&peer);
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
    /// The TLS-verified connection peer, kept for the CLOSE row's attribution.
    ///
    /// This is a TRANSPORT fact, not an authorization one, and decision 3 is
    /// untouched by it: D3 forbids caching a resolved requester UUID, because
    /// a newer set may re-bind an endpoint to another device. The endpoint
    /// itself cannot be re-bound — it is what the TLS layer authenticated for
    /// this connection — and nothing reads this field to decide anything.
    /// `a_close_row_names_its_peer_by_endpoint_and_that_endpoint_decides_nothing`
    /// is the pin.
    peer: MeshId,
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
    upstream: Option<Upstream>,
    /// Held for as long as `upstream` is open, and dropped with the session.
    /// The slot is the CONNECTION's, not a request's: an idle stream keeps
    /// its socket, so it must keep its slot. Shared with the dial while it
    /// opens (`round_trip`), so an open the dial abandons keeps it too.
    upstream_permit: Option<Arc<UpstreamSlot>>,
    /// Counted over RECEIVED requests, from 0, for the cross-seat join.
    request_index: u64,
    tainted: bool,
    bind_attempt: Option<BindOutcome>,
    started_at: SystemTime,
    /// Why the handler ended the stream, for the close row that
    /// [`AgentStreamEnd::Local`] deliberately does not guess.
    local_close: Option<&'static str>,
}

impl KeyHoldingSession {
    fn new(inner: Arc<Inner>, peer: MeshId, open: AgentOpen) -> Self {
        Self {
            inner,
            open,
            peer,
            connection_id: uuid::Uuid::new_v4().to_string(),
            driver: Connection::new(),
            upstream: None,
            upstream_permit: None,
            request_index: 0,
            tainted: false,
            bind_attempt: None,
            started_at: SystemTime::now(),
            local_close: None,
        }
    }
}

/// One upstream connection's claim: a permit of the daemon-wide bound, counted
/// against its peer's share, both released when the stream's socket closes —
/// or, for an open the dial's timer abandoned, when that open RETURNS (Astra
/// review A8-04): the slot is shared (`Arc`) with every attempt of the dial,
/// so it is freed only when the last holder drops it.
struct UpstreamSlot {
    _fleet: tokio::sync::OwnedSemaphorePermit,
    peer: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for UpstreamSlot {
    fn drop(&mut self) {
        self.peer.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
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
    if let Err(error) = inner
        .work
        .spawn(async move {
            crate::grants::signing::decorate_request(&pins, &mut row).await;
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
///
/// `reserved` is a slot the caller already took for this exchange — a SIGN's,
/// claimed before its verdict spends (F-18) — and is used instead of taking
/// another.
async fn round_trip(
    upstream: &mut Option<Upstream>,
    permit: &mut Option<Arc<UpstreamSlot>>,
    reserved: Option<UpstreamSlot>,
    inner: &Inner,
    peer: MeshId,
    request: &[u8],
) -> Result<proxenos_ssh_agent_broker::framing::Frame, UpstreamError> {
    if upstream.is_none() {
        // The slot is taken BEFORE the socket, and held for the connection's
        // whole life. The operator's agent has a finite descriptor budget and
        // the local door does not queue behind this semaphore, so the fleet's
        // share of it is bounded here or nowhere.
        let slot = Arc::new(match reserved {
            Some(slot) => slot,
            None => inner
                .take_upstream_slot(peer)
                .ok_or(UpstreamError::Unavailable)?,
        });
        // A clone rides the dial (on Windows, into every blocking attempt): a
        // dial that fails, times out or is dropped with this request releases
        // only its own reference, and an open still running keeps the slot
        // taken until it returns (Astra review A8-04).
        *upstream = Some(
            crate::agent::upstream::dial(&inner.upstream, slot.clone())
                .await
                .map_err(|_| UpstreamError::Unavailable)?,
        );
        *permit = Some(slot);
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
            peer: _session_peer,
            connection_id,
            driver,
            upstream,
            upstream_permit,
            request_index,
            tainted,
            bind_attempt,
            started_at: _session_started_at,
            local_close,
        } = self;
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
                // The real type byte, as its sibling refusals record it
                // (gortyn/4.6 review F-54).
                message.first().copied().unwrap_or_default(),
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
                Ok(found) => {
                    let reason = unnamed_reason(&found);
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
        let sign_permit = if message.first() == Some(&kind::SIGN_REQUEST) {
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

        // A SIGN on a stream with no upstream connection yet claims its
        // upstream slot HERE, beside the sign permit and before the verdict
        // spends (gortyn/4.6 review F-18). Taken after, as it once was, a
        // sign-first client arriving while every slot was held spent a
        // counted use and wrote `grant.allowed{counted}` — then was refused
        // `upstream_unavailable`, and a retry spent again. Stock OpenSSH lists
        // identities first, which is why this was narrow, not why it was
        // right: bounds come before the verdict. An identities request spends
        // nothing, so it still claims its slot at the upstream exchange.
        let reserved = if message.first() == Some(&kind::SIGN_REQUEST) && upstream.is_none() {
            match inner.take_upstream_slot(peer) {
                Some(slot) => Some(slot),
                None => {
                    refuse(
                        inner,
                        connection_id,
                        open,
                        peer,
                        &requester,
                        "upstream_unavailable",
                        kind::SIGN_REQUEST,
                        index,
                        &gate,
                    )
                    .await;
                    // The stream stays up, as it does for `sign_capacity`: a
                    // transient bound is not teardown authority.
                    return AgentOutcome::Refused {
                        reason: "upstream_unavailable".into(),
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
            approval: None,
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
                match round_trip(
                    upstream,
                    upstream_permit,
                    reserved,
                    inner,
                    peer,
                    &[0, 0, 0, 1, 11],
                )
                .await
                {
                    Ok(frame) => {
                        // Coverage read #2, from the SAME snapshot: the STANDING
                        // union only, so a prompt-only key is withheld.
                        //
                        // Deliberately a second walk, AFTER the upstream round
                        // trip, not merged with the naming read before it: the
                        // grant PLANE's installed set is read here, so a
                        // revocation that lands during the round trip is
                        // reflected in this answer. Merging the two would move
                        // this read before the round trip to save one walk over
                        // a handful of records (gortyn/4.6 review F-108, ruled
                        // won't-fix 2026-09-23).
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
                                approval: None,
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
                    // Enforced at every posture (decision 4): the named-key
                    // pre-check above ran with `advisory: false`.
                    CoverageCheck::Ran,
                    None,
                    None,
                    0,
                );
                stamp_connection(&mut denial_row, *bind_attempt, *tainted);
                stamp(&mut denial_row, peer, &requester, open);
                denial_row.request_index = Some(index);
                let (decision, returned) = signing_verdict_holding(
                    &inner.plane,
                    &inner.audit,
                    &inner.work,
                    SigningRequest {
                        key_fp: &key_fp,
                        requester: Requester::Peer(&requester),
                        kind: context.sign_kind(),
                        now,
                        // The REQUEST's snapshot, so the verdict's membership
                        // is the one the requester was resolved from. Moved,
                        // not cloned: nothing reads it after the verdict, and
                        // a clone copies every member record (F-107).
                        set: Some(set),
                        presenting_endpoint_id: hex(&peer),
                        budget: Some(gate.clone()),
                        denial_request: Some(crate::grants::signing::DenialRequest {
                            row: denial_row,
                            started,
                            pins: inner.pins.clone(),
                        }),
                        // A peer seat asks here, never a local sandbox.
                        sandbox: None,
                    },
                    // Into the detached verdict task and back (F-21): a
                    // request cancelled mid-verdict leaves the permit with
                    // the verdict, not with the cancelled future.
                    sign_permit,
                )
                .await;
                // Held across the upstream exchange below.
                let _sign_permit = returned;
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
                        match round_trip(
                            upstream,
                            upstream_permit,
                            reserved,
                            inner,
                            peer,
                            forward.upstream_frame.as_slice(),
                        )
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
            // A peer's coverage ran whatever the posture (decision 4).
            CoverageCheck::Ran,
            grant_id,
            // Never advisory for a peer (decision 4), so there is no advisory
            // denial to report.
            None,
            micros(started),
        );
        stamp_connection(&mut row, *bind_attempt, *tainted);
        stamp(&mut row, peer, &requester, open);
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

        reply_outcome(refused, close_after_reply, &reply, local_close)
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
        let event = proxenos_audit::build_event(
            AgentConnectionClosedPayload {
                sandbox_id: String::new(),
                connection_id: self.connection_id.clone(),
                reason: reason.to_owned(),
                requests,
                duration_us: wall_micros(self.started_at),
                // Resolving the peer again here would need a snapshot the
                // close path does not have; the row's correlation is the
                // `connection_id` its request rows carry.
                peer_device_uuid: String::new(),
                // The close path holds no snapshot to resolve a requester
                // from, but the ENDPOINT is authenticated and always
                // present — so a close row is attributable even when its
                // request rows were cancelled or withheld.
                presenting_endpoint_id: hex(&self.peer),
                direction: DIRECTION_SERVED.to_owned(),
                correlation_id: self.open.correlation_id.clone(),
            },
            None,
            None,
            None,
            None,
        );
        let audit = self.inner.audit.clone();
        // The supervisor bounds its stream drain. Once this close has been
        // judged, aborting that drain must not cancel the append. Register
        // the worker BEFORE releasing the session's producer guard, or a
        // concurrent shutdown drain could observe a false empty interval.
        let write = self.inner.work.spawn(async move {
            audit.append_or_log(event).await;
        });
        drop(self);
        if let Err(error) = write.await {
            tracing::error!(%error, "agent tenant close audit task failed");
        }
    }
}

/// What crosses the wire for one judged request, and how its close row will
/// read. A free function over the request's final facts, so every arm is
/// reachable from a unit test.
///
/// `refused` is the record's refusal reason, if any; `close_after_reply` is
/// the CLOSE row's reason (`io` / `framing`) for an upstream fault that ends
/// the stream. The two are never confused: a wire refusal always carries the
/// REFUSAL's reason, and a close reason never crosses.
fn reply_outcome(
    refused: Option<&'static str>,
    close_after_reply: Option<&'static str>,
    reply: &[u8],
    local_close: &mut Option<&'static str>,
) -> AgentOutcome {
    if let Some(refusal) = refused {
        // Every refusal crosses TYPED with its reason, and the core's FAILURE
        // reply is discarded (P4-20) — the upstream's own FAILURE included,
        // which the core has already made `upstream_failed`. So no reply on
        // this door ever carries the FAILURE byte.
        let reason = refusal.to_owned();
        return match close_after_reply {
            Some(close) => {
                *local_close = Some(close);
                AgentOutcome::RefusedThenEnd { reason }
            }
            None => AgentOutcome::Refused { reason },
        };
    }
    // A served reply. Every upstream fault resolves its pending as a REFUSAL
    // (`unavailable` / `failed` both record one), so a close reason cannot
    // arrive here today (gortyn/4.6 review F-100). If a broker change ever
    // made it arrive, a release build FAILS CLOSED: the stream ends under
    // that close reason and the reply is not sent — the fault is not
    // silently dropped, and the close reason is not turned into a wire
    // refusal (round 2). Debug builds say so loudly first.
    if let Some(close) = close_after_reply {
        debug_assert!(false, "an upstream fault resolved as a served reply");
        *local_close = Some(close);
        return AgentOutcome::End;
    }
    let Some(message) = inner_message(reply) else {
        *local_close = Some("framing");
        return AgentOutcome::End;
    };
    AgentOutcome::Reply(message)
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
        stamp(&mut row, peer, requester, open);
        inner.append(row).await;
    }
}

/// WARN one line per installed `ssh-signing` record that names a PEER
/// requester — authority that can become live while this seat serves (P4-28).
///
/// This is the first of the approval surface's three carrying duties, and it
/// exists because the phone's grant rendering cannot yet show a requester
/// subtitle: an operator approved those requester rows while the dimension was
/// INERT, and setting `serve_ssh_agent` is what turns them into live authority.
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
            "serve_ssh_agent is set but NO grant set is installed: the requester rows this \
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
            "serve_ssh_agent is set but this seat resolves no device_uuid in the installed \
             membership: it authorizes nothing until it is enrolled."
        );
        return;
    };
    let Some(subject) = plane.subject_user() else {
        tracing::warn!(
            target: "grants",
            "serve_ssh_agent is set but this seat has no subject user: it authorizes nothing."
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
        // A scheduled record needs disclosure when installed: its not-before
        // boundary can activate it without another install or startup. This
        // future instant is used only to READ the signed binding for the WARN;
        // authorization continues to use the request's real clock.
        let Some(current) = record.valid_at(now.max(record.not_before_unix())) else {
            continue;
        };
        let Ok(proxenos_grants::Binding::SshSigningV1(binding)) =
            proxenos_grants::decode_binding(profile, current.binding())
        else {
            continue;
        };
        // The PEER requesters only. This seat's own uuid in the list is
        // served via `allow_self_requester`'s rule, never as a peer, so a
        // record naming only this seat names no peer — WARNing it as one
        // over-disclosed and suppressed the "no peer can be served" INFO
        // (gortyn/4.6 review F-31).
        let peers: Vec<&str> = binding
            .requester_device_uuids
            .iter()
            .map(String::as_str)
            .filter(|requester| *requester != seat)
            .collect();
        if peers.is_empty() {
            continue;
        }
        named += 1;
        if previous.is_some_and(|set| {
            set.records().iter().any(|old| {
                old.valid_at(now.max(old.not_before_unix()))
                    .is_some_and(|old| {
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
            requesters = %peers.join(","),
            keys = %binding.key_fingerprints.join(","),
            kinds = %binding.kinds.join(","),
            any_user = binding.any_user,
            users = %binding.users.join(","),
            any_destination = binding.any_destination,
            allow_unbound_destination = binding.allow_unbound_destination,
            destinations = %binding.dest_hostkey_fingerprints.join(","),
            namespaces = %binding.sshsig_namespaces.join(","),
            human_in_loop = current.human_in_loop(),
            not_before_unix = current.not_before_unix(),
            expires_at_unix = current.expires_at_unix(),
            valid_now = current.not_before_unix() <= now,
            "serve_ssh_agent: this ssh-signing record names a PEER requester \
             — within its validity window, any principal on that seat can ask for these keys"
        );
    }
    if named == 0 {
        tracing::info!(
            target: "grants",
            seq = set.seq(),
            "serve_ssh_agent: no installed ssh-signing record names a peer requester, so no \
             peer can be served yet"
        );
    }
}

#[cfg(test)]
mod tests;
