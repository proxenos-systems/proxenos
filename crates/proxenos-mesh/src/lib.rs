// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The proxd mesh-connection supervisor (byzantion/1.3) — the two halves the
//! transport seam deliberately does not own:
//!
//! - **Revoked-live-connection teardown (H9's daemon half).** The
//!   `AdmissionHook` gates NEW connections; the
//!   supervisor kills EXISTING ones. On snapshot-epoch advance, every
//!   registered connection whose peer left the `AuthorizedSet` is closed —
//!   both directions (we-dialed and they-dialed flow through one registration
//!   point), and the revocation sweep runs on EVERY poll tick, never only on
//!   snapshot change (the admit-vs-register race; exposure is bounded to one
//!   poll interval).
//! - **Presence/keepalive (H8).** iroh does no liveness detection: a graceful
//!   close is fast and informative, an abrupt endpoint loss is not surfaced.
//!   The supervisor owns an application-level keepalive and a pure
//!   Up|Degraded|Gone presence machine with observation-based reasons (the
//!   `TerminationReason` idiom). `PathMetrics` are surfaced as ADVISORY
//!   liveness only — never a state input, never a routing input until
//!   byzantion/phase-4.
//!
//! Scope (byzantion/3.2 — `future/0022` discharged): supervised connections
//! carry presence, and — on the service ALPNs — envelope-gated dispatch:
//! `proxenos/stoa/1` through the injected `StoaHandler` (byzantion/3.2) and,
//! since byzantion/4.3, `proxenos/inference/1` through the injected
//! `InferenceHandler` (each bound IFF its handler is configured;
//! fail-closed). NO session is ever minted for a fleet peer; attribution is
//! `Requestor::FleetPeer` via the signed envelope, threaded by the daemon's
//! handler. Unexpected streams on the presence ALPN are still closed unread.
//! Inbound `proxenos/coord/1` on the daemon endpoint is SERVED as of
//! byzantion/5.4 (`serve_coordinator`, default false — the phase-2 tripwire
//! retired deliberately with ADR 0020, exactly as the `future/0043` §7 plan
//! of record instructed): the serving half lives in `coord_server`, shared
//! verbatim with the standalone `proxenos-agora` persona.
//!
//! # ALPN registry (append-only — ALPN strings are wire-visible forever)
//!
//! Production ALPNs are namespaced `proxenos/<service>/<version>`:
//!
//! | ALPN | status |
//! |---|---|
//! | `proxenos/presence/1` | **bound** (byzantion/1.3, `PRESENCE_ALPN`) |
//! | `proxenos/coord/1` | **bound** (byzantion/2.1, `COORD_ALPN` — the coordination service: membership fetch/publish/notify + the advisory directory; served by `proxenos-agora` AND, as of byzantion/5.4, by the daemon supervisor IFF `serve_coordinator` (fail-closed; ADR 0020); spoken client-side by every seat; the one protocol a seat dials a member with no capability key for, and the one a seat with none dials (coordinator-roles part 1)) |
//! | `proxenos/a2a/1` | **unbound** (bound byzantion/3.2 to the fleet operations until stoa, owed release-readiness t13/104, moved them to `proxenos/stoa/1`; this build has no constant for it and does not offer it. That binding was a mis-implementation of the string's reserved purpose, corrected while only the company's own seats spoke it (rr-fleet-plan2-2): a correction, not a precedent, and the registry stays append-only. Reserved for real A2A) |
//! | `proxenos/inference/1` | **bound** (byzantion/4.3, `INFERENCE_ALPN` — the envelope-gated fleet inference data plane, ADR 0017; offered IFF an `InferenceHandler` is configured, fail-closed; chunked-symmetric framed streams with progress heartbeats; the stream semantics stay a two-way door behind the ALPN version) |
//! | `proxenos/ssh/1` | **bound** (gortyn/1.1 admission + gortyn/2.1 splice, `SSH_ALPN`, ADR 0029 — the fleet-SSH stream bridge). Offered IFF an `SshHandler` is configured (`[mesh].serve_ssh`, fail-closed — the stoa idiom; the outbound dial leg registers handler-free, the inference `WeDialed` exemption's twin); membership gates the connection at accept, the `ssh-admission` grant gates each STREAM at its open frame, an admitted stream splices to the seat-local destination, and the grant-coverage sweep clause is scoped to `ConnKind::Ssh` + `Direction::TheyDialed` — obligations whose discriminating tests are NOT the obvious ones (see the `ssh` module docs) |
//! | `proxenos/agent/1` | **retired** (bound gortyn/4.1 to mesh agent forwarding until stoa, owed release-readiness t13/104, renamed it `proxenos/ssh-agent/1`; this build has no constant for it and does not offer it. Never bound again (rr-stoa-agent1-retired-1)) |
//! | `proxenos/stoa/1` | **bound** (stoa, owed release-readiness t13/104, `STOA_ALPN` — the fleet operations: one seat's envelope-gated audit and pool reads of another, moved from `proxenos/a2a/1` with their frames, envelope and gates unchanged; offered IFF a `StoaHandler` is configured, fail-closed; the stream semantics stay a two-way door behind the ALPN version) |
//! | `proxenos/ssh-agent/1` | **bound** (stoa, owed release-readiness t13/104, `SSH_AGENT_ALPN`, ADR 0029 — mesh ssh-agent forwarding, renamed from `proxenos/agent/1` (bound gortyn/4.1) with its frames byte-identical: the key-holding seat's upstream ssh-agent reached per signature through its own `ssh-signing` verdict). Offered IFF an `SshAgentHandler` is configured (`[mesh].serve_ssh_agent`, fail-closed — the stoa idiom; the outbound dial leg registers handler-free, the ssh `WeDialed` exemption's twin); membership gates the connection at accept; framed throughout with its OWN caps, never the shared 4 MiB; ONE bidi stream per dialing agent connection FOR LIFE; bounds are per PEER across that peer's connections; retention is KEY-granular through the `Event::SshAgentKeyServed` write-site guard, and the grant-coverage sweep clause is scoped to `ConnKind::SshAgent` + `Direction::TheyDialed` — the same not-the-obvious-one discriminating-test shape as ssh (see the `ssh_agent` module docs). Served by the daemon's `KernelSshAgentHandler` (gortyn/4.2) when `[mesh].serve_ssh_agent` is set; dialed by the forwarding door (gortyn/4.3) |
//! | `proxenos/keryx/1` | **bound** (`future/0102`, `KERYX_ALPN` — two seats prove their capability keys to each other and then say what they have: the member list, the grant set, and what each enforces; then the seat with the older member list takes the newer one, and after it the newer grant set, each through its one install gate). Offered IFF a `KeryxHandler` is configured and the seat has a capability key (fail-closed); one exchange per connection, with its own frame cap, 4 KiB and 8 MiB for a file that was asked for; neither side says anything about itself before it has judged the other's proof; every send after that asks the installed set again, on a dialed connection too |
//! | `proxenos/submit/1` | **bound** (join-ceremony, `SUBMIT_ALPN` — the hosted relay's snapshot door, ADR 0028's door amendment: one request (a paid voucher and a signed snapshot) and one reply per connection, on the door's own endpoint under its own key, a member of no mesh; offered only by `proxenos-agora` IFF the door's config table is present (fail-closed); spoken only by the join step's short-lived endpoint, never by the running daemon) |
//!
//! # Close-code table (documented consts; informational, never trust-bearing)
//!
//! | code | meaning |
//! |---|---|
//! | 0 | `CLOSE_SHUTDOWN` — daemon shutdown; also a hosted relay's coordinator, on a session that makes room for a newer one |
//! | 1 | `CLOSE_ADMISSION_REJECT` — the admission hook's reject (emitted in proxenos-ipc) |
//! | 2 | `CLOSE_REVOKED` — epoch sweep teardown |
//! | 3 | `CLOSE_KEEPALIVE_TIMEOUT` — presence verdict |
//! | 4 | `CLOSE_PROTOCOL_ERROR` — keepalive protocol violation (a recorded M1.3 addition: the spec's table assigned no code for it); also the hosted coord router's Phase-1 bind deadline (byzantion/10, reason `bind-deadline`) — a connection that never named a slot has not followed the protocol; and the single-mesh coordinator's serving loop, agora's or a seat's: a peer that keeps a read, a write or a notice waiting past its limit (reason `request-deadline`), a request it cannot read (`bad-frame`), one with no body (`no-body`), or an answer it could not write (`answer-failed`); the hosted loop drops the connection there without this code; a seat's stoa serving loop, with `request-deadline`, `bad-frame` and `answer-failed` in the same cases; a keryx exchange, with the same three reasons, or past the limit of exchanges under way (`keryx-busy`); and a member's connection past the limit of its protocol (`<protocol>-connection-limit`) |
//! | 5 | `CLOSE_RELAY_DEAUTHORIZED` — the ceiling sweep clause (byzantion/5.3): the connection's selected path transits a relay outside the effective set |
//!
//! # Observability contract (tracing + the MeshEvent feed)
//!
//! The stable observable surface is structured tracing on target `mesh`
//! plus, since byzantion/2.1, the OPTIONAL `MeshEvent` feed
//! (`MeshConfig::events`) — the daemon's audit pump appends the three
//! `mesh.*` kinds from it, kernel-initiated, while this crate stays
//! audit-free (agora shares the machinery and never writes a seat chain).
//! The
//! event registry below is APPEND-ONLY (like the ALPN registry — the live-run
//! harnesses parse these names forever) and splits by role: lifecycle events
//! (rare transitions) are INFO, periodic telemetry is DEBUG (harnesses run
//! `info,mesh=debug`).
//!
//! Lifecycle (INFO):
//! `mesh_started{policy, epoch, members, endpoint_id}`,
//! `snapshot_installed{epoch, members, source}`,
//! `snapshot_rollback_refused{current, candidate, source}`,
//! `snapshot_rejected{error, source}` (WARN),
//! `conn_registered{peer, direction}`,
//! `conn_closed{peer, direction, reason}`,
//! `presence_changed{peer, from, to, reason}`,
//! `coordinator_connected{coordinator}` /
//! `coordinator_disconnected{coordinator, cause}` (byzantion/2.1 — the `source`
//! field on the three snapshot events is byzantion/2.1's appended field,
//! `source ∈ {file, coordinator, publish, reevaluate, kept, peer}` append-only
//! (`publish` joined at byzantion/5.4 — an inbound publish that installs is
//! the seat's OWN trust-state transition; `kept` at release-readiness
//! t13/215 — the seat's own kept list, at start; `peer` with `future/0102` —
//! another member handed the list over); field growth is additive,
//! never a rename),
//! `relay_dropped{url}` (WARN, byzantion/5.3 — a relay left this seat's
//! live relay map under the ceiling: an out-of-ceiling bootstrap/config
//! relay at the ceiling's arrival, or a de-authorized/de-selected relay at
//! an epoch advance),
//! `relay_hint_stripped{peer, url}` (WARN, byzantion/5.3 — a composed
//! out-of-ceiling relay hint was STRIPPED at dial time; the dial proceeds
//! on its remaining paths, never refused. Once per (peer, epoch)).
//!
//! Telemetry (DEBUG):
//! `path_report{peer, direction, path_kind, rtt_ms, relay_url}`
//! (byzantion/1.4) — one per supervised connection per keepalive interval,
//! UNCONDITIONAL (tick-driven, never pong-gated: samples keep flowing when
//! pongs fail and when nothing transitions), values verbatim from
//! `MeshConn::path()` at emission time (`rtt_ms` is the transport's smoothed
//! RTT; absent values log as `-`). Advisory telemetry only — never a state or
//! routing input; `PathMetrics.path_changes` stays a stateless 0 until an
//! in-process consumer arrives (byzantion/phase-4).
//!
//! # Keepalive vs the QUIC idle timeout (do not "fix")
//!
//! With production knobs (10 s interval × 4 misses ≈ 40 s), iroh's ~30 s QUIC
//! idle timeout fires FIRST on total peer loss, so an abruptly-vanished peer
//! surfaces as `Gone{transport_error}`; the keepalive verdict
//! (`Gone{keepalive_timeout}`) wins when the peer's transport still ACKs but
//! the application is wedged. Both are honest observations — reasons state
//! what was OBSERVED, never inferred.

#[cfg(feature = "mesh")]
mod carrier;
#[cfg(feature = "mesh")]
pub mod coord;
#[cfg(feature = "mesh")]
pub mod coord_server;
#[cfg(feature = "mesh")]
mod coordinator;
#[cfg(feature = "mesh")]
pub mod endpoint;
#[cfg(feature = "mesh")]
pub mod inference;
#[cfg(feature = "mesh")]
mod keepalive;
#[cfg(feature = "mesh")]
pub mod keryx;
#[cfg(feature = "mesh")]
mod keyfile;
#[cfg(feature = "mesh")]
mod outbound;
#[cfg(feature = "mesh")]
pub mod presence;
#[cfg(feature = "mesh")]
mod relays;
#[cfg(feature = "mesh")]
pub mod ssh;
#[cfg(feature = "mesh")]
pub mod ssh_agent;
#[cfg(feature = "mesh")]
pub mod stoa;
#[cfg(feature = "mesh")]
mod supervisor;

/// The ONE managed-relay matching rule (byzantion/10.5a): the supervisor
/// decides where a voucher attaches with it, and the daemon decides whether to
/// fetch one at all with it.
#[cfg(feature = "mesh")]
pub use endpoint::relay_url_is_managed;
/// The ONE cached-voucher verdict (R4b): `MeshSupervisor::start` judges it
/// against the root it pinned, and the daemon acts on it for the cache file.
#[cfg(feature = "mesh")]
pub use endpoint::{CachedVoucher, VoucherJudgment};
#[cfg(feature = "mesh")]
pub use inference::{
    InfHeader, InferenceClient, InferenceHandler, InferenceOutcome, RemoteInferenceReply,
    RemoteInferenceRequest,
};
#[cfg(feature = "mesh")]
pub use keryx::{KeryxClient, KeryxError, KeryxHandler};
#[cfg(feature = "mesh")]
pub use keyfile::{
    KeyfileError, TransportKey, create_mesh_dir, load_capability_key,
    load_or_create_capability_key, load_or_create_transport_key, load_transport_key,
};
/// Re-exported for the daemon wiring (the policy is part of [`MeshConfig`]'s
/// surface; consumers should not need a direct proxenos-mesh-cert edge).
#[cfg(feature = "mesh")]
pub use proxenos_mesh_cert::VerifierPolicy;
/// Re-exported for the daemon's stoa handler (byzantion/3.2 — the serving
/// gate runs clauses 1–4 via [`verify_envelope`] and clause 5 on
/// [`VerifiedEnvelope::grant_payload`]; the `VerifierPolicy` precedent:
/// consumers should not need a direct proxenos-mesh-cert edge).
#[cfg(feature = "mesh")]
pub use proxenos_mesh_cert::{
    AuthorizedSet, CapabilityEnvelopePayload, EnvelopeError, VerifiedEnvelope, verify_envelope,
};
#[cfg(feature = "mesh")]
pub use ssh::{SshAdmission, SshClient, SshDialed, SshHandler, SshOpen, wall_ms};
#[cfg(feature = "mesh")]
pub use ssh_agent::{
    AGENT_MAX_FRAME_LEN, AGENT_MAX_INNER_MESSAGE_LEN, AGENT_OPEN_MAX_LEN,
    AGENT_PEER_CONNECTION_LIMIT, AGENT_PEER_STREAM_LIMIT, AgentClient, AgentClientError,
    AgentClientStream, AgentDialed, AgentKeySink, AgentKeySinkError, AgentOpen, AgentOpenVerdict,
    AgentOutcome, AgentSession, AgentStreamEnd, AttestedPrincipal, SshAgentHandler,
    agent_stream_end_str,
};
#[cfg(feature = "mesh")]
pub use stoa::{StoaClient, StoaHandler, StoaRequest, StoaResponse};
#[cfg(feature = "mesh")]
pub use supervisor::{
    CoordinatorPeer, GrantSweepClient, HostResumeClient, KeepaliveConfig, KeptList, MeshConfig,
    MeshEvent, MeshStartError, MeshStatusClient, MeshSupervisor, PeerStatus, PeerStatusClient,
    REJECTION_ROWS_PER_SOURCE_PER_TICK, RelayAuthClient, SavedList, StaticPeer, path_kind_str,
    start_list,
};

/// The presence ALPN — always bound by the supervisor (see the crate-level
/// registry table).
#[cfg(feature = "mesh")]
pub const PRESENCE_ALPN: &[u8] = b"proxenos/presence/1";

/// The stoa ALPN: the fleet operations, one seat's audit and pool reads of
/// another (see the crate-level registry table). Bound by the supervisor IFF
/// a [`StoaHandler`] is configured (fail-closed); every operation on it
/// presents a signed capability envelope, verified on the serving seat
/// against its own installed set.
#[cfg(feature = "mesh")]
pub const STOA_ALPN: &[u8] = b"proxenos/stoa/1";

/// The coordination-service ALPN (byzantion/2.1; see the crate-level registry
/// table). Bound by `proxenos-agora`'s coordinator half AND, as of
/// byzantion/5.4 (ADR 0020), by the daemon supervisor IFF
/// `serve_coordinator` (fail-closed — the stoa/inference idiom); spoken
/// client-side by every seat (dialed connections to configured/derived
/// coordinators). Both personas serve the ONE `coord_server`
/// implementation. Defined once, in `proxenos-ipc`, whose admission hook
/// dials a keyless member for this protocol only (coordinator-roles part 1).
#[cfg(feature = "mesh")]
pub const COORD_ALPN: &[u8] = proxenos_ipc::COORD_ALPN;

/// The fleet inference data-plane ALPN (byzantion/4.3, ADR 0017; see the
/// crate-level registry table). Bound by the supervisor IFF an
/// [`InferenceHandler`] is configured (fail-closed — the stoa precedent);
/// every stream presents a signed capability envelope, verified at stream
/// START on the serving seat; stream LIFE is governed by the epoch sweep
/// (inference connections register in the supervisor registry BOTH
/// directions).
#[cfg(feature = "mesh")]
pub const INFERENCE_ALPN: &[u8] = b"proxenos/inference/1";

/// The fleet-SSH admission ALPN (gortyn/1.1, ADR 0029; see the crate-level
/// registry table) — **BOUND.** Offered by `MeshSupervisor::start` IFF
/// [`MeshConfig::ssh_handler`] is configured (`[mesh].serve_ssh`, fail-closed
/// — the stoa idiom); `register()`'s no-handler leg still closes it
/// `ssh-not-served`, which is unreachable through the transport and kept as
/// the refusal a missing handler must produce rather than a panic. Admission
/// is per STREAM against the `ssh-admission` grant; teardown is the grant
/// sweep clause, which MUST stay scoped to `ConnKind::Ssh` (see the [`ssh`]
/// module docs for why the discriminating test is not the obvious one).
#[cfg(feature = "mesh")]
pub const SSH_ALPN: &[u8] = b"proxenos/ssh/1";

/// The mesh agent-forwarding ALPN (gortyn/4.1; see the crate-level registry
/// table) — **BOUND**, and served by the daemon's `KernelSshAgentHandler`
/// (gortyn/4.2). Offered by `MeshSupervisor::start` IFF
/// [`MeshConfig::ssh_agent_handler`] is configured (`[mesh].serve_ssh_agent`,
/// fail-closed — the stoa idiom);
/// `register()`'s no-handler leg closes it `agent-not-served`, which is
/// unreachable through the transport and kept as the refusal a missing
/// handler must produce rather than a panic.
///
/// Deliberately NOT paired with a directory-service publish, and not at
/// gortyn/4.2 either: publishing an `agent` flag would be a fleet-wide map
/// of where the keys are, readable passively by every member and by a hosted
/// coordinator, in an append-only registry, with zero consumers — the
/// dialing seat names its key-holding seat by uuid, so a discovery hint adds
/// nothing. (What this does not hide: a member can still probe which seats
/// offer the ALPN, and audit rows name the pairs.)
#[cfg(feature = "mesh")]
pub const SSH_AGENT_ALPN: &[u8] = b"proxenos/ssh-agent/1";

/// The keryx ALPN (`future/0102`; see the crate-level registry table). Bound by the
/// supervisor IFF a [`KeryxHandler`] is configured and the seat has a capability key.
/// It publishes no directory service.
#[cfg(feature = "mesh")]
pub const KERYX_ALPN: &[u8] = b"proxenos/keryx/1";

/// The hosted relay's snapshot-door ALPN (join-ceremony; see the crate-level
/// registry table): ONE request (a paid voucher and a signed snapshot) and
/// one reply per connection, on the door's own endpoint under its own key.
/// Offered only by `proxenos-agora`, iff the door's config table is present;
/// spoken only by the join step's short-lived endpoint.
#[cfg(feature = "mesh")]
pub const SUBMIT_ALPN: &[u8] = proxenos_ipc::SUBMIT_ALPN;

/// The mDNS LAN-discovery service name (byzantion/2.1, the ratified rider) —
/// announcements appear as `<endpoint-id>._proxenosv1._udp.local` on the
/// local segment. APPEND-ONLY like the ALPN registry (wire-visible on every
/// LAN forever; changing it partitions discovery between versions — a
/// successor is `proxenosv2`, never an edit). Proxenos-scoped rather than
/// the `irohv1` default so unrelated iroh apps neither see nor are seen by
/// proxenos endpoints at the announcement layer; it discloses nothing the
/// `proxenos/...` ALPNs don't already put on the wire. Addressing only —
/// admission gates every discovered connection exactly as any other.
#[cfg(feature = "mesh")]
pub const LAN_DISCOVERY_SERVICE_NAME: &str = "proxenosv1";

/// The advisory-directory SERVICE-STRING registry (byzantion/2.1; append-only
/// like the ALPN registry — `NodeAddr.services` strings are ALPN middle
/// segments, published fleet-wide):
///
/// | service string | status |
/// |---|---|
/// | `presence` | **bound** (byzantion/2.1 — the daemon's self-published flag; derived dialing targets entries advertising it) |
/// | `a2a` | **unbound** (bound byzantion/3.2 until stoa, t13/104; this build does not publish it. Reserved for real A2A, with `proxenos/a2a/1`) |
/// | `inference` | **bound** (byzantion/4.2 — self-published IFF the seat serves fleet inference (`[mesh].serve_inference`); advisory only, and NO model IDs or namespace strings ever enter the directory (ADR 0018). Since byzantion/4.3 the flag names BOTH halves: `query_pools` over stoa and the bound `proxenos/inference/1` data plane) |
/// | `coord` | **bound** (byzantion/5.4, ADR 0020 — self-published IFF the seat serves the embedded coordinator (`[mesh].serve_coordinator`); advisory reachability only, AND consumed: seats derive coordinator fetch targets from membership ∩ directory entries advertising it — static `[[mesh.coordinators]]` stays the bootstrap + manual override) |
/// | `stoa` | **bound** (stoa, t13/104 — self-published IFF the seat serves stoa; advisory reachability only, never authorization) |
#[cfg(feature = "mesh")]
pub const PRESENCE_SERVICE: &str = "presence";

/// The stoa directory service string (see the registry table above).
#[cfg(feature = "mesh")]
pub const STOA_SERVICE: &str = "stoa";

/// The inference directory service string (byzantion/4.2; see the registry
/// table above — the fleet puller targets present peers advertising it).
#[cfg(feature = "mesh")]
pub const INFERENCE_SERVICE: &str = "inference";

/// The coordinator directory service string (byzantion/5.4; see the
/// registry table above — published AND consumed: derived coordinator
/// polling targets members advertising it).
#[cfg(feature = "mesh")]
pub const COORD_SERVICE: &str = "coord";

/// Application close code: daemon shutdown. A hosted relay's coordinator also ends
/// a session with it that makes room for a newer one.
#[cfg(feature = "mesh")]
pub const CLOSE_SHUTDOWN: u32 = 0;
/// Application close code: admission reject. Emitted by proxenos-ipc's
/// `AdmissionHook` at `after_handshake` — documented here so the table is in
/// one place; this crate never sends it.
#[cfg(feature = "mesh")]
pub const CLOSE_ADMISSION_REJECT: u32 = 1;
/// Application close code: the peer left the `AuthorizedSet`, or is a member
/// with no capability key (epoch sweep).
#[cfg(feature = "mesh")]
pub const CLOSE_REVOKED: u32 = 2;
/// Application close code: the keepalive presence verdict.
#[cfg(feature = "mesh")]
pub const CLOSE_KEEPALIVE_TIMEOUT: u32 = 3;
/// Application close code: keepalive protocol violation (unknown frame kind,
/// or frames on the wrong stream). A recorded M1.3 addition to the spec's
/// 0–3 table, which assigned no code for the violation close it requires.
///
/// Reused by the hosted coord router's Phase-1 bind deadline (byzantion/10,
/// reason `bind-deadline`): a connection that never named a slot has not
/// followed the protocol either. Reused rather than minting a sixth code
/// deliberately — the deadline is state-independent by design, and a code of
/// its own would tell a prober that this relay runs the hosted router.
///
/// Reused too by the single-mesh coordinator's serving loop, agora's or a
/// seat's: for a peer that keeps a read, a write or a notice waiting past its
/// limit (reason `request-deadline`), for a request it cannot read
/// (`bad-frame`) or that has no body (`no-body`), and for an answer it could
/// not write (`answer-failed`). The hosted loop drops the connection there
/// without this code. A coordinator's client closes with it too
/// (`request-deadline`), on a coordinator that leaves an exchange unfinished.
///
/// A seat's stoa serving loop closes with it for the same reasons but `no-body`.
/// And it closes a member's connection past the limit of its protocol
/// (`stoa-connection-limit` and so on), before that is registered.
#[cfg(feature = "mesh")]
pub const CLOSE_PROTOCOL_ERROR: u32 = 4;
/// Application close code: the connection's selected path transits a relay
/// outside the seat's effective ceiling (the byzantion/5.3 sweep clause —
/// the relay analog of [`CLOSE_REVOKED`]).
#[cfg(feature = "mesh")]
pub const CLOSE_RELAY_DEAUTHORIZED: u32 = 5;

#[cfg(feature = "mesh")]
/// Why an outbound mesh call failed. The daemon maps these onto the eight
/// wire error codes at the dispatch site (no new codes — the standing rule).
#[derive(Debug, thiserror::Error)]
pub enum MeshCallError {
    /// This seat has no capability signing key — the phase-3 rider's
    /// outbound-refusal posture; the message names the keyfile to provision.
    #[error("no capability key at {}: provision the seat's capability key; this call needs it", path.display())]
    NoCapabilityKey {
        /// The configured keyfile path.
        path: std::path::PathBuf,
    },
    /// The named peer device is not in OUR installed authorized set.
    #[error("peer device {0} is not in the installed authorized set")]
    UnknownPeer(String),
    /// Our own endpoint has no cert in the installed set (a bootstrap-order
    /// posture: an issuer outside the fleet can mint nothing verifiable).
    #[error("this seat's endpoint has no cert in the installed authorized set")]
    SelfNotInSet,
    /// The envelope mint refused the payload shape (a structural bug — a
    /// well-formed dispatch arm never produces one).
    #[error("envelope mint refused: {0}")]
    Mint(&'static str),
    /// Dial / stream / timeout failure.
    #[error("peer unreachable: {0}")]
    Unreachable(String),
    /// The serving seat refused (envelope denial or insufficient grant);
    /// carries the append-only denial reason.
    #[error("peer refused the request: {0}")]
    Refused(String),
    /// The peer answered outside the protocol (missing body). On the ssh-agent
    /// dial, any wire violation on the decision frame, after the stream is
    /// reset.
    #[error("mesh protocol error: {0}")]
    Protocol(String),
    /// The mesh supervisor is not running (shutdown race).
    #[error("mesh supervisor stopped")]
    SupervisorStopped,
}
